//! Gravieren in Zeilen: Bilder (Punkte, Schwarz-Weiß, Graustufen) und gefüllte Flächen.

use super::geraet::Geraet;
use super::job::Satz;
use crate::fraes::geom::P;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum BildArt {
    /// Floyd-Steinberg
    Punkte,
    /// Jarvis: feiner verteilt, ruhigere Flächen
    PunkteFein,
    SchwarzWeiss,
    Grau,
}

impl BildArt {
    pub const ALLE: [BildArt; 4] = [BildArt::Punkte, BildArt::PunkteFein, BildArt::SchwarzWeiss, BildArt::Grau];
    pub fn name(self) -> &'static str {
        match self {
            BildArt::Punkte => "Punkte (Foto)",
            BildArt::PunkteFein => "Punkte fein",
            BildArt::SchwarzWeiss => "Schwarz-Weiß",
            BildArt::Grau => "Graustufen",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BildEin {
    pub art: BildArt,
    /// −100 … 100
    pub hell: f64,
    pub kontrast: f64,
    pub gamma: f64,
    /// für Schwarz-Weiß, 0 … 255
    pub schwelle: f64,
    pub umkehren: bool,
}

impl Default for BildEin {
    fn default() -> Self {
        BildEin { art: BildArt::Punkte, hell: 0.0, kontrast: 0.0, gamma: 1.0, schwelle: 128.0, umkehren: false }
    }
}

/// Helligkeit (0…255) nach den Einstellungen in Dunkelheit 0…1
pub fn tabelle(e: &BildEin) -> [f32; 256] {
    let k = ((e.kontrast.clamp(-100.0, 100.0) + 100.0) / 100.0).powi(2);
    let mut t = [0.0f32; 256];
    for (i, o) in t.iter_mut().enumerate() {
        let mut v = i as f64 / 255.0;
        v = (v - 0.5) * k + 0.5 + e.hell / 100.0;
        v = v.clamp(0.0, 1.0).powf(1.0 / e.gamma.clamp(0.1, 10.0));
        *o = if e.umkehren { v } else { 1.0 - v } as f32;
    }
    t
}

/// Dunkelheit je Punkt (w × h, Zeile 0 zuerst) in Leistungsanteil 0…1 umsetzen
pub fn punkte(w: usize, h: usize, dunkel: &mut [f32], e: &BildEin) {
    match e.art {
        BildArt::Grau => {
            for v in dunkel.iter_mut() {
                if *v < 0.02 {
                    *v = 0.0;
                }
            }
        }
        BildArt::SchwarzWeiss => {
            let s = 1.0 - e.schwelle.clamp(0.0, 255.0) as f32 / 255.0;
            for v in dunkel.iter_mut() {
                *v = if *v > s + 0.002 { 1.0 } else { 0.0 };
            }
        }
        BildArt::Punkte | BildArt::PunkteFein => {
            let floyd: &[(i32, usize, f32)] = &[(1, 0, 7.0 / 16.0), (-1, 1, 3.0 / 16.0), (0, 1, 5.0 / 16.0), (1, 1, 1.0 / 16.0)];
            let jarvis: &[(i32, usize, f32)] = &[(1, 0, 7.0 / 48.0), (2, 0, 5.0 / 48.0), (-2, 1, 3.0 / 48.0), (-1, 1, 5.0 / 48.0), (0, 1, 7.0 / 48.0), (1, 1, 5.0 / 48.0), (2, 1, 3.0 / 48.0), (-2, 2, 1.0 / 48.0), (-1, 2, 3.0 / 48.0), (0, 2, 5.0 / 48.0), (1, 2, 3.0 / 48.0), (2, 2, 1.0 / 48.0)];
            let kern = if e.art == BildArt::Punkte { floyd } else { jarvis };
            for y in 0..h {
                // jede zweite Zeile rückwärts, damit keine Würmer entstehen
                let r = y % 2 == 1;
                for i in 0..w {
                    let x = if r { w - 1 - i } else { i };
                    let k = y * w + x;
                    let alt = dunkel[k];
                    let neu = if alt >= 0.5 { 1.0 } else { 0.0 };
                    dunkel[k] = neu;
                    let f = alt - neu;
                    for (dx, dy, g) in kern {
                        let xn = x as i32 + if r { -dx } else { *dx };
                        if xn >= 0 && (xn as usize) < w && y + dy < h {
                            let q = &mut dunkel[(y + dy) * w + xn as usize];
                            // reines Weiß bleibt weiß: keine Streupunkte neben dem Motiv
                            if *q > 0.004 {
                                *q += f * g;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Eine Zeile: Höhe y und Stücke (von, bis, Leistung in %), nach x sortiert
pub struct Zeile {
    pub y: f64,
    pub stuecke: Vec<(f64, f64, f32)>,
}

/// Anlauf in mm, damit die Geschwindigkeit am Rand schon stimmt
pub fn anlauf(v: f64, g: &Geraet) -> f64 {
    let v = v.min(g.v_max[0]);
    v * v / (2.0 * g.a_max[0].max(1.0)) * 1.1 + 0.5
}

/// Zeilen fahren, mit Überfahren an beiden Enden. Gibt zurück, ob der Anlauf am Bauraum gekürzt werden musste.
pub fn fahren(zeilen: &[Zeile], v: f64, g: &Geraet, out: &mut Vec<Satz>) -> bool {
    let os = anlauf(v, g);
    let mut kurz = false;
    let mut vor = true;
    for z in zeilen {
        // weit auseinander liegende Stücke einzeln anfahren, dazwischen im Eilgang
        let mut gruppen: Vec<&[(f64, f64, f32)]> = Vec::new();
        let mut a = 0;
        for i in 1..=z.stuecke.len() {
            if i == z.stuecke.len() || z.stuecke[i].0 - z.stuecke[i - 1].1 > 2.0 * os + 15.0 {
                if i > a {
                    gruppen.push(&z.stuecke[a..i]);
                }
                a = i;
            }
        }
        if gruppen.is_empty() {
            continue;
        }
        if !vor {
            gruppen.reverse();
        }
        for gr in gruppen {
            let (x0, x1) = (gr[0].0, gr[gr.len() - 1].1);
            let rand = |x: f64, d: f64| {
                let w = x + d;
                // am Bauraum entlang kürzen, aber nie weiter als bis zum Teil selbst
                if d < 0.0 { w.max(0.0f64.min(x)) } else { w.min(g.feld[0].max(x)) }
            };
            let (l, r) = (rand(x0, -os), rand(x1, os));
            kurz |= x0 - l < os * 0.6 || r - x1 < os * 0.6;
            let ver = if vor { 0.0 } else { g.versatz };
            let p = |x: f64| P::new(x + ver, z.y);
            out.push(Satz::Fahr(p(if vor { l } else { r })));
            let mut linie = |x: f64, s: f32| out.push(Satz::Linie { nach: p(x), s, v: v as f32 });
            if vor {
                let mut x = l;
                for t in gr {
                    if t.0 > x + 1e-6 {
                        linie(t.0, 0.0);
                    }
                    linie(t.1, t.2);
                    x = t.1;
                }
                if r > x + 1e-6 {
                    linie(r, 0.0);
                }
            } else {
                let mut x = r;
                for t in gr.iter().rev() {
                    if t.1 < x - 1e-6 {
                        linie(t.1, 0.0);
                    }
                    linie(t.0, t.2);
                    x = t.0;
                }
                if l < x - 1e-6 {
                    linie(l, 0.0);
                }
            }
        }
        if g.beide {
            vor = !vor;
        }
    }
    kurz
}

/// Punktzeile in Stücke gleicher Leistung zusammenfassen
pub fn stuecke(werte: &[f32], x0: f64, dx: f64, leistung: impl Fn(f32) -> f32) -> Vec<(f64, f64, f32)> {
    let mut out: Vec<(f64, f64, f32)> = Vec::new();
    let mut i = 0;
    while i < werte.len() {
        let s = leistung(werte[i]);
        let mut j = i + 1;
        while j < werte.len() && leistung(werte[j]) == s {
            j += 1;
        }
        if s > 0.0 {
            out.push((x0 + i as f64 * dx, x0 + j as f64 * dx, s));
        }
        i = j;
    }
    out
}

/// Gefüllte Flächen (gerade/ungerade): Zeilen im Abstand `d`
pub fn fuellen(loops: &[Vec<P>], d: f64, s: f32) -> Vec<Zeile> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for q in loops.iter().flatten() {
        lo = lo.min(q.y);
        hi = hi.max(q.y);
    }
    if !(hi > lo) {
        return Vec::new();
    }
    let n = ((hi - lo) / d).ceil().max(1.0) as usize;
    let y0 = (lo + hi) / 2.0 - (n - 1) as f64 * d / 2.0;
    let mut xs: Vec<Vec<f64>> = vec![Vec::new(); n];
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if a.y == b.y {
                continue;
            }
            let (u, o) = (a.y.min(b.y), a.y.max(b.y));
            let k0 = ((u - y0) / d).ceil().max(0.0) as usize;
            for k in k0..n {
                let y = y0 + k as f64 * d;
                if y >= o {
                    break;
                }
                xs[k].push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
            }
        }
    }
    xs.into_iter().enumerate().map(|(k, mut x)| {
        x.sort_by(f64::total_cmp);
        Zeile { y: y0 + k as f64 * d, stuecke: x.chunks_exact(2).filter(|c| c[1] - c[0] > 0.01).map(|c| (c[0], c[1], s)).collect() }
    }).collect()
}
