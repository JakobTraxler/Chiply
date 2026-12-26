//! 3D-Teile (STEP, STL) als Flächen: zum Anzeigen, Anklicken und um den Umriss einer ebenen Fläche
//! als Zeichnung (DXF) herauszuholen.

use super::*;
use std::f64::consts::{PI, TAU};

type A3 = [f64; 3];

fn a(p: V3) -> A3 {
    [p.x, p.y, p.z]
}
fn v(p: A3) -> V3 {
    V3 { x: p[0], y: p[1], z: p[2] }
}

/// Achsenkreuz
#[derive(Clone, Copy, Debug)]
struct Lage {
    o: V3,
    x: V3,
    y: V3,
    z: V3,
}

impl Lage {
    fn new(o: V3, z: V3, x: V3) -> Self {
        let z = z.norm();
        let mut x = x.sub(z.mul(x.dot(z)));
        if x.len() < 1e-9 {
            let h = if z.x.abs() < 0.9 { V3 { x: 1.0, y: 0.0, z: 0.0 } } else { V3 { x: 0.0, y: 1.0, z: 0.0 } };
            x = h.sub(z.mul(h.dot(z)));
        }
        let x = x.norm();
        Lage { o, x, y: z.cross(x), z }
    }
    fn rein(&self, p: V3) -> V3 {
        let d = p.sub(self.o);
        V3 { x: d.dot(self.x), y: d.dot(self.y), z: d.dot(self.z) }
    }
    fn raus(&self, p: V3) -> V3 {
        self.o.add(self.x.mul(p.x)).add(self.y.mul(p.y)).add(self.z.mul(p.z))
    }
}

#[derive(Clone, Copy, Debug)]
enum Art {
    Linie,
    /// Mitte, Achse, Radius
    Kreis(V3, V3, f64),
    Frei,
}

#[derive(Clone, Debug)]
struct Kante {
    pts: Vec<V3>,
    art: Art,
}

pub struct Flaeche {
    /// Dreiecke mit Normalen je Ecke (außen)
    pub tris: Vec<([A3; 3], [A3; 3])>,
    /// sichtbare Kanten
    pub kanten: Vec<Vec<A3>>,
    eben: Option<Lage>,
    loops: Vec<Vec<Kante>>,
}

impl Flaeche {
    pub fn ist_eben(&self) -> bool {
        self.eben.is_some()
    }
}

#[derive(Default)]
pub struct Koerper {
    pub flaechen: Vec<Flaeche>,
    pub hinweise: Vec<String>,
}

/// Stück der flachen Zeichnung
#[derive(Clone, Debug)]
pub enum Teil {
    Linie(P, P),
    Kreis(P, f64),
    /// Mitte, Radius, Anfang und Ende gegen den Uhrzeigersinn
    Bogen(P, f64, f64, f64),
    Zug(Vec<P>),
}

/// Krumme Flächen in Parametern (u, v)
enum Form {
    Zyl(Lage, f64),
    Kegel(Lage, f64, f64),
    Torus(Lage, f64, f64),
    Kugel(Lage, f64),
    /// Drehfläche: Profil (Radius, Höhe) als Linienzug, v = Punktnummer
    Dreh(Lage, Vec<[f64; 2]>),
    /// Linienzug in Richtung d geschoben, u = Punktnummer
    Schub(Vec<V3>, V3),
    Spline(BSurf),
}

fn atan_u(q: V3, prev: Option<f64>) -> f64 {
    if q.x.hypot(q.y) < 1e-7 {
        prev.unwrap_or(0.0)
    } else {
        q.y.atan2(q.x)
    }
}

/// nächster Punkt auf einem Linienzug: (Punktnummer mit Bruchteil)
fn auf_zug<const N: usize>(pts: &[[f64; N]], p: [f64; N]) -> f64 {
    let mut best = (f64::INFINITY, 0.0);
    for (i, w) in pts.windows(2).enumerate() {
        let (mut l2, mut s) = (0.0, 0.0);
        for k in 0..N {
            l2 += (w[1][k] - w[0][k]).powi(2);
            s += (p[k] - w[0][k]) * (w[1][k] - w[0][k]);
        }
        let t = if l2 > 1e-18 { (s / l2).clamp(0.0, 1.0) } else { 0.0 };
        let d: f64 = (0..N).map(|k| (w[0][k] + (w[1][k] - w[0][k]) * t - p[k]).powi(2)).sum();
        if d < best.0 - 1e-15 {
            best = (d, i as f64 + t);
        }
    }
    best.1
}

impl Form {
    fn at(&self, u: f64, w: f64) -> V3 {
        let rund = |l: &Lage, r: f64, z: f64| l.raus(V3 { x: r * u.cos(), y: r * u.sin(), z });
        match self {
            Form::Zyl(l, r) => rund(l, *r, w),
            Form::Kegel(l, r, h) => rund(l, r + w * h.tan(), w),
            Form::Torus(l, rr, r) => rund(l, rr + r * w.cos(), r * w.sin()),
            Form::Kugel(l, r) => rund(l, r * w.cos(), r * w.sin()),
            Form::Dreh(l, p) => {
                let i = (w.max(0.0) as usize).min(p.len() - 2);
                let f = w - i as f64;
                rund(l, p[i][0] + (p[i + 1][0] - p[i][0]) * f, p[i][1] + (p[i + 1][1] - p[i][1]) * f)
            }
            Form::Schub(p, d) => {
                let i = (u.max(0.0) as usize).min(p.len() - 2);
                p[i].add(p[i + 1].sub(p[i]).mul(u - i as f64)).add(d.mul(w))
            }
            Form::Spline(b) => b.eval(u, w),
        }
    }
    fn uv(&self, p: V3, prev: Option<[f64; 2]>) -> [f64; 2] {
        let pu = prev.map(|q| q[0]);
        match self {
            Form::Zyl(l, _) | Form::Kegel(l, _, _) => {
                let q = l.rein(p);
                [atan_u(q, pu), q.z]
            }
            Form::Torus(l, rr, _) => {
                let q = l.rein(p);
                [atan_u(q, pu), q.z.atan2(q.x.hypot(q.y) - rr)]
            }
            Form::Kugel(l, _) => {
                let q = l.rein(p);
                [atan_u(q, pu), q.z.atan2(q.x.hypot(q.y))]
            }
            Form::Dreh(l, pr) => {
                let q = l.rein(p);
                [atan_u(q, pu), auf_zug(pr, [q.x.hypot(q.y), q.z])]
            }
            Form::Schub(pts, d) => {
                // Blick in Schubrichtung: dort liegt der Punkt auf dem Linienzug
                let l = Lage::new(pts[0], *d, V3 { x: 1.0, y: 0.0, z: 0.0 });
                let fl: Vec<[f64; 2]> = pts.iter().map(|q| l.rein(*q)).map(|q| [q.x, q.y]).collect();
                let q = l.rein(p);
                let u = auf_zug(&fl, [q.x, q.y]);
                [u, p.sub(self.at(u, 0.0)).dot(d.norm()) / d.len()]
            }
            Form::Spline(b) => {
                let ((u0, u1), (v0, v1)) = (b.urange(), b.vrange());
                let raster = || {
                    let mut best = (f64::INFINITY, [u0, v0]);
                    for i in 0..=24 {
                        for j in 0..=24 {
                            let q = [u0 + (u1 - u0) * i as f64 / 24.0, v0 + (v1 - v0) * j as f64 / 24.0];
                            let d = b.eval(q[0], q[1]).sub(p).len();
                            if d < best.0 {
                                best = (d, q);
                            }
                        }
                    }
                    best.1
                };
                let newton = |mut q: [f64; 2]| {
                    let (hu, hv) = ((u1 - u0) * 1e-5, (v1 - v0) * 1e-5);
                    for _ in 0..25 {
                        let (qa, qb) = (q[0].min(u1 - hu), q[1].min(v1 - hv));
                        let c = b.eval(qa, qb);
                        let (du, dv) = (b.eval(qa + hu, qb).sub(c).mul(1.0 / hu), b.eval(qa, qb + hv).sub(c).mul(1.0 / hv));
                        let e = p.sub(b.eval(q[0], q[1]));
                        let (a11, a12, a22, b1, b2) = (du.dot(du), du.dot(dv), dv.dot(dv), du.dot(e), dv.dot(e));
                        let det = a11 * a22 - a12 * a12;
                        let (su, sv) = if det > 1e-9 * a11 * a22 + 1e-30 { ((b1 * a22 - b2 * a12) / det, (b2 * a11 - b1 * a12) / det) } else { (b1 / (a11 + 1e-12), b2 / (a22 + 1e-12)) };
                        let n = [(q[0] + su).clamp(u0, u1), (q[1] + sv).clamp(v0, v1)];
                        let done = (n[0] - q[0]).abs() < 1e-9 * (u1 - u0) && (n[1] - q[1]).abs() < 1e-9 * (v1 - v0);
                        q = n;
                        if done {
                            break;
                        }
                    }
                    (b.eval(q[0], q[1]).sub(p).len(), q)
                };
                let first = prev.map(newton);
                match first {
                    Some((d, q)) if d < 0.02 => q,
                    _ => {
                        let r = newton(raster());
                        first.filter(|f| f.0 < r.0).map_or(r.1, |f| f.1)
                    }
                }
            }
        }
    }
    /// Umlauf in u und v (0 = läuft nicht um)
    fn period(&self) -> [f64; 2] {
        match self {
            Form::Torus(..) => [TAU, TAU],
            Form::Schub(p, _) if p[0].sub(p[p.len() - 1]).len() < 1e-6 => [(p.len() - 1) as f64, 0.0],
            Form::Schub(..) => [0.0, 0.0],
            Form::Spline(b) => {
                let ((u0, u1), (v0, v1)) = (b.urange(), b.vrange());
                let near = |p: V3, q: V3| p.sub(q).len() < 1e-5;
                let t = [0.13, 0.37, 0.61, 0.89];
                let cu = t.iter().all(|f| near(b.eval(u0, v0 + (v1 - v0) * f), b.eval(u1, v0 + (v1 - v0) * f)));
                let cv = t.iter().all(|f| near(b.eval(u0 + (u1 - u0) * f, v0), b.eval(u0 + (u1 - u0) * f, v1)));
                [if cu { u1 - u0 } else { 0.0 }, if cv { v1 - v0 } else { 0.0 }]
            }
            _ => [TAU, 0.0],
        }
    }
    /// Schrittweite in u und v; 0 = in dieser Richtung gerade
    fn step(&self) -> [f64; 2] {
        let w = |r: f64| (2.0 * (1.0 - 0.03 / r.abs().max(0.06)).acos()).clamp(0.05, 0.27);
        match self {
            Form::Zyl(_, r) => [w(*r), 0.0],
            Form::Kegel(_, r, _) => [w(r.abs().max(2.0)), 0.0],
            Form::Torus(_, rr, r) => [w(rr + r), w(*r)],
            Form::Kugel(_, r) => [w(*r), w(*r)],
            Form::Dreh(_, p) => [w(p.iter().map(|q| q[0]).fold(1.0, f64::max)), 1.0],
            Form::Schub(..) => [1.0, 0.0],
            Form::Spline(b) => {
                // so viele Stücke, dass die Sehnen höchstens 0,03 mm neben der Fläche liegen
                let ((u0, u1), (v0, v1)) = (b.urange(), b.vrange());
                let stuecke = |quer: bool, n0: usize| -> usize {
                    let at = |t: f64, q: f64| if quer { b.eval(u0 + (u1 - u0) * q, v0 + (v1 - v0) * t) } else { b.eval(u0 + (u1 - u0) * t, v0 + (v1 - v0) * q) };
                    let mut n = n0.clamp(1, 16);
                    while n < 160 {
                        let gut = [0.02, 0.35, 0.65, 0.98].iter().all(|&q| {
                            (0..n).all(|i| {
                                let (x, y) = (at(i as f64 / n as f64, q), at((i + 1) as f64 / n as f64, q));
                                [0.25, 0.5, 0.75].iter().all(|&f| at((i as f64 + f) / n as f64, q).sub(x.add(y.sub(x).mul(f))).len() < 0.03 + 0.04 * x.sub(y).len().min(0.5))
                            })
                        });
                        if gut {
                            break;
                        }
                        n = (n * 3).div_ceil(2);
                    }
                    n
                };
                [(u1 - u0) / stuecke(false, b.ctrl.len() - b.ud) as f64, (v1 - v0) / stuecke(true, b.ctrl[0].len() - b.vd) as f64]
            }
        }
    }
    /// `s` = Schrittweite aus `step`
    fn normal(&self, u: f64, w: f64, s: [f64; 2]) -> V3 {
        let (hu, hv) = (s[0].max(1e-6) * 1e-3, if s[1] > 0.0 { s[1] * 1e-3 } else { 1e-3 });
        let d = |w: f64| self.at(u + hu, w).sub(self.at(u - hu, w)).cross(self.at(u, w + hv).sub(self.at(u, w - hv)));
        let n = d(w);
        if n.len() > 1e-14 {
            return n.norm();
        }
        // am Pol: knapp daneben nehmen
        let (x, y) = (d(w + 20.0 * hv), d(w - 20.0 * hv));
        if x.len() > y.len() { x } else { y }.norm()
    }
}

