//! Bilder nachzeichnen: aus einem Foto oder einer Zeichnung (PNG, JPG …) werden Konturen.
//! „Linien“ macht aus jedem Strich eine Linie in der Mitte, „Flächen“ fährt die Ränder nach.
//! Gerechnet wird in Bildpunkten, x nach rechts, y nach unten.

use crate::fraes::dxf::RawPath;
use crate::fraes::geom::*;
use std::collections::HashMap;

/// Helligkeit 0 (schwarz) … 255 (weiß)
#[derive(Clone)]
pub struct Grau {
    pub w: usize,
    pub h: usize,
    pub v: Vec<u8>,
    /// so viel wurde ein kleines Bild vergrößert
    pub mal: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Art {
    Linien,
    Flaechen,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wahl {
    pub art: Art,
    /// ab dieser Dunkelheit zählt ein Punkt als gezeichnet (0…255)
    pub schwelle: f64,
    pub umkehren: bool,
    /// ungleiches Licht ausgleichen (abfotografiertes Papier)
    pub foto: bool,
    /// 0 = wie gezeichnet … 10 = sehr glatt
    pub glatt: f64,
    /// Flecken und Löcher bis zu diesem Durchmesser weglassen (Bildpunkte)
    pub klein: f64,
    /// Lücken zwischen Linienenden bis zu dieser Weite schließen (Bildpunkte)
    pub luecke: f64,
    /// äußeren Rand der Zeichnung als geschlossene Kontur
    pub rand: bool,
    /// offene Striche weglassen, nur geschlossene Konturen behalten
    pub nur_zu: bool,
}

#[derive(Clone, Default)]
pub struct Bahnen {
    pub linien: Vec<(Vec<P>, bool)>,
    /// mittlere Strichbreite in Bildpunkten
    pub strich: f64,
}

/// Bild öffnen, auf eine gut rechenbare Größe bringen
pub fn laden(pfad: &std::path::Path) -> Result<Grau, String> {
    let daten = std::fs::read(pfad).map_err(|e| e.to_string())?;
    lesen(&daten)
}

pub fn lesen(daten: &[u8]) -> Result<Grau, String> {
    use image::ImageDecoder;
    let fehler = |e: image::ImageError| format!("Das Bild lässt sich nicht lesen ({e})");
    let mut dec = image::ImageReader::new(std::io::Cursor::new(daten)).with_guessed_format().map_err(|e| e.to_string())?.into_decoder().map_err(fehler)?;
    let lage = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut b = image::DynamicImage::from_decoder(dec).map_err(fehler)?;
    b.apply_orientation(lage);
    // hochgezogene Pixelgrafik: erst auf die echten Bildpunkte zurück
    let k = pixelblock(&b.to_rgb8());
    if k > 1 {
        b = b.resize_exact(b.width() / k, b.height() / k, image::imageops::FilterType::Nearest);
    }
    let seite = b.width().max(b.height());
    if b.width() < 3 || b.height() < 3 {
        return Err("Das Bild ist zu klein".into());
    }
    let mut mal = 1.0;
    if seite > 2400 {
        b = b.thumbnail(2400, 2400);
    } else if seite < 1000 {
        let f = (1600 / seite).clamp(2, 10);
        mal = f as f64;
        b = b.resize_exact(b.width() * f, b.height() * f, image::imageops::FilterType::CatmullRom);
    }
    let rgba = b.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    // farbige Striche sollen so dunkel zählen wie graue: halb Helligkeit, halb dunkelster Farbkanal
    let mut v: Vec<u8> = rgba
        .pixels()
        .map(|p| {
            let [r, g, b, a] = p.0;
            let hell = 0.3 * r as f32 + 0.59 * g as f32 + 0.11 * b as f32;
            let d = 0.5 * hell + 0.5 * r.min(g).min(b) as f32;
            let a = a as f32 / 255.0;
            (d * a + 255.0 * (1.0 - a)).round() as u8
        })
        .collect();
    // weiße Striche auf durchsichtigem Grund: die Deckkraft ist die Zeichnung
    let (lo, hi) = v.iter().fold((255u8, 0u8), |(l, h), x| (l.min(*x), h.max(*x)));
    if hi - lo < 60 && rgba.pixels().any(|p| p.0[3] < 128) {
        v = rgba.pixels().map(|p| 255 - p.0[3]).collect();
    }
    Ok(Grau { w, h, v, mal })
}

/// Kantenlänge der Klötze, aus denen das Bild besteht (1 = normale Bildpunkte)
fn pixelblock(b: &image::RgbImage) -> u32 {
    let (w, h) = b.dimensions();
    let verschieden = |p: &image::Rgb<u8>, q: &image::Rgb<u8>| (0..3).any(|i| p.0[i].abs_diff(q.0[i]) > 24);
    let mut wo: HashMap<u32, usize> = HashMap::new();
    for y in (0..h).step_by(3) {
        for x in 1..w {
            if verschieden(b.get_pixel(x - 1, y), b.get_pixel(x, y)) {
                *wo.entry(x).or_default() += 1;
            }
        }
    }
    for x in (0..w).step_by(3) {
        for y in 1..h {
            if verschieden(b.get_pixel(x, y - 1), b.get_pixel(x, y)) {
                *wo.entry(y).or_default() += 1;
            }
        }
    }
    let ges: usize = wo.values().sum();
    if ges < 20 {
        return 1;
    }
    (2..=(w.min(h) / 24).max(2)).rev().find(|k| wo.iter().filter(|e| e.0 % k == 0).map(|e| e.1).sum::<usize>() as f64 > 0.97 * ges as f64 && wo.len() > 8).unwrap_or(1)
}

/// weicher machen (1 2 1), nimmt einzelnen Punkten das Rauschen
fn weich(v: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut a = vec![0.0; v.len()];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            a[i] = (v[i - (x > 0) as usize] + 2.0 * v[i] + v[i + (x + 1 < w) as usize]) / 4.0;
        }
    }
    let mut b = vec![0.0; v.len()];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            b[i] = (a[if y > 0 { i - w } else { i }] + 2.0 * a[i] + a[if y + 1 < h { i + w } else { i }]) / 4.0;
        }
    }
    b
}

