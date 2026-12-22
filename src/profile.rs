//! Halbprofil eines Drehteils in (z, r): Segmente (Linie/Bogen), geschlossene Schleifen,
//! Gewindefreistich einfügen, DXF-Export.

use crate::geom::*;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum SegKind {
    Line,
    /// Bogen mit Mittelpunkt; ccw in (z, r)
    Arc { c: P, ccw: bool },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PSeg {
    pub a: P,
    pub b: P,
    pub kind: SegKind,
    /// Segment liegt auf der Drehachse (nur zum Schließen)
    #[serde(default)]
    pub axis: bool,
}

impl PSeg {
    pub fn line(a: P, b: P) -> PSeg {
        PSeg { a, b, kind: SegKind::Line, axis: false }
    }
    /// kürzerer Bogen zwischen a und b um c
    pub fn arc_minor(a: P, b: P, c: P) -> PSeg {
        let cr = a.sub(c).cross(b.sub(c));
        PSeg { a, b, kind: SegKind::Arc { c, ccw: cr > 0.0 }, axis: false }
    }
    pub fn reversed(&self) -> PSeg {
        let kind = match self.kind {
            SegKind::Line => SegKind::Line,
            SegKind::Arc { c, ccw } => SegKind::Arc { c, ccw: !ccw },
        };
        PSeg { a: self.b, b: self.a, kind, axis: self.axis }
    }
    pub fn points(&self, tol: f64) -> Vec<P> {
        match self.kind {
            SegKind::Line => vec![self.a, self.b],
            SegKind::Arc { c, ccw } => {
                let r = self.a.dist(c);
                let mut v = arc_points(c, r, self.a.sub(c).angle(), self.b.sub(c).angle(), ccw, tol);
                if let Some(l) = v.last_mut() {
                    *l = self.b;
                }
                if let Some(f) = v.first_mut() {
                    *f = self.a;
                }
                v
            }
        }
    }
    pub fn dist(&self, p: P) -> f64 {
        let pts = self.points(0.01);
        pts.windows(2).map(|w| dist_point_seg(p, w[0], w[1])).fold(f64::INFINITY, f64::min)
    }
    pub fn map(&self, f: &dyn Fn(P) -> P, mirror: bool) -> PSeg {
        let kind = match self.kind {
            SegKind::Line => SegKind::Line,
            SegKind::Arc { c, ccw } => SegKind::Arc { c: f(c), ccw: if mirror { !ccw } else { ccw } },
        };
        PSeg { a: f(self.a), b: f(self.b), kind, axis: self.axis }
    }
    pub fn is_horizontal(&self) -> bool {
        matches!(self.kind, SegKind::Line) && (self.a.y - self.b.y).abs() < 1e-6 && (self.a.x - self.b.x).abs() > 1e-6
    }
    fn same(&self, o: &PSeg) -> bool {
        let e = 1e-4;
        let fwd = self.a.dist(o.a) < e && self.b.dist(o.b) < e;
        let rev = self.a.dist(o.b) < e && self.b.dist(o.a) < e;
        if !(fwd || rev) {
            return false;
        }
        match (self.kind, o.kind) {
            (SegKind::Line, SegKind::Line) => true,
            (SegKind::Arc { c: c1, .. }, SegKind::Arc { c: c2, .. }) => c1.dist(c2) < e,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Profile {
    pub segs: Vec<PSeg>,
    /// geschlossene Schleifen als Polygone (Inneres links)
    #[serde(skip)]
    pub loops: Vec<Vec<P>>,
}

impl Profile {
    /// Segmente (beliebige Richtung/Reihenfolge) zu geschlossenen Schleifen verbinden;
    /// offene Enden auf der Achse werden über die Achse geschlossen.
    pub fn from_segments(input: Vec<PSeg>) -> Profile {
        let mut segs: Vec<PSeg> = Vec::new();
        for s in input {
            if s.a.dist(s.b) < 1e-6 {
                continue;
            }
            if !segs.iter().any(|o| o.same(&s)) {
                segs.push(s);
            }
        }
        // überlappende kollineare Linien zusammenfassen (aufgeteilte Flächen)
        segs = merge_collinear(segs);
        // Achs-Segmente ergänzen
        let tol = 1e-3;
        let mut ends: Vec<P> = Vec::new();
        for s in segs.iter() {
            for p in [s.a, s.b] {
                let deg = segs.iter().filter(|o| o.a.dist(p) < tol || o.b.dist(p) < tol).count();
                if deg == 1 && p.y.abs() < 1e-3 && !ends.iter().any(|q| q.dist(p) < tol) {
                    ends.push(P::new(p.x, 0.0));
                }
            }
        }
        ends.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
        for pair in ends.chunks(2) {
            if pair.len() == 2 {
                let mut s = PSeg::line(pair[0], pair[1]);
                s.axis = true;
                segs.push(s);
            }
        }
        let mut p = Profile { segs, loops: Vec::new() };
        p.rebuild();
        p
    }

    /// Schleifen aus den Segmenten neu aufbauen
    pub fn rebuild(&mut self) {
        let tol = 1e-3;
        let n = self.segs.len();
        let mut used = vec![false; n];
        let mut loops = Vec::new();
        for i in 0..n {
            if used[i] {
                continue;
            }
            used[i] = true;
            let start = self.segs[i].a;
            let mut pts = self.segs[i].points(0.002);
            let mut cur = self.segs[i].b;
            let mut closed = false;
            for _ in 0..n {
                if cur.dist(start) < tol {
                    closed = true;
                    break;
                }
                let mut found = None;
                for j in 0..n {
                    if used[j] {
                        continue;
                    }
                    if self.segs[j].a.dist(cur) < tol {
                        found = Some((j, false));
                        break;
                    }
                    if self.segs[j].b.dist(cur) < tol {
                        found = Some((j, true));
                        break;
                    }
                }
                let Some((j, rev)) = found else { break };
                used[j] = true;
                let s = if rev { self.segs[j].reversed() } else { self.segs[j] };
                let p = s.points(0.002);
                pts.extend_from_slice(&p[1..]);
                cur = s.b;
            }
            if closed {
                pts.pop();
                let mut l = simplify(&pts, true, 1e-7);
                if area(&l) < 0.0 {
                    l.reverse();
                }
                if l.len() >= 3 {
                    loops.push(l);
                }
            }
        }
        self.loops = loops;
    }

    pub fn bbox(&self) -> BBox {
        let mut b = BBox::empty();
        for s in &self.segs {
            for p in s.points(0.05) {
                b.add(p);
            }
        }
        b
    }

    pub fn is_closed(&self) -> bool {
        !self.loops.is_empty()
    }

    /// Kegel auf einer zylindrischen Fläche: von (z_small, r − dr) bis (z_large, r).
    /// dr < 0 öffnet nach außen (Innenkegel).
    pub fn insert_taper(&mut self, r: f64, z_small: f64, z_large: f64, dr: f64) -> Result<(), String> {
        let (z1, z2) = (z_small.min(z_large), z_small.max(z_large));
        let idx = self
            .segs
            .iter()
            .position(|s| s.is_horizontal() && (s.a.y - r).abs() < 1e-3 && s.a.x.min(s.b.x) <= z1 + 1e-3 && s.a.x.max(s.b.x) >= z2 - 1e-3)
            .ok_or("Kegel: passende zylindrische Fläche nicht gefunden")?;
        let s = self.segs.remove(idx);
        let (lo, hi) = (s.a.x.min(s.b.x), s.a.x.max(s.b.x));
        let small = P::new(z_small, r - dr);
        if z1 - lo > 1e-6 {
            self.segs.push(PSeg::line(P::new(lo, r), P::new(z1, r)));
        }
        if hi - z2 > 1e-6 {
            self.segs.push(PSeg::line(P::new(z2, r), P::new(hi, r)));
        }
        self.segs.push(PSeg::line(small, P::new(z_large, r)));
        // am kleinen Ende: anschließende Wand verlängern/kürzen oder Stufe einfügen
        let at_end = (z_small - lo).abs() < 1e-3 || (z_small - hi).abs() < 1e-3;
        let mut moved = false;
        if at_end {
            for q in self.segs.iter_mut() {
                if matches!(q.kind, SegKind::Line) && (q.a.x - q.b.x).abs() < 1e-6 && (q.a.x - z_small).abs() < 1e-3 {
                    if q.a.dist(P::new(z_small, r)) < 1e-3 {
                        q.a = small;
                        moved = true;
                        break;
                    }
                    if q.b.dist(P::new(z_small, r)) < 1e-3 {
                        q.b = small;
                        moved = true;
                        break;
                    }
                }
            }
        }
        if !moved && dr.abs() > 1e-9 {
            self.segs.push(PSeg::line(P::new(z_small, r), small));
        }
        self.segs = merge_collinear(std::mem::take(&mut self.segs));
        self.rebuild();
        Ok(())
    }

    /// Kanten brechen: an allen scharfen, nach außen zeigenden Ecken zwischen zwei Geraden
    /// eine Fase mit Schenkellänge `c` (höchstens 40 % der kürzeren Kante). Ecken auf der Achse bleiben.
    pub fn break_edges(&mut self, c: f64) {
        if c <= 1e-6 || self.loops.is_empty() {
            return;
        }
        let key = |q: P| ((q.x * 1e4).round() as i64, (q.y * 1e4).round() as i64);
        let mut at: std::collections::HashMap<(i64, i64), Vec<(usize, bool)>> = std::collections::HashMap::new();
        for (i, sg) in self.segs.iter().enumerate() {
            at.entry(key(sg.a)).or_default().push((i, true));
            at.entry(key(sg.b)).or_default().push((i, false));
        }
        // (Segment, Ende a?, neuer Punkt) und neue Fasen
        let mut moves: Vec<(usize, bool, P)> = Vec::new();
        let mut add: Vec<PSeg> = Vec::new();
        for list in at.values() {
            if list.len() != 2 {
                continue;
            }
            let (i1, a1) = list[0];
            let (i2, a2) = list[1];
            let (s1, s2) = (&self.segs[i1], &self.segs[i2]);
            if !matches!(s1.kind, SegKind::Line) || !matches!(s2.kind, SegKind::Line) {
                continue;
            }
            let v = if a1 { s1.a } else { s1.b };
            if v.y < 1e-6 {
                continue;
            }
            let o1 = if a1 { s1.b } else { s1.a };
            let o2 = if a2 { s2.b } else { s2.a };
            let (l1, l2) = (v.dist(o1), v.dist(o2));
            if l1 < 1e-6 || l2 < 1e-6 {
                continue;
            }
            let d1 = o1.sub(v).mul(1.0 / l1);
            let d2 = o2.sub(v).mul(1.0 / l2);
            let cosang = (d1.x * d2.x + d1.y * d2.y).clamp(-1.0, 1.0);
            let ang = cosang.acos().to_degrees();
            if !(20.0..=170.0).contains(&ang) {
                continue;
            }
            // nur Außenecken: Material liegt im spitzen/rechten Winkel
            let bis = d1.add(d2);
            let bl = bis.len();
            if bl < 1e-9 {
                continue;
            }
            let probe = v.add(bis.mul((c * 0.3).min(0.05) / bl));
            if !self.inside(probe) {
                continue;
            }
            let cc = c.min(0.4 * l1).min(0.4 * l2);
            let p1 = v.add(d1.mul(cc));
            let p2 = v.add(d2.mul(cc));
            moves.push((i1, a1, p1));
            moves.push((i2, a2, p2));
            add.push(PSeg::line(p1, p2));
        }
        if add.is_empty() {
            return;
        }
        for (i, is_a, q) in moves {
            if is_a {
                self.segs[i].a = q;
            } else {
                self.segs[i].b = q;
            }
        }
        self.segs.extend(add);
        self.rebuild();
    }

    /// Material in diesem Punkt?
    pub fn inside(&self, p: P) -> bool {
        let mut c = false;
        for l in &self.loops {
            if point_in_poly(p, l) {
                c = !c;
            }
        }
        c
    }

    /// z-Transformation: z' = sign * (z - z0)
    pub fn transformed(&self, z0: f64, sign: f64) -> Profile {
        let f = move |p: P| P::new(sign * (p.x - z0), p.y);
        let segs = self.segs.iter().map(|s| s.map(&f, sign < 0.0)).collect();
        let mut p = Profile { segs, loops: Vec::new() };
        p.rebuild();
        p
    }

    /// Freistich (Nut) in eine waagrechte Fläche bei Radius `r` zwischen z1..z2 einfügen.
    /// `depth_r` = Radius des Nutgrunds, `rr` = Rundung am Grund.
    /// Nut (Freistich) in eine zylindrische Fläche einfügen.
    /// `slope`: (z der Wand, Winkel zur Achse in Grad) – diese Wand wird schräg (z. B. DIN 76: 30° zur Gewindeseite).
    pub fn insert_groove(&mut self, r: f64, z1: f64, z2: f64, depth_r: f64, rr: f64, slope: Option<(f64, f64)>) -> Result<(), String> {
        let (z1, z2) = (z1.min(z2), z1.max(z2));
        let idx = self
            .segs
            .iter()
            .position(|s| s.is_horizontal() && (s.a.y - r).abs() < 1e-3 && s.a.x.min(s.b.x) <= z1 + 1e-6 && s.a.x.max(s.b.x) >= z2 - 1e-6)
            .ok_or("Freistich: passende zylindrische Fläche nicht gefunden")?;
        let w = z2 - z1;
        let depth = (r - depth_r).abs();
        if depth < 1e-6 || w < 1e-6 {
            return Err("Freistich: Tiefe oder Breite ist 0".into());
        }
        let s = self.segs.remove(idx);
        let (lo, hi) = (s.a.x.min(s.b.x), s.a.x.max(s.b.x));
        let down = depth_r < r; // Außen: Nut nach innen
        let sg = if down { 1.0 } else { -1.0 };
        // schräge Seite: 0 = z1, 1 = z2
        let mut slope_len = [0.0f64; 2];
        if let Some((zs, ang)) = slope {
            if ang > 0.5 && ang < 89.5 {
                let k = if (zs - z1).abs() <= (zs - z2).abs() { 0 } else { 1 };
                slope_len[k] = (depth / ang.to_radians().tan()).min(w * 0.95);
            }
        }
        let rr0 = rr.min(w / 2.0 - 1e-4).min(depth - 1e-4).max(0.0);
        if z1 - lo > 1e-6 {
            self.segs.push(PSeg::line(P::new(lo, r), P::new(z1, r)));
        }
        if hi - z2 > 1e-6 {
            self.segs.push(PSeg::line(P::new(z2, r), P::new(hi, r)));
        }
        // Wände: grenzt eine Kante an, die ebenfalls in Nutrichtung abfällt, wird sie gekürzt
        let mut rrs = [rr0, rr0];
        let mut bottom = [z1, z2];
        for (k, z) in [z1, z2].into_iter().enumerate() {
            let inward = if k == 0 { 1.0 } else { -1.0 };
            if slope_len[k] > 1e-9 {
                rrs[k] = 0.0;
                bottom[k] = z + inward * slope_len[k];
                self.segs.push(PSeg::line(P::new(z, r), P::new(bottom[k], depth_r)));
                continue;
            }
            let nb = self.segs.iter().position(|q| {
                matches!(q.kind, SegKind::Line)
                    && (q.a.x - z).abs() < 1e-6
                    && (q.b.x - z).abs() < 1e-6
                    && ((q.a.y - r).abs() < 1e-6 || (q.b.y - r).abs() < 1e-6)
                    && {
                        let other = if (q.a.y - r).abs() < 1e-6 { q.b.y } else { q.a.y };
                        (other - r) * sg < 0.0
                    }
            });
            if let Some(i) = nb {
                let q = self.segs.remove(i);
                let rn = if (q.a.y - r).abs() < 1e-6 { q.b.y } else { q.a.y };
                rrs[k] = 0.0;
                if (rn - depth_r).abs() > 1e-6 {
                    self.segs.push(PSeg::line(P::new(z, rn), P::new(z, depth_r)));
                }
            } else {
                self.segs.push(PSeg::line(P::new(z, r), P::new(z, depth_r + sg * rrs[k])));
            }
            bottom[k] = z + inward * rrs[k];
        }
        let (ra, rb) = (rrs[0], rrs[1]);
        if ra > 1e-6 {
            self.segs.push(PSeg::arc_minor(P::new(z1, depth_r + sg * ra), P::new(z1 + ra, depth_r), P::new(z1 + ra, depth_r + sg * ra)));
        }
        if rb > 1e-6 {
            self.segs.push(PSeg::arc_minor(P::new(z2 - rb, depth_r), P::new(z2, depth_r + sg * rb), P::new(z2 - rb, depth_r + sg * rb)));
        }
        if bottom[1] - bottom[0] > 1e-6 {
            self.segs.push(PSeg::line(P::new(bottom[0], depth_r), P::new(bottom[1], depth_r)));
        }
        self.segs = merge_collinear(std::mem::take(&mut self.segs));
        self.rebuild();
        Ok(())
    }

    /// DXF (R12) mit Halbprofil und Drehachse: X = Z-Achse der Drehmaschine, Y = Radius
    pub fn to_dxf(&self) -> String {
        let mut s = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n0\nLAYER\n2\nPROFIL\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nLAYER\n2\nACHSE\n70\n0\n62\n1\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
        for sg in self.segs.iter().filter(|x| !x.axis) {
            match sg.kind {
                SegKind::Line => {
                    s += &format!("0\nLINE\n8\nPROFIL\n10\n{:.6}\n20\n{:.6}\n11\n{:.6}\n21\n{:.6}\n", sg.a.x, sg.a.y, sg.b.x, sg.b.y);
                }
                SegKind::Arc { c, ccw } => {
                    let r = sg.a.dist(c);
                    let (p0, p1) = if ccw { (sg.a, sg.b) } else { (sg.b, sg.a) };
                    let a0 = p0.sub(c).angle().to_degrees();
                    let a1 = p1.sub(c).angle().to_degrees();
                    s += &format!("0\nARC\n8\nPROFIL\n10\n{:.6}\n20\n{:.6}\n40\n{:.6}\n50\n{:.6}\n51\n{:.6}\n", c.x, c.y, r, a0, a1);
                }
            }
        }
        let b = self.bbox();
        s += &format!("0\nLINE\n8\nACHSE\n10\n{:.6}\n20\n0\n11\n{:.6}\n21\n0\n", b.min.x - 5.0, b.max.x + 5.0);
        s += "0\nENDSEC\n0\nEOF\n";
        s
    }
}

/// Kollineare, sich berührende/überlappende waagrechte oder senkrechte Linien zusammenfassen
fn merge_collinear(segs: Vec<PSeg>) -> Vec<PSeg> {
    let mut out: Vec<PSeg> = Vec::new();
    let mut lines: Vec<PSeg> = Vec::new();
    for s in segs {
        if matches!(s.kind, SegKind::Line) && !s.axis {
            lines.push(s);
        } else {
            out.push(s);
        }
    }
    // nur echte Überlappungen (Doppel durch geteilte Flächen) zusammenführen,
    // aneinanderstoßende Linien bleiben getrennt (Kanten im Profil)
    let mut merged = vec![false; lines.len()];
    for i in 0..lines.len() {
        if merged[i] {
            continue;
        }
        let mut a = lines[i];
        for j in i + 1..lines.len() {
            if merged[j] {
                continue;
            }
            let b = lines[j];
            let da = a.b.sub(a.a);
            let db = b.b.sub(b.a);
            if da.cross(db).abs() > 1e-9 * da.len() * db.len() {
                continue;
            }
            if da.norm().cross(b.a.sub(a.a)).abs() > 1e-5 {
                continue;
            }
            // Projektion auf a
            let dir = da.norm();
            let t = |p: P| p.sub(a.a).dot(dir);
            let (a0, a1) = (0.0f64, da.len());
            let (b0, b1) = (t(b.a).min(t(b.b)), t(b.a).max(t(b.b)));
            let overlap = a1.min(b1) - a0.max(b0);
            if overlap > 1e-5 {
                let lo = a0.min(b0);
                let hi = a1.max(b1);
                let base = a.a;
                a = PSeg::line(base.add(dir.mul(lo)), base.add(dir.mul(hi)));
                merged[j] = true;
            }
        }
        out.push(a);
    }
    out
}

/// Fase/Rundung an den Ecken eines Polygonzugs erzeugen.
/// `pts` offener Zug, `corners[i]` gilt für Punkt i (Endpunkte werden ignoriert).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Corner {
    None,
    Radius(f64),
    Fase(f64),
}

pub fn corner_chain(pts: &[P], corners: &[Corner]) -> Vec<PSeg> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    // Für jede Ecke: (Ende vorheriges Segment, Start nächstes, optional Bogen/Fase)
    let mut start = pts[0];
    let mut out = Vec::new();
    for i in 1..n {
        let p = pts[i];
        if i == n - 1 {
            out.push(PSeg::line(start, p));
            break;
        }
        let next = pts[i + 1];
        let d_in = p.sub(pts[i - 1]);
        let d_out = next.sub(p);
        let c = corners.get(i).copied().unwrap_or(Corner::None);
        let ang = (-(d_in.norm().dot(d_out.norm()))).clamp(-1.0, 1.0).acos(); // Innenwinkel
        let turn = d_in.cross(d_out);
        match c {
            Corner::Radius(r) if r > 1e-6 && turn.abs() > 1e-9 => {
                let t = r / (ang / 2.0).tan();
                let t = t.min(d_in.len() * 0.999).min(d_out.len() * 0.999);
                let r_eff = t * (ang / 2.0).tan();
                let p1 = p.sub(d_in.norm().mul(t));
                let p2 = p.add(d_out.norm().mul(t));
                let side = if turn > 0.0 { d_in.norm().left() } else { d_in.norm().left().mul(-1.0) };
                let center = p1.add(side.mul(r_eff));
                out.push(PSeg::line(start, p1));
                out.push(PSeg { a: p1, b: p2, kind: SegKind::Arc { c: center, ccw: turn > 0.0 }, axis: false });
                start = p2;
            }
            Corner::Fase(f) if f > 1e-6 => {
                let f1 = f.min(d_in.len() * 0.999);
                let f2 = f.min(d_out.len() * 0.999);
                let p1 = p.sub(d_in.norm().mul(f1));
                let p2 = p.add(d_out.norm().mul(f2));
                out.push(PSeg::line(start, p1));
                out.push(PSeg::line(p1, p2));
                start = p2;
            }
            _ => {
                out.push(PSeg::line(start, p));
                start = p;
            }
        }
    }
    let _ = PI;
    out.into_iter().filter(|s| s.a.dist(s.b) > 1e-7).collect()
}

/// DXF-Halbprofil: X = Drehachse, Y = Radius (Teile unterhalb der Achse werden ignoriert)
pub fn profile_from_dxf(text: &str) -> Result<Profile, String> {
    let raw = crate::dxf::parse_dxf(text, 0.002)?;
    let mut segs = Vec::new();
    for r in raw {
        let n = r.pts.len();
        let m = if r.closed { n } else { n - 1 };
        for i in 0..m {
            let a = r.pts[i];
            let b = r.pts[(i + 1) % n];
            // nur obere Hälfte; Achslinie selbst ignorieren
            if a.y < -1e-6 || b.y < -1e-6 {
                continue;
            }
            if a.y.abs() < 1e-6 && b.y.abs() < 1e-6 {
                continue;
            }
            segs.push(PSeg::line(a, b));
        }
    }
    let p = Profile::from_segments(segs);
    if !p.is_closed() {
        return Err("Profil nicht geschlossen – Halbprofil mit Enden auf der Achse (Y = 0) zeichnen".into());
    }
        Ok(p)
}

