//! Gewicht von Rohteil, Teil, Spänen und Verschnitt.

use super::cam::{HeightMap, TimedSeg};
use super::geom::*;
use super::model::*;
use super::relief::{self, Relief};
use std::sync::Arc;

/// Volumen in mm³
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Volumen {
    /// 0 = Dicke des Rohteils unbekannt
    pub roh: f64,
    pub teil: f64,
    pub spaene: f64,
    /// Stücke, die ganz übrig bleiben (nur wenn das Teil ausgeschnitten wird)
    pub rest: f64,
}

/// Volumen eines geschlossenen 3D-Teils in der Zeichnung
pub fn netz_volumen(r: &Relief) -> f64 {
    let Some(n) = relief::holen(r.netz) else { return 0.0 };
    let v: f64 = n
        .tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|p| p.map(|v| v as f64));
            a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum();
    (v / 6.0 * (r.lage.m[0] * r.lage.m[3] - r.lage.m[1] * r.lage.m[2])).abs()
}

/// `aussen` = ausgeschnittene Umrisse, `teile` = 3D-Teile, falls bekannt
pub fn rechnen(stock: &Rohteil, segs: &[TimedSeg], total: f64, aussen: &[Vec<P>], teile: &[Relief], fein: f64) -> Volumen {
    let bb = stock.bbox();
    let span = (bb.max.x - bb.min.x).max(bb.max.y - bb.min.y);
    // rund vier Zellen über den kleinsten Fräser, höchstens gut eine Million Zellen
    let zelle = (fein / 4.0).max(((bb.max.x - bb.min.x) * (bb.max.y - bb.min.y) / 1.2e6).sqrt()).max(0.02);
    let mut hm = HeightMap::with_res(bb, 0.0, -stock.z.max(0.1), (span / zelle).max(50.0));
    hm.advance(segs, total + 1.0);
    let f = hm.cell * hm.cell;
    let idx: Vec<(BBox, EdgeIndex)> = aussen.iter().map(|l| (BBox::of(l), EdgeIndex::new(&[l.clone()], 5.0))).collect();
    let (mut weg, mut drin) = (0.0, 0.0);
    for j in 0..hm.ny {
        for i in 0..hm.nx {
            let q = P::new(hm.x0 + (i as f64 + 0.5) * hm.cell, hm.y0 + (j as f64 + 0.5) * hm.cell);
            if stock.margin(q) < 0.0 {
                continue;
            }
            let h = (hm.h[j * hm.nx + i] as f64).max(-stock.z).min(0.0);
            weg -= h * f;
            if idx.iter().any(|(b, e)| q.x >= b.min.x && q.x <= b.max.x && q.y >= b.min.y && q.y <= b.max.y && e.inside(q)) {
                drin += (h + stock.z) * f;
            }
        }
    }
    let flaeche = if stock.rund { std::f64::consts::PI * stock.w * stock.w / 4.0 } else { stock.w * stock.h };
    let roh = flaeche * stock.z;
    let netz: f64 = teile.iter().map(netz_volumen).sum();
    let teil = if netz > 0.0 { netz } else if idx.is_empty() { roh - weg } else { drin };
    Volumen { roh, teil, spaene: weg, rest: if idx.is_empty() { 0.0 } else { (roh - weg - teil).max(0.0) } }
}

/// Gewicht zu Volumen (mm³) und Dichte (g/cm³), passend in g oder kg
pub fn text(mm3: f64, dichte: f64) -> String {
    let g = mm3 / 1000.0 * dichte;
    let z = |v: f64, n: usize| format!("{:.*}", n, v).replace('.', ",");
    if g >= 1000.0 {
        format!("{} kg", z(g / 1000.0, if g < 10_000.0 { 2 } else { 1 }))
    } else {
        format!("{} g", z(g, if g < 10.0 { 1 } else { 0 }))
    }
}

/// läuft im Hintergrund, weil das Werkstück dafür einmal ganz gefräst wird
#[derive(Default)]
pub struct Rechner {
    pub da: Option<(String, Volumen)>,
    lauf: Option<(String, std::sync::mpsc::Receiver<Volumen>)>,
}

impl Rechner {
    /// Ergebnis zum Schlüssel; startet die Rechnung, wenn noch keine läuft. Bis dahin None.
    pub fn holen(&mut self, key: &str, neu: impl FnOnce() -> (Rohteil, Arc<Vec<TimedSeg>>, f64, Vec<Vec<P>>, Vec<Relief>, f64)) -> Option<Volumen> {
        if let Some((k, rx)) = &self.lauf {
            match rx.try_recv() {
                Ok(v) => {
                    self.da = Some((k.clone(), v));
                    self.lauf = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.da = Some((k.clone(), Volumen::default()));
                    self.lauf = None;
                }
                _ => return None,
            }
        }
        if self.da.as_ref().map_or(true, |d| d.0 != key) {
            let (tx, rx) = std::sync::mpsc::channel();
            let (s, segs, total, aussen, teile, fein) = neu();
            std::thread::spawn(move || {
                let _ = tx.send(rechnen(&s, &segs, total, &aussen, &teile, fein));
            });
            self.lauf = Some((key.to_string(), rx));
            return None;
        }
        self.da.as_ref().map(|d| d.1).filter(|v| v.roh > 0.0)
    }
}