/// Helligkeit des Papiers je Feld, dazwischen fließend
fn papier(g: &Grau) -> Vec<f32> {
    let n = 16usize;
    let mut feld = vec![0.0f32; n * n];
    for fy in 0..n {
        for fx in 0..n {
            let mut hist = [0usize; 256];
            let mut k = 0;
            for y in fy * g.h / n..((fy + 1) * g.h / n).max(fy * g.h / n + 1).min(g.h) {
                for x in fx * g.w / n..((fx + 1) * g.w / n).max(fx * g.w / n + 1).min(g.w) {
                    hist[g.v[y * g.w + x] as usize] += 1;
                    k += 1;
                }
            }
            let mut rest = k / 5;
            let mut q = 255;
            while q > 0 && rest >= hist[q] {
                rest -= hist[q];
                q -= 1;
            }
            feld[fy * n + fx] = q as f32;
        }
    }
    // Papier wird nur allmählich dunkler. Von der hellsten Stelle aus weiterlaufen; was plötzlich dunkel ist, ist ausgemalt.
    let nachbarn = |k: usize| NACHBAR.iter().map(move |(dx, dy)| ((k % n) as i32 + dx, (k / n) as i32 + dy)).filter(|(x, y)| (0..n as i32).contains(x) && (0..n as i32).contains(y)).map(|(x, y)| y as usize * n + x as usize);
    let hell = (0..n * n).max_by(|a, b| feld[*a].total_cmp(&feld[*b])).unwrap();
    let mut papier = vec![false; n * n];
    papier[hell] = true;
    let mut st = vec![hell];
    while let Some(k) = st.pop() {
        for j in nachbarn(k) {
            if !papier[j] && feld[j] > 0.72 * feld[k] {
                papier[j] = true;
                st.push(j);
            }
        }
    }
    while papier.iter().any(|p| !p) {
        let neu: Vec<(usize, f32)> = (0..n * n).filter(|k| !papier[*k]).filter_map(|k| {
            let l: Vec<f32> = nachbarn(k).filter(|j| papier[*j]).map(|j| feld[j]).collect();
            (!l.is_empty()).then(|| (k, l.iter().sum::<f32>() / l.len() as f32))
        }).collect();
        for (k, v) in neu {
            feld[k] = v;
            papier[k] = true;
        }
    }
    let mut out = vec![0.0; g.w * g.h];
    for y in 0..g.h {
        let v = ((y as f32 + 0.5) / g.h as f32 * n as f32 - 0.5).clamp(0.0, n as f32 - 1.001);
        let (y0, fy) = (v as usize, v.fract());
        for x in 0..g.w {
            let u = ((x as f32 + 0.5) / g.w as f32 * n as f32 - 0.5).clamp(0.0, n as f32 - 1.001);
            let (x0, fx) = (u as usize, u.fract());
            let z = |a: usize, b: usize| feld[(y0 + b) * n + x0 + a];
            out[y * g.w + x] = (z(0, 0) * (1.0 - fx) + z(1, 0) * fx) * (1.0 - fy) + (z(0, 1) * (1.0 - fx) + z(1, 1) * fx) * fy;
        }
    }
    out
}

/// Dunkelheit 0…255, gezeichnet = groß
fn tinte(g: &Grau, umkehren: bool, foto: bool) -> Vec<f32> {
    let mut v: Vec<f32> = g.v.iter().map(|x| *x as f32).collect();
    if umkehren {
        v.iter_mut().for_each(|x| *x = 255.0 - *x);
    }
    if foto {
        let p = papier(&Grau { w: g.w, h: g.h, v: v.iter().map(|x| *x as u8).collect(), mal: 1.0 });
        v.iter_mut().zip(p).for_each(|(x, p)| *x = (*x / p.max(1.0) * 255.0).min(255.0));
    }
    v.iter_mut().for_each(|x| *x = 255.0 - *x);
    weich(&v, g.w, g.h)
}

/// Schwelle, die hell und dunkel am besten trennt (Otsu)
fn trennen(v: &[f32]) -> f64 {
    let mut hist = [0f64; 256];
    v.iter().for_each(|x| hist[(*x as usize).min(255)] += 1.0);
    let n = v.len() as f64;
    let ges: f64 = hist.iter().enumerate().map(|(i, h)| i as f64 * h).sum();
    let (mut nu, mut su, mut best) = (0.0, 0.0, (0.0, 0.0, 0.0));
    for (i, h) in hist.iter().enumerate() {
        nu += h;
        su += i as f64 * h;
        if nu == 0.0 || nu >= n {
            continue;
        }
        let d = su / nu - (ges - su) / (n - nu);
        let s = nu * (n - nu) * d * d;
        if s > best.0 * (1.0 + 1e-9) {
            best = (s, i as f64, i as f64);
        } else if s >= best.0 * (1.0 - 1e-9) {
            best.2 = i as f64;
        }
    }
    ((best.1 + best.2) / 2.0 + 0.5).clamp(12.0, 243.0)
}

/// Besteht die Zeichnung aus Strichen von ungefähr gleicher Breite?
fn gleich_breit(m: &[bool], w: usize, h: usize) -> bool {
    let (gw, gh) = (w + 2, h + 2);
    let mut g = vec![false; gw * gh];
    for y in 0..h {
        g[(y + 1) * gw + 1..(y + 1) * gw + 1 + w].copy_from_slice(&m[y * w..(y + 1) * w]);
    }
    let dt = abstand(|i| !g[i], gw, gh);
    let mut sk = g;
    ausduennen(&mut sk, gw);
    let mut b: Vec<f32> = (0..sk.len()).filter(|i| sk[*i]).map(|i| dt[i]).collect();
    if b.len() < 20 {
        return false;
    }
    b.sort_by(f32::total_cmp);
    let q = |f: f64| b[((b.len() - 1) as f64 * f) as usize];
    let mitte = q(0.5).max(1.0);
    q(0.85) < 1.45 * mitte && q(0.25) > 0.55 * mitte && b.len() as f32 > 24.0 * mitte
}

