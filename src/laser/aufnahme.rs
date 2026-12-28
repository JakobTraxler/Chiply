//! Bilder von der Webcam holen.

use super::kamera::Farbbild;
use std::sync::atomic::{AtomicBool, Ordering};

fn grenze(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

fn yuv(y: u8, u: u8, v: u8) -> [u8; 3] {
    // BT.601, eingeschränkter Bereich
    let (c, d, e) = (298 * (y as i32 - 16), u as i32 - 128, v as i32 - 128);
    [grenze((c + 409 * e + 128) >> 8), grenze((c - 100 * d - 208 * e + 128) >> 8), grenze((c + 516 * d + 128) >> 8)]
}

/// Anfang und Länge der Abschnitte bis zu den Bilddaten
fn abschnitte(d: &[u8]) -> Vec<(u8, usize, usize)> {
    let mut l = Vec::new();
    let mut i = 2;
    while i + 4 <= d.len() && d[i] == 0xFF {
        let n = 2 + u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
        l.push((d[i + 1], i, n));
        if d[i + 1] == 0xDA || i + n > d.len() {
            break;
        }
        i += n;
    }
    l
}

/// Viele Webcams lassen die Huffman-Tabellen weg, weil es immer die aus der Norm sind: dann einsetzen
fn mit_tabellen(d: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    let l = abschnitte(d);
    let Some(sos) = l.iter().find(|a| a.0 == 0xDA) else { return d.into() };
    if l.iter().any(|a| a.0 == 0xC4) {
        return d.into();
    }
    // die Tabellen aus der Norm stehen in jedem Bild, das der eigene Schreiber macht
    let mut b = Vec::new();
    if image::RgbImage::new(8, 8).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Jpeg).is_err() {
        return d.into();
    }
    let mut o = d[..sos.1].to_vec();
    for a in abschnitte(&b).iter().filter(|a| a.0 == 0xC4) {
        o.extend(&b[a.1..a.1 + a.2]);
    }
    o.extend(&d[sos.1..]);
    o.into()
}

/// Rohdaten der Kamera in Farbpunkte umrechnen; `art` wie bei FourCC
pub fn umrechnen(art: &str, w: usize, h: usize, d: &[u8]) -> Option<Farbbild> {
    let n = w * h;
    let rgb = match art {
        "MJPG" => {
            let im = image::load_from_memory_with_format(&mit_tabellen(d), image::ImageFormat::Jpeg).ok()?.to_rgb8();
            return Some(Farbbild { w: im.width() as usize, h: im.height() as usize, rgb: im.into_raw() });
        }
        "YUYV" if d.len() >= n * 2 => d[..n * 2].chunks_exact(4).flat_map(|c| {
            let (a, b) = (yuv(c[0], c[1], c[3]), yuv(c[2], c[1], c[3]));
            [a[0], a[1], a[2], b[0], b[1], b[2]]
        }).collect(),
        "NV12" if d.len() >= n + n / 2 => (0..n).flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let k = n + y / 2 * w + (x & !1);
            yuv(d[i], d[k], d[k + 1])
        }).collect(),
        "GRAY" if d.len() >= n => d[..n].iter().flat_map(|g| [*g; 3]).collect(),
        "RGB3" if d.len() >= n * 3 => d[..n * 3].to_vec(),
        "BGR3" if d.len() >= n * 3 => d[..n * 3].chunks_exact(3).flat_map(|c| [c[2], c[1], c[0]]).collect(),
        _ => return None,
    };
    Some(Farbbild { w, h, rgb })
}

#[cfg(all(windows, not(test)))]
mod echt {
    use super::*;
    use nokhwa::pixel_format::RgbFormat;
    use nokhwa::utils::{ApiBackend, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType};

    pub fn liste() -> Vec<String> {
        nokhwa::query(ApiBackend::Auto).map(|l| l.iter().map(|c| c.human_name()).collect()).unwrap_or_default()
    }

    pub fn laufen(name: &str, halt: &AtomicBool, neu: &mut dyn FnMut(Farbbild)) -> Result<(), String> {
        let l = nokhwa::query(ApiBackend::Auto).map_err(|e| format!("Kameras lassen sich nicht abfragen: {e}"))?;
        let i = l.iter().find(|c| c.human_name() == name).map(|c| c.index().clone()).unwrap_or(CameraIndex::Index(0));
        let mut k = nokhwa::Camera::new(i, RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestResolution)).map_err(|e| format!("Die Kamera lässt sich nicht öffnen. Verwendet sie gerade ein anderes Programm? ({e})"))?;
        k.open_stream().map_err(|e| format!("Die Kamera liefert kein Bild: {e}"))?;
        let mut fehl = 0;
        while !halt.load(Ordering::Relaxed) {
            match k.frame() {
                Ok(b) => {
                    let r = b.resolution();
                    let art = match b.source_frame_format() {
                        FrameFormat::MJPEG => "MJPG",
                        FrameFormat::YUYV => "YUYV",
                        FrameFormat::NV12 => "NV12",
                        FrameFormat::GRAY => "GRAY",
                        FrameFormat::RAWRGB => "RGB3",
                        FrameFormat::RAWBGR => "BGR3",
                    };
                    match umrechnen(art, r.width() as usize, r.height() as usize, b.buffer()) {
                        Some(f) => {
                            fehl = 0;
                            neu(f);
                        }
                        None => fehl += 1,
                    }
                }
                Err(_) => fehl += 1,
            }
            if fehl > 40 {
                return Err("Von der Kamera kommen keine brauchbaren Bilder mehr.".into());
            }
            // zum Ausrichten reichen ein paar Bilder je Sekunde
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        let _ = k.stop_stream();
        Ok(())
    }
}

/// Ohne Windows: Bilddatei aus CHIPLY_KAMERA (für Tests)
#[cfg(not(all(windows, not(test))))]
mod echt {
    use super::*;
    pub fn liste() -> Vec<String> {
        std::env::var("CHIPLY_KAMERA").ok().map(|_| vec!["Testbild".to_string()]).unwrap_or_default()
    }
    pub fn laufen(_: &str, halt: &AtomicBool, neu: &mut dyn FnMut(Farbbild)) -> Result<(), String> {
        let p = std::env::var("CHIPLY_KAMERA").map_err(|_| "Kamera gibt es hier nicht.".to_string())?;
        while !halt.load(Ordering::Relaxed) {
            let im = image::open(&p).map_err(|e| e.to_string())?.to_rgb8();
            neu(Farbbild { w: im.width() as usize, h: im.height() as usize, rgb: im.into_raw() });
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Ok(())
    }
}

pub use echt::{laufen, liste};