/// Punkte weglassen, die weniger als `tol` neben der Verbindung ihrer Nachbarn liegen
fn duenn(p: Vec<V3>, tol: f64) -> Vec<V3> {
    if p.len() < 4 {
        return p;
    }
    let mut da = vec![false; p.len()];
    // geschlossene Kurven haben keine Sehne: an der Mitte teilen
    let mitte = p.len() / 2;
    for k in [0, mitte, p.len() - 1] {
        da[k] = true;
    }
    let mut st = vec![(0, mitte), (mitte, p.len() - 1)];
    while let Some((i, j)) = st.pop() {
        if j < i + 2 {
            continue;
        }
        let d = p[j].sub(p[i]);
        let l2 = d.dot(d).max(1e-18);
        let mut best = (0.0, i);
        for (k, q) in p.iter().enumerate().take(j).skip(i + 1) {
            let e = q.sub(p[i]);
            let x = e.sub(d.mul((e.dot(d) / l2).clamp(0.0, 1.0))).len();
            if x > best.0 {
                best = (x, k);
            }
        }
        if best.0 > tol {
            da[best.1] = true;
            st.push((i, best.1));
            st.push((best.1, j));
        }
    }
    p.into_iter().zip(da).filter(|x| x.1).map(|x| x.0).collect()
}

fn poly_area(r: &[[f64; 2]]) -> f64 {
    (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>() / 2.0
}

/// Ränder in der Parameterebene: Umläufe glätten, offene Umläufe (Rohr ohne Naht, Kugelkappe) schließen
fn ringe(f: &Form, loops: &[Vec<V3>], sense: bool) -> Option<Vec<Vec<[f64; 2]>>> {
    let per = f.period();
    let wrap = |d: f64, p: f64| if p > 0.0 { d - (d / p).round() * p } else { d };
    let mut zu: Vec<Vec<[f64; 2]>> = Vec::new();
    // Ringe, die einmal ganz herumlaufen: (Richtung u/v, Vorzeichen, Punkte)
    let mut um: Vec<(usize, f64, Vec<[f64; 2]>)> = Vec::new();
    for l in loops.iter().filter(|l| l.len() > 1) {
        let mut r: Vec<[f64; 2]> = Vec::with_capacity(l.len());
        let mut prev: Option<[f64; 2]> = None;
        // nicht an einem Pol anfangen
        let start = (0..l.len()).find(|&i| !matches!(f, Form::Zyl(q, _) | Form::Kegel(q, _, _) | Form::Kugel(q, _) | Form::Dreh(q, _) if { let w = q.rein(l[i]); w.x.hypot(w.y) < 1e-6 })).unwrap_or(0);
        for k in 0..=l.len() {
            let p = l[(start + k) % l.len()];
            let q = f.uv(p, prev);
            let q = match prev {
                Some(o) => [o[0] + wrap(q[0] - o[0], per[0]), o[1] + wrap(q[1] - o[1], per[1])],
                None => q,
            };
            r.push(q);
            prev = Some(q);
        }
        let (s, e) = (r[0], r[r.len() - 1]);
        let k = (0..2).find(|&k| per[k] > 0.0 && (e[k] - s[k]).abs() > 0.5 * per[k]);
        match k {
            Some(k) => um.push((k, (e[k] - s[k]).signum(), r)),
            None => {
                r.pop();
                zu.push(r);
            }
        }
    }
    if um.is_empty() && zu.iter().all(|r| poly_area(r).abs() < 1e-12) {
        // ohne Rand: ganze Kugel oder ganzer Ring
        let v = match f {
            Form::Kugel(..) => [-PI / 2.0, PI / 2.0],
            Form::Torus(..) => [0.0, TAU],
            Form::Dreh(_, p) => [0.0, (p.len() - 1) as f64],
            _ => return None,
        };
        return Some(vec![vec![[0.0, v[0]], [TAU, v[0]], [TAU, v[1]], [0.0, v[1]]]]);
    }
    if um.len() == 2 && um[0].0 == um[1].0 {
        let (k, dir, mut ring) = um.remove(0);
        let (_, d2, mut other) = um.remove(0);
        if d2 == dir {
            other.reverse();
        }
        // die Fläche liegt links der Laufrichtung
        let o = 1 - k;
        let left = if k == 0 { dir } else { -dir } * if sense { 1.0 } else { -1.0 };
        let mean = |r: &[[f64; 2]]| r.iter().map(|q| q[o]).sum::<f64>() / r.len() as f64;
        if per[o] > 0.0 {
            let d = mean(&other) - mean(&ring);
            let want = d.rem_euclid(per[o]) - if left < 0.0 { per[o] } else { 0.0 };
            for q in &mut other {
                q[o] += want - d;
            }
        }
        // zweiten Ring dort beginnen, wo der erste aufhört
        other.pop();
        let end = ring[ring.len() - 1][k];
        let n = other.len();
        let s = (0..n).min_by(|&i, &j| wrap(other[i][k] - end, per[k]).abs().total_cmp(&wrap(other[j][k] - end, per[k]).abs()))?;
        let mut last = end;
        for i in 0..=n {
            let mut q = other[(s + i) % n];
            q[k] = last + wrap(q[k] - last, per[k]);
            last = q[k];
            ring.push(q);
        }
        zu.push(ring);
    } else if um.len() == 1 {
        let (k, dir, mut ring) = um.remove(0);
        if k != 0 {
            return None;
        }
        let left = if sense { dir } else { -dir };
        let pol = match f {
            Form::Kegel(_, r, h) => -r / h.tan(),
            Form::Kugel(..) => left * PI / 2.0,
            Form::Dreh(_, p) => {
                if p[0][0] < p[p.len() - 1][0] {
                    0.0
                } else {
                    (p.len() - 1) as f64
                }
            }
            _ => return None,
        };
        let (s, e) = (ring[0][0], ring[ring.len() - 1][0]);
        ring.push([e, pol]);
        ring.push([s, pol]);
        zu.push(ring);
    } else if !um.is_empty() {
        return None;
    }
    // Löcher auf dieselbe Runde wie den größten Ring schieben
    let big = (0..zu.len()).max_by(|&i, &j| poly_area(&zu[i]).abs().total_cmp(&poly_area(&zu[j]).abs()))?;
    let mid = |r: &[[f64; 2]], k: usize| {
        let (lo, hi) = r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, q| (m.0.min(q[k]), m.1.max(q[k])));
        (lo + hi) / 2.0
    };
    let c = [mid(&zu[big], 0), mid(&zu[big], 1)];
    for (i, r) in zu.iter_mut().enumerate() {
        for k in 0..2 {
            if i != big && per[k] > 0.0 {
                let s = ((c[k] - mid(r, k)) / per[k]).round() * per[k];
                r.iter_mut().for_each(|q| q[k] += s);
            }
        }
    }
    Some(zu)
}