/// passende Einstellungen für das Bild suchen
pub fn vorschlag(g: &Grau) -> Wahl {
    let n = (g.w.max(g.h) / 12).max(2);
    // Licht: Helligkeit in den vier Ecken
    let ecke = |x0: usize, y0: usize| {
        let mut e: Vec<u8> = (0..n.min(g.h)).flat_map(|y| (0..n.min(g.w)).map(move |x| (x, y))).map(|(x, y)| g.v[(y0 + y).min(g.h - 1) * g.w + (x0 + x).min(g.w - 1)]).collect();
        e.sort();
        e[e.len() / 2]
    };
    let e = [ecke(0, 0), ecke(g.w.saturating_sub(n), 0), ecke(0, g.h.saturating_sub(n)), ecke(g.w.saturating_sub(n), g.h.saturating_sub(n))];
    let roh = tinte(g, false, false);
    let t = trennen(&roh);
    let rand: Vec<bool> = (0..g.w).flat_map(|x| [x, (g.h - 1) * g.w + x]).chain((0..g.h).flat_map(|y| [y * g.w, y * g.w + g.w - 1])).map(|i| roh[i] as f64 > t).collect();
    let hell = e.iter().max().unwrap();
    let foto = *hell > 90 && hell - e.iter().min().unwrap() > 18;
    let umkehren = !foto && rand.iter().filter(|x| **x).count() * 2 > rand.len();
    let f = tinte(g, umkehren, foto);
    let schwelle = trennen(&f);
    let m: Vec<bool> = f.iter().map(|x| *x as f64 > schwelle).collect();
    // mittlere Breite = 2 · Fläche / Umfang
    let flaeche = m.iter().filter(|x| **x).count() as f64;
    let mut umfang = 0.0;
    for y in 1..g.h {
        for x in 1..g.w {
            let i = y * g.w + x;
            umfang += (m[i] != m[i - 1]) as u8 as f64 + (m[i] != m[i - g.w]) as u8 as f64;
        }
    }
    let breite = 2.0 * flaeche / (umfang * 0.8).max(1.0);
    let seite = g.w.max(g.h) as f64;
    // dicke Stifte: überall etwa gleich breit und viel länger als breit
    let linien = breite < (0.012 * seite).max(3.0 * g.mal) || breite < 0.07 * seite && gleich_breit(&m, g.w, g.h);
    Wahl { art: if linien { Art::Linien } else { Art::Flaechen }, schwelle, umkehren, foto, glatt: (4.0 + 0.8 * (g.mal - 1.0)).min(9.0).round(), klein: (seite / 250.0).max(4.0), luecke: (seite / 200.0).round(), rand: true, nur_zu: false }
}

/// Anteil des Bilds, den die geschlossenen Konturen umfassen
fn umfasst(b: &Bahnen) -> f64 {
    let Some((lo, hi)) = b.rahmen() else { return 0.0 };
    let gross = b.linien.iter().filter(|l| l.1).map(|l| area(&l.0).abs()).fold(0.0, f64::max);
    gross / ((hi.x - lo.x) * (hi.y - lo.y)).max(1.0)
}

/// Vorschlag samt Ergebnis. Schließt sich der Umriss nicht, werden größere Lücken überbrückt, bis er zu ist.
pub fn vorschlag_zu(g: &Grau) -> (Wahl, Bahnen) {
    let w = vorschlag(g);
    let b = nachzeichnen(g, &w);
    if w.art == Art::Flaechen || umfasst(&b) > 0.35 {
        return (w, b);
    }
    let mut best = (umfasst(&b), w, b);
    let t0 = std::time::Instant::now();
    for f in [2.0, 4.0, 8.0, 16.0, 24.0] {
        let v = Wahl { luecke: w.luecke * f, ..w };
        let b = nachzeichnen(g, &v);
        let u = umfasst(&b);
        if u > best.0 + 0.1 {
            best = (u, v, b);
        }
        // bei verwinkelten Fotos nicht ewig weitersuchen
        if best.0 > 0.35 || t0.elapsed().as_secs_f64() > 2.0 {
            break;
        }
    }
    (best.1, best.2)
}

/// kleine Flecken im einen und im anderen Zustand umdrehen
fn putzen(m: &mut [bool], f: &mut [f32], w: usize, h: usize, min: f64) {
    for zustand in [true, false] {
        for (l, _) in haufen(m, w, h, zustand) {
            if (l.len() as f64) < min {
                for i in l {
                    m[i] = !zustand;
                    f[i] = if zustand { 0.0 } else { 255.0 };
                }
            }
        }
    }
}

const NACHBAR: [(i32, i32); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];

/// zusammenhängende Stücke mit Breite und Höhe; Gezeichnetes hängt auch schräg zusammen, Grund nur gerade
fn haufen(m: &[bool], w: usize, h: usize, zustand: bool) -> Vec<(Vec<usize>, [usize; 2])> {
    let mut da = vec![false; m.len()];
    let mut out = Vec::new();
    for s in 0..m.len() {
        if da[s] || m[s] != zustand {
            continue;
        }
        let mut st = vec![s];
        da[s] = true;
        let (mut lo, mut hi) = ([usize::MAX; 2], [0; 2]);
        let mut k = 0;
        while k < st.len() {
            let i = st[k];
            k += 1;
            let q = [i % w, i / w];
            for a in 0..2 {
                lo[a] = lo[a].min(q[a]);
                hi[a] = hi[a].max(q[a]);
            }
            for (dx, dy) in NACHBAR {
                if !zustand && dx != 0 && dy != 0 {
                    continue;
                }
                let (a, b) = (q[0] as i32 + dx, q[1] as i32 + dy);
                if a >= 0 && b >= 0 && a < w as i32 && b < h as i32 {
                    let j = b as usize * w + a as usize;
                    if !da[j] && m[j] == zustand {
                        da[j] = true;
                        st.push(j);
                    }
                }
            }
        }
        out.push((st, [hi[0] - lo[0] + 1, hi[1] - lo[1] + 1]));
    }
    out
}

/// Abstand jedes Punkts zum nächsten Punkt mit `ziel` (Felzenszwalb, genau)
fn abstand(ziel: impl Fn(usize) -> bool, w: usize, h: usize) -> Vec<f32> {
    let gross = 1e12f64;
    let mut d: Vec<f64> = (0..w * h).map(|i| if ziel(i) { 0.0 } else { gross }).collect();
    let zeile = |f: &mut Vec<f64>, v: &mut Vec<usize>, z: &mut Vec<f64>| {
        let n = f.len();
        v.clear();
        z.clear();
        for q in 0..n {
            if f[q] >= gross {
                continue;
            }
            let mut s = f64::NEG_INFINITY;
            while let Some(&p) = v.last() {
                s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
                if s <= *z.last().unwrap() {
                    v.pop();
                    z.pop();
                    s = f64::NEG_INFINITY;
                } else {
                    break;
                }
            }
            v.push(q);
            z.push(s);
        }
        if v.is_empty() {
            return;
        }
        let g = f.clone();
        let mut k = 0;
        for (q, o) in f.iter_mut().enumerate() {
            while k + 1 < v.len() && z[k + 1] < q as f64 {
                k += 1;
            }
            let e = q as f64 - v[k] as f64;
            *o = e * e + g[v[k]];
        }
    };
    let (mut v, mut z) = (Vec::new(), Vec::new());
    for x in 0..w {
        let mut f: Vec<f64> = (0..h).map(|y| d[y * w + x]).collect();
        zeile(&mut f, &mut v, &mut z);
        f.iter().enumerate().for_each(|(y, q)| d[y * w + x] = *q);
    }
    for y in 0..h {
        let mut f = d[y * w..(y + 1) * w].to_vec();
        zeile(&mut f, &mut v, &mut z);
        d[y * w..(y + 1) * w].copy_from_slice(&f);
    }
    d.into_iter().map(|x| x.sqrt() as f32).collect()
}

