//! CAD-Skizze für Drehteile: Punkte, Linien/Bögen, Zwangsbedingungen (waagrecht, senkrecht,
//! auf Achse) und Bemaßungen (Ø, Z-Position, Abstand, Länge, Winkel) mit numerischem Löser.
//! Koordinaten: z = Drehachse (Z0 = Stirnfläche), r = Radius (≥ 0).

use crate::geom::P;
use crate::profile::{Corner, PSeg, Profile, SegKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct SkPt {
    pub z: f64,
    pub r: f64,
    #[serde(default = "no_corner")]
    pub corner: Corner,
}

fn no_corner() -> Corner {
    Corner::None
}

impl SkPt {
    pub fn p(&self) -> P {
        P::new(self.z, self.r)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct SkEdge {
    pub a: usize,
    pub b: usize,
    /// 0 = Linie; ≠ 0 = Bogen mit diesem Radius (Vorzeichen = Seite)
    #[serde(default)]
    pub radius: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Con {
    /// Linie waagrecht
    H(usize),
    /// Linie senkrecht
    V(usize),
    /// Punkt auf der Drehachse
    Axis(usize),
    /// Durchmesser eines Punkts
    Dia(usize, f64),
    /// Z-Position eines Punkts (Abstand zur Stirnfläche Z0, negativ = links)
    ZPos(usize, f64),
    /// Z-Abstand zweier Punkte (vorzeichenbehaftet: z1 − z2)
    DistZ(usize, usize, f64),
    /// Länge einer Linie
    Len(usize, f64),
    /// Winkel einer Linie zur Drehachse (Grad)
    Ang(usize, f64),
    /// zwei Linien rechtwinklig
    Perp(usize, usize),
    /// zwei Linien parallel
    Par(usize, usize),
    /// zwei Linien gleich lang
    Equal(usize, usize),
    /// Linie und Bogen (oder zwei Bögen) gehen am gemeinsamen Punkt tangential ineinander über
    Tan(usize, usize),
    /// Abstand zweier paralleler Linien (vorzeichenbehaftet: Seite von Linie 2 zu Linie 1)
    Dist(usize, usize, f64),
    /// Fräs-Skizze: Kreis um den Mittelpunkt (Punkt-Index) mit diesem Durchmesser
    Circle(usize, f64),
    /// senkrechter Abstand zweier Punkte (r1 − r2, vorzeichenbehaftet)
    DistR(usize, usize, f64),
    /// direkter (schräger) Abstand zweier Punkte
    DistP(usize, usize, f64),
    /// Abstand eines Punkts von einer (verlängerten) Linie, vorzeichenbehaftet
    PtLine(usize, usize, f64),
    /// Winkel zwischen zwei Linien (Grad, vorzeichenbehaftet: Drehung von Linie 1 zu Linie 2)
    Ang2(usize, usize, f64),
}

impl Con {
    pub fn is_dim(&self) -> bool {
        matches!(self, Con::Dia(..) | Con::ZPos(..) | Con::DistZ(..) | Con::Len(..) | Con::Ang(..) | Con::Dist(..) | Con::Circle(..) | Con::DistR(..) | Con::DistP(..) | Con::PtLine(..) | Con::Ang2(..))
    }
    pub fn value(&self) -> Option<f64> {
        match *self {
            Con::Dia(_, v) | Con::Len(_, v) | Con::Ang(_, v) | Con::Circle(_, v) => Some(v),
            Con::ZPos(_, v) => Some(-v),
            Con::DistZ(_, _, v) | Con::Dist(_, _, v) | Con::DistR(_, _, v) | Con::DistP(_, _, v) | Con::PtLine(_, _, v) | Con::Ang2(_, _, v) => Some(v.abs()),
            _ => None,
        }
    }
    /// Wert setzen (Anzeige-Wert, z. B. Z-Position als positiver Abstand)
    pub fn set_value(&mut self, nv: f64) {
        match self {
            Con::Dia(_, v) | Con::Len(_, v) | Con::Ang(_, v) => *v = nv,
            Con::Circle(_, v) => *v = nv.abs().max(0.01),
            Con::ZPos(_, v) => *v = -nv,
            Con::DistZ(_, _, v) | Con::Dist(_, _, v) | Con::DistR(_, _, v) | Con::PtLine(_, _, v) | Con::Ang2(_, _, v) => *v = if *v < 0.0 { -nv.abs() } else { nv.abs() },
            Con::DistP(_, _, v) => *v = nv.abs(),
            _ => {}
        }
    }
    pub fn label(&self) -> String {
        match *self {
            Con::Dia(_, v) | Con::Circle(_, v) => format!("Ø{}", fmt(v)),
            Con::ZPos(_, v) => fmt(-v),
            Con::DistZ(_, _, v) | Con::Dist(_, _, v) | Con::DistR(_, _, v) | Con::DistP(_, _, v) | Con::PtLine(_, _, v) => fmt(v.abs()),
            Con::Ang2(_, _, v) => format!("{}°", fmt(v.abs())),
            Con::Len(_, v) => fmt(v),
            Con::Ang(_, v) => format!("{}°", fmt(v)),
            Con::H(_) => "H".into(),
            Con::V(_) => "V".into(),
            Con::Axis(_) => "A".into(),
            Con::Perp(..) => "⊥".into(),
            Con::Par(..) => "∥".into(),
            Con::Equal(..) => "=".into(),
            Con::Tan(..) => "T".into(),
        }
    }
    fn uses_point(&self, p: usize) -> bool {
        match *self {
            Con::Axis(a) | Con::Dia(a, _) | Con::ZPos(a, _) | Con::Circle(a, _) => a == p,
            Con::DistZ(a, b, _) | Con::DistR(a, b, _) | Con::DistP(a, b, _) => a == p || b == p,
            Con::PtLine(a, _, _) => a == p,
            _ => false,
        }
    }
    fn uses_edge(&self, e: usize) -> bool {
        match *self {
            Con::H(a) | Con::V(a) | Con::Len(a, _) | Con::Ang(a, _) => a == e,
            Con::Perp(a, b) | Con::Par(a, b) | Con::Equal(a, b) | Con::Tan(a, b) | Con::Dist(a, b, _) | Con::Ang2(a, b, _) => a == e || b == e,
            Con::PtLine(_, a, _) => a == e,
            _ => false,
        }
    }
}

pub fn fmt(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Sketch {
    pub pts: Vec<SkPt>,
    pub edges: Vec<SkEdge>,
    pub cons: Vec<Con>,
    /// Fräs-Skizze: auch unterhalb der Achse (Y < 0) erlaubt
    #[serde(default)]
    pub frei: bool,
}

impl Sketch {
    /// Beispiel: Stufenwelle Ø20 × 25 / Ø30 × 20, voll bemaßt
    pub fn example() -> Sketch {
        let pt = |z: f64, r: f64| SkPt { z, r, corner: Corner::None };
        let mut s = Sketch {
            frei: false,
            pts: vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-25.0, 10.0), pt(-25.0, 15.0), pt(-45.0, 15.0), pt(-45.0, 0.0)],
            edges: (0..5).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
            cons: vec![
                Con::Axis(0),
                Con::Axis(5),
                Con::V(0),
                Con::H(1),
                Con::V(2),
                Con::H(3),
                Con::V(4),
                Con::ZPos(0, 0.0),
                Con::ZPos(2, -25.0),
                Con::ZPos(4, -45.0),
                Con::Dia(1, 20.0),
                Con::Dia(3, 30.0),
            ],
        };
        s.pts[1].corner = Corner::Fase(0.5);
        s.pts[4].corner = Corner::Fase(0.5);
        s
    }

    pub fn edge_line(&self, e: usize) -> (P, P) {
        let ed = self.edges[e];
        (self.pts[ed.a].p(), self.pts[ed.b].p())
    }

    pub fn degree(&self, p: usize) -> usize {
        self.edges.iter().filter(|e| e.a == p || e.b == p).count()
    }

    /// Punkt löschen (mit allen Linien und Bedingungen daran)
    pub fn remove_point(&mut self, p: usize) {
        let edges: Vec<usize> = (0..self.edges.len()).filter(|&i| self.edges[i].a == p || self.edges[i].b == p).collect();
        for e in edges.into_iter().rev() {
            self.remove_edge(e);
        }
        self.cons.retain(|c| !c.uses_point(p));
        self.pts.remove(p);
        let fix = |i: &mut usize| {
            if *i > p {
                *i -= 1
            }
        };
        for e in self.edges.iter_mut() {
            fix(&mut e.a);
            fix(&mut e.b);
        }
        for c in self.cons.iter_mut() {
            match c {
                Con::Axis(a) | Con::Dia(a, _) | Con::ZPos(a, _) | Con::Circle(a, _) => fix(a),
                Con::DistZ(a, b, _) | Con::DistR(a, b, _) | Con::DistP(a, b, _) => {
                    fix(a);
                    fix(b)
                }
                Con::PtLine(a, _, _) => fix(a),
                _ => {}
            }
        }
    }

    pub fn remove_edge(&mut self, e: usize) {
        self.cons.retain(|c| !c.uses_edge(e));
        self.edges.remove(e);
        for c in self.cons.iter_mut() {
            match c {
                Con::H(a) | Con::V(a) | Con::Len(a, _) | Con::Ang(a, _) => {
                    if *a > e {
                        *a -= 1
                    }
                }
                Con::Perp(a, b) | Con::Par(a, b) | Con::Equal(a, b) | Con::Tan(a, b) | Con::Dist(a, b, _) | Con::Ang2(a, b, _) => {
                    if *a > e {
                        *a -= 1
                    }
                    if *b > e {
                        *b -= 1
                    }
                }
                Con::PtLine(_, a, _) => {
                    if *a > e {
                        *a -= 1
                    }
                }
                _ => {}
            }
        }
    }

    /// Lose Punkte (ohne Linie) entfernen
    pub fn cleanup(&mut self) {
        let mut i = self.pts.len();
        while i > 0 {
            i -= 1;
            // Kreismittelpunkte haben keine Linien, bleiben aber
            if self.degree(i) == 0 && !self.cons.iter().any(|c| matches!(c, Con::Circle(a, _) if *a == i)) {
                self.remove_point(i);
            }
        }
    }

    fn residuals(&self, x: &[f64], out: &mut Vec<f64>) {
        out.clear();
        for c in &self.cons {
            self.residual(c, x, out);
        }
    }

    fn residual(&self, c: &Con, x: &[f64], out: &mut Vec<f64>) {
        let pz = |i: usize| x[2 * i];
        let pr = |i: usize| x[2 * i + 1];
        {
            match *c {
                Con::H(e) => {
                    let ed = self.edges[e];
                    out.push(pr(ed.b) - pr(ed.a));
                }
                Con::V(e) => {
                    let ed = self.edges[e];
                    out.push(pz(ed.b) - pz(ed.a));
                }
                Con::Axis(p) => out.push(pr(p)),
                Con::Circle(..) => {}
                Con::Dia(p, d) => out.push(2.0 * pr(p) - d),
                Con::ZPos(p, v) => out.push(pz(p) - v),
                Con::DistZ(a, b, v) => out.push(pz(a) - pz(b) - v),
                Con::DistR(a, b, v) => out.push(pr(a) - pr(b) - v),
                Con::DistP(a, b, v) => {
                    let (dz, dr) = (pz(a) - pz(b), pr(a) - pr(b));
                    out.push((dz * dz + dr * dr).sqrt() - v);
                }
                Con::PtLine(p, e, v) => {
                    let ed = self.edges[e];
                    let (z1, r1) = (pz(ed.b) - pz(ed.a), pr(ed.b) - pr(ed.a));
                    let l1 = (z1 * z1 + r1 * r1).sqrt().max(1e-9);
                    let (dz, dr) = (pz(p) - pz(ed.a), pr(p) - pr(ed.a));
                    out.push((z1 * dr - r1 * dz) / l1 - v);
                }
                Con::Ang2(e1, e2, deg) => {
                    let (a, b) = (self.edges[e1], self.edges[e2]);
                    let (z1, r1) = (pz(a.b) - pz(a.a), pr(a.b) - pr(a.a));
                    let (z2, r2) = (pz(b.b) - pz(b.a), pr(b.b) - pr(b.a));
                    let l1 = (z1 * z1 + r1 * r1).sqrt().max(1e-9);
                    let l2 = (z2 * z2 + r2 * r2).sqrt().max(1e-9);
                    let (sn, cs) = deg.to_radians().sin_cos();
                    let cr = (z1 * r2 - r1 * z2) / (l1 * l2);
                    let dt = (z1 * z2 + r1 * r2) / (l1 * l2);
                    // sin(ist − soll), gewichtet mit der mittleren Länge
                    out.push((cr * cs - dt * sn) * 0.5 * (l1 + l2));
                }
                Con::Len(e, v) => {
                    let ed = self.edges[e];
                    let dz = pz(ed.b) - pz(ed.a);
                    let dr = pr(ed.b) - pr(ed.a);
                    out.push((dz * dz + dr * dr).sqrt() - v);
                }
                Con::Ang(e, deg) => {
                    let ed = self.edges[e];
                    let dz = pz(ed.b) - pz(ed.a);
                    let dr = pr(ed.b) - pr(ed.a);
                    out.push(angle_res(dz, dr, deg));
                }
                Con::Dist(e1, e2, v) => {
                    // beide Endpunkte von Linie 2 haben den Abstand v zur (verlängerten) Linie 1 -> auch parallel
                    let (a, b) = (self.edges[e1], self.edges[e2]);
                    let (z1, r1) = (pz(a.b) - pz(a.a), pr(a.b) - pr(a.a));
                    let l1 = (z1 * z1 + r1 * r1).sqrt().max(1e-9);
                    for q in [b.a, b.b] {
                        let (dz, dr) = (pz(q) - pz(a.a), pr(q) - pr(a.a));
                        out.push((z1 * dr - r1 * dz) / l1 - v);
                    }
                }
                Con::Tan(e1, e2) => {
                    let (a, b) = (self.edges[e1], self.edges[e2]);
                    let shared = [a.a, a.b].into_iter().find(|&q| q == b.a || q == b.b);
                    match shared {
                        None => out.push(0.0),
                        Some(sp) => {
                            let pt = |i: usize| P::new(pz(i), pr(i));
                            // Tangentenrichtung der Kante am gemeinsamen Punkt
                            let tdir = |e: SkEdge| -> P {
                                let (pa, pb) = (pt(e.a), pt(e.b));
                                if e.radius.abs() < 1e-9 {
                                    pb.sub(pa)
                                } else {
                                    let c = arc_center(pa, pb, e.radius);
                                    let q = if sp == e.a { pa } else { pb };
                                    q.sub(c).left()
                                }
                            };
                            let (t1, t2) = (tdir(a), tdir(b));
                            let (l1, l2) = (t1.len().max(1e-9), t2.len().max(1e-9));
                            let lm = 0.5 * (pt(a.a).dist(pt(a.b)) + pt(b.a).dist(pt(b.b)));
                            out.push((t1.x * t2.y - t1.y * t2.x) / (l1 * l2) * lm.max(1.0));
                        }
                    }
                }
                Con::Perp(e1, e2) | Con::Par(e1, e2) | Con::Equal(e1, e2) => {
                    let (a, b) = (self.edges[e1], self.edges[e2]);
                    let (z1, r1) = (pz(a.b) - pz(a.a), pr(a.b) - pr(a.a));
                    let (z2, r2) = (pz(b.b) - pz(b.a), pr(b.b) - pr(b.a));
                    let l1 = (z1 * z1 + r1 * r1).sqrt().max(1e-9);
                    let l2 = (z2 * z2 + r2 * r2).sqrt().max(1e-9);
                    // Einheit mm: Sinus/Kosinus mit der mittleren Länge gewichtet
                    let lm = 0.5 * (l1 + l2);
                    match c {
                        Con::Perp(..) => out.push((z1 * z2 + r1 * r2) / (l1 * l2) * lm),
                        Con::Par(..) => out.push((z1 * r2 - r1 * z2) / (l1 * l2) * lm),
                        _ => out.push(l1 - l2),
                    }
                }
            }
        }
    }

    /// Bedingungen erfüllen. `drag`: Punkt, der zur Mausposition gezogen wird.
    /// Rückgabe: größte verbleibende Abweichung.
    pub fn solve(&mut self, drag: Option<(usize, P)>) -> f64 {
        // große Skizzen (umgezeichnete Teile): nur die Punkte rechnen, die über Beziehungen wirklich zusammenhängen
        if self.pts.len() > 60 {
            return self.solve_teile(drag);
        }
        self.solve_ganz(drag)
    }

    fn con_punkte(&self, c: &Con) -> Vec<usize> {
        let k = |e: usize| [self.edges[e].a, self.edges[e].b];
        match *c {
            Con::Axis(a) | Con::Dia(a, _) | Con::ZPos(a, _) | Con::Circle(a, _) => vec![a],
            Con::DistZ(a, b, _) | Con::DistR(a, b, _) | Con::DistP(a, b, _) => vec![a, b],
            Con::PtLine(a, e, _) => vec![a, k(e)[0], k(e)[1]],
            Con::H(e) | Con::V(e) | Con::Len(e, _) | Con::Ang(e, _) => k(e).to_vec(),
            Con::Perp(a, b) | Con::Par(a, b) | Con::Equal(a, b) | Con::Tan(a, b) | Con::Dist(a, b, _) | Con::Ang2(a, b, _) => vec![k(a)[0], k(a)[1], k(b)[0], k(b)[1]],
        }
    }

    fn solve_teile(&mut self, drag: Option<(usize, P)>) -> f64 {
        let n = self.pts.len();
        let mut chef: Vec<usize> = (0..n).collect();
        fn wurzel(c: &mut [usize], mut i: usize) -> usize {
            while c[i] != i {
                c[i] = c[c[i]];
                i = c[i];
            }
            i
        }
        for c in &self.cons {
            let p = self.con_punkte(c);
            for q in &p[1..] {
                let (a, b) = (wurzel(&mut chef, p[0]), wurzel(&mut chef, *q));
                chef[a] = b;
            }
        }
        // Gruppen mit einer verletzten Beziehung oder dem gezogenen Punkt
        let x: Vec<f64> = self.pts.iter().flat_map(|p| [p.z, p.r]).collect();
        let mut dran = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        let mut r = Vec::new();
        for (ci, c) in self.cons.iter().enumerate() {
            self.residual(c, &x, &mut r);
            if r.iter().any(|v| v.abs() >= 1e-10) {
                dran.entry(wurzel(&mut chef, self.con_punkte(&self.cons[ci])[0])).or_default();
            }
            r.clear();
        }
        if let Some((p, _)) = drag {
            dran.entry(wurzel(&mut chef, p)).or_default();
        }
        for (i, c) in self.cons.iter().enumerate() {
            let w = wurzel(&mut chef, self.con_punkte(c)[0]);
            if let Some(v) = dran.get_mut(&w) {
                v.push(i);
            }
        }
        let mut err = 0.0f64;
        for (w, cons) in dran {
            let pts: Vec<usize> = (0..n).filter(|&i| wurzel(&mut chef, i) == w).collect();
            let pnr: std::collections::HashMap<usize, usize> = pts.iter().enumerate().map(|(k, i)| (*i, k)).collect();
            let mut t = Sketch { pts: pts.iter().map(|&i| self.pts[i].clone()).collect(), frei: self.frei, ..Default::default() };
            let mut enr: std::collections::HashMap<usize, usize> = Default::default();
            for ci in cons {
                let mut c = self.cons[ci].clone();
                {
                    let mut e = |i: &mut usize| {
                        *i = *enr.entry(*i).or_insert_with(|| {
                            let k = self.edges[*i];
                            t.edges.push(SkEdge { a: pnr[&k.a], b: pnr[&k.b], radius: k.radius });
                            t.edges.len() - 1
                        })
                    };
                    match &mut c {
                        Con::H(a) | Con::V(a) | Con::Len(a, _) | Con::Ang(a, _) => e(a),
                        Con::Perp(a, b) | Con::Par(a, b) | Con::Equal(a, b) | Con::Tan(a, b) | Con::Dist(a, b, _) | Con::Ang2(a, b, _) => {
                            e(a);
                            e(b);
                        }
                        Con::PtLine(p, a, _) => {
                            *p = pnr[p];
                            e(a);
                        }
                        Con::Axis(p) | Con::Dia(p, _) | Con::ZPos(p, _) | Con::Circle(p, _) => *p = pnr[p],
                        Con::DistZ(a, b, _) | Con::DistR(a, b, _) | Con::DistP(a, b, _) => {
                            *a = pnr[a];
                            *b = pnr[b];
                        }
                    }
                }
                t.cons.push(c);
            }
            err = err.max(t.solve_ganz(drag.and_then(|(p, q)| pnr.get(&p).map(|k| (*k, q)))));
            for (k, i) in pts.iter().enumerate() {
                self.pts[*i] = t.pts[k].clone();
            }
        }
        err
    }

    fn solve_ganz(&mut self, drag: Option<(usize, P)>) -> f64 {
        let n = self.pts.len() * 2;
        if n == 0 {
            return 0.0;
        }
        let mut x: Vec<f64> = self.pts.iter().flat_map(|p| [p.z, p.r]).collect();
        let mut r = Vec::new();
        let mut r2 = Vec::new();
        // mehrere Durchläufe: die Regularisierung zieht jeweils nur zur letzten Lösung
        for _outer in 0..8 {
            self.solve_inner(&mut x, drag, &mut r, &mut r2);
            self.residuals(&x, &mut r);
            if r.iter().map(|v| v.abs()).fold(0.0, f64::max) < 1e-10 {
                break;
            }
        }
        for (i, p) in self.pts.iter_mut().enumerate() {
            p.z = x[2 * i];
            p.r = if self.frei { x[2 * i + 1] } else { x[2 * i + 1].max(0.0) };
        }
        self.residuals(&x, &mut r);
        r.iter().map(|v| v.abs()).fold(0.0, f64::max)
    }

    fn solve_inner(&self, x: &mut Vec<f64>, drag: Option<(usize, P)>, r: &mut Vec<f64>, r2: &mut Vec<f64>) {
        let n = x.len();
        let x0 = x.clone();
        let reg = 1e-3;
        let wd = 0.2;
        let full = |s: &Sketch, x: &[f64], out: &mut Vec<f64>| {
            s.residuals(x, out);
            for i in 0..x.len() {
                out.push(reg * (x[i] - x0[i]));
            }
            if let Some((p, m)) = drag {
                out.push(wd * (x[2 * p] - m.x));
                out.push(wd * (x[2 * p + 1] - m.y));
            }
        };
        for _iter in 0..40 {
            full(self, x, r);
            let m = r.len();
            // numerische Jacobi-Matrix
            let mut j = vec![0.0; m * n];
            let h = 1e-7;
            for k in 0..n {
                let old = x[k];
                x[k] = old + h;
                full(self, x, r2);
                x[k] = old;
                for i in 0..m {
                    j[i * n + k] = (r2[i] - r[i]) / h;
                }
            }
            // (JᵀJ + μI) Δ = −Jᵀr
            let mu = 1e-9;
            let mut a = vec![0.0; n * n];
            let mut g = vec![0.0; n];
            for i in 0..m {
                let row = &j[i * n..(i + 1) * n];
                for p in 0..n {
                    if row[p] == 0.0 {
                        continue;
                    }
                    g[p] -= row[p] * r[i];
                    for q in 0..n {
                        a[p * n + q] += row[p] * row[q];
                    }
                }
            }
            for p in 0..n {
                a[p * n + p] += mu;
            }
            let Some(dx) = gauss(&mut a, &mut g, n) else { break };
            let step: f64 = dx.iter().map(|v| v.abs()).fold(0.0, f64::max);
            for k in 0..n {
                x[k] += dx[k];
            }
            if step < 1e-11 {
                break;
            }
        }
    }

    /// In ein geschlossenes Profil umwandeln (mit Fasen/Rundungen an Ecken)
    /// Ecken (Fase/Rundung) zwischen zwei Linien: gekürzte Linienenden und je Punkt das Eckstück
    /// gekürzte Enden jeder Kante und das Stück an jeder Ecke (Rundung oder Fase)
    pub fn corner_cuts(&self) -> (Vec<(P, P)>, Vec<Option<PSeg>>) {
        // Endpunkte jeder Linie (werden durch Ecken gekürzt)
        let mut ends: Vec<(P, P)> = self.edges.iter().map(|e| (self.pts[e.a].p(), self.pts[e.b].p())).collect();
        let mut extra: Vec<Option<PSeg>> = vec![None; self.pts.len()];
        let mut an: Vec<Vec<usize>> = vec![Vec::new(); self.pts.len()];
        for (i, e) in self.edges.iter().enumerate() {
            an[e.a].push(i);
            if e.b != e.a {
                an[e.b].push(i);
            }
        }
        for (pi, pt) in self.pts.iter().enumerate() {
            if pt.corner == Corner::None {
                continue;
            }
            let inc = &an[pi];
            if inc.len() != 2 || inc.iter().any(|&e| self.edges[e].radius != 0.0) {
                continue;
            }
            let p = pt.p();
            let other = |e: usize| if self.edges[e].a == pi { self.pts[self.edges[e].b].p() } else { self.pts[self.edges[e].a].p() };
            let (o1, o2) = (other(inc[0]), other(inc[1]));
            let u1 = o1.sub(p).norm();
            let u2 = o2.sub(p).norm();
            let cosang = u1.dot(u2).clamp(-1.0, 1.0);
            let ang = cosang.acos();
            if ang < 1e-3 || (std::f64::consts::PI - ang) < 1e-3 {
                continue;
            }
            let l1 = o1.dist(p);
            let l2 = o2.dist(p);
            let (p1, p2, seg) = match pt.corner {
                Corner::Fase(f) => {
                    let f1 = f.min(l1 * 0.49);
                    let f2 = f.min(l2 * 0.49);
                    let p1 = p.add(u1.mul(f1));
                    let p2 = p.add(u2.mul(f2));
                    (p1, p2, PSeg::line(p1, p2))
                }
                Corner::Radius(rad) => {
                    let t = (rad / (ang / 2.0).tan()).min(l1 * 0.49).min(l2 * 0.49);
                    let r_eff = t * (ang / 2.0).tan();
                    let p1 = p.add(u1.mul(t));
                    let p2 = p.add(u2.mul(t));
                    let c = p.add(u1.add(u2).norm().mul(r_eff / (ang / 2.0).sin()));
                    (p1, p2, PSeg::arc_minor(p1, p2, c))
                }
                Corner::None => continue,
            };
            for (k, e) in inc.iter().enumerate() {
                let np = if k == 0 { p1 } else { p2 };
                if self.edges[*e].a == pi {
                    ends[*e].0 = np;
                } else {
                    ends[*e].1 = np;
                }
            }
            extra[pi] = Some(seg);
        }
        (ends, extra)
    }

    pub fn to_profile(&self) -> Result<Profile, String> {
        if self.edges.is_empty() {
            return Err("Skizze ist leer".into());
        }
        let (ends, corner_segs) = self.corner_cuts();
        let extra: Vec<PSeg> = corner_segs.into_iter().flatten().collect();
        let mut segs: Vec<PSeg> = Vec::new();
        for (i, e) in self.edges.iter().enumerate() {
            let (a, b) = ends[i];
            if e.radius.abs() > 1e-9 {
                let chord = a.dist(b);
                let rad = e.radius.abs().max(chord / 2.0 + 1e-9);
                let h = (rad * rad - chord * chord / 4.0).max(0.0).sqrt();
                let dir = b.sub(a).norm();
                let side = if e.radius > 0.0 { 1.0 } else { -1.0 };
                let c = a.lerp(b, 0.5).add(dir.left().mul(h * side));
                segs.push(PSeg::arc_minor(a, b, c));
            } else {
                segs.push(PSeg::line(a, b));
            }
        }
        segs.extend(extra);
        let p = Profile::from_segments(segs);
        if !p.is_closed() {
            return Err("Kontur ist nicht geschlossen – Linien müssen eine geschlossene Form mit der Achse bilden (Enden auf die Achse ziehen)".into());
        }
        let _ = SegKind::Line;
        Ok(p)
    }

    /// Geschlossener Umriss (z. B. Formdrehmeißel) als Polygon, beginnend bei Punkt 0.
    /// Bögen werden fein unterteilt. Fehler, wenn die Linien keinen geschlossenen Zug bilden.
    pub fn closed_polygon(&self) -> Result<Vec<P>, String> {
        if self.edges.len() < 3 {
            return Err("Mindestens drei Linien zeichnen".into());
        }
        for i in 0..self.pts.len() {
            let d = self.degree(i);
            if d != 0 && d != 2 {
                return Err("Der Umriss muss ein geschlossener Linienzug sein (jeder Punkt genau zwei Linien)".into());
            }
        }
        let start = self.edges[0].a;
        let mut used = vec![false; self.edges.len()];
        let mut cur = start;
        let mut out: Vec<P> = Vec::new();
        loop {
            let Some((ei, rev)) = self.edges.iter().enumerate().find_map(|(i, e)| {
                if used[i] {
                    None
                } else if e.a == cur {
                    Some((i, false))
                } else if e.b == cur {
                    Some((i, true))
                } else {
                    None
                }
            }) else {
                break;
            };
            used[ei] = true;
            let e = self.edges[ei];
            let (a, b) = (self.pts[e.a].p(), self.pts[e.b].p());
            let seg = if e.radius.abs() > 1e-9 {
                let chord = a.dist(b);
                let rad = e.radius.abs().max(chord / 2.0 + 1e-9);
                let h = (rad * rad - chord * chord / 4.0).max(0.0).sqrt();
                let dir = b.sub(a).norm();
                let side = if e.radius > 0.0 { 1.0 } else { -1.0 };
                let c = a.lerp(b, 0.5).add(dir.left().mul(h * side));
                PSeg::arc_minor(a, b, c)
            } else {
                PSeg::line(a, b)
            };
            let mut pts = seg.points(0.02);
            if rev {
                pts.reverse();
            }
            for q in pts {
                if out.last().map_or(true, |l: &P| l.dist(q) > 1e-6) {
                    out.push(q);
                }
            }
            cur = if rev { e.a } else { e.b };
            if cur == start {
                break;
            }
        }
        if cur != start || used.iter().any(|u| !u) {
            return Err("Umriss ist nicht geschlossen – den letzten Punkt auf den ersten setzen".into());
        }
        if out.len() > 1 && out[0].dist(*out.last().unwrap()) < 1e-6 {
            out.pop();
        }
        Ok(out)
    }

    /// Punkte einer Kante (Linie oder Bogen), in Richtung a→b
    pub fn edge_points(&self, ei: usize, tol: f64) -> Vec<P> {
        let e = self.edges[ei];
        let (a, b) = (self.pts[e.a].p(), self.pts[e.b].p());
        if e.radius.abs() > 1e-9 {
            let chord = a.dist(b);
            let rad = e.radius.abs().max(chord / 2.0 + 1e-9);
            let h = (rad * rad - chord * chord / 4.0).max(0.0).sqrt();
            let dir = b.sub(a).norm();
            let side = if e.radius > 0.0 { 1.0 } else { -1.0 };
            let c = a.lerp(b, 0.5).add(dir.left().mul(h * side));
            PSeg::arc_minor(a, b, c).points(tol)
        } else {
            vec![a, b]
        }
    }

    /// Fräs-Skizze: alle Konturen (Punktfolge, geschlossen?, Kreis (Mitte, Radius)?)
    pub fn mill_loops(&self, tol: f64) -> Vec<(Vec<P>, bool, Option<(P, f64)>)> {
        let mut out = Vec::new();
        let mut used = vec![false; self.edges.len()];
        // Fase/Rundung an Ecken zwischen zwei Linien
        let (ends, corners) = self.corner_cuts();
        let push = |pts: &mut Vec<P>, q: Vec<P>| {
            for x in q {
                if pts.last().map_or(true, |l: &P| l.dist(x) > 1e-7) {
                    pts.push(x);
                }
            }
        };
        let corner_pts = |pi: usize, from: Option<P>| -> Vec<P> {
            let Some(seg) = corners.get(pi).and_then(|c| c.as_ref()) else { return Vec::new() };
            let mut q = seg.points(tol);
            if let (Some(f), Some(a), Some(b)) = (from, q.first(), q.last()) {
                if f.dist(*b) < f.dist(*a) {
                    q.reverse();
                }
            }
            q
        };
        let mut an: Vec<Vec<usize>> = vec![Vec::new(); self.pts.len()];
        for (i, e) in self.edges.iter().enumerate() {
            an[e.a].push(i);
            an[e.b].push(i);
        }
        loop {
            // Start bevorzugt an einem offenen Ende, sonst an einer beliebigen freien Kante
            let free: Vec<usize> = (0..self.edges.len()).filter(|&i| !used[i]).collect();
            if free.is_empty() {
                break;
            }
            let deg = |p: usize| an[p].iter().filter(|i| !used[**i]).count();
            let start = free.iter().flat_map(|&i| [self.edges[i].a, self.edges[i].b]).find(|&p| deg(p) == 1).unwrap_or(self.edges[free[0]].a);
            let mut cur = start;
            let mut pts: Vec<P> = Vec::new();
            loop {
                let Some((ei, rev)) = an[cur].iter().map(|&i| (i, &self.edges[i])).find_map(|(i, e)| {
                    if used[i] {
                        None
                    } else if e.a == cur {
                        Some((i, false))
                    } else if e.b == cur {
                        Some((i, true))
                    } else {
                        None
                    }
                }) else {
                    break;
                };
                used[ei] = true;
                let e = self.edges[ei];
                let mut q = if e.radius.abs() > 1e-9 { self.edge_points(ei, tol) } else { vec![ends[ei].0, ends[ei].1] };
                if rev {
                    q.reverse();
                }
                push(&mut pts, q);
                cur = if rev { e.a } else { e.b };
                // Eckstück am erreichten Punkt (auch am Startpunkt, wenn sich der Zug schließt)
                let cp = corner_pts(cur, pts.last().copied());
                push(&mut pts, cp);
                if cur == start {
                    break;
                }
            }
            let closed = cur == start && pts.len() > 3;
            if closed {
                // Startpunkt doppelt (Eckstück endet am Anfang der ersten Kante)
                while pts.len() > 1 && pts[0].dist(*pts.last().unwrap()) < 1e-7 {
                    pts.pop();
                }
            }
            if pts.len() >= 2 {
                out.push((pts, closed, None));
            }
        }
        for c in &self.cons {
            if let Con::Circle(p, d) = *c {
                if let Some(pt) = self.pts.get(p) {
                    let r = d / 2.0;
                    let n = ((2.0 * std::f64::consts::PI * r / tol.max(0.01)).sqrt() * 4.0).clamp(24.0, 720.0) as usize;
                    let pts = (0..n).map(|k| {
                        let a = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
                        P::new(pt.z + r * a.cos(), pt.r + r * a.sin())
                    }).collect();
                    out.push((pts, true, Some((pt.p(), r))));
                }
            }
        }
        out
    }

    /// Bedingungen, die zu einem Punkt gehören (für Anzeige)
    pub fn point_dims(&self, p: usize) -> Vec<usize> {
        (0..self.cons.len()).filter(|&i| self.cons[i].uses_point(p) && self.cons[i].is_dim()).collect()
    }
}

fn angle_res(dz: f64, dr: f64, deg: f64) -> f64 {
    // Winkel der Linie zur Achse (0..180), unabhängig von der Zeichenrichtung
    let (s, c) = deg.to_radians().sin_cos();
    // zwei mögliche Richtungen (±): kleineres Residuum
    let r1 = c * dr - s * dz;
    let r2 = c * dr + s * dz;
    if r1.abs() < r2.abs() {
        r1
    } else {
        r2
    }
}

/// Gauß-Elimination mit Pivotsuche
fn gauss(a: &mut [f64], b: &mut [f64], n: usize) -> Option<Vec<f64>> {
    for col in 0..n {
        let mut piv = col;
        for row in col + 1..n {
            if a[row * n + col].abs() > a[piv * n + col].abs() {
                piv = row;
            }
        }
        if a[piv * n + col].abs() < 1e-14 {
            continue;
        }
        if piv != col {
            for k in 0..n {
                a.swap(col * n + k, piv * n + k);
            }
            b.swap(col, piv);
        }
        let d = a[col * n + col];
        for row in col + 1..n {
            let f = a[row * n + col] / d;
            if f == 0.0 {
                continue;
            }
            for k in col..n {
                a[row * n + k] -= f * a[col * n + k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let d = a[i * n + i];
        if d.abs() < 1e-14 {
            x[i] = 0.0;
            continue;
        }
        let mut s = b[i];
        for k in i + 1..n {
            s -= a[i * n + k] * x[k];
        }
        x[i] = s / d;
    }
    Some(x)
}

/// Mittelpunkt eines Bogens von a nach b mit Radius (Vorzeichen = Seite, wie in SkEdge)
pub fn arc_center(a: P, b: P, radius: f64) -> P {
    let chord = a.dist(b).max(1e-12);
    let rad = radius.abs().max(chord / 2.0 + 1e-9);
    let h = (rad * rad - chord * chord / 4.0).max(0.0).sqrt();
    let dir = b.sub(a).mul(1.0 / chord);
    let side = if radius > 0.0 { 1.0 } else { -1.0 };
    a.lerp(b, 0.5).add(dir.left().mul(h * side))
}


/// Vorzeichenbehafteter Abstand der Linie 2 (Mitte) zur verlängerten Linie 1
pub fn line_dist(a1: P, b1: P, q: P) -> f64 {
    let d = b1.sub(a1);
    let l = d.len().max(1e-9);
    (d.x * (q.y - a1.y) - d.y * (q.x - a1.x)) / l
}