/// Krumme Fläche in Dreiecke zerlegen: Streifen in u, darin Stücke in v
fn netz(f: &Form, rings: &[Vec<[f64; 2]>], sense: bool) -> Vec<([A3; 3], [A3; 3])> {
    let st = f.step();
    let mut us: Vec<f64> = rings.iter().flatten().map(|q| q[0]).collect();
    let (lo, hi) = us.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, u| (m.0.min(*u), m.1.max(*u)));
    if !(hi > lo) || st[0] <= 0.0 {
        return Vec::new();
    }
    let k0 = (lo / st[0]).ceil() as i64;
    us.extend((0..((hi - lo) / st[0]).min(5000.0) as i64 + 1).map(|k| (k0 + k) as f64 * st[0]).filter(|u| *u < hi));
    us.sort_by(f64::total_cmp);
    us.dedup_by(|x, y| (*x - *y).abs() < 1e-9 * (1.0 + hi - lo));
    let edges: Vec<([f64; 2], [f64; 2])> = rings.iter().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()]))).map(|(p, q)| if p[0] <= q[0] { (p, q) } else { (q, p) }).collect();
    let mut out = Vec::new();
    // Ecken mit fertiger Lage: Punkte am Rand eines großen Feldes liegen auf dessen Kante, damit keine Ritzen entstehen
    type Ecke = ([f64; 2], V3);
    let mut tri = |q: [Ecke; 3]| {
        let p = q.map(|q| q.1);
        let q = q.map(|q| q.0);
        if p[1].sub(p[0]).cross(p[2].sub(p[0])).len() < 1e-12 {
            return;
        }
        // Normalen etwas im Inneren nehmen (Pole, Knicke)
        let m = [(q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0];
        let n = q.map(|q| f.normal(q[0] + (m[0] - q[0]) * 0.02, q[1] + (m[1] - q[1]) * 0.02, st));
        out.push(if sense { (p.map(a), n.map(a)) } else { ([a(p[0]), a(p[2]), a(p[1])], [n[0], n[2], n[1]].map(|n| a(n.mul(-1.0)))) });
    };
    let auf = |u: f64, w: f64| -> Ecke { ([u, w], f.at(u, w)) };
    // Spalten zwischen zwei Randpunkten: je Paar unterer und oberer Rand (links, rechts)
    let mut links: Vec<usize> = (0..edges.len()).collect();
    links.sort_by(|a, b| edges[*a].0[0].total_cmp(&edges[*b].0[0]));
    let mut offen: Vec<usize> = Vec::new();
    let mut naechste = 0;
    struct Spalte {
        u: [f64; 2],
        paare: Vec<[[f64; 2]; 2]>,
    }
    let mut spalten: Vec<Spalte> = Vec::with_capacity(us.len());
    for w in us.windows(2) {
        let um = 0.5 * (w[0] + w[1]);
        while naechste < links.len() && edges[links[naechste]].0[0] < um {
            offen.push(links[naechste]);
            naechste += 1;
        }
        offen.retain(|&k| edges[k].1[0] > um);
        let mut cr: Vec<(f64, f64, f64)> = offen
            .iter()
            .map(|&k| {
                let (p, q) = edges[k];
                let g = |u: f64| p[1] + (q[1] - p[1]) * (u - p[0]) / (q[0] - p[0]);
                (g(um), g(w[0]), g(w[1]))
            })
            .collect();
        cr.sort_by(|x, y| x.0.total_cmp(&y.0));
        spalten.push(Spalte { u: [w[0], w[1]], paare: cr.chunks_exact(2).map(|c| [[c[0].1, c[0].2], [c[1].1, c[1].2]]).collect() });
    }
    let stueck = |w: [f64; 2], lo: [f64; 2], hi: [f64; 2], tri: &mut dyn FnMut([Ecke; 3]), kante: Option<(bool, &dyn Fn(f64) -> V3)>| {
        // Viereck einer Spalte, in v geteilt; `kante`: unterer (false) oder oberer Rand liegt auf einem großen Feld
        let d = 0.5 * (hi[0] - lo[0] + hi[1] - lo[1]);
        let n = if st[1] > 0.0 { ((d / st[1]).ceil() as usize).clamp(1, 400) } else { 1 };
        let e = |k: usize, s: usize| -> Ecke {
            let q = [w[s], lo[s] + (hi[s] - lo[s]) * k as f64 / n as f64];
            match kante {
                Some((oben, g)) if k == if oben { n } else { 0 } => (q, g(w[s])),
                _ => auf(q[0], q[1]),
            }
        };
        for k in 0..n {
            let (p, q, r, s) = (e(k, 0), e(k, 1), e(k + 1, 1), e(k + 1, 0));
            tri([p, q, r]);
            tri([p, r, s]);
        }
    };
    let mut i = 0;
    while i < spalten.len() {
        // Spalten derselben Masche mit gleich vielen Abschnitten gehören zusammen
        let masche = |s: &Spalte| (0.5 * (s.u[0] + s.u[1]) / st[0]).floor();
        let (m0, n0) = (masche(&spalten[i]), spalten[i].paare.len());
        let mut j = i + 1;
        while j < spalten.len() && masche(&spalten[j]) == m0 && spalten[j].paare.len() == n0 {
            j += 1;
        }
        let gr = &spalten[i..j];
        let (ua, ub) = (gr[0].u[0], gr[gr.len() - 1].u[1]);
        for k in 0..n0 {
            // Bereich in v, den alle Spalten ganz überdecken
            let lo = gr.iter().map(|s| s.paare[k][0][0].max(s.paare[k][0][1])).fold(f64::NEG_INFINITY, f64::max);
            let hi = gr.iter().map(|s| s.paare[k][1][0].min(s.paare[k][1][1])).fold(f64::INFINITY, f64::min);
            let (a0, b0) = if st[1] > 0.0 { ((lo / st[1]).ceil(), (hi / st[1]).floor()) } else { (0.0, 0.0) };
            if gr.len() < 2 || b0 <= a0 || b0 - a0 > 4000.0 {
                for s in gr {
                    stueck(s.u, s.paare[k][0], s.paare[k][1], &mut tri, None);
                }
                continue;
            }
            for c in a0 as i64..b0 as i64 {
                let (v0, v1) = (c as f64 * st[1], (c + 1) as f64 * st[1]);
                let (p, q, r, s) = (auf(ua, v0), auf(ub, v0), auf(ub, v1), auf(ua, v1));
                tri([p, q, r]);
                tri([p, r, s]);
            }
            for (v, oben) in [(a0 * st[1], true), (b0 * st[1], false)] {
                let (x, y) = (f.at(ua, v), f.at(ub, v));
                let g = |u: f64| x.add(y.sub(x).mul((u - ua) / (ub - ua)));
                for s in gr {
                    if oben {
                        stueck(s.u, s.paare[k][0], [v, v], &mut tri, Some((true, &g)));
                    } else {
                        stueck(s.u, [v, v], s.paare[k][1], &mut tri, Some((false, &g)));
                    }
                }
            }
        }
        i = j;
    }
    out
}

/// Ebene Fläche mit Löchern in Dreiecke zerlegen
fn eben_netz(l: &Lage, loops: &[Vec<V3>]) -> Vec<([A3; 3], [A3; 3])> {
    use lyon_tessellation::{geometry_builder::BuffersBuilder, math::point, path::Path, FillOptions, FillTessellator, FillVertex, VertexBuffers};
    let mut b = Path::builder();
    for r in loops.iter().filter(|r| r.len() > 2) {
        for (i, p) in r.iter().enumerate() {
            let q = l.rein(*p);
            let q = point(q.x as f32, q.y as f32);
            if i == 0 {
                b.begin(q);
            } else {
                b.line_to(q);
            }
        }
        b.end(true);
    }
    let mut buf: VertexBuffers<lyon_tessellation::math::Point, u32> = VertexBuffers::new();
    if FillTessellator::new().tessellate_path(&b.build(), &FillOptions::even_odd().with_tolerance(0.001), &mut BuffersBuilder::new(&mut buf, |v: FillVertex| v.position())).is_err() {
        return Vec::new();
    }
    let n = a(l.z);
    buf.indices
        .chunks_exact(3)
        .map(|t| {
            let q = [t[0], t[1], t[2]].map(|i| buf.vertices[i as usize]);
            let mut p = q.map(|q| a(l.raus(V3 { x: q.x as f64, y: q.y as f64, z: 0.0 })));
            if (q[1] - q[0]).cross(q[2] - q[0]) < 0.0 {
                p.swap(1, 2);
            }
            (p, [n; 3])
        })
        .collect()
}

