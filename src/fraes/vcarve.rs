//! V-Carving: Der V-Fräser fährt so tief, dass er beide Ränder der Form gerade berührt.
//! Für jeden Randpunkt wird der größte Kreis gesucht, der dort anliegt und in die Form passt;
//! seine Mitte ist die Bahn, sein Radius ergibt die Tiefe.

use crate::fraes::cam::P3;
use crate::fraes::geom::*;

/// Bahn über den Rand jeder Schleife: Punkte mit Tiefe (z ≤ 0) und größter vorkommender Radius
pub fn paths(region: &[Vec<P>], half_angle: f64, tip_r: f64, rmax: f64) -> (Vec<Vec<P3>>, f64) {
    let loops = orient_region(region);
    let idx = EdgeIndex::new(&loops, (rmax * 0.5).clamp(0.3, 3.0));
    let ta = half_angle.to_radians().tan().max(1e-3);
    let step = (rmax / 12.0).clamp(0.05, 0.25);
    let mut big = 0.0f64;
    let mut out = Vec::new();
    for l in &loops {
        let n = l.len();
        let mut path: Vec<P3> = Vec::new();
        let mut last = 0.3 * rmax;
        let mut at = |p: P, dir: P| -> P3 {
            let ok = |r: f64| {
                let c = p.add(dir.mul(r));
                idx.clear_of(c, r - 0.01 - 0.002 * r)
            };
            // vom Nachbarwert aus einschachteln
            let (mut lo, mut hi) = (0.0, rmax);
            if ok(rmax) {
                lo = rmax;
            } else {
                let (a, b) = ((last * 0.93).min(rmax), (last * 1.07 + 0.02).min(rmax));
                if ok(a) {
                    lo = a;
                    if !ok(b) {
                        hi = b;
                    }
                } else {
                    hi = a;
                }
                while hi - lo > 0.003 {
                    let m = (lo + hi) / 2.0;
                    if ok(m) {
                        lo = m
                    } else {
                        hi = m
                    }
                }
            }
            last = lo;
            big = big.max(lo);
            let c = p.add(dir.mul(lo));
            P3::new(c.x, c.y, -((lo - tip_r).max(0.0) / ta))
        };
        for i in 0..n {
            let (a, b, c) = (l[(i + n - 1) % n], l[i], l[(i + 1) % n]);
            let (d1, d2) = (b.sub(a).norm(), c.sub(b).norm());
            let turn = d1.cross(d2).atan2(d1.dot(d2));
            if turn > 0.26 {
                // Innenecke: Spitze läuft bis in die Ecke hinauf
                path.push(P3::new(b.x, b.y, 0.0));
            } else if turn < -0.12 {
                // Außenecke des Materials: Kreis rollt um die Ecke
                let k = ((-turn / 0.12).ceil() as usize).max(2);
                let a0 = d1.left().angle();
                for j in 1..k {
                    path.push(at(b, P::polar(P::new(0.0, 0.0), 1.0, a0 + turn * j as f64 / k as f64)));
                }
            }
            let len = b.dist(c);
            let m = (len / step).ceil().max(1.0) as usize;
            for j in 0..m {
                path.push(at(b.lerp(c, (j as f64 + 0.5) / m as f64), d2.left()));
            }
        }
        if path.len() < 2 {
            continue;
        }
        // am höchsten Punkt anfangen
        let k = (0..path.len()).max_by(|&a, &b| path[a].z.partial_cmp(&path[b].z).unwrap()).unwrap();
        path.rotate_left(k);
        path.push(path[0]);
        out.push(thin(&path, 0.006));
    }
    (out, big)
}

/// Punkte weglassen, die fast auf der Geraden liegen (räumlich)
fn thin(p: &[P3], tol: f64) -> Vec<P3> {
    let off = |q: P3, a: P3, b: P3| -> f64 {
        let (d, e) = (P3::new(b.x - a.x, b.y - a.y, b.z - a.z), P3::new(q.x - a.x, q.y - a.y, q.z - a.z));
        let l2 = d.x * d.x + d.y * d.y + d.z * d.z;
        let t = if l2 > 1e-18 { ((d.x * e.x + d.y * e.y + d.z * e.z) / l2).clamp(0.0, 1.0) } else { 0.0 };
        q.dist(P3::new(a.x + d.x * t, a.y + d.y * t, a.z + d.z * t))
    };
    let mut out = vec![p[0]];
    let mut a = 0;
    while a + 1 < p.len() {
        let mut b = a + 1;
        while b + 1 < p.len() && b - a < 80 && !p[a + 1..=b].iter().any(|q| off(*q, p[a], p[b + 1]) > tol) {
            b += 1;
        }
        out.push(p[b]);
        a = b;
    }
    out
}