/// Striche auf ein Pixel Breite ausdünnen (Guo-Hall). Der Bildrand muss leer sein.
fn ausduennen(m: &mut [bool], w: usize) {
    let mut liste: Vec<usize> = (0..m.len()).filter(|i| m[*i]).collect();
    let off = NACHBAR.map(|(dx, dy)| dy as isize * w as isize + dx as isize);
    loop {
        let vorher = liste.len();
        for halb in 0..2 {
            let weg: Vec<usize> = liste
                .iter()
                .copied()
                .filter(|&i| {
                    let p = off.map(|o| m[(i as isize + o) as usize]);
                    let c = (0..4).filter(|k| !p[2 * k] && (p[2 * k + 1] || p[(2 * k + 2) % 8])).count();
                    if c != 1 {
                        return false;
                    }
                    let n1 = (0..4).filter(|k| p[(2 * k + 7) % 8] || p[2 * k]).count();
                    let n2 = (0..4).filter(|k| p[2 * k] || p[2 * k + 1]).count();
                    let n = n1.min(n2);
                    let e = if halb == 0 { (p[0] || p[1] || !p[3]) && p[2] } else { (p[4] || p[5] || !p[7]) && p[6] };
                    (2..=3).contains(&n) && !e
                })
                .collect();
            weg.iter().for_each(|i| m[*i] = false);
            liste.retain(|i| m[*i]);
        }
        if liste.len() == vorher {
            return;
        }
    }
}

/// gleichmäßige Punkte im Abstand von rund einem Bildpunkt
fn gleichmaessig(p: &[P], zu: bool) -> Vec<P> {
    let mut q = p.to_vec();
    if zu {
        q.push(p[0]);
    }
    let len: f64 = q.windows(2).map(|w| w[0].dist(w[1])).sum();
    let n = (len.round() as usize).max(2);
    let s = len / n as f64;
    let mut out = vec![q[0]];
    let (mut weg, mut ziel) = (0.0, s);
    for w in q.windows(2) {
        let d = w[0].dist(w[1]);
        while ziel <= weg + d + 1e-9 && out.len() < n {
            out.push(w[0].lerp(w[1], if d > 0.0 { (ziel - weg) / d } else { 0.0 }));
            ziel += s;
        }
        weg += d;
    }
    if !zu {
        out.push(*q.last().unwrap());
    }
    out
}

/// glätten, ohne zu schrumpfen (Taubin); offene Enden bleiben
fn glaetten(p: &[P], zu: bool, runden: usize) -> Vec<P> {
    let mut q = gleichmaessig(p, zu);
    let n = q.len();
    if n < 4 {
        return q;
    }
    for _ in 0..runden {
        for l in [0.5, -0.52] {
            let a = q.clone();
            for i in if zu { 0..n } else { 1..n - 1 } {
                let m = a[(i + n - 1) % n].lerp(a[(i + 1) % n], 0.5);
                q[i] = a[i].add(m.sub(a[i]).mul(l));
            }
        }
    }
    q
}

/// Punkte weglassen, die kaum etwas ändern (Douglas-Peucker)
fn ausduennen_pts(p: &[P], tol: f64) -> Vec<P> {
    let mut an = vec![false; p.len()];
    an[0] = true;
    an[p.len() - 1] = true;
    let mut st = vec![(0, p.len() - 1)];
    while let Some((a, b)) = st.pop() {
        let mut best = (tol, 0);
        for i in a + 1..b {
            let d = dist_point_seg(p[i], p[a], p[b]);
            if d > best.0 {
                best = (d, i);
            }
        }
        if best.1 > 0 {
            an[best.1] = true;
            st.push((a, best.1));
            st.push((best.1, b));
        }
    }
    p.iter().zip(an).filter(|x| x.1).map(|x| *x.0).collect()
}

fn vereinfachen(p: Vec<P>, zu: bool) -> Vec<P> {
    if !zu {
        return ausduennen_pts(&p, 0.12);
    }
    let mut q = p;
    q.push(q[0]);
    // an der weitesten Stelle teilen, sonst fällt der Ring zusammen
    let k = (0..q.len()).max_by(|a, b| q[*a].dist(q[0]).total_cmp(&q[*b].dist(q[0]))).unwrap();
    if k == 0 || k + 1 == q.len() {
        return q;
    }
    let mut a = ausduennen_pts(&q[..=k], 0.12);
    a.pop();
    let mut b = ausduennen_pts(&q[k..], 0.12);
    b.pop();
    a.extend(b);
    a
}

/// Ränder der Flächen, auf Bruchteile eines Bildpunkts genau
fn raender(f: &[f32], w: usize, h: usize, t: f32) -> Vec<Vec<P>> {
    // ein leerer Rand rundherum
    let (gw, gh) = (w + 2, h + 2);
    let z = |x: usize, y: usize| if x == 0 || y == 0 || x > w || y > h { 0.0 } else { f[(y - 1) * w + x - 1] };
    let mut nach: HashMap<usize, usize> = HashMap::new();
    let (waag, senk) = (|x: usize, y: usize| 2 * (y * gw + x), |x: usize, y: usize| 2 * (y * gw + x) + 1);
    for y in 0..gh - 1 {
        for x in 0..gw - 1 {
            let e = [z(x, y), z(x + 1, y), z(x + 1, y + 1), z(x, y + 1)];
            let k = e.iter().enumerate().map(|(i, v)| ((*v > t) as usize) << i).sum::<usize>();
            if k == 0 || k == 15 {
                continue;
            }
            let (o, r, u, l) = (waag(x, y), senk(x + 1, y), waag(x, y + 1), senk(x, y));
            let voll = (e[0] + e[1] + e[2] + e[3]) / 4.0 > t;
            let paare: &[(usize, usize)] = match k {
                1 => &[(o, l)],
                2 => &[(r, o)],
                3 => &[(r, l)],
                4 => &[(u, r)],
                5 if voll => &[(o, r), (u, l)],
                5 => &[(o, l), (u, r)],
                6 => &[(u, o)],
                7 => &[(u, l)],
                8 => &[(l, u)],
                9 => &[(o, u)],
                10 if voll => &[(l, o), (r, u)],
                10 => &[(r, o), (l, u)],
                11 => &[(r, u)],
                12 => &[(l, r)],
                13 => &[(o, r)],
                _ => &[(l, o)],
            };
            nach.extend(paare.iter().copied());
        }
    }
    let ort = |k: usize| {
        let (x, y) = ((k / 2) % gw, (k / 2) / gw);
        let a = z(x, y);
        let b = if k % 2 == 0 { z(x + 1, y) } else { z(x, y + 1) };
        let s = ((t - a) / (b - a)) as f64;
        // Bildpunkt (i, j) hat seine Mitte bei i + 0,5
        let q = P::new(x as f64 - 0.5, y as f64 - 0.5);
        if k % 2 == 0 { P::new(q.x + s, q.y) } else { P::new(q.x, q.y + s) }
    };
    let mut start: Vec<usize> = nach.keys().copied().collect();
    start.sort();
    let mut out = Vec::new();
    for s in start {
        let mut ring = Vec::new();
        let mut k = s;
        while let Some(n) = nach.remove(&k) {
            ring.push(ort(k));
            k = n;
        }
        if ring.len() > 3 {
            out.push(ring);
        }
    }
    out
}