impl Model<'_> {
    fn lage(&self, id: u64) -> Option<Lage> {
        let e = self.get(id)?;
        let p = self.placement(id)?;
        let x = e.args.get(3).and_then(|v| v.rf()).and_then(|r| self.dir(r)).unwrap_or(V3 { x: 1.0, y: 0.0, z: 0.0 });
        Some(Lage::new(p.o, p.d, x))
    }
    /// Kurve von p nach q (gleiche Punkte = ganzer Umlauf), `vor` = in Richtung der Kurve
    fn kurve(&self, id: u64, p: V3, q: V3, vor: bool) -> Option<Kante> {
        let c = self.get(id)?;
        let rf = |i: usize| c.args.get(i).and_then(|v| v.rf());
        let num = |i: usize| c.args.get(i).and_then(|v| v.num()).unwrap_or(0.0) * self.scale;
        let zu = p.sub(q).len() < 1e-7;
        match c.name.as_str() {
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "TRIMMED_CURVE" => self.kurve(rf(1)?, p, q, vor),
            "LINE" => Some(Kante { pts: vec![p, q], art: Art::Linie }),
            "CIRCLE" | "ELLIPSE" => {
                let l = self.lage(rf(1)?)?;
                let kreis = c.name == "CIRCLE";
                let (rx, ry) = if kreis { (num(2), num(2)) } else { (num(2), num(3)) };
                let w = |p: V3| {
                    let s = l.rein(p);
                    (s.y / ry).atan2(s.x / rx)
                };
                let (w0, w1) = (w(p), w(q));
                let mut d = if vor { (w1 - w0).rem_euclid(TAU) } else { -(w0 - w1).rem_euclid(TAU) };
                if zu || d.abs() < 1e-9 {
                    d = if vor { TAU } else { -TAU };
                }
                let tol = if kreis { 0.02 } else { 0.002 };
                let st = (2.0 * (1.0 - tol / rx.max(ry).max(tol * 2.0)).acos()).clamp(0.01, 0.27);
                let n = ((d.abs() / st).ceil() as usize).max(2);
                let mut pts: Vec<V3> = (0..=n).map(|k| w0 + d * k as f64 / n as f64).map(|t| l.raus(V3 { x: rx * t.cos(), y: ry * t.sin(), z: 0.0 })).collect();
                pts[0] = p;
                pts[n] = q;
                Some(Kante { pts, art: if kreis { Art::Kreis(l.o, l.z, rx) } else { Art::Frei } })
            }
            _ => {
                let s = self.curve_samples(id, 240);
                if s.len() < 2 {
                    return Some(Kante { pts: vec![p, q], art: Art::Frei });
                }
                // Stück zwischen den Eckpunkten
                let n = s.len();
                let rund = s[0].sub(s[n - 1]).len() < 1e-6;
                let xs: Vec<A3> = s.iter().map(|q| a(*q)).collect();
                let (mut i, mut j) = (auf_zug(&xs, a(p)), auf_zug(&xs, a(q)));
                let last = (n - 1) as f64;
                if !vor {
                    std::mem::swap(&mut i, &mut j);
                }
                if rund && (zu || j <= i + 1e-9) {
                    j += last;
                }
                let mut pts: Vec<V3> = ((i + 1e-6).ceil() as usize..=(j - 1e-6).floor().max(0.0) as usize).map(|k| s[if k >= n { k - (n - 1) } else { k }]).collect();
                if !vor {
                    pts.reverse();
                }
                pts.retain(|r| r.sub(p).len() > 1e-6 && r.sub(q).len() > 1e-6);
                pts.insert(0, p);
                pts.push(q);
                Some(Kante { pts: duenn(pts, 0.001), art: Art::Frei })
            }
        }
    }
    /// Punkte einer Kante von p nach q
    pub(super) fn verlauf(&self, id: u64, p: V3, q: V3, vor: bool) -> Vec<V3> {
        self.kurve(id, p, q, vor).map(|k| k.pts).unwrap_or_default()
    }
    fn ring(&self, id: u64) -> Option<Vec<Kante>> {
        let l = self.get(id)?;
        let punkt = |v: &Val| self.point(self.get(v.rf()?)?.args.get(1)?.rf()?);
        if l.name == "POLY_LOOP" {
            let p: Vec<V3> = l.args.get(1)?.list().iter().filter_map(|x| x.rf()).filter_map(|r| self.point(r)).collect();
            return Some((0..p.len()).map(|i| Kante { pts: vec![p[i], p[(i + 1) % p.len()]], art: Art::Linie }).collect());
        }
        if l.name != "EDGE_LOOP" {
            return Some(Vec::new()); // einzelner Punkt (Pol)
        }
        let mut out = Vec::new();
        for oe in l.args.get(1)?.list() {
            let oe = self.get(oe.rf()?)?;
            let ec = self.get(oe.args.get(3)?.rf()?)?;
            let (p, q) = (punkt(ec.args.get(1)?)?, punkt(ec.args.get(2)?)?);
            let mut k = self.kurve(ec.args.get(3)?.rf()?, p, q, ec.args.get(4).map_or(true, |v| v.is_true()))?;
            if !oe.args.get(4).map_or(true, |v| v.is_true()) {
                k.pts.reverse();
            }
            out.push(k);
        }
        Some(out)
    }
    /// Erzeugende einer Fläche als Linienzug (Spline, Kreis, Ellipse)
    fn ganze_kurve(&self, id: u64, n: usize) -> Option<Vec<V3>> {
        let c = self.get(id)?;
        let num = |i: usize| c.args.get(i).and_then(|v| v.num()).unwrap_or(0.0) * self.scale;
        let s = match c.name.as_str() {
            "CIRCLE" | "ELLIPSE" => {
                let l = self.lage(c.args.get(1)?.rf()?)?;
                let (rx, ry) = (num(2), if c.name == "CIRCLE" { num(2) } else { num(3) });
                (0..=n).map(|k| (k % n) as f64 * TAU / n as f64).map(|t| l.raus(V3 { x: rx * t.cos(), y: ry * t.sin(), z: 0.0 })).collect()
            }
            _ => self.curve_samples(id, n),
        };
        (s.len() > 1).then_some(s)
    }
    fn form(&self, id: u64) -> Option<Form> {
        let e = self.get(id)?;
        let rf = |i: usize| e.args.get(i).and_then(|v| v.rf());
        let n = |i: usize| e.args.get(i).and_then(|v| v.num()).unwrap_or(0.0);
        Some(match e.name.as_str() {
            "CYLINDRICAL_SURFACE" => Form::Zyl(self.lage(rf(1)?)?, n(2) * self.scale),
            "CONICAL_SURFACE" => Form::Kegel(self.lage(rf(1)?)?, n(2) * self.scale, n(3)),
            "TOROIDAL_SURFACE" => Form::Torus(self.lage(rf(1)?)?, n(2) * self.scale, n(3) * self.scale),
            "SPHERICAL_SURFACE" => Form::Kugel(self.lage(rf(1)?)?, n(2) * self.scale),
            "SURFACE_OF_REVOLUTION" => {
                let l = self.lage(rf(2)?)?;
                let s = self.ganze_kurve(rf(1)?, 60)?;
                Form::Dreh(l, s.iter().map(|p| l.rein(*p)).map(|q| [q.x.hypot(q.y), q.z]).collect())
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let ve = self.get(rf(2)?)?;
                let d = self.dir(ve.args.get(1)?.rf()?)?;
                Form::Schub(self.ganze_kurve(rf(1)?, 80)?, d)
            }
            _ => Form::Spline(self.bsurf(e)?),
        })
    }
}

fn punkte(l: &[Kante]) -> Vec<V3> {
    let mut p: Vec<V3> = Vec::new();
    for k in l {
        p.extend(&k.pts[..k.pts.len() - 1]);
    }
    p
}

pub fn lies_step(text: &str) -> Result<Koerper, String> {
    let ents = parse_entities(text);
    if ents.is_empty() {
        return Err("Keine STEP-Daten gefunden.".into());
    }
    let m = Model { e: &ents, scale: einheit(&ents) };
    let mut ids: Vec<u64> = ents.iter().filter(|(_, e)| e.name == "ADVANCED_FACE" || e.name == "FACE_SURFACE").map(|(id, _)| *id).collect();
    ids.sort();
    if ids.is_empty() {
        return Err("In der Datei sind keine Flächen (nur Volumenmodelle werden unterstützt).".into());
    }
    let mut k = Koerper::default();
    let alle = crate::fraes::relief::verteilt(ids.len(), || (), |_, nr| {
        let id = ids[nr];
        let e = &ents[&id];
        let sense = e.args.get(3).map_or(true, |v| v.is_true());
        let loops: Vec<Vec<Kante>> = e
            .args
            .get(1)
            .map_or(&[][..], |v| v.list())
            .iter()
            .filter_map(|b| {
                let b = m.get(b.rf()?)?;
                let mut r = m.ring(b.args.get(1)?.rf()?)?;
                if !b.args.get(2).map_or(true, |v| v.is_true()) {
                    r.reverse();
                    r.iter_mut().for_each(|k| k.pts.reverse());
                }
                (!r.is_empty()).then_some(r)
            })
            .collect();
        let pts: Vec<Vec<V3>> = loops.iter().map(|l| punkte(l)).collect();
        let sid = e.args.get(2).and_then(|v| v.rf()).unwrap_or(0);
        let eben = m.get(sid).filter(|s| s.name == "PLANE").and_then(|s| m.lage(s.args.get(1)?.rf()?)).map(|l| {
            let z = if sense { l.z } else { l.z.mul(-1.0) };
            Lage::new(pts.first().and_then(|p| p.first()).copied().unwrap_or(l.o), z, l.x)
        });
        let tris = match &eben {
            Some(l) => eben_netz(l, &pts),
            None => m.form(sid).and_then(|f| ringe(&f, &pts, sense).map(|r| netz(&f, &r, sense))).unwrap_or_default(),
        };
        // Naht eines Zylinders (Kante kommt in derselben Fläche zweimal vor) nicht zeichnen
        let mut kanten: Vec<Vec<A3>> = Vec::new();
        for (i, c) in loops.iter().flatten().enumerate() {
            let same = |d: &Kante| d.pts.len() == c.pts.len() && d.pts[0].sub(c.pts[c.pts.len() - 1]).len() < 1e-7 && c.pts[0].sub(d.pts[d.pts.len() - 1]).len() < 1e-7 && d.pts[d.pts.len() / 2].sub(c.pts[(c.pts.len() - 1) - d.pts.len() / 2]).len() < 1e-6;
            if !loops.iter().flatten().enumerate().any(|(j, d)| i != j && same(d)) {
                kanten.push(c.pts.iter().map(|p| a(*p)).collect());
            }
        }
        Flaeche { tris, kanten, eben, loops }
    });
    let schlecht = alle.iter().filter(|f| f.tris.is_empty()).count();
    k.flaechen = alle;
    if schlecht > 0 {
        k.hinweise.push(format!("{} besondere Flächen lassen sich nicht zeigen, dort sind nur die Kanten zu sehen.", schlecht));
    }
    if ents.values().any(|e| e.name == "NEXT_ASSEMBLY_USAGE_OCCURRENCE") {
        k.hinweise.push("Die Datei ist eine Baugruppe: Teile können übereinander liegen. Besser das einzelne Teil exportieren.".into());
    }
    Ok(k)
}

