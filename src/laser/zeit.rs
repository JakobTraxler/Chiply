//! Laufzeit eines Laser-Programms mit Beschleunigung und Vorausschau wie im Planer von GRBL.

use super::geraet::Geraet;
use super::job::Satz;
use crate::fraes::geom::P;

/// Endzeit jedes Satzes in Sekunden
pub fn zeiten(saetze: &[Satz], g: &Geraet, start: P) -> Vec<f32> {
    struct B {
        i: usize,
        l: f64,
        v: f64,
        a: f64,
        u: P,
        /// größte Geschwindigkeit am Anfang
        ein: f64,
    }
    let mut out = vec![0.0f32; saetze.len()];
    let mut extra = vec![0.0f64; saetze.len()];
    let mut bl: Vec<B> = Vec::new();
    let mut pos = start;
    let mut halt = true;
    let mut z: Option<f64> = None;
    for (i, s) in saetze.iter().enumerate() {
        let (q, v) = match s {
            Satz::Fahr(q) => (*q, f64::INFINITY),
            Satz::Linie { nach, v, .. } => (*nach, *v as f64),
            Satz::Tisch(n) => {
                // nur grob: die erste Höhe ist unbekannt
                let d = z.map_or(0.0, |a: f64| (a - n).abs());
                let (v, a) = (g.v_max[2], g.a_max[2]);
                extra[i] = if d > v * v / a { d / v + v / a } else { 2.0 * (d / a).sqrt() };
                z = Some(*n);
                halt = true;
                continue;
            }
            Satz::Text(_) => continue,
            _ => {
                halt = true;
                continue;
            }
        };
        let d = q.sub(pos);
        let l = d.len();
        if l < 1e-6 {
            continue;
        }
        let u = d.mul(1.0 / l);
        let achse = |m: &[f64; 3]| (m[0] / u.x.abs().max(1e-9)).min(m[1] / u.y.abs().max(1e-9));
        let a = achse(&g.a_max);
        let v = v.min(achse(&g.v_max)).max(0.01);
        // Ecke: Abweichung 0,01 mm wie GRBL $11
        let ein = match bl.last() {
            Some(b) if !halt => {
                let c = -(b.u.x * u.x + b.u.y * u.y);
                if c > 0.999999 {
                    0.0
                } else if c < -0.999999 {
                    f64::INFINITY
                } else {
                    let h = (0.5 * (1.0 - c)).sqrt();
                    (a.min(b.a) * 0.01 * h / (1.0 - h)).sqrt()
                }
                .min(b.v)
                .min(v)
            }
            _ => 0.0,
        };
        bl.push(B { i, l, v, a, u, ein });
        halt = false;
        pos = q;
    }
    // rückwärts: rechtzeitig bremsen
    let mut aus = 0.0f64;
    for b in bl.iter_mut().rev() {
        b.ein = b.ein.min((aus * aus + 2.0 * b.a * b.l).sqrt());
        aus = b.ein;
    }
    // vorwärts: nicht schneller als beschleunigt werden kann
    let mut dauer = extra;
    let mut v0 = 0.0f64;
    for k in 0..bl.len() {
        let ziel = bl.get(k + 1).map_or(0.0, |b| b.ein);
        let b = &bl[k];
        let v1 = ziel.min((v0 * v0 + 2.0 * b.a * b.l).sqrt());
        let spitze = ((2.0 * b.a * b.l + v0 * v0 + v1 * v1) / 2.0).sqrt().min(b.v).max(v0).max(v1).max(1e-6);
        let la = (spitze * spitze - v0 * v0) / (2.0 * b.a);
        let lb = (spitze * spitze - v1 * v1) / (2.0 * b.a);
        dauer[b.i] += (spitze - v0) / b.a + (spitze - v1) / b.a + (b.l - la - lb).max(0.0) / spitze;
        v0 = v1;
    }
    let mut t = 0.0f64;
    for (o, d) in out.iter_mut().zip(&dauer) {
        t += d;
        *o = t as f32;
    }
    out
}

/// „1:05 h“, „12:30 min“
pub fn dauer_text(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    if s >= 3600 { format!("{}:{:02} h", s / 3600, s % 3600 / 60) } else { format!("{}:{:02} min", s / 60, s % 60) }
}