/// Strich zwischen zwei Knoten
#[derive(Clone, Debug)]
struct Kante {
    a: usize,
    b: usize,
    p: Vec<P>,
}

fn laenge(p: &[P]) -> f64 {
    p.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// ausgedünntes Bild in Knoten, Kanten und freie Ringe zerlegen
fn netz(m: &[bool], w: usize) -> (Vec<P>, Vec<Kante>, Vec<Vec<P>>) {
    let off = NACHBAR.map(|(dx, dy)| dy as isize * w as isize + dx as isize);
    let nb = |i: usize| off.iter().map(move |o| (i as isize + o) as usize).filter(|j| m[*j]);
    let ort = |i: usize| P::new((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
    let px: Vec<usize> = (0..m.len()).filter(|i| m[*i]).collect();
    const LEER: u32 = u32::MAX;
    let mut zu = vec![LEER; m.len()];
    let mut knoten: Vec<P> = Vec::new();
    let mut haufen: Vec<Vec<usize>> = Vec::new();
    for &i in &px {
        if zu[i] != LEER || nb(i).count() == 2 {
            continue;
        }
        let k = knoten.len() as u32;
        let mut st = vec![i];
        zu[i] = k;
        let mut q = 0;
        while q < st.len() {
            for j in nb(st[q]) {
                if zu[j] == LEER && nb(j).count() != 2 {
                    zu[j] = k;
                    st.push(j);
                }
            }
            q += 1;
        }
        let s = st.iter().fold(P::new(0.0, 0.0), |s, i| s.add(ort(*i)));
        knoten.push(s.mul(1.0 / st.len() as f64));
        haufen.push(st);
    }
    let mut da = vec![false; m.len()];
    let mut kanten = Vec::new();
    for (k, st) in haufen.iter().enumerate() {
        for &s in st {
            for j in nb(s) {
                if zu[j] != LEER || da[j] {
                    continue;
                }
                let mut p = vec![knoten[k]];
                let (mut vor, mut i) = (s, j);
                let b = loop {
                    da[i] = true;
                    p.push(ort(i));
                    let Some(n) = nb(i).find(|n| *n != vor && (zu[*n] != LEER || !da[*n])) else { break k };
                    if zu[n] != LEER {
                        break zu[n] as usize;
                    }
                    vor = i;
                    i = n;
                };
                p.push(knoten[b]);
                if b != k || p.len() > 6 {
                    kanten.push(Kante { a: k, b, p });
                }
            }
        }
    }
    let mut ringe = Vec::new();
    for &s in &px {
        if zu[s] != LEER || da[s] {
            continue;
        }
        let mut p = Vec::new();
        let mut i = Some(s);
        while let Some(c) = i {
            da[c] = true;
            p.push(ort(c));
            i = nb(c).find(|n| !da[*n]);
        }
        if p.len() > 6 {
            ringe.push(p);
        }
    }
    (knoten, kanten, ringe)
}

fn grade(n: usize, k: &[Kante]) -> Vec<usize> {
    let mut g = vec![0; n];
    k.iter().for_each(|e| {
        g[e.a] += 1;
        g[e.b] += 1;
    });
    g
}

/// Richtung, in der die Kante am Anfang bzw. Ende vom Knoten wegführt
fn richtung(e: &Kante, ende: bool, weit: f64) -> P {
    let n = e.p.len();
    let at = |i: usize| if ende { e.p[n - 1 - i] } else { e.p[i] };
    let weit = weit.min(laenge(&e.p) * 0.4);
    let mut l = 0.0;
    for i in 1..n {
        l += at(i - 1).dist(at(i));
        if l >= weit {
            return at(i).sub(at(0)).norm();
        }
    }
    at(n - 1).sub(at(0)).norm()
}

/// Knoten mit genau zwei Enden auflösen; Ringe herausnehmen
fn verschmelzen(n: usize, kanten: &mut Vec<Kante>, ringe: &mut Vec<Vec<P>>) {
    loop {
        let mut an: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, e) in kanten.iter().enumerate() {
            an[e.a].push(i);
            an[e.b].push(i);
        }
        let mut weg = vec![false; kanten.len()];
        let mut neu = Vec::new();
        for (k, l) in an.iter().enumerate() {
            if l.len() != 2 || weg[l[0]] || weg[l[1]] {
                continue;
            }
            if l[0] == l[1] {
                let mut p = kanten[l[0]].p.clone();
                p.pop();
                ringe.push(p);
                weg[l[0]] = true;
                continue;
            }
            let (mut x, mut y) = (kanten[l[0]].clone(), kanten[l[1]].clone());
            if x.b != k {
                x.p.reverse();
                std::mem::swap(&mut x.a, &mut x.b);
            }
            if y.a != k {
                y.p.reverse();
                std::mem::swap(&mut y.a, &mut y.b);
            }
            x.p.extend_from_slice(&y.p[1..]);
            weg[l[0]] = true;
            weg[l[1]] = true;
            neu.push(Kante { a: x.a, b: y.b, p: x.p });
        }
        if !weg.iter().any(|x| *x) {
            return;
        }
        let mut i = 0;
        kanten.retain(|_| {
            i += 1;
            !weg[i - 1]
        });
        kanten.extend(neu);
    }
}

/// Außenrand aus den Kanten lösen: geschlossene Ringe; der Rest bleibt in `kanten`
fn aussenrand(n: usize, kanten: &mut Vec<Kante>, weit: f64) -> Vec<Vec<P>> {
    // Halbkante 2i läuft a→b, 2i+1 läuft b→a
    let von = |h: usize| if h % 2 == 0 { kanten[h / 2].a } else { kanten[h / 2].b };
    let mut ab: Vec<Vec<(f64, usize)>> = vec![Vec::new(); n];
    for h in 0..2 * kanten.len() {
        let r = richtung(&kanten[h / 2], h % 2 == 1, weit);
        ab[von(h)].push((r.y.atan2(r.x), h));
    }
    let mut platz = vec![0; 2 * kanten.len()];
    for l in ab.iter_mut() {
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        l.iter().enumerate().for_each(|(i, x)| platz[x.1] = i);
    }
    let folge = |h: usize| {
        let t = h ^ 1;
        let l = &ab[von(t)];
        l[(platz[t] + 1) % l.len()].1
    };
    let mut masche = vec![usize::MAX; 2 * kanten.len()];
    let mut maschen: Vec<(Vec<usize>, f64)> = Vec::new();
    for s in 0..2 * kanten.len() {
        if masche[s] != usize::MAX {
            continue;
        }
        let (mut l, mut fl, mut h) = (Vec::new(), 0.0, s);
        while masche[h] == usize::MAX {
            masche[h] = maschen.len();
            l.push(h);
            let f: f64 = kanten[h / 2].p.windows(2).map(|w| w[0].cross(w[1])).sum();
            fl += if h % 2 == 0 { f } else { -f };
            h = folge(h);
        }
        maschen.push((l, fl / 2.0));
    }
    // zusammenhängende Teile: je Teil ist die Masche mit dem größten Betrag die Außenseite
    let mut teil: Vec<usize> = (0..n).collect();
    fn wurzel(t: &mut [usize], mut i: usize) -> usize {
        while t[i] != i {
            t[i] = t[t[i]];
            i = t[i];
        }
        i
    }
    for e in kanten.iter() {
        let (a, b) = (wurzel(&mut teil, e.a), wurzel(&mut teil, e.b));
        teil[a] = b;
    }
    let mut aussen: HashMap<usize, usize> = HashMap::new();
    for (i, (l, f)) in maschen.iter().enumerate() {
        let t = wurzel(&mut teil, von(l[0]));
        let e = aussen.entry(t).or_insert(i);
        if f.abs() > maschen[*e].1.abs() {
            *e = i;
        }
    }
    let mut weg = vec![false; kanten.len()];
    let mut ringe = Vec::new();
    let mut nr: Vec<usize> = aussen.into_values().collect();
    nr.sort();
    for m in nr {
        // Kanten mit der Außenseite links und rechts sind lose Striche, keine Umrandung
        let walk: Vec<usize> = maschen[m].0.iter().copied().filter(|h| masche[h ^ 1] != m).collect();
        let mut st: Vec<usize> = Vec::new();
        for h in walk {
            st.push(h);
            let ziel = von(h ^ 1);
            if let Some(k) = st.iter().position(|x| von(*x) == ziel) {
                let mut p: Vec<P> = Vec::new();
                for x in st.drain(k..) {
                    weg[x / 2] = true;
                    let mut q = kanten[x / 2].p.clone();
                    if x % 2 == 1 {
                        q.reverse();
                    }
                    q.pop();
                    p.extend(q);
                }
                ringe.push(p);
            }
        }
    }
    let mut i = 0;
    kanten.retain(|_| {
        i += 1;
        !weg[i - 1]
    });
    ringe
}

/// an Kreuzungen geradeaus weiterfahren: möglichst lange Striche
fn durchziehen(n: usize, kanten: Vec<Kante>, weit: f64) -> Vec<Vec<P>> {
    let mut an: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, e) in kanten.iter().enumerate() {
        an[e.a].push(2 * i);
        an[e.b].push(2 * i + 1);
    }
    let mut partner = vec![usize::MAX; 2 * kanten.len()];
    for l in &an {
        let r: Vec<P> = l.iter().map(|h| richtung(&kanten[h / 2], h % 2 == 1, weit)).collect();
        let mut paare: Vec<(f64, usize, usize)> = (0..l.len()).flat_map(|i| (i + 1..l.len()).map(move |j| (i, j))).map(|(i, j)| (r[i].dot(r[j]), i, j)).filter(|x| x.0 < -0.5 || l.len() == 2).collect();
        paare.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, i, j) in paare {
            if partner[l[i]] == usize::MAX && partner[l[j]] == usize::MAX {
                partner[l[i]] = l[j];
                partner[l[j]] = l[i];
            }
        }
    }
    let mut da = vec![false; kanten.len()];
    let mut out = Vec::new();
    let mut lauf = |s: usize, da: &mut Vec<bool>| {
        let mut p: Vec<P> = Vec::new();
        let mut h = s;
        while h != usize::MAX && !da[h / 2] {
            da[h / 2] = true;
            let mut q = kanten[h / 2].p.clone();
            if h % 2 == 1 {
                q.reverse();
            }
            p.extend(q.into_iter().skip(!p.is_empty() as usize));
            h = partner[h ^ 1];
        }
        out.push(p);
    };
    for h in 0..2 * kanten.len() {
        if partner[h] == usize::MAX && !da[h / 2] {
            lauf(h, &mut da);
        }
    }
    for i in 0..kanten.len() {
        if !da[i] {
            lauf(2 * i, &mut da);
        }
    }
    out
}