/// STL (Text oder binär): Dreiecke in einer Ebene werden wieder zu Flächen zusammengefasst
pub fn lies_stl(b: &[u8]) -> Result<Koerper, String> {
    let bad = || "Die STL-Datei ist nicht lesbar.".to_string();
    let mut t: Vec<[V3; 3]> = Vec::new();
    let n = b.get(80..84).map_or(0, |c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize);
    if n > 0 && b.len() >= 84 + n * 50 {
        for k in 0..n {
            let r = &b[84 + k * 50..];
            let f = |i: usize| f32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]) as f64;
            t.push([0, 1, 2].map(|j| V3 { x: f(12 + j * 12), y: f(16 + j * 12), z: f(20 + j * 12) }));
        }
    } else {
        let s = String::from_utf8_lossy(b);
        let v: Vec<V3> = s
            .lines()
            .filter_map(|l| l.trim().strip_prefix("vertex"))
            .filter_map(|l| {
                let q: Vec<f64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                (q.len() == 3).then(|| V3 { x: q[0], y: q[1], z: q[2] })
            })
            .collect();
        t.extend(v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]));
    }
    t.retain(|q| q.iter().all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite()));
    if t.is_empty() {
        return Err(bad());
    }
    // gleiche Ecken zusammenlegen
    let mut nr: HashMap<[i64; 3], usize> = HashMap::new();
    let mut ecken: Vec<V3> = Vec::new();
    let q = |x: f64| (x * 5000.0).round() as i64;
    let mut tri: Vec<([usize; 3], V3)> = Vec::new();
    for p in &t {
        let i = p.map(|p| {
            *nr.entry([q(p.x), q(p.y), q(p.z)]).or_insert_with(|| {
                ecken.push(p);
                ecken.len() - 1
            })
        });
        let n = p[1].sub(p[0]).cross(p[2].sub(p[0]));
        if i[0] != i[1] && i[1] != i[2] && i[0] != i[2] && n.len() > 1e-12 {
            tri.push((i, n.norm()));
        }
    }
    let mut an: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (k, (i, _)) in tri.iter().enumerate() {
        for e in 0..3 {
            an.entry((i[e], i[(e + 1) % 3])).or_default().push(k);
        }
    }
    let mut grp = vec![usize::MAX; tri.len()];
    let mut order: Vec<usize> = (0..tri.len()).collect();
    let fl = |k: usize| {
        let i = tri[k].0;
        ecken[i[1]].sub(ecken[i[0]]).cross(ecken[i[2]].sub(ecken[i[0]])).len()
    };
    order.sort_by(|x, y| fl(*y).total_cmp(&fl(*x)));
    let mut k = Koerper::default();
    for s in order {
        if grp[s] != usize::MAX {
            continue;
        }
        let g = k.flaechen.len();
        let (o, n) = (ecken[tri[s].0[0]], tri[s].1);
        let mut todo = vec![s];
        let mut mine = Vec::new();
        grp[s] = g;
        while let Some(c) = todo.pop() {
            mine.push(c);
            let i = tri[c].0;
            for e in 0..3 {
                for &d in an.get(&(i[(e + 1) % 3], i[e])).into_iter().flatten() {
                    if grp[d] == usize::MAX && tri[d].1.dot(n) > 0.9999 && tri[d].0.iter().all(|p| ecken[*p].sub(o).dot(n).abs() < 0.005) {
                        grp[d] = g;
                        todo.push(d);
                    }
                }
            }
        }
        // Rand: Kanten ohne Nachbar in derselben Gruppe
        let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
        for &c in &mine {
            let i = tri[c].0;
            for e in 0..3 {
                let (p, q) = (i[e], i[(e + 1) % 3]);
                if !an.get(&(q, p)).map_or(false, |v| v.iter().any(|d| grp[*d] == g)) {
                    next.entry(p).or_default().push(q);
                }
            }
        }
        let mut loops = Vec::new();
        while let Some(&s) = next.iter().find(|(_, v)| !v.is_empty()).map(|(k, _)| k) {
            let mut r = vec![ecken[s]];
            let mut c = s;
            while let Some(q) = next.get_mut(&c).and_then(|v| v.pop()) {
                if q == s {
                    break;
                }
                r.push(ecken[q]);
                c = q;
            }
            // Punkte auf gerader Linie weglassen
            let n = r.len();
            let r: Vec<V3> = (0..n).filter(|&i| {
                let (x, y) = (r[i].sub(r[(i + n - 1) % n]).norm(), r[(i + 1) % n].sub(r[i]).norm());
                x.cross(y).len() > 1e-5
            }).map(|i| r[i]).collect();
            if r.len() > 2 {
                loops.push(stl_ring(&r, tri[mine[0]].1));
            }
        }
        k.flaechen.push(Flaeche {
            tris: mine.iter().map(|&c| (tri[c].0.map(|i| a(ecken[i])), [a(tri[c].1); 3])).collect(),
            kanten: Vec::new(),
            eben: Some(Lage::new(o, n, V3 { x: 1.0, y: 0.0, z: 0.0 })),
            loops,
        });
    }
    // sichtbare Kanten: deutlicher Knick zwischen den Nachbarn
    for (&(p, q), v) in &an {
        let other = an.get(&(q, p)).and_then(|w| w.first());
        if p < q && other.map_or(false, |d| tri[*d].1.dot(tri[v[0]].1) < 0.94) || other.is_none() {
            k.flaechen[grp[v[0]]].kanten.push(vec![a(ecken[p]), a(ecken[q])]);
        }
    }
    Ok(k)
}

/// Rand aus einer STL-Datei: ein gleichmäßiges Vieleck ist ein Kreis
fn stl_ring(r: &[V3], normal: V3) -> Vec<Kante> {
    let m = r.iter().fold(V3 { x: 0.0, y: 0.0, z: 0.0 }, |s, p| s.add(*p)).mul(1.0 / r.len() as f64);
    let l = Lage::new(m, normal, r[0].sub(m));
    let c = fit(&r.iter().map(|p| l.rein(*p)).map(|q| P::new(q.x, q.y)).collect::<Vec<_>>());
    if let Some((c, rad)) = c.filter(|_| r.len() >= 8) {
        let c = l.raus(V3 { x: c.x, y: c.y, z: 0.0 });
        let dev = r.iter().map(|p| (p.sub(c).len() - rad).abs()).fold(0.0, f64::max);
        let gap = (0..r.len()).map(|i| r[(i + 1) % r.len()].sub(r[i]).len()).fold(0.0, f64::max);
        if dev < 0.004 + rad * 2e-4 && gap < rad * 0.9 {
            let mut pts = r.to_vec();
            pts.push(r[0]);
            return vec![Kante { pts, art: Art::Kreis(c, normal, rad) }];
        }
    }
    // zwischen deutlichen Ecken ist es ein Linienzug (Rundung aus vielen kurzen Strichen)
    let n = r.len();
    let ecke = |i: usize| r[i].sub(r[(i + n - 1) % n]).norm().dot(r[(i + 1) % n].sub(r[i]).norm()) < 0.9;
    let ecken: Vec<usize> = (0..n).filter(|&i| ecke(i)).collect();
    if ecken.is_empty() {
        let mut pts = r.to_vec();
        pts.push(r[0]);
        return vec![Kante { pts, art: Art::Frei }];
    }
    (0..ecken.len())
        .map(|k| {
            let (i, j) = (ecken[k], if k + 1 < ecken.len() { ecken[k + 1] } else { ecken[0] + n });
            let pts: Vec<V3> = (i..=j).map(|m| r[m % n]).collect();
            let art = if pts.len() == 2 { Art::Linie } else { Art::Frei };
            Kante { pts, art }
        })
        .collect()
}

/// Ausgleichskreis (Kasa)
fn fit(p: &[P]) -> Option<(P, f64)> {
    let n = p.len() as f64;
    let (mut sx, mut sy, mut sxx, mut syy, mut sxy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for q in p {
        let z = q.x * q.x + q.y * q.y;
        sx += q.x;
        sy += q.y;
        sxx += q.x * q.x;
        syy += q.y * q.y;
        sxy += q.x * q.y;
        sxz += q.x * z;
        syz += q.y * z;
        sz += z;
    }
    let (a11, a12, a22) = (sxx - sx * sx / n, sxy - sx * sy / n, syy - sy * sy / n);
    let (b1, b2) = ((sxz - sx * sz / n) / 2.0, (syz - sy * sz / n) / 2.0);
    let det = a11 * a22 - a12 * a12;
    if det.abs() < 1e-12 {
        return None;
    }
    let c = P::new((b1 * a22 - b2 * a12) / det, (b2 * a11 - b1 * a12) / det);
    let r = (p.iter().map(|q| q.dist(c)).sum::<f64>()) / n;
    r.is_finite().then_some((c, r))
}

/// So liegt das Teil, wenn die gewählte Fläche oben ist: Zeilen X, Y, Z der Drehung und der Nullpunkt
#[derive(Clone, Copy, Debug)]
pub struct Ablage(Lage);

impl Ablage {
    pub fn punkt(&self, p: A3) -> A3 {
        a(self.0.rein(v(p)))
    }
    pub fn richtung(&self, n: A3) -> A3 {
        let n = v(n);
        [n.dot(self.0.x), n.dot(self.0.y), n.dot(self.0.z)]
    }
}

/// Waagrechte Fläche des liegenden Teils
pub struct EbeneFlaeche {
    pub z: f64,
    /// schaut nach oben
    pub oben: bool,
    pub loops: Vec<Vec<crate::fraes::geom::P>>,
    pub innen: crate::fraes::geom::P,
}

/// Teil in Maschinenlage: Oberkante bei Z 0, Unterkante bei −dicke
#[derive(Default)]
pub struct Liegend {
    pub tris: Vec<[A3; 3]>,
    pub eben: Vec<EbeneFlaeche>,
    pub dicke: f64,
}

/// Höhe des Teils von oben gesehen, an beliebigen Stellen (Dreiecke in einem Raster)
pub struct Hoehen<'a> {
    l: &'a Liegend,
    o: [f64; 2],
    z: f64,
    n: [usize; 2],
    zellen: Vec<Vec<u32>>,
}

impl<'a> Hoehen<'a> {
    pub fn neu(l: &'a Liegend) -> Self {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in l.tris.iter().flatten() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if l.tris.is_empty() {
            (lo, hi) = ([0.0; 2], [1.0; 2]);
        }
        let z = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / (l.tris.len() as f64 / 4.0).sqrt().clamp(128.0, 700.0)).max(1e-3);
        let n = [0, 1].map(|k| ((hi[k] - lo[k]) / z) as usize + 1);
        let mut zellen = vec![Vec::new(); n[0] * n[1]];
        for (i, t) in l.tris.iter().enumerate() {
            let r = |k: usize| {
                let (a, b) = (t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min), t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
                (((a - lo[k]) / z - 1e-6).max(0.0) as usize, (((b - lo[k]) / z + 1e-6) as usize).min(n[k] - 1))
            };
            let ((x0, x1), (y0, y1)) = (r(0), r(1));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    zellen[y * n[0] + x].push(i as u32);
                }
            }
        }
        Hoehen { l, o: lo, z, n, zellen }
    }
    /// None = dort ist kein Material
    pub fn bei(&self, x: f64, y: f64) -> Option<f64> {
        let (i, j) = ((x - self.o[0]) / self.z, (y - self.o[1]) / self.z);
        if i < 0.0 || j < 0.0 || i as usize >= self.n[0] || j as usize >= self.n[1] {
            return None;
        }
        let mut best: Option<f64> = None;
        for &t in &self.zellen[j as usize * self.n[0] + i as usize] {
            let [a, b, c] = self.l.tris[t as usize];
            let kr = |p: A3, r: A3| (r[0] - p[0]) * (y - p[1]) - (r[1] - p[1]) * (x - p[0]);
            let (u, v, w) = (kr(b, c), kr(c, a), kr(a, b));
            let s = u + v + w;
            if s.abs() < 1e-10 || !((u >= -1e-12 && v >= -1e-12 && w >= -1e-12) || (u <= 1e-12 && v <= 1e-12 && w <= 1e-12)) {
                continue;
            }
            let h = (u * a[2] + v * b[2] + w * c[2]) / s;
            if best.map_or(true, |b| h > b) {
                best = Some(h);
            }
        }
        best
    }
}

impl Koerper {
    pub fn aus_datei(p: &std::path::Path) -> Result<Koerper, String> {
        let b = std::fs::read(p).map_err(|e| format!("Datei nicht lesbar: {}", e))?;
        if p.extension().map_or(false, |e| e.eq_ignore_ascii_case("stl")) {
            lies_stl(&b)
        } else {
            lies_step(&String::from_utf8_lossy(&b))
        }
    }

