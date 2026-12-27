//! Punktzüge in Linien und Bögen zerlegen (Gegenstück zum Aufteilen von Bögen in Punkte).

use crate::geom::*;
use crate::profile::{PSeg, SegKind};
use std::f64::consts::PI;

/// Weitester Punkt, bis zu dem ab `i` alles auf einem Bogen liegt
fn bogen_ab(p: &[P], i: usize, tol: f64) -> Option<(usize, P, bool)> {
    let mut best = None;
    let mut j = i + 3;
    while j < p.len() {
        let q = &p[i..=j];
        let n = q.len();
        let Some((c, r)) = circumcircle(q[0], q[n / 2], q[n - 1]) else { break };
        if !(0.02..5000.0).contains(&r) || q.iter().any(|x| (x.dist(c) - r).abs() > tol) {
            break;
        }
        let (mut dreh, mut gut) = (0.0f64, true);
        for w in q.windows(2) {
            let s = w[0].dist(w[1]);
            // Ecken eines Sechskants liegen auch auf einem Kreis: der Pfeil der Sehne muss klein sein
            let pfeil = r - (r * r - s * s / 4.0).max(0.0).sqrt();
            let d = 2.0 * (s / (2.0 * r)).min(1.0).asin() * w[0].sub(c).cross(w[1].sub(c)).signum();
            gut &= pfeil <= (8.0 * tol).min(0.05) && d.abs() < 0.8 && (dreh == 0.0 || dreh.signum() == d.signum());
            dreh += d;
        }
        if !gut || dreh.abs() > 1.98 * PI {
            break;
        }
        best = Some((j, c, dreh > 0.0));
        j += 1;
    }
    // kaum gekrümmt ist eine Linie
    best.filter(|(j, c, _)| {
        let (a, b) = (p[i], p[*j]);
        p[i..=*j].iter().any(|q| dist_point_seg(*q, a, b) > 1.5 * tol) && a.dist(*c) < 5000.0
    })
}

/// `geschlossen`: der letzte Punkt hängt am ersten. `tol` = erlaubte Abweichung der Punkte.
pub fn zerlegen(pts: &[P], geschlossen: bool, tol: f64) -> Vec<PSeg> {
    let mut p: Vec<P> = Vec::with_capacity(pts.len() + 1);
    for q in pts {
        if p.last().map_or(true, |l| l.dist(*q) > 1e-6) {
            p.push(*q);
        }
    }
    if geschlossen {
        while p.len() > 1 && p[0].dist(p[p.len() - 1]) < 1e-6 {
            p.pop();
        }
        if p.len() < 3 {
            return Vec::new();
        }
        // hinter der längsten Strecke anfangen: dort ist sicher kein Bogen in der Mitte
        let n = p.len();
        let i = (0..n).max_by(|&a, &b| p[a].dist(p[(a + 1) % n]).total_cmp(&p[b].dist(p[(b + 1) % n]))).unwrap_or(0);
        p.rotate_left((i + 1) % n);
        p.push(p[0]);
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < p.len() {
        let mut l = i + 1;
        while l + 1 < p.len() && p[i + 1..=l].iter().all(|q| dist_point_seg(*q, p[i], p[l + 1]) < tol * 0.5) && p[l + 1].sub(p[l]).dot(p[l].sub(p[i])) > 0.0 {
            l += 1;
        }
        match bogen_ab(&p, i, tol) {
            Some((j, c, ccw)) if j > l => {
                // in Stücke unter 120°, die Skizze kennt nur kurze Bögen
                let (a, r) = (p[i], p[i].dist(c));
                let mut w = (p[j].sub(c).angle() - a.sub(c).angle()).rem_euclid(2.0 * PI);
                if !ccw {
                    w -= 2.0 * PI;
                }
                let n = (w.abs() / 2.05).ceil().max(1.0) as usize;
                let ort = |k: usize| if k == 0 { a } else if k == n { p[j] } else { let t = a.sub(c).angle() + w * k as f64 / n as f64; P::new(c.x + r * t.cos(), c.y + r * t.sin()) };
                out.extend((0..n).map(|k| PSeg { a: ort(k), b: ort(k + 1), kind: SegKind::Arc { c, ccw }, axis: false }));
                i = j;
            }
            _ => {
                out.push(PSeg::line(p[i], p[l]));
                i = l;
            }
        }
    }
    out
}

/// Freihandlinien mit möglichst wenigen Linien und Bögen annähern: jedes Stück so lang, wie es innerhalb von `tol` passt.
/// Anders als `zerlegen` dürfen die Punkte innerhalb der Abweichung zittern.
pub fn grob(pts: &[P], geschlossen: bool, tol: f64) -> Vec<PSeg> {
    let mut q = pts.to_vec();
    if geschlossen {
        if q.len() < 3 {
            return Vec::new();
        }
        q.push(q[0]);
    }
    // lange Strecken unterteilen, damit auch dazwischen geprüft wird
    let mut p: Vec<P> = Vec::new();
    for w in q.windows(2) {
        let n = (w[0].dist(w[1]) / (10.0 * tol)).ceil().max(1.0) as usize;
        if w[0].dist(w[1]) > 1e-9 {
            p.extend((0..n).map(|k| w[0].lerp(w[1], k as f64 / n as f64)));
        }
    }
    p.extend(q.last().copied());
    let stueck = |i: usize, j: usize| -> Option<PSeg> {
        let (a, b) = (p[i], p[j]);
        if (i + 1..j).all(|k| dist_point_seg(p[k], a, b) <= tol) {
            return Some(PSeg::line(a, b));
        }
        let (c, r) = circumcircle(a, p[(i + j) / 2], b)?;
        if !(4.0 * tol..5000.0).contains(&r) {
            return None;
        }
        let dreh: f64 = (i..j).map(|k| p[k].sub(c).cross(p[k + 1].sub(c)).atan2(p[k].sub(c).dot(p[k + 1].sub(c)))).sum();
        // die Skizze kennt nur kurze Bögen
        (dreh.abs() < 2.0 && (i..=j).all(|k| (p[k].dist(c) - r).abs() <= tol)).then(|| PSeg::arc_minor(a, b, c))
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < p.len() {
        // erst verdoppeln, dann eingrenzen
        let (mut gut, mut weit) = ((i + 1, PSeg::line(p[i], p[i + 1])), 2);
        while i + weit < p.len() {
            match stueck(i, i + weit) {
                Some(s) => gut = (i + weit, s),
                None => break,
            }
            weit *= 2;
        }
        let (mut lo, mut hi) = (gut.0, (i + weit).min(p.len()));
        while lo + 1 < hi {
            let m = (lo + hi) / 2;
            match stueck(i, m) {
                Some(s) => {
                    gut = (m, s);
                    lo = m;
                }
                None => hi = m,
            }
        }
        out.push(gut.1);
        i = gut.0;
    }
    out
}