fn mittellinien(m: &[bool], f: &[f32], w: usize, h: usize, wahl: &Wahl) -> Bahnen {
    // leerer Rand, damit die Nachbarn immer im Bild liegen
    let (gw, gh) = (w + 2, h + 2);
    let mut g = vec![false; gw * gh];
    for y in 0..h {
        g[(y + 1) * gw + 1..(y + 1) * gw + 1 + w].copy_from_slice(&m[y * w..(y + 1) * w]);
    }
    let mut dt = abstand(|i| !g[i], gw, gh);
    let mut sk = g.clone();
    ausduennen(&mut sk, gw);
    let mut br: Vec<f32> = (0..sk.len()).filter(|i| sk[*i]).map(|i| dt[i]).collect();
    if br.is_empty() {
        return Bahnen::default();
    }
    br.sort_by(f32::total_cmp);
    let halb = br[br.len() / 2].max(1.0);
    // schmale Schlitze zwischen doppelt gezogenen Strichen füllen
    let leer = abstand(|i| g[i], gw, gh);
    let mut gefuellt = false;
    for (l, _) in haufen(&g, gw, gh, false) {
        if l[0] != 0 && l.iter().all(|i| leer[*i] < 0.7 * halb + 0.5) {
            l.iter().for_each(|i| g[*i] = true);
            gefuellt = true;
        }
    }
    if gefuellt {
        dt = abstand(|i| !g[i], gw, gh);
    }
    // Tupfen: kaum länger als breit, die werden kleine Flächen
    let mut tupfen = vec![false; g.len()];
    let mut punkte = false;
    for (l, [bx, by]) in haufen(&g, gw, gh, true) {
        // rundlich, nicht nur ein kurzes Strichstück
        let r = l.iter().map(|i| dt[*i]).fold(0.0, f32::max);
        if (bx.max(by) as f32) < 6.0 * halb && (l.len() as f32) < 3.0 * std::f32::consts::PI * r * r {
            l.iter().for_each(|i| tupfen[*i] = true);
            punkte = true;
        }
    }
    let runden = (3.0 * wahl.glatt * wahl.glatt) as usize;
    let mut out = Bahnen { linien: Vec::new(), strich: 2.0 * halb as f64 - 1.0 };
    // ausgemalte Stellen sind viel dicker als ein Strich: die bekommen ihren Rand
    let r = 2.6 * halb + 1.0;
    if br.last().unwrap() > &r || punkte || gefuellt {
        let mut kern = abstand(|i| dt[i] > r, gw, gh);
        (0..g.len()).filter(|i| tupfen[*i]).for_each(|i| kern[i] = 0.0);
        // der weiche Saum der Tupfen gehört dazu
        let saum = abstand(|i| tupfen[i], gw, gh);
        (0..g.len()).filter(|i| saum[*i] < 2.0).for_each(|i| kern[i] = 0.0);
        let dick: Vec<bool> = (0..g.len()).map(|i| g[i] && kern[i] <= r + 0.5).collect();
        let nur: Vec<f32> = (0..w * h).map(|i| if kern[(i / w + 1) * gw + i % w + 1] <= r + 1.5 { f[i] } else { 0.0 }).collect();
        for p in raender(&nur, w, h, wahl.schwelle as f32) {
            if area(&p).abs() > wahl.klein * wahl.klein {
                out.linien.push((vereinfachen(glaetten(&p, true, runden / 2 + 2), true), true));
            }
        }
        // Reste am Rand der Fläche gehören zu ihr, nicht zu einem Strich
        let nahe = abstand(|i| dick[i], gw, gh);
        for i in 0..g.len() {
            g[i] &= nahe[i] > 0.6 * halb;
        }
        sk = g.clone();
        ausduennen(&mut sk, gw);
    }
    let (mut knoten, mut kanten, mut ringe) = netz(&sk, gw);
    let dick = |p: P| dt[(p.y as usize).min(gh - 1) * gw + (p.x as usize).min(gw - 1)].max(halb) as f64;
    // Härchen: kurze lose Enden an einer Kreuzung
    loop {
        let gr = grade(knoten.len(), &kanten);
        let vorher = kanten.len();
        // je Knoten nur das kürzeste, sonst verschwindet ein ganzer Strich
        let mut kurz: HashMap<usize, (f64, usize)> = HashMap::new();
        for (i, e) in kanten.iter().enumerate() {
            let k = if gr[e.a] == 1 && gr[e.b] > 2 { e.b } else if gr[e.b] == 1 && gr[e.a] > 2 { e.a } else { continue };
            let l = laenge(&e.p);
            if l < (1.5 * dick(knoten[k]) + 2.0).max(wahl.klein) && kurz.get(&k).map_or(true, |x| l < x.0) {
                kurz.insert(k, (l, i));
            }
        }
        let weg: std::collections::HashSet<usize> = kurz.values().map(|x| x.1).collect();
        let mut i = 0;
        kanten.retain(|_| {
            i += 1;
            !weg.contains(&(i - 1))
        });
        verschmelzen(knoten.len(), &mut kanten, &mut ringe);
        if kanten.len() == vorher {
            break;
        }
    }
    // eine Kreuzung zerfällt beim Ausdünnen oft in zwei Knoten: wieder zusammenlegen
    while let Some(i) = kanten.iter().position(|e| e.a != e.b && {
        let gr = |k: usize| kanten.iter().filter(|x| x.a == k || x.b == k).count();
        laenge(&e.p) < 1.3 * dick(knoten[e.a]).max(dick(knoten[e.b])) && gr(e.a) > 2 && gr(e.b) > 2
    }) {
        let e = kanten.swap_remove(i);
        let mitte = knoten[e.a].lerp(knoten[e.b], 0.5);
        knoten[e.a] = mitte;
        for k in kanten.iter_mut() {
            if k.a == e.a || k.a == e.b {
                k.a = e.a;
                k.p[0] = mitte;
            }
            if k.b == e.a || k.b == e.b {
                k.b = e.a;
                *k.p.last_mut().unwrap() = mitte;
            }
        }
        kanten.retain(|k| k.a != k.b || laenge(&k.p) > 4.0 * halb as f64);
    }
    // Lücken zwischen losen Enden schließen, die kürzesten zuerst
    if wahl.luecke > 0.0 {
        let gr = grade(knoten.len(), &kanten);
        let lose: Vec<usize> = (0..knoten.len()).filter(|k| gr[*k] == 1).collect();
        let andere: HashMap<usize, (usize, f64)> = kanten.iter().flat_map(|e| [(e.a, (e.b, laenge(&e.p))), (e.b, (e.a, laenge(&e.p)))]).collect();
        // wohin ein loses Ende zeigt
        let zeigt: HashMap<usize, P> = kanten.iter().flat_map(|e| [(e.a, richtung(e, false, 4.0 * halb as f64)), (e.b, richtung(e, true, 4.0 * halb as f64))]).map(|(k, r)| (k, r.mul(-1.0))).collect();
        let nah = 4.0 * halb as f64;
        let mut paare = Vec::new();
        for (i, &a) in lose.iter().enumerate() {
            for &b in &lose[i + 1..] {
                let d = knoten[a].dist(knoten[b]);
                let selbst = andere.get(&a).map_or(false, |x| x.0 == b && x.1 < 6.0 * d);
                if d > wahl.luecke + 2.0 * halb as f64 || selbst {
                    continue;
                }
                // weiter weg nur, wenn die Enden ungefähr aufeinander zu laufen
                let r = knoten[b].sub(knoten[a]).norm();
                let (ca, cb) = (zeigt[&a].dot(r), -zeigt[&b].dot(r));
                if d <= nah || ca > 0.2 && cb > 0.2 || ca + cb > 0.9 {
                    paare.push((d * (2.5 - 0.5 * (ca + cb)), a, b));
                }
            }
        }
        paare.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut da = std::collections::HashSet::new();
        for (_, a, b) in paare {
            if !da.contains(&a) && !da.contains(&b) {
                da.insert(a);
                da.insert(b);
                kanten.push(Kante { a, b, p: vec![knoten[a], knoten[b]] });
            }
        }
        // Enden, die kurz vor einem anderen Strich aufhören, bis dorthin verlängern
        for a in lose {
            if da.contains(&a) {
                continue;
            }
            let (q, r) = (knoten[a], zeigt[&a]);
            let mut best: Option<(f64, usize, usize)> = None;
            for (i, e) in kanten.iter().enumerate() {
                if e.a == a || e.b == a {
                    continue;
                }
                for (j, p) in e.p.iter().enumerate().skip(1).take(e.p.len().saturating_sub(2)) {
                    let d = p.dist(q);
                    if d < wahl.luecke.min(nah) + 2.0 * halb as f64 && p.sub(q).norm().dot(r) > 0.6 && best.map_or(true, |b| d < b.0) {
                        best = Some((d, i, j));
                    }
                }
            }
            // ein freier Ring wird dafür an der Stelle aufgeschnitten
            let ring = ringe.iter().enumerate().flat_map(|(i, p)| p.iter().enumerate().map(move |(j, p)| (p.dist(q), *p, i, j))).filter(|x| x.0 < best.map_or(wahl.luecke.min(nah) + 2.0 * halb as f64, |b| b.0) && x.1.sub(q).norm().dot(r) > 0.6).min_by(|a, b| a.0.total_cmp(&b.0));
            let k = knoten.len();
            if let Some((_, p, i, j)) = ring {
                let mut l = ringe.swap_remove(i);
                l.rotate_left(j);
                l.push(l[0]);
                knoten.push(p);
                kanten.push(Kante { a: k, b: k, p: l });
            } else if let Some((_, i, j)) = best {
                let e = kanten.swap_remove(i);
                knoten.push(e.p[j]);
                kanten.push(Kante { a: e.a, b: k, p: e.p[..=j].to_vec() });
                kanten.push(Kante { a: k, b: e.b, p: e.p[j..].to_vec() });
            } else {
                continue;
            }
            kanten.push(Kante { a, b: k, p: vec![q, knoten[k]] });
        }
        verschmelzen(knoten.len(), &mut kanten, &mut ringe);
    }
    // nahe an Kreuzungen ist die Mittellinie verzogen: dort gerade auf den Knoten zu
    for e in kanten.iter_mut() {
        let (a, b) = (e.p[0], *e.p.last().unwrap());
        let gr = laenge(&e.p);
        let (ra, rb) = ((1.5 * dick(a)).min(gr / 4.0), (1.5 * dick(b)).min(gr / 4.0));
        let n = e.p.len();
        let mut i = 0;
        e.p.retain(|q| {
            i += 1;
            i == 1 || i == n || q.dist(a) > ra && q.dist(b) > rb
        });
    }
    // an einer Einmündung zieht der dritte Strich den Knoten zu sich: zurück auf die durchgehende Linie
    for k in 0..knoten.len() {
        let mut enden: Vec<P> = Vec::new();
        for e in &kanten {
            let n = e.p.len();
            if n > 2 && e.a == k {
                enden.push(e.p[1]);
            }
            if n > 2 && e.b == k {
                enden.push(e.p[n - 2]);
            }
        }
        if enden.len() < 3 {
            continue;
        }
        let q = knoten[k];
        let mut best = (-0.5, q);
        for i in 0..enden.len() {
            for j in i + 1..enden.len() {
                let (u, v) = (enden[i].sub(q), enden[j].sub(q));
                let c = u.norm().dot(v.norm());
                if c < best.0 {
                    let r = enden[j].sub(enden[i]);
                    let t = q.sub(enden[i]).dot(r) / r.dot(r).max(1e-9);
                    best = (c, enden[i].lerp(enden[j], t.clamp(0.0, 1.0)));
                }
            }
        }
        knoten[k] = best.1;
        for e in kanten.iter_mut() {
            if e.a == k {
                e.p[0] = best.1;
            }
            if e.b == k {
                *e.p.last_mut().unwrap() = best.1;
            }
        }
    }
    let weit = 3.0 * halb as f64;
    if wahl.rand {
        ringe.extend(aussenrand(knoten.len(), &mut kanten, weit));
    }
    let striche = durchziehen(knoten.len(), kanten, weit);
    let min = wahl.klein;
    let mut fertig: Vec<(Vec<P>, bool)> = ringe.into_iter().map(|p| (p, true)).collect();
    for mut p in striche {
        let zu = p.len() > 3 && p[0].dist(*p.last().unwrap()) < 1e-6;
        if zu {
            p.pop();
        }
        fertig.push((p, zu));
    }
    for (p, zu) in fertig {
        if p.len() < 2 || laenge(&p) < min {
            continue;
        }
        let q = vereinfachen(glaetten(&p, zu, runden), zu);
        if q.len() >= if zu { 3 } else { 2 } {
            // der leere Rand zählt nicht mit
            out.linien.push((q.into_iter().map(|q| P::new(q.x - 1.0, q.y - 1.0)).collect(), zu));
        }
    }
    out
}