    pub fn grenzen(&self) -> (A3, A3) {
        let mut b = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in self.flaechen.iter().flat_map(|f| f.tris.iter().flat_map(|t| t.0.iter()).chain(f.kanten.iter().flatten())) {
            for k in 0..3 {
                b.0[k] = b.0[k].min(p[k]);
                b.1[k] = b.1[k].max(p[k]);
            }
        }
        b
    }

    /// Volumen aus dem Netz (nur richtig, wenn alle Flächen dicht und richtig herum sind)
    #[cfg(test)]
    pub fn volumen(&self) -> f64 {
        self.flaechen.iter().flat_map(|f| f.tris.iter()).map(|t| v(t.0[0]).dot(v(t.0[1]).cross(v(t.0[2]))) / 6.0).sum()
    }

    /// Fläche i nach oben legen; die längste gerade Kante liegt waagrecht oder senkrecht, `viertel` dreht weiter
    pub fn ablage(&self, i: usize, viertel: i32) -> Option<Ablage> {
        self.ablage_seite(i, viertel, false)
    }

    /// wie `ablage`; mit `unten` liegt die gewählte Fläche auf dem Tisch (Reliefs haben oben oft keine ebene Fläche)
    pub fn ablage_seite(&self, i: usize, viertel: i32, unten: bool) -> Option<Ablage> {
        let f = self.flaechen.get(i)?;
        let mut l = f.eben?;
        if unten {
            l.z = l.z.mul(-1.0);
        }
        // möglichst nahe an den Achsen des Modells bleiben
        let nah = [V3 { x: 1.0, y: 0.0, z: 0.0 }, V3 { x: 0.0, y: 1.0, z: 0.0 }].into_iter().find(|x| x.dot(l.z).abs() < 0.9).unwrap();
        let mut x = Lage::new(l.o, l.z, nah).x;
        let gerade = f.loops.iter().flatten().filter(|k| !matches!(k.art, Art::Kreis(..))).flat_map(|k| k.pts.windows(2)).map(|w| w[1].sub(w[0]));
        if let Some(k) = gerade.max_by(|p, q| p.len().total_cmp(&q.len())) {
            let d = k.norm();
            let e = l.z.cross(d);
            x = [d, d.mul(-1.0), e, e.mul(-1.0)].into_iter().max_by(|p, q| p.dot(x).total_cmp(&q.dot(x))).unwrap();
        }
        for _ in 0..viertel.rem_euclid(4) {
            x = l.z.cross(x);
        }
        let mut g = Lage::new(l.o, l.z, x);
        // links unten = Nullpunkt
        let (mut mx, mut my) = (f64::INFINITY, f64::INFINITY);
        for p in f.loops.iter().flatten().flat_map(|k| k.pts.iter()) {
            let q = g.rein(*p);
            mx = mx.min(q.x);
            my = my.min(q.y);
        }
        if mx.is_finite() {
            g.o = g.raus(V3 { x: mx, y: my, z: 0.0 });
        }
        Some(Ablage(g))
    }

