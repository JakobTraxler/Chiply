//! Modellierte Gewinde im Drehprofil erkennen und durch einen glatten Zylinder ersetzen.
//!
//! Zähne sind eine Folge gleicher Stücke mit festem Abstand und zwei schrägen Flanken. Das gilt für einzelne Rillen
//! genauso wie für den Schnitt durch eine echte Wendel.

use crate::geom::*;
use crate::profile::{PSeg, Profile, SegKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Modelliert {
    pub innen: bool,
    /// Nenn-Ø (größter Ø des Gewindes)
    pub d: f64,
    /// Ø des glatten Zylinders, auf dem es sitzt (außen = d, innen = Kernloch)
    pub glatt: f64,
    pub steigung: f64,
    /// Flankenwinkel in Grad
    pub winkel: f64,
    pub tiefe: f64,
    pub z1: f64,
    pub z2: f64,
    /// Gänge (mehrgängig) und Drehrichtung, wenn es eine echte Wendel ist
    #[serde(default = "eins")]
    pub gaenge: u32,
    #[serde(default)]
    pub links: bool,
}

fn eins() -> u32 {
    1
}

const REGEL: [(f64, f64); 23] = [
    (3.0, 0.5), (4.0, 0.7), (5.0, 0.8), (6.0, 1.0), (8.0, 1.25), (10.0, 1.5), (12.0, 1.75), (14.0, 2.0), (16.0, 2.0), (18.0, 2.5), (20.0, 2.5), (22.0, 2.5),
    (24.0, 3.0), (27.0, 3.0), (30.0, 3.5), (33.0, 3.5), (36.0, 4.0), (39.0, 4.0), (42.0, 4.5), (45.0, 4.5), (48.0, 5.0), (52.0, 5.0), (56.0, 5.5),
];

impl Modelliert {
    /// Normname, z. B. M20 oder M20x1.5; None = kein metrisches Maß
    pub fn norm(&self) -> Option<String> {
        if (self.winkel - 60.0).abs() > 0.1 {
            return None;
        }
        let d = self.d.round();
        if (self.d - d).abs() > 0.26 || d < 3.0 {
            return None;
        }
        if REGEL.iter().any(|r| r.0 == d && (r.1 - self.steigung).abs() < 0.02) {
            return Some(format!("M{d}"));
        }
        [0.35, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0].iter().find(|p| (*p - self.steigung).abs() < 0.02).map(|p| format!("M{d}x{p}"))
    }
    pub fn name(&self) -> String {
        let z = |v: f64| crate::sketch::fmt((v * 100.0).round() / 100.0).replace('.', ",");
        let mut t = match self.norm() {
            Some(n) if n.contains('x') => n.replace('x', " × ").replace('.', ","),
            Some(n) => format!("{n} × {}", z(self.steigung)),
            None if self.winkel < 31.0 => format!("Trapezgewinde Ø{} × {}", z(self.d), z(self.steigung)),
            None => format!("Gewinde Ø{} × {} ({}°)", z(self.d), z(self.steigung), z(self.winkel)),
        };
        if self.gaenge > 1 {
            t += &format!(", {}-gängig", self.gaenge);
        }
        if self.links {
            t += ", links";
        }
        t
    }
}

/// Segmente je geschlossenem Umriss in Laufrichtung, Material links
fn ringe(p: &Profile) -> Vec<Vec<PSeg>> {
    let mut frei: Vec<PSeg> = p.segs.clone();
    let mut out = Vec::new();
    while let Some(s) = frei.pop() {
        let mut r = vec![s];
        loop {
            let e = r[r.len() - 1].b;
            let Some(i) = (0..frei.len()).filter(|&i| frei[i].a.dist(e).min(frei[i].b.dist(e)) < 2e-3).min_by(|&a, &b| frei[a].a.dist(e).min(frei[a].b.dist(e)).total_cmp(&frei[b].a.dist(e).min(frei[b].b.dist(e)))) else { break };
            let s = frei.swap_remove(i);
            r.push(if s.a.dist(e) <= s.b.dist(e) { s } else { s.reversed() });
        }
        if r.len() > 2 && r[0].a.dist(r[r.len() - 1].b) < 2e-3 {
            let pts: Vec<P> = r.iter().flat_map(|s| { let q = s.points(0.05); q[..q.len() - 1].to_vec() }).collect();
            if area(&pts) < 0.0 {
                r = r.iter().rev().map(|s| s.reversed()).collect();
            }
            out.push(r);
        }
    }
    out
}

struct Fund {
    m: Modelliert,
    ring: usize,
    /// Ecken, zwischen denen der glatte Zylinder kommt; dazu die Punkte, an denen er anfängt und aufhört
    von: usize,
    bis: usize,
    a: P,
    b: P,
}

/// Zähne vor der ersten vollen Spitze `i0` mitnehmen: bis zur letzten Ecke auf Spitzenhöhe, oder bis dorthin, wo die Fase den
/// glatten Zylinder trifft. Zurück: Zahl der Ecken und der neue Anfangspunkt.
fn anfang(ecke: &dyn Fn(i64) -> P, seg: &dyn Fn(i64) -> PSeg, i0: i64, k: i64, st: f64, hoch: f64, tief: f64, innen: bool, n: i64) -> (i64, P) {
    let start = ecke(i0);
    let (mut s0, mut p0) = (0, start);
    for s in 1..=(2 * k + 2).min(n - 1) {
        let w = ecke(i0 - s);
        if (w.x - start.x).abs() > 1.6 * st {
            break;
        }
        if (w.y - hoch).abs() < 0.04 {
            (s0, p0) = (s, w);
        }
    }
    let mut unten = false;
    for s in s0 + 1..=(s0 + 2 * k + 2).min(n - 1) {
        let w = ecke(i0 - s);
        // erst wenn dazwischen noch eine angeschnittene Lücke liegt; eine Fase direkt an der Spitze bleibt
        let grund = (w.y - tief).abs() < 0.04;
        unten |= grund && (w.y - ecke(i0 - s + 1).y).abs() < 0.02;
        if (w.x - p0.x).abs() > 1.6 * st {
            break;
        }
        let q = seg(i0 - s - 1);
        let naeher = if innen { q.a.y > w.y + 1e-6 } else { q.a.y < w.y - 1e-6 };
        let offen = unten;
        unten |= grund;
        if !offen || !matches!(q.kind, SegKind::Line) || q.axis || !naeher {
            continue;
        }
        let t = (hoch - q.a.y) / (q.b.y - q.a.y);
        let x = q.a.x + (q.b.x - q.a.x) * t;
        // Schnitt liegt zwischen Fasenende und Gewinde
        if t >= 0.999 && (x - w.x) * (p0.x - w.x) >= -1e-9 && (x - w.x).abs() <= (p0.x - w.x).abs() + 1e-6 {
            return (s, P::new(x, hoch));
        }
    }
    (s0, p0)
}

fn finden_genau(p: &Profile) -> (Vec<Vec<PSeg>>, Vec<Fund>) {
    let ringe = ringe(p);
    let mut out: Vec<Fund> = Vec::new();
    for (ri, r) in ringe.iter().enumerate() {
        let n = r.len();
        let v = |i: usize| r[i % n].a;
        let mut weg = vec![false; n];
        for k in 2..=24usize {
            if n < 3 * k {
                break;
            }
            let mut i = 0;
            while i < n {
                let d = v(i + k).sub(v(i));
                let st = d.x.abs();
                if d.y.abs() > 0.04 || !(0.2..40.0).contains(&st) {
                    i += 1;
                    continue;
                }
                let tol = 0.03 + 0.01 * st;
                let mut m = 1;
                while m + k < n && v(i + m + k).sub(v(i + m)).dist(d) < tol {
                    m += 1;
                }
                // mindestens drei volle Zähne
                if m < 2 * k || (i..i + m + k - 1).any(|q| weg[q % n] || r[q % n].axis) {
                    i += 1;
                    continue;
                }
                // ein Zahn aus der Mitte: am Rand kann einer angeschnitten sein
                let q0 = i + m / 2;
                let st = (v(q0 + k).x - v(q0).x).abs();
                let zahn: Vec<PSeg> = (q0..q0 + k).map(|q| r[q % n]).collect();
                let ys = (i..i + m + k).map(|q| v(q).y);
                let (lo, hi) = (ys.clone().fold(f64::INFINITY, f64::min), ys.fold(f64::NEG_INFINITY, f64::max));
                let h = hi - lo;
                let flanke = |auf: bool| zahn.iter().filter(|s| matches!(s.kind, SegKind::Line) && (s.b.y > s.a.y) == auf && (s.b.y - s.a.y).abs() > 0.35 * h).max_by(|a, b| (a.b.y - a.a.y).abs().total_cmp(&(b.b.y - b.a.y).abs())).map(|s| ((s.b.x - s.a.x) / (s.b.y - s.a.y)).abs().atan().to_degrees());
                let passt = match (flanke(true), flanke(false)) {
                    (Some(a), Some(b)) => {
                        let w = a + b;
                        // 32–50° sind Riemenscheiben, keine Gewinde
                        ((a - b).abs() < 5.0 && ((27.0..31.5).contains(&w) || (50.0..63.0).contains(&w)) && (0.4..0.92).contains(&(h / st)) && 2.0 * hi > 3.0 * st).then_some(w)
                    }
                    _ => None,
                };
                let Some(w) = passt else {
                    i += 1;
                    continue;
                };
                let winkel = [29.0, 30.0, 55.0, 60.0].into_iter().min_by(|a, b| (a - w).abs().total_cmp(&(b - w).abs())).filter(|x| (x - w).abs() < 2.0).unwrap_or((w * 10.0).round() / 10.0);
                // Material links: nach +z gelaufen liegt es darüber, das ist eine Bohrung
                let innen = d.x > 0.0;
                let hoch = if innen { lo } else { hi };
                let spitzen: Vec<usize> = (i..i + m + k).filter(|&q| (v(q).y - hoch).abs() < 0.04).collect();
                let (Some(&i0), Some(&i1)) = (spitzen.first(), spitzen.last()) else {
                    i += 1;
                    continue;
                };
                let nn = n as i64;
                let e = |q: i64| r[q.rem_euclid(nn) as usize].a;
                let s = |q: i64| r[q.rem_euclid(nn) as usize];
                let (s0, a) = anfang(&e, &s, i0 as i64, k as i64, st, hoch, if innen { hi } else { lo }, innen, nn);
                // dasselbe von hinten: Ecke q rückwärts gezählt
                let er = |q: i64| r[(-q).rem_euclid(nn) as usize].a;
                let sr = |q: i64| r[(-q - 1).rem_euclid(nn) as usize].reversed();
                let (s1, b) = anfang(&er, &sr, -(i1 as i64), k as i64, st, hoch, if innen { hi } else { lo }, innen, nn);
                let (von, bis) = (i0 as i64 - s0, i1 as i64 + s1);
                if bis - von >= nn {
                    i += 1;
                    continue;
                }
                (von..bis).for_each(|q| weg[q.rem_euclid(nn) as usize] = true);
                let rund = |x: f64, s: f64| (x / s).round() * s;
                // kleine Netzfehler weg, wenn ein übliches Maß knapp daneben liegt
                let steigung = [0.05, 0.1, 0.25].iter().map(|s| rund(st, *s)).find(|x| (x - st).abs() < 0.012).unwrap_or(rund(st, 0.001));
                out.push(Fund { m: Modelliert { innen, d: rund(2.0 * hi, 0.01), glatt: rund(2.0 * hoch, 1e-4), steigung, winkel, tiefe: rund(h, 0.001), z1: a.x.min(b.x), z2: a.x.max(b.x), gaenge: 1, links: false }, ring: ri, von: von.rem_euclid(nn) as usize, bis: (bis.rem_euclid(nn)) as usize, a, b });
                i += m + k;
            }
        }
    }
    (ringe, out)
}

pub fn finden(p: &Profile) -> Vec<Modelliert> {
    let mut v: Vec<Modelliert> = finden_genau(p).1.into_iter().map(|f| f.m).collect();
    v.sort_by(|a, b| b.z2.total_cmp(&a.z2));
    v
}

/// Profil mit glattem Zylinder statt der Zähne
pub fn glaetten(p: &Profile, m: &Modelliert) -> Option<Profile> {
    let (ringe, f) = finden_genau(p);
    let f = f.into_iter().find(|f| f.m.innen == m.innen && (f.m.z1 - m.z1).abs() < 0.05 && (f.m.z2 - m.z2).abs() < 0.05 && (f.m.glatt - m.glatt).abs() < 0.05)?;
    let mut segs = Vec::new();
    for (ri, r) in ringe.into_iter().enumerate() {
        if ri != f.ring {
            segs.extend(r);
            continue;
        }
        let n = r.len();
        // Ring ab dem Gewindeende bis zu seinem Anfang, dazwischen der Zylinder
        let mut rest: Vec<PSeg> = (0..n).map(|k| r[(f.bis + k) % n]).take((f.von + n - f.bis) % n).collect();
        if let Some(s) = rest.first_mut().filter(|s| matches!(s.kind, SegKind::Line)) {
            s.a = f.b;
        }
        if let Some(s) = rest.last_mut().filter(|s| matches!(s.kind, SegKind::Line)) {
            s.b = f.a;
        }
        segs.extend(rest);
        segs.push(PSeg::line(f.a, f.b));
    }
    segs.retain(|s| !s.axis);
    let q = Profile::from_segments(segs);
    (!q.loops.is_empty()).then_some(q)
}

/// Schnitte durch ein Teil mit echten Wendeln: Profil mit Zähnen, dazu Gänge und Drehrichtung
/// `schnitt(phi)` liefert den Halbschnitt unter diesem Winkel um die Achse.
pub fn aus_wendel(schnitt: &dyn Fn(f64) -> Profile, ecke: Option<f64>) -> Option<(Profile, Vec<Modelliert>)> {
    for phi in ecke.into_iter().chain([0.3137f64, 1.137, 2.217, 4.03]) {
        let p = schnitt(phi);
        let mut g = finden(&p);
        if g.is_empty() || p.loops.is_empty() {
            continue;
        }
        // um 30° weitergedreht sind die Zähne um ein Zwölftel der Ganghöhe gewandert
        {
            let q = schnitt(phi + std::f64::consts::PI / 6.0);
            let lage = |p: &Profile, m: &Modelliert| -> Option<f64> {
                let (z0, r) = ((m.z1 + m.z2) / 2.0, (m.d - m.tiefe) / 2.0);
                // Flanken, die den mittleren Ø nach oben schneiden, nahe der Mitte
                p.segs.iter().filter_map(|s| {
                    let (a, b) = if s.a.x < s.b.x { (s.a, s.b) } else { (s.b, s.a) };
                    (a.y < r && b.y >= r).then(|| a.x + (b.x - a.x) * (r - a.y) / (b.y - a.y))
                }).min_by(|a, b| (a - z0).abs().total_cmp(&(b - z0).abs()))
            };
            for m in g.iter_mut() {
                if let (Some(a), Some(b)) = (lage(&p, m), lage(&q, m)) {
                    let w = (b - a + m.steigung / 2.0).rem_euclid(m.steigung) - m.steigung / 2.0;
                    let g = (12.0 * w.abs() / m.steigung).round();
                    if g >= 1.0 {
                        m.gaenge = g as u32;
                        m.links = w < 0.0;
                    }
                }
            }
        }
        return Some((p, g));
    }
    None
}