/// Bild nachzeichnen
pub fn nachzeichnen(g: &Grau, wahl: &Wahl) -> Bahnen {
    let mut f = tinte(g, wahl.umkehren, wahl.foto);
    let mut m: Vec<bool> = f.iter().map(|x| *x as f64 > wahl.schwelle).collect();
    putzen(&mut m, &mut f, g.w, g.h, 0.785 * wahl.klein * wahl.klein);
    let mut b = match wahl.art {
        Art::Linien => mittellinien(&m, &f, g.w, g.h, wahl),
        Art::Flaechen => {
            let runden = (wahl.glatt * wahl.glatt) as usize;
            Bahnen { linien: raender(&f, g.w, g.h, wahl.schwelle as f32).into_iter().map(|p| (vereinfachen(glaetten(&p, true, runden), true), true)).collect(), strich: 0.0 }
        }
    };
    if wahl.nur_zu {
        b.linien.retain(|l| l.1);
    }
    b
}

impl Bahnen {
    /// Es gibt Striche, aber keine geschlossene Kontur um den Großteil der Zeichnung
    pub fn umriss_offen(&self) -> bool {
        self.linien.iter().any(|l| !l.1) && umfasst(self) <= 0.35
    }

    /// Rahmen um alles
    pub fn rahmen(&self) -> Option<(P, P)> {
        let mut it = self.linien.iter().flat_map(|l| &l.0);
        let a = *it.next()?;
        Some(it.fold((a, a), |(a, b), p| (P::new(a.x.min(p.x), a.y.min(p.y)), P::new(b.x.max(p.x), b.y.max(p.y)))))
    }

    /// in mm, Ecke links unten bei 0, mm je Bildpunkt in X und Y
    pub fn zeichnung(&self, mx: f64, my: f64) -> Vec<RawPath> {
        let Some((a, b)) = self.rahmen() else { return Vec::new() };
        self.linien.iter().map(|(p, zu)| RawPath { pts: p.iter().map(|q| P::new((q.x - a.x) * mx, (b.y - q.y) * my)).collect(), closed: *zu, circle: None }).collect()
    }
}

/// Konturen als DXF
pub fn als_dxf(raw: &[RawPath]) -> String {
    let mut p = crate::fraes::model::Project::default();
    p.contours = crate::fraes::model::build_contours(raw.to_vec(), p.settings.join_tol);
    crate::fraes::anordnen::als_dxf(&p, &(0..p.contours.len()).collect())
}