    /// Der Körper, wie er auf der Maschine liegt (Oberkante bei Z 0): Dreiecke und waagrechte Flächen mit feinen Rändern
    pub fn liegend(&self, ab: &Ablage) -> Liegend {
        let g = ab.0;
        let mut l = Liegend::default();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for f in &self.flaechen {
            for (p, _) in &f.tris {
                let q = p.map(|p| a(g.rein(v(p))));
                q.iter().for_each(|q| {
                    lo = lo.min(q[2]);
                    hi = hi.max(q[2]);
                });
                l.tris.push(q);
            }
        }
        for t in &mut l.tris {
            t.iter_mut().for_each(|q| q[2] -= hi);
        }
        l.dicke = hi - lo;
        for f in &self.flaechen {
            let Some(e) = f.eben.filter(|e| e.z.dot(g.z).abs() > 0.99999) else { continue };
            let mut loops = Vec::new();
            for r in &f.loops {
                let mut ring: Vec<P> = Vec::new();
                for k in r {
                    let p: Vec<P> = k.pts.iter().map(|p| g.rein(*p)).map(|q| P::new(q.x, q.y)).collect();
                    let n = p.len();
                    match k.art {
                        Art::Kreis(c, _, r) if n > 2 => {
                            // fein genug zum Fräsen (0,002 mm)
                            let c = g.rein(c);
                            let c = P::new(c.x, c.y);
                            let w = |p: P| (p.y - c.y).atan2(p.x - c.x);
                            let da = |x: f64| x - (x / TAU).round() * TAU;
                            // Drehsinn und Winkel aus den vorhandenen Punkten
                            let sweep: f64 = p.windows(2).map(|q| da(w(q[1]) - w(q[0]))).sum();
                            let m = ((sweep.abs() / (2.0 * (1.0 - 0.002 / r.max(0.01)).acos()).clamp(0.005, 0.2)).ceil() as usize).max(2);
                            let w0 = w(p[0]);
                            ring.push(p[0]);
                            ring.extend((1..m).map(|i| w0 + sweep * i as f64 / m as f64).map(|t| P::new(c.x + r * t.cos(), c.y + r * t.sin())));
                        }
                        _ => ring.extend(&p[..n - 1]),
                    }
                }
                if ring.len() > 2 {
                    loops.push(ring.iter().map(|q| crate::fraes::geom::P::new(q.x, q.y)).collect::<Vec<_>>());
                }
            }
            // ein Punkt sicher in der Fläche: Mitte des größten Dreiecks
            let gross = f.tris.iter().map(|t| t.0.map(|p| a(g.rein(v(p))))).max_by(|p, q| {
                let fl = |t: &[A3; 3]| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs();
                fl(p).total_cmp(&fl(q))
            });
            if let (Some(t), false) = (gross, loops.is_empty()) {
                l.eben.push(EbeneFlaeche { z: t[0][2] - hi, oben: e.z.dot(g.z) > 0.0, loops, innen: crate::fraes::geom::P::new((t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0) });
            }
        }
        l
    }

    /// Fläche, die am besten oben liegt: möglichst alles ist von oben erreichbar
    pub fn beste_oberseite(&self) -> Option<usize> {
        self.beste_seite(false).map(|b| b.0)
    }

    /// Beste Lage: eine ebene Fläche oben, oder – wenn so mehr erreichbar ist – eine unten
    pub fn beste_lage(&self) -> Option<(usize, bool)> {
        let (oben, unten) = std::thread::scope(|sc| {
            let u = sc.spawn(|| self.beste_seite(true));
            (self.beste_seite(false), u.join().unwrap_or(None))
        });
        match (oben, unten) {
            (Some(o), Some(u)) if (u.1 as f64) < o.1 as f64 * 0.8 - 100.0 => Some((u.0, true)),
            (Some(o), _) => Some((o.0, false)),
            (None, u) => u.map(|u| (u.0, true)),
        }
    }

    /// zweiter Wert: nicht erreichbare Fläche in 0,1 mm²
    fn beste_seite(&self, unten: bool) -> Option<(usize, i64)> {
        let mut best: Option<((i64, i64), usize)> = None;
        let mut da: Vec<V3> = Vec::new();
        let mut ord: Vec<usize> = (0..self.flaechen.len()).filter(|&i| self.flaechen[i].eben.is_some()).collect();
        let fl = |f: &Flaeche| -> f64 { f.tris.iter().map(|t| v(t.0[1]).sub(v(t.0[0])).cross(v(t.0[2]).sub(v(t.0[0]))).len() / 2.0).sum() };
        ord.sort_by(|p, q| fl(&self.flaechen[*q]).total_cmp(&fl(&self.flaechen[*p])));
        // zuerst nur zählen, was nach unten schaut: das geht schnell und schließt die meisten Lagen gleich aus
        let mut kand: Vec<(f64, usize)> = Vec::new();
        for i in ord {
            let z = self.flaechen[i].eben.unwrap().z;
            if da.len() >= 14 || da.iter().any(|d| d.dot(z) > 0.9999) {
                continue;
            }
            da.push(z);
            let z = if unten { z.mul(-1.0) } else { z };
            let boden = self.flaechen.iter().flat_map(|f| f.tris.iter()).flat_map(|t| t.0.iter()).map(|p| v(*p).dot(z)).fold(f64::INFINITY, f64::min);
            let mut weg = 0.0;
            for (t, _) in self.flaechen.iter().flat_map(|f| f.tris.iter()) {
                let n = v(t[1]).sub(v(t[0])).cross(v(t[2]).sub(v(t[0])));
                let l = n.len();
                if l > 1e-12 && n.dot(z) < -0.02 * l && (v(t[0]).dot(z) + v(t[1]).dot(z) + v(t[2]).dot(z)) / 3.0 > boden + 0.01 {
                    weg += l / 2.0;
                }
            }
            kand.push((weg, i));
        }
        kand.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (weg, i) in kand {
            if best.map_or(false, |b| (weg * 10.0).round() as i64 > b.0 .0) {
                break;
            }
            let Some(ab) = self.ablage_seite(i, 0, unten) else { continue };
            let l = self.liegend(&ab);
            let h = Hoehen::neu(&l);
            // dazu, was von oben verdeckt ist
            let mut schlecht = weg;
            for t in &l.tris {
                let nz = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
                let (d, e) = (v(t[1]).sub(v(t[0])), v(t[2]).sub(v(t[0])));
                let s = d.cross(e).len();
                let m = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                if s > 1e-12 && nz > 0.02 * s && h.bei(m[0], m[1]).map_or(false, |z| z > m[2] + 0.05) {
                    schlecht += s / 2.0;
                }
            }
            let k = ((schlecht * 10.0).round() as i64, (l.dicke * 100.0).round() as i64);
            if best.map_or(true, |b| k < b.0) {
                best = Some((k, i));
            }
        }
        // die am weitesten oben liegende Fläche dieser Lage nehmen
        let (wert, i) = (best?.0 .0, best?.1);
        let z = self.flaechen[i].eben?.z;
        (0..self.flaechen.len()).filter(|&j| self.flaechen[j].eben.map_or(false, |l| l.z.dot(z) > 0.9999)).max_by_key(|&p| ((self.flaechen[p].eben.unwrap().o.dot(z) * 1000.0).round() as i64, (fl(&self.flaechen[p]) * 1000.0) as i64)).map(|i| (i, wert))
    }

    /// wie `zeichnung_z`, ohne Höhen
    pub fn zeichnung(&self, i: usize, ab: &Ablage, tiefer: bool) -> Vec<Teil> {
        self.zeichnung_z(i, ab, tiefer).into_iter().map(|t| t.0).collect()
    }

    /// Umriss der Fläche als flache Zeichnung, dazu die Höhe jeder Linie (0 = gewählte Fläche). Mit `tiefer` auch alles, was
    /// auf anderen Ebenen liegt und von oben zu sehen ist: Taschenböden, Absätze, Ränder von Fasen, Rundungen und Schrägen,
    /// jede als eigene geschlossene Kontur, und der gesamte Umriss.
    pub fn zeichnung_z(&self, i: usize, ab: &Ablage, tiefer: bool) -> Vec<(Teil, f64)> {
        let g = ab.0;
        let p2 = |p: V3| {
            let q = g.rein(p);
            P::new(q.x, q.y)
        };
        // Kante als Linie, Kreis, Bogen oder Linienzug
        let teil = |k: &Kante| {
            let (s, e) = (p2(k.pts[0]), p2(k.pts[k.pts.len() - 1]));
            match k.art {
                Art::Linie => Teil::Linie(s, e),
                Art::Kreis(c, z, r) if z.dot(g.z).abs() > 0.9999 => {
                    let c = p2(c);
                    if s.dist(e) < 1e-6 {
                        return Teil::Kreis(c, r);
                    }
                    let m = p2(k.pts[k.pts.len() / 2]);
                    let w = |p: P| (p.y - c.y).atan2(p.x - c.x);
                    let ccw = (w(m) - w(s)).rem_euclid(TAU) < (w(e) - w(s)).rem_euclid(TAU);
                    let (a0, a1) = if ccw { (w(s), w(e)) } else { (w(e), w(s)) };
                    Teil::Bogen(c, r, a0, a1)
                }
                _ => Teil::Zug(k.pts.iter().map(|p| p2(*p)).collect()),
            }
        };
        if !tiefer {
            return self.flaechen[i].loops.iter().flatten().map(|k| (teil(k), 0.0)).collect();
        }
        // Punkte einer Kante, Bögen fein genug zum Fräsen
        let fein = |k: &Kante| -> Vec<P> {
            let (s, e) = (p2(k.pts[0]), p2(k.pts[k.pts.len() - 1]));
            match teil(k) {
                Teil::Bogen(c, r, a0, a1) => {
                    let w = (a1 - a0).rem_euclid(TAU);
                    let n = ((w / (2.0 * (1.0 - 0.002 / r.max(0.01)).acos()).clamp(0.005, 0.2)).ceil() as usize).max(2);
                    let mut v: Vec<P> = (0..=n).map(|k| a0 + w * k as f64 / n as f64).map(|t| P::new(c.x + r * t.cos(), c.y + r * t.sin())).collect();
                    if v[0].dist(s) > v[n].dist(s) {
                        v.reverse();
                    }
                    v[0] = s;
                    v[n] = e;
                    v
                }
                _ => k.pts.iter().map(|p| p2(*p)).collect(),
            }
        };
        let gleich = |p: P, q: P| p.dist(q) < 0.003;
        let mut out: Vec<(Teil, f64)> = Vec::new();
        // schon ausgegebene Konturen: Schwerpunkt der Punkte und Umfang
        let mut da: Vec<(P, f64)> = Vec::new();
        let mut neu = |v: Vec<P>, z: f64, out: &mut Vec<(Teil, f64)>| {
            let u: f64 = (0..v.len()).map(|k| v[k].dist(v[(k + 1) % v.len()])).sum();
            let m = (0..v.len()).map(|k| (v[k], v[(k + 1) % v.len()])).fold(P::new(0.0, 0.0), |s, (p, q)| {
                let l = p.dist(q) / u.max(1e-9) / 2.0;
                P::new(s.x + (p.x + q.x) * l, s.y + (p.y + q.y) * l)
            });
            if u > 0.05 && !da.iter().any(|d| d.0.dist(m) < 0.01 && (d.1 - u).abs() < 0.02) {
                da.push((m, u));
                let mut v = v;
                v.push(v[0]);
                out.push((Teil::Zug(v), z));
            }
        };
        let mut kreise: Vec<(P, f64)> = Vec::new();
        let mut rand: Vec<(Vec<P>, usize)> = Vec::new();
        let mut suche: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
        let mut order: Vec<usize> = vec![i];
        // von oben zu sehen? (Höhen zählen ab der höchsten Stelle des Teils)
        let lieg = self.liegend(ab);
        let hoch = Hoehen::neu(&lieg);
        let oben = self.flaechen.iter().flat_map(|f| f.tris.iter()).flat_map(|t| t.0).map(|p| g.rein(v(p)).z).fold(f64::NEG_INFINITY, f64::max);
        let frei = |x: f64, y: f64, z: f64| hoch.bei(x, y).map_or(true, |h| h + oben <= z + 0.02);
        order.extend((0..self.flaechen.len()).filter(|&j| {
            j != i
                && self.flaechen[j].eben.map_or(false, |l| l.z.dot(g.z) > 0.9999)
                && self.flaechen[j].tris.iter().any(|t| {
                    let q = t.0.map(|p| g.rein(v(p)));
                    frei((q[0].x + q[1].x + q[2].x) / 3.0, (q[0].y + q[1].y + q[2].y) / 3.0, q[0].z)
                })
        }));
        for j in order {
            let ez = self.flaechen[j].eben.map_or(0.0, |l| g.rein(l.o).z);
            for l in &self.flaechen[j].loops {
                if let [k] = &l[..] {
                    if let Teil::Kreis(c, r) = teil(k) {
                        if !kreise.iter().any(|k| gleich(k.0, c) && (k.1 - r).abs() < 0.003) {
                            kreise.push((c, r));
                            out.push((Teil::Kreis(c, r), ez));
                        }
                        continue;
                    }
                }
                let mut ring: Vec<P> = Vec::new();
                for k in l {
                    let v = fein(k);
                    ring.extend(&v[..v.len() - 1]);
                    // Kanten, die zwei Flächen gemeinsam haben, gehören nicht zum gesamten Umriss
                    let m = v[0].lerp(v[v.len() - 1], 0.5);
                    let key = [(m.x * 10.0).round() as i64, (m.y * 10.0).round() as i64];
                    let same = |w: &[P]| (gleich(w[0], v[0]) && gleich(w[w.len() - 1], v[v.len() - 1]) || gleich(w[0], v[v.len() - 1]) && gleich(w[w.len() - 1], v[0])) && {
                        let q = v[v.len() / 2];
                        w.windows(2).any(|s| crate::fraes::geom::dist_point_seg(crate::fraes::geom::P::new(q.x, q.y), crate::fraes::geom::P::new(s[0].x, s[0].y), crate::fraes::geom::P::new(s[1].x, s[1].y)) < 0.01)
                    };
                    let hit = (-1..=1).flat_map(|x| (-1..=1).map(move |y| [key[0] + x, key[1] + y])).filter_map(|k| suche.get(&k)).flatten().copied().find(|&n| same(&rand[n].0));
                    match hit {
                        Some(n) => rand[n].1 += 1,
                        None => {
                            suche.entry(key).or_default().push(rand.len());
                            rand.push((v, 1));
                        }
                    }
                }
                neu(ring, ez, &mut out);
            }
        }
        // übrige Kanten zu geschlossenen Umrissen verketten
        let mut rest: Vec<Vec<P>> = rand.into_iter().filter(|r| r.1 == 1).map(|r| r.0).collect();
        while let Some(mut v) = rest.pop() {
            while !gleich(v[0], v[v.len() - 1]) {
                let e = v[v.len() - 1];
                let Some(n) = rest.iter().position(|r| gleich(r[0], e) || gleich(r[r.len() - 1], e)) else { break };
                let mut r = rest.swap_remove(n);
                if !gleich(r[0], e) {
                    r.reverse();
                }
                v.extend(&r[1..]);
            }
            if v.len() > 3 && gleich(v[0], v[v.len() - 1]) {
                v.pop();
                neu(v, f64::NEG_INFINITY, &mut out);
            }
        }
        // waagrechte Kanten, die zu keiner waagrechten Fläche gehören: Fasen, Senkungen, Rundungen, Schrägen
        let mut kanten: HashMap<i64, Vec<Vec<P>>> = HashMap::new();
        for f in self.flaechen.iter().filter(|f| f.eben.map_or(true, |l| l.z.dot(g.z).abs() < 0.9999)) {
            for k in f.loops.iter().flatten() {
                let z = g.rein(k.pts[0]).z;
                if k.pts.iter().any(|p| (g.rein(*p).z - z).abs() > 2e-4) {
                    continue;
                }
                if let Teil::Kreis(c, r) = teil(k) {
                    let sicht = (0..8).all(|n| {
                        let t = (n as f64 + 0.37) * TAU / 8.0;
                        [r - 0.02, r + 0.02].iter().any(|r| frei(c.x + r * t.cos(), c.y + r * t.sin(), z))
                    });
                    if sicht && !kreise.iter().any(|k| gleich(k.0, c) && (k.1 - r).abs() < 0.003) {
                        kreise.push((c, r));
                        out.push((Teil::Kreis(c, r), z));
                    }
                    continue;
                }
                let w = fein(k);
                let m = w.len() / 2;
                let (p, q) = (w[m - 1], w[m]);
                let l = p.dist(q);
                if l < 1e-6 {
                    continue;
                }
                let (mx, my, nx, ny) = ((p.x + q.x) / 2.0, (p.y + q.y) / 2.0, (q.y - p.y) / l * 0.02, (p.x - q.x) / l * 0.02);
                if !frei(mx + nx, my + ny, z) && !frei(mx - nx, my - ny, z) {
                    continue;
                }
                let e = kanten.entry((z * 1000.0).round() as i64).or_default();
                let (a, b, c) = (w[0], w[w.len() - 1], P::new(mx, my));
                let doppelt = e.iter().any(|x| {
                    let (s, t, n) = (x[0], x[x.len() - 1], x.len() / 2);
                    (gleich(s, a) && gleich(t, b) || gleich(s, b) && gleich(t, a)) && x[n - 1].lerp(x[n], 0.5).dist(c) < 0.05
                });
                if !doppelt {
                    e.push(w);
                }
            }
        }
        let mut ebenen: Vec<(i64, Vec<Vec<P>>)> = kanten.into_iter().collect();
        ebenen.sort_by_key(|e| -e.0);
        for (z, mut rest) in ebenen {
            let z = z as f64 / 1000.0;
            while let Some(mut v) = rest.pop() {
                while !gleich(v[0], v[v.len() - 1]) {
                    let e = v[v.len() - 1];
                    let Some(n) = rest.iter().position(|r| gleich(r[0], e) || gleich(r[r.len() - 1], e)) else { break };
                    let mut r = rest.swap_remove(n);
                    if !gleich(r[0], e) {
                        r.reverse();
                    }
                    v.extend(&r[1..]);
                }
                if v.len() < 4 || !gleich(v[0], v[v.len() - 1]) {
                    continue;
                }
                v.pop();
                // viele kurze Striche im Kreis (STL) sind ein Kreis
                if let Some((c, r)) = fit(&v).filter(|(c, r)| v.len() >= 8 && v.iter().all(|p| (p.dist(*c) - r).abs() < 0.004 + r * 2e-4) && (0..v.len()).all(|k| v[k].dist(v[(k + 1) % v.len()]) < r * 0.9)) {
                    if !kreise.iter().any(|k| k.0.dist(c) < 0.01 && (k.1 - r).abs() < 0.01) {
                        kreise.push((c, r));
                        out.push((Teil::Kreis(c, r), z));
                    }
                    continue;
                }
                neu(v, z, &mut out);
            }
        }
        let tief = -lieg.dicke + oben;
        out.iter_mut().filter(|t| t.1 == f64::NEG_INFINITY).for_each(|t| t.1 = tief);
        out
    }
}

/// Zeichnung so schieben, dass sie links unten bei 0/0 beginnt
pub fn an_null(t: &mut [Teil]) {
    let (mut x, mut y) = (f64::INFINITY, f64::INFINITY);
    let mut nimm = |p: P| {
        x = x.min(p.x);
        y = y.min(p.y);
    };
    for t in t.iter() {
        match t {
            Teil::Linie(p, q) => [*p, *q].into_iter().for_each(&mut nimm),
            Teil::Kreis(c, r) => nimm(P::new(c.x - r, c.y - r)),
            Teil::Bogen(c, r, a, b) => {
                let w = (b - a).rem_euclid(TAU);
                (0..=64).map(|k| a + w * k as f64 / 64.0).chain([PI, 1.5 * PI].into_iter().filter(|q| (q - a).rem_euclid(TAU) < w)).for_each(|t| nimm(P::new(c.x + r * t.cos(), c.y + r * t.sin())));
            }
            Teil::Zug(p) => p.iter().copied().for_each(&mut nimm),
        }
    }
    if !x.is_finite() {
        return;
    }
    let s = |p: &mut P| *p = P::new(p.x - x, p.y - y);
    for t in t.iter_mut() {
        match t {
            Teil::Linie(p, q) => {
                s(p);
                s(q);
            }
            Teil::Kreis(c, _) | Teil::Bogen(c, ..) => s(c),
            Teil::Zug(p) => p.iter_mut().for_each(s),
        }
    }
}

/// Zeichnung als DXF (mm)
pub fn dxf(t: &[Teil]) -> String {
    let mut s = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let xy = |c: i32, p: &P| format!("{}\n{:.6}\n{}\n{:.6}\n", c, p.x, c + 10, p.y);
    for t in t {
        s += &match t {
            Teil::Linie(p, q) => format!("0\nLINE\n8\n0\n{}{}", xy(10, p), xy(11, q)),
            Teil::Kreis(c, r) => format!("0\nCIRCLE\n8\n0\n{}40\n{:.6}\n", xy(10, c), r),
            Teil::Bogen(c, r, a0, a1) => format!("0\nARC\n8\n0\n{}40\n{:.6}\n50\n{:.8}\n51\n{:.8}\n", xy(10, c), r, a0.to_degrees().rem_euclid(360.0), a1.to_degrees().rem_euclid(360.0)),
            Teil::Zug(p) => {
                let zu = p.len() > 2 && p[0].dist(p[p.len() - 1]) < 1e-6;
                let p = &p[..p.len() - zu as usize];
                format!("0\nLWPOLYLINE\n8\n0\n90\n{}\n70\n{}\n{}", p.len(), zu as i32, p.iter().map(|q| xy(10, q)).collect::<String>())
            }
        };
    }
    s + "0\nENDSEC\n0\nEOF\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fraes::model::{build_contours, Contour};

    fn teil(ext: &str) -> Koerper {
        Koerper::aus_datei(std::path::Path::new(&format!("{}/Testdateien/fraesteil_halterung.{ext}", env!("CARGO_MANIFEST_DIR")))).unwrap()
    }
    fn konturen(k: &Koerper, i: usize, viertel: i32, tiefer: bool) -> Vec<Contour> {
        let ab = k.ablage(i, viertel).unwrap();
        build_contours(crate::fraes::dxf::parse_dxf(&dxf(&k.zeichnung(i, &ab, tiefer)), 0.002).unwrap(), 0.02)
    }

    /// Schief im Raum liegende Halterung (L-Form, 110 × 85 × 16) aus dem CAD: Volumen, Umriss, Löcher, nicht gespiegelt
    #[test]
    fn halterung_step_und_stl() {
        for ext in ["step", "stl"] {
            let k = teil(ext);
            assert!(k.hinweise.is_empty(), "{:?}", k.hinweise);
            let vol = 84983.0944147272;
            assert!((k.volumen() / vol - 1.0).abs() < 2e-3, "{ext}: Volumen {}", k.volumen());
            // Oberseite: ebene Fläche mit den meisten Löchern, bei der nichts darüber liegt
            let oben = (0..k.flaechen.len())
                .filter(|&i| k.flaechen[i].ist_eben())
                .find(|&i| {
                    let ab = k.ablage(i, 0).unwrap();
                    let z = k.flaechen.iter().flat_map(|f| f.tris.iter()).flat_map(|t| t.0).map(|p| ab.punkt(p)[2]).fold((0.0f64, 0.0f64), |m, z| (m.0.min(z), m.1.max(z)));
                    k.flaechen[i].loops.len() == 6 && z.1 < 1e-3 && (z.0 + 16.0).abs() < 1e-3
                })
                .unwrap();
            let mut gut = false;
            for v in 0..4 {
                let cs = konturen(&k, oben, v, false);
                assert!(cs.len() == 6 && cs.iter().all(|c| c.closed), "{ext} {v}: {} Konturen", cs.len());
                let b = cs.iter().map(|c| c.bbox()).fold(crate::fraes::geom::BBox::empty(), |mut b, c| { b.add(c.min); b.add(c.max); b });
                assert!(b.min.x.abs() < 1e-3 && b.min.y.abs() < 1e-3);
                // Löcher Ø6,6 und Ø10 in der richtigen Lage (nur in einer der vier Drehungen, nie gespiegelt)
                let loch = |x: f64, y: f64, r: f64| cs.iter().filter_map(|c| c.circle).any(|(c, q)| (c.x - x).hypot(c.y - y) < 0.01 && (q - r).abs() < 0.01);
                gut |= loch(12.0, 12.0, 3.3) && loch(12.0, 45.0, 3.3) && loch(38.0, 45.0, 5.0) && (b.max.x - 110.0).abs() < 1e-3;
                // mit Absätzen darunter: Tasche und Bohrung im Taschenboden dazu
                let t = konturen(&k, oben, v, true);
                assert!(t.iter().all(|c| c.closed), "{ext}: offen");
                // Oberseite 6, Bohrung im Taschenboden, Absatz, Streifen darüber, gesamter Umriss
                assert!(t.iter().any(|c| { let b = c.bbox(); ((b.max.x - b.min.x) * (b.max.y - b.min.y) - 110.0 * 85.0).abs() < 1.0 }), "{ext}: Gesamtumriss fehlt");
                assert!(t.len() == 10 && t.iter().filter_map(|c| c.circle).any(|c| (c.1 - 8.0).abs() < 0.01), "{ext}: {}", t.len());
            }
            assert!(gut, "{ext}: Teil liegt falsch oder gespiegelt");
        }
    }

    /// Alle STEP-Testteile (Drehteile, Splines, NURBS) ergeben ein dichtes Netz
    #[test]
    fn andere_step_dateien() {
        for n in ["welle.step", "buchse.stp", "onshape_spline.step", "revol_nurbs.step", "revol_spline.step"] {
            let k = Koerper::aus_datei(std::path::Path::new(&format!("{}/Testdateien/{n}", env!("CARGO_MANIFEST_DIR")))).unwrap();
            println!("{n}: {:.1} mm³, {} Flächen, {:?}, leer {}", k.volumen(), k.flaechen.len(), k.hinweise, k.flaechen.iter().filter(|f| f.tris.is_empty()).count());
            assert!(k.volumen() > 0.0 && k.hinweise.is_empty(), "{n}");
        }
        assert!(lies_stl(b"kaputt").is_err() && lies_step("nix").is_err());
        assert!(lies_stl(&[1u8; 200]).is_err());
    }
}

#[cfg(test)]
mod ebenen_tests {
    use super::*;

    /// Linien auf anderen Ebenen kommen in die Zeichnung, egal welche waagrechte Fläche angeklickt wurde
    #[test]
    fn linien_auf_allen_ebenen() {
        for n in ["auto_platte.step", "auto_stufen.step", "ebenen_fasen.step"] {
            let k = Koerper::aus_datei(std::path::Path::new(&format!("{}/Testdateien/{n}", env!("CARGO_MANIFEST_DIR")))).unwrap();
            let i = k.beste_oberseite().unwrap();
            let z0 = k.flaechen[i].eben.unwrap().z;
            let mut zahl = Vec::new();
            for j in 0..k.flaechen.len() {
                if !k.flaechen[j].eben.map_or(false, |l| l.z.dot(z0) > 0.9999) {
                    continue;
                }
                let ab = k.ablage(j, 0).unwrap();
                let nur = k.zeichnung(j, &ab, false).len();
                let t = k.zeichnung_z(j, &ab, true);
                if j == i {
                    println!("{n}: nur Fläche {nur} Linien, alle Ebenen {} Konturen", t.len());
                    for (t, z) in &t {
                        match t {
                            Teil::Kreis(c, r) => println!("   Z {z:.2} Kreis Ø{:.2} bei {:.1}/{:.1}", 2.0 * r, c.x, c.y),
                            Teil::Zug(p) => {
                                let b = p.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, q| [b[0].min(q.x), b[1].min(q.y), b[2].max(q.x), b[3].max(q.y)]);
                                println!("   Z {z:.2} Zug {:.2} x {:.2}", b[2] - b[0], b[3] - b[1]);
                            }
                            _ => println!("   {t:?}"),
                        }
                    }
                }
                zahl.push(t.len());
            }
            assert!(zahl.iter().all(|z| *z == zahl[0]), "{n}: {zahl:?}");
            if n.starts_with("ebenen") {
                // Zapfen, Rand innen und außen an der Fase, Tasche mit Fase, Senkung mit Loch, Loch im Boden; nicht das Sackloch von unten
                assert_eq!(zahl[0], 8);
            }
        }
    }
}
