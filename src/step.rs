//! STEP-Import (ISO 10303-21) für Drehteile:
//! Drehachse automatisch finden und das Halbprofil (z, r) aus den Flächen ableiten.

pub mod koerper;

use crate::geom::P;
use crate::profile::{PSeg, Profile};
use std::collections::HashMap;

#[derive(Clone, Debug)]
enum Val {
    Num(f64),
    Str(String),
    Enum(String),
    Ref(u64),
    List(Vec<Val>),
    Null,
    Typed(String, Box<Val>),
}

impl Val {
    fn num(&self) -> Option<f64> {
        match self {
            Val::Num(v) => Some(*v),
            Val::Typed(_, v) => v.num(),
            _ => None,
        }
    }
    fn rf(&self) -> Option<u64> {
        match self {
            Val::Ref(r) => Some(*r),
            _ => None,
        }
    }
    fn list(&self) -> &[Val] {
        match self {
            Val::List(v) => v,
            _ => &[],
        }
    }
    fn is_true(&self) -> bool {
        matches!(self, Val::Enum(e) if e == "T")
    }
}

struct Ent {
    name: String,
    args: Vec<Val>,
    /// Bei komplexen Entities: alle Teil-Namen
    parts: Vec<(String, Vec<Val>)>,
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Lexer<'a> {
    fn skip_ws(&mut self) {
        loop {
            while self.i < self.b.len() && (self.b[self.i] as char).is_whitespace() {
                self.i += 1;
            }
            if self.i + 1 < self.b.len() && self.b[self.i] == b'/' && self.b[self.i + 1] == b'*' {
                self.i += 2;
                while self.i + 1 < self.b.len() && !(self.b[self.i] == b'*' && self.b[self.i + 1] == b'/') {
                    self.i += 1;
                }
                self.i += 2;
                continue;
            }
            break;
        }
    }
    fn peek(&mut self) -> u8 {
        self.skip_ws();
        if self.i < self.b.len() {
            self.b[self.i]
        } else {
            0
        }
    }
    fn ident(&mut self) -> String {
        self.skip_ws();
        let s = self.i;
        while self.i < self.b.len() && ((self.b[self.i] as char).is_ascii_alphanumeric() || self.b[self.i] == b'_') {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.b[s..self.i]).to_uppercase()
    }
    fn value(&mut self) -> Val {
        let c = self.peek();
        match c {
            b'(' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    let c = self.peek();
                    if c == b')' {
                        self.i += 1;
                        break;
                    }
                    if c == 0 {
                        break;
                    }
                    v.push(self.value());
                    if self.peek() == b',' {
                        self.i += 1;
                    }
                }
                Val::List(v)
            }
            b'\'' => {
                self.i += 1;
                let mut s = Vec::new();
                while self.i < self.b.len() {
                    if self.b[self.i] == b'\'' {
                        if self.i + 1 < self.b.len() && self.b[self.i + 1] == b'\'' {
                            s.push(b'\'');
                            self.i += 2;
                            continue;
                        }
                        self.i += 1;
                        break;
                    }
                    s.push(self.b[self.i]);
                    self.i += 1;
                }
                Val::Str(String::from_utf8_lossy(&s).to_string())
            }
            b'.' => {
                self.i += 1;
                let s = self.i;
                while self.i < self.b.len() && self.b[self.i] != b'.' {
                    self.i += 1;
                }
                let e = String::from_utf8_lossy(&self.b[s..self.i]).to_uppercase();
                self.i += 1;
                Val::Enum(e)
            }
            b'#' => {
                self.i += 1;
                let s = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                Val::Ref(String::from_utf8_lossy(&self.b[s..self.i]).parse().unwrap_or(0))
            }
            b'$' | b'*' => {
                self.i += 1;
                Val::Null
            }
            b'"' => {
                self.i += 1;
                while self.i < self.b.len() && self.b[self.i] != b'"' {
                    self.i += 1;
                }
                self.i += 1;
                Val::Null
            }
            c if c == b'-' || c == b'+' || c.is_ascii_digit() => {
                let s = self.i;
                self.i += 1;
                while self.i < self.b.len() && {
                    let ch = self.b[self.i];
                    ch.is_ascii_digit() || ch == b'.' || ch == b'E' || ch == b'e' || ch == b'-' || ch == b'+'
                } {
                    self.i += 1;
                }
                Val::Num(String::from_utf8_lossy(&self.b[s..self.i]).parse().unwrap_or(0.0))
            }
            c if (c as char).is_ascii_alphabetic() => {
                let name = self.ident();
                if self.peek() == b'(' {
                    let inner = self.value();
                    let first = inner.list().first().cloned().unwrap_or(Val::Null);
                    Val::Typed(name, Box::new(first))
                } else {
                    Val::Enum(name)
                }
            }
            _ => {
                self.i += 1;
                Val::Null
            }
        }
    }
}

fn parse_entities(text: &str) -> HashMap<u64, Ent> {
    let mut map = HashMap::new();
    let data_start = text.find("DATA;").map(|i| i + 5).unwrap_or(0);
    let b = text.as_bytes();
    let mut lx = Lexer { b, i: data_start };
    loop {
        // nächstes '#'
        lx.skip_ws();
        while lx.i < b.len() && b[lx.i] != b'#' {
            if b[lx.i] == b'\'' {
                // String überspringen
                lx.value();
                continue;
            }
            if text[lx.i..].starts_with("ENDSEC") {
                return map;
            }
            lx.i += 1;
        }
        if lx.i >= b.len() {
            break;
        }
        lx.i += 1;
        let s = lx.i;
        while lx.i < b.len() && b[lx.i].is_ascii_digit() {
            lx.i += 1;
        }
        let Ok(id) = text[s..lx.i].parse::<u64>() else { continue };
        if lx.peek() != b'=' {
            continue;
        }
        lx.i += 1;
        if lx.peek() == b'(' {
            // komplexe Entity: (A(..) B(..))
            lx.i += 1;
            let mut parts = Vec::new();
            loop {
                let c = lx.peek();
                if c == b')' {
                    lx.i += 1;
                    break;
                }
                if c == 0 {
                    break;
                }
                let n = lx.ident();
                if n.is_empty() {
                    lx.i += 1;
                    continue;
                }
                let args = match lx.value() {
                    Val::List(v) => v,
                    _ => Vec::new(),
                };
                parts.push((n, args));
            }
            map.insert(id, Ent { name: "COMPLEX".into(), args: Vec::new(), parts });
        } else {
            let name = lx.ident();
            let args = match lx.value() {
                Val::List(v) => v,
                _ => Vec::new(),
            };
            map.insert(id, Ent { name, args, parts: Vec::new() });
        }
        // bis ';'
        while lx.i < b.len() && b[lx.i] != b';' {
            if b[lx.i] == b'\'' {
                lx.value();
                continue;
            }
            lx.i += 1;
        }
    }
    map
}

#[derive(Clone, Copy, Debug)]
struct V3 {
    x: f64,
    y: f64,
    z: f64,
}
impl V3 {
    fn sub(self, o: V3) -> V3 {
        V3 { x: self.x - o.x, y: self.y - o.y, z: self.z - o.z }
    }
    fn add(self, o: V3) -> V3 {
        V3 { x: self.x + o.x, y: self.y + o.y, z: self.z + o.z }
    }
    fn mul(self, s: f64) -> V3 {
        V3 { x: self.x * s, y: self.y * s, z: self.z * s }
    }
    fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    fn cross(self, o: V3) -> V3 {
        V3 { x: self.y * o.z - self.z * o.y, y: self.z * o.x - self.x * o.z, z: self.x * o.y - self.y * o.x }
    }
    fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    fn norm(self) -> V3 {
        let l = self.len();
        if l < 1e-15 {
            self
        } else {
            self.mul(1.0 / l)
        }
    }
}

struct Model<'a> {
    e: &'a HashMap<u64, Ent>,
    scale: f64,
}

#[derive(Clone, Copy, Debug)]
struct Placement {
    o: V3,
    d: V3,
}

#[derive(Clone, Debug)]
enum Surf {
    Plane(Placement),
    Cyl(Placement, f64),
    Cone(Placement, f64, f64),
    Torus(Placement, f64, f64),
    Sphere(Placement, f64),
    /// Rotationsfläche: Achse + Punkte der Erzeugenden
    Rev(Placement, Vec<V3>),
    /// B-Spline-Fläche (z. B. Onshape: rotierte Splines werden so exportiert)
    BSpl(BSurf),
    Other(String),
}

#[derive(Clone, Debug)]
struct BSurf {
    ud: usize,
    vd: usize,
    ctrl: Vec<Vec<V3>>,
    w: Vec<Vec<f64>>,
    ukv: Vec<f64>,
    vkv: Vec<f64>,
}

fn expand_knots(mults: &[usize], knots: &[f64]) -> Vec<f64> {
    let mut kv = Vec::new();
    for (k, m) in knots.iter().zip(mults.iter()) {
        for _ in 0..*m {
            kv.push(*k);
        }
    }
    kv
}

/// Basisfunktionen N_{k-deg..k}(t) (Cox-de Boor), gibt (k, Werte) zurück
/// Grade über 25 kommen in STEP nicht vor (siehe `valid`).
fn basis(deg: usize, kv: &[f64], n_ctrl: usize, t: f64) -> (usize, [f64; 26]) {
    let k = (deg + kv[deg + 1..n_ctrl].partition_point(|x| *x <= t)).min(n_ctrl - 1);
    let mut nb = [0.0; 26];
    nb[0] = 1.0;
    let mut left = [0.0; 26];
    let mut right = [0.0; 26];
    for j in 1..=deg {
        left[j] = t - kv[k + 1 - j];
        right[j] = kv[k + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let den = right[r + 1] + left[j - r];
            let tmp = if den.abs() < 1e-14 { 0.0 } else { nb[r] / den };
            nb[r] = saved + right[r + 1] * tmp;
            saved = left[j - r] * tmp;
        }
        nb[j] = saved;
    }
    (k, nb)
}

impl BSurf {
    fn valid(&self) -> bool {
        let nu = self.ctrl.len();
        let nv = self.ctrl.first().map(|r| r.len()).unwrap_or(0);
        self.ud < 26 && self.vd < 26 && nu > self.ud && nv > self.vd && self.ctrl.iter().all(|r| r.len() == nv) && self.ukv.len() == nu + self.ud + 1 && self.vkv.len() == nv + self.vd + 1
    }
    fn urange(&self) -> (f64, f64) {
        (self.ukv[self.ud], self.ukv[self.ctrl.len()])
    }
    fn vrange(&self) -> (f64, f64) {
        (self.vkv[self.vd], self.vkv[self.ctrl[0].len()])
    }
    fn eval(&self, u: f64, v: f64) -> V3 {
        let nu = self.ctrl.len();
        let nv = self.ctrl[0].len();
        let (u0, u1) = self.urange();
        let (v0, v1) = self.vrange();
        let u = u.clamp(u0, u1 - 1e-12 * (u1 - u0).abs().max(1e-12));
        let v = v.clamp(v0, v1 - 1e-12 * (v1 - v0).abs().max(1e-12));
        let (ku, bu) = basis(self.ud, &self.ukv, nu, u);
        let (kv, bv) = basis(self.vd, &self.vkv, nv, v);
        let mut acc = V3 { x: 0.0, y: 0.0, z: 0.0 };
        let mut wsum = 0.0;
        for (i, nui) in bu.iter().take(self.ud + 1).enumerate() {
            let ii = ku - self.ud + i;
            for (j, nvj) in bv.iter().take(self.vd + 1).enumerate() {
                let jj = kv - self.vd + j;
                let w = self.w.get(ii).and_then(|r| r.get(jj)).copied().unwrap_or(1.0);
                let f = nui * nvj * w;
                acc = acc.add(self.ctrl[ii][jj].mul(f));
                wsum += f;
            }
        }
        if wsum.abs() > 1e-14 {
            acc.mul(1.0 / wsum)
        } else {
            acc
        }
    }
}

#[derive(Clone, Debug)]
enum EdgeGeom {
    Circle(Placement, f64),
    Other,
}

struct EdgeInfo {
    pts: Vec<V3>,
    /// Zwischenpunkte entlang der Kurve (Splines)
    samples: Vec<V3>,
    geom: EdgeGeom,
    /// Punkte von Anfang bis Ende der Kante
    weg: Vec<V3>,
}

struct FaceInfo {
    surf: Surf,
    loops: Vec<Vec<EdgeInfo>>,
}

impl<'a> Model<'a> {
    fn get(&self, id: u64) -> Option<&Ent> {
        self.e.get(&id)
    }
    fn point(&self, id: u64) -> Option<V3> {
        let e = self.get(id)?;
        if e.name != "CARTESIAN_POINT" {
            return None;
        }
        let c = e.args.get(1)?.list();
        let g = |i: usize| c.get(i).and_then(|v| v.num()).unwrap_or(0.0) * self.scale;
        Some(V3 { x: g(0), y: g(1), z: g(2) })
    }
    fn dir(&self, id: u64) -> Option<V3> {
        let e = self.get(id)?;
        let c = e.args.get(1)?.list();
        let g = |i: usize| c.get(i).and_then(|v| v.num()).unwrap_or(0.0);
        Some(V3 { x: g(0), y: g(1), z: g(2) }.norm())
    }
    fn placement(&self, id: u64) -> Option<Placement> {
        let e = self.get(id)?;
        let o = self.point(e.args.get(1)?.rf()?)?;
        let d = e.args.get(2).and_then(|v| v.rf()).and_then(|r| self.dir(r)).unwrap_or(V3 { x: 0.0, y: 0.0, z: 1.0 });
        Some(Placement { o, d })
    }
    fn surface(&self, id: u64) -> Surf {
        let Some(e) = self.get(id) else { return Surf::Other("?".into()) };
        let pl = || e.args.get(1).and_then(|v| v.rf()).and_then(|r| self.placement(r));
        let n = |i: usize| e.args.get(i).and_then(|v| v.num()).unwrap_or(0.0);
        match e.name.as_str() {
            "PLANE" => pl().map(Surf::Plane).unwrap_or(Surf::Other("PLANE".into())),
            "CYLINDRICAL_SURFACE" => pl().map(|p| Surf::Cyl(p, n(2) * self.scale)).unwrap_or(Surf::Other("CYL".into())),
            "CONICAL_SURFACE" => pl().map(|p| Surf::Cone(p, n(2) * self.scale, n(3))).unwrap_or(Surf::Other("CONE".into())),
            "TOROIDAL_SURFACE" => pl().map(|p| Surf::Torus(p, n(2) * self.scale, n(3) * self.scale)).unwrap_or(Surf::Other("TORUS".into())),
            "SPHERICAL_SURFACE" => pl().map(|p| Surf::Sphere(p, n(2) * self.scale)).unwrap_or(Surf::Other("SPHERE".into())),
            "SURFACE_OF_REVOLUTION" => {
                let curve = e.args.get(1).and_then(|v| v.rf());
                let ax = e.args.get(2).and_then(|v| v.rf()).and_then(|r| self.placement(r));
                match (curve, ax) {
                    (Some(c), Some(a)) => {
                        let mut pts = self.curve_samples(c, 64);
                        if pts.is_empty() {
                            pts = self.curve_end_points(c);
                        }
                        Surf::Rev(a, pts)
                    }
                    _ => Surf::Other("SURFACE_OF_REVOLUTION".into()),
                }
            }
            "B_SPLINE_SURFACE_WITH_KNOTS" | "COMPLEX" => self.bsurf(e).map(Surf::BSpl).unwrap_or(Surf::Other(e.name.clone())),
            other => Surf::Other(other.to_string()),
        }
    }
    fn bsurf(&self, e: &Ent) -> Option<BSurf> {
        let pts = |v: &Val| -> Vec<Vec<V3>> { v.list().iter().map(|row| row.list().iter().filter_map(|x| x.rf()).filter_map(|r| self.point(r)).collect()).collect() };
        let nums = |v: &Val| -> Vec<f64> { v.list().iter().filter_map(|x| x.num()).collect() };
        let usz = |v: &Val| -> Vec<usize> { v.list().iter().filter_map(|x| x.num()).map(|x| x as usize).collect() };
        let mut b = BSurf { ud: 3, vd: 3, ctrl: Vec::new(), w: Vec::new(), ukv: Vec::new(), vkv: Vec::new() };
        if e.name == "B_SPLINE_SURFACE_WITH_KNOTS" {
            b.ud = e.args.get(1)?.num()? as usize;
            b.vd = e.args.get(2)?.num()? as usize;
            b.ctrl = pts(e.args.get(3)?);
            b.ukv = expand_knots(&usz(e.args.get(8)?), &nums(e.args.get(10)?));
            b.vkv = expand_knots(&usz(e.args.get(9)?), &nums(e.args.get(11)?));
        } else {
            let mut ok = false;
            for (pn, a) in &e.parts {
                match pn.as_str() {
                    "B_SPLINE_SURFACE" => {
                        b.ud = a.first()?.num()? as usize;
                        b.vd = a.get(1)?.num()? as usize;
                        b.ctrl = pts(a.get(2)?);
                    }
                    "B_SPLINE_SURFACE_WITH_KNOTS" => {
                        b.ukv = expand_knots(&usz(a.first()?), &nums(a.get(2)?));
                        b.vkv = expand_knots(&usz(a.get(1)?), &nums(a.get(3)?));
                        ok = true;
                    }
                    "RATIONAL_B_SPLINE_SURFACE" => {
                        b.w = a.first()?.list().iter().map(|row| nums(row)).collect();
                    }
                    _ => {}
                }
            }
            if !ok {
                return None;
            }
        }
        if b.valid() {
            Some(b)
        } else {
            None
        }
    }
    fn edge(&self, oriented_edge: u64) -> Option<EdgeInfo> {
        let oe = self.get(oriented_edge)?;
        let ec_id = if oe.name == "ORIENTED_EDGE" { oe.args.get(3)?.rf()? } else { oriented_edge };
        let ec = self.get(ec_id)?;
        if ec.name != "EDGE_CURVE" {
            return None;
        }
        let vp = |v: &Val| -> Option<V3> {
            let vx = self.get(v.rf()?)?;
            self.point(vx.args.get(1)?.rf()?)
        };
        let mut pts = Vec::new();
        if let Some(p) = ec.args.get(1).and_then(|v| vp(v)) {
            pts.push(p);
        }
        if let Some(p) = ec.args.get(2).and_then(|v| vp(v)) {
            pts.push(p);
        }
        let mut geom = EdgeGeom::Other;
        let mut samples = Vec::new();
        if let Some(cid) = ec.args.get(3).and_then(|v| v.rf()) {
            samples = self.curve_samples(cid, 24);
            let mut cid = cid;
            // SURFACE_CURVE / SEAM_CURVE -> 3D-Kurve
            if let Some(c) = self.get(cid) {
                if c.name == "SURFACE_CURVE" || c.name == "SEAM_CURVE" {
                    if let Some(r) = c.args.get(1).and_then(|v| v.rf()) {
                        cid = r;
                    }
                }
            }
            if let Some(c) = self.get(cid) {
                if c.name == "CIRCLE" {
                    if let (Some(p), Some(r)) = (c.args.get(1).and_then(|v| v.rf()).and_then(|r| self.placement(r)), c.args.get(2).and_then(|v| v.num())) {
                        geom = EdgeGeom::Circle(p, r * self.scale);
                    }
                }
            }
        }
        // ganzer Verlauf (auch Kreisbögen mit der richtigen Seite)
        let weg = match (pts.len(), ec.args.get(3).and_then(|v| v.rf())) {
            (2, Some(c)) => self.verlauf(c, pts[0], pts[1], ec.args.get(4).map_or(true, |v| v.is_true())),
            _ => Vec::new(),
        };
        Some(EdgeInfo { pts, samples, geom, weg })
    }

    /// Punkte entlang einer Kurve (nur für Splines/Polylinien/getrimmte Kurven)
    fn curve_samples(&self, id: u64, n: usize) -> Vec<V3> {
        let Some(c) = self.get(id) else { return Vec::new() };
        match c.name.as_str() {
            "SURFACE_CURVE" | "SEAM_CURVE" | "TRIMMED_CURVE" => {
                let idx = if c.name == "TRIMMED_CURVE" { 1 } else { 1 };
                c.args.get(idx).and_then(|v| v.rf()).map(|r| self.curve_samples(r, n)).unwrap_or_default()
            }
            "POLYLINE" => c.args.get(1).map(|v| v.list().iter().filter_map(|x| x.rf()).filter_map(|r| self.point(r)).collect()).unwrap_or_default(),
            "B_SPLINE_CURVE_WITH_KNOTS" => {
                let deg = c.args.get(1).and_then(|v| v.num()).unwrap_or(3.0) as usize;
                let ctrl: Vec<V3> = c.args.get(2).map(|v| v.list().iter().filter_map(|x| x.rf()).filter_map(|r| self.point(r)).collect()).unwrap_or_default();
                let mults: Vec<usize> = c.args.get(6).map(|v| v.list().iter().filter_map(|x| x.num()).map(|x| x as usize).collect()).unwrap_or_default();
                let knots: Vec<f64> = c.args.get(7).map(|v| v.list().iter().filter_map(|x| x.num()).collect()).unwrap_or_default();
                bspline_samples(deg, &ctrl, &mults, &knots, &[], n)
            }
            "COMPLEX" => {
                let mut deg = 3;
                let mut ctrl = Vec::new();
                let mut mults = Vec::new();
                let mut knots = Vec::new();
                let mut w = Vec::new();
                for (pn, a) in &c.parts {
                    match pn.as_str() {
                        "B_SPLINE_CURVE" => {
                            deg = a.first().and_then(|v| v.num()).unwrap_or(3.0) as usize;
                            ctrl = a.get(1).map(|v| v.list().iter().filter_map(|x| x.rf()).filter_map(|r| self.point(r)).collect()).unwrap_or_default();
                        }
                        "B_SPLINE_CURVE_WITH_KNOTS" => {
                            mults = a.first().map(|v| v.list().iter().filter_map(|x| x.num()).map(|x| x as usize).collect()).unwrap_or_default();
                            knots = a.get(1).map(|v| v.list().iter().filter_map(|x| x.num()).collect()).unwrap_or_default();
                        }
                        "RATIONAL_B_SPLINE_CURVE" => {
                            w = a.first().map(|v| v.list().iter().filter_map(|x| x.num()).collect()).unwrap_or_default();
                        }
                        _ => {}
                    }
                }
                bspline_samples(deg, &ctrl, &mults, &knots, &w, n)
            }
            _ => Vec::new(),
        }
    }

    fn curve_end_points(&self, id: u64) -> Vec<V3> {
        let Some(c) = self.get(id) else { return Vec::new() };
        if c.name == "LINE" {
            if let (Some(p), Some(vid)) = (c.args.get(1).and_then(|v| v.rf()).and_then(|r| self.point(r)), c.args.get(2).and_then(|v| v.rf())) {
                // VECTOR('', DIRECTION, Länge)
                if let Some(ve) = self.get(vid) {
                    let d = ve.args.get(1).and_then(|v| v.rf()).and_then(|r| self.dir(r));
                    let l = ve.args.get(2).and_then(|v| v.num()).unwrap_or(1.0) * self.scale;
                    if let Some(d) = d {
                        return vec![p, p.add(d.mul(l.max(1.0) * 1000.0)), p.sub(d.mul(l.max(1.0) * 1000.0))];
                    }
                }
            }
        }
        Vec::new()
    }
    fn face(&self, id: u64) -> Option<FaceInfo> {
        let f = self.get(id)?;
        let surf = self.surface(f.args.get(2)?.rf()?);
        let mut loops = Vec::new();
        for b in f.args.get(1)?.list() {
            let Some(bid) = b.rf() else { continue };
            let Some(be) = self.get(bid) else { continue };
            let Some(lid) = be.args.get(1).and_then(|v| v.rf()) else { continue };
            let Some(le) = self.get(lid) else { continue };
            let mut edges = Vec::new();
            if le.name == "EDGE_LOOP" {
                for oe in le.args.get(1).map(|v| v.list()).unwrap_or(&[]) {
                    if let Some(ei) = oe.rf().and_then(|r| self.edge(r)) {
                        edges.push(ei);
                    }
                }
            } else if le.name == "VERTEX_LOOP" {
                if let Some(vx) = le.args.get(1).and_then(|v| v.rf()).and_then(|r| self.get(r)) {
                    if let Some(p) = vx.args.get(1).and_then(|v| v.rf()).and_then(|r| self.point(r)) {
                        edges.push(EdgeInfo { pts: vec![p], samples: Vec::new(), geom: EdgeGeom::Other, weg: Vec::new() });
                    }
                }
            }
            loops.push(edges);
        }
        Some(FaceInfo { surf, loops })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Axis {
    o: V3,
    d: V3,
}

impl Axis {
    fn zr(&self, p: V3) -> P {
        let v = p.sub(self.o);
        let z = v.dot(self.d);
        let r = v.sub(self.d.mul(z)).len();
        P::new(z, r)
    }
    fn coaxial(&self, pl: &Placement, tol: f64) -> bool {
        let par = pl.d.cross(self.d).len() < 1e-4;
        let v = pl.o.sub(self.o);
        let off = v.sub(self.d.mul(v.dot(self.d))).len();
        par && off < tol
    }
}

pub struct StepResult {
    pub profile: Profile,
    pub ignored_faces: usize,
    pub info: String,
    /// modellierte Gewinde im Profil
    pub gewinde: Vec<crate::gewinde::Modelliert>,
}

/// Millimeter je Längeneinheit der Datei
fn einheit(ents: &HashMap<u64, Ent>) -> f64 {
    // Einheit: Standard mm; Zoll erkennen
    let mut scale = 1.0;
    for e in ents.values() {
        for (n, a) in &e.parts {
            if n == "CONVERSION_BASED_UNIT" {
                if let Some(Val::Str(s)) = a.first() {
                    let s = s.to_uppercase();
                    if s.contains("INCH") {
                        scale = 25.4;
                    }
                }
            }
            if n == "SI_UNIT" && a.iter().any(|v| matches!(v, Val::Enum(x) if x == "METRE")) {
                if a.iter().any(|v| matches!(v, Val::Enum(x) if x == "MILLI")) {
                    scale = 1.0;
                } else if !a.iter().any(|v| matches!(v, Val::Enum(x) if x == "CENTI" || x == "MICRO")) && e.parts.iter().any(|(p, _)| p == "LENGTH_UNIT") {
                    scale = 1000.0;
                }
            }
        }
    }
    scale
}

/// Zwei Richtungen quer zur Achse (rechtshändig)
fn quer(axis: &Axis) -> (V3, V3) {
    let h = if axis.d.x.abs() < 0.9 { V3 { x: 1.0, y: 0.0, z: 0.0 } } else { V3 { x: 0.0, y: 1.0, z: 0.0 } };
    let ex = h.sub(axis.d.mul(h.dot(axis.d))).norm();
    (ex, axis.d.cross(ex))
}

/// Winkel der äußersten Ecke an Schlüsselflächen (Sechskant): dort geschnitten zeigt das Profil das Eckmaß, das gedreht wird
fn eck_winkel(faces: &[FaceInfo], axis: &Axis) -> Option<f64> {
    let (ex, ey) = quer(axis);
    let p = faces.iter().filter(|f| matches!(&f.surf, Surf::Plane(pl) if pl.d.cross(axis.d).len() > 0.99))
        // zwei achsparallele Kanten auf demselben Radius: Schlüsselfläche, nicht der Auslauf eines Gewindes
        .filter(|f| {
            let r: Vec<f64> = f.loops.iter().flatten().filter(|e| e.pts.len() == 2 && e.pts[0].sub(e.pts[1]).cross(axis.d).len() < 1e-4).map(|e| axis.zr(e.pts[0]).y).collect();
            (1..r.len()).any(|i| r[..i].iter().any(|q| (q - r[i]).abs() < 1e-3))
        })
        .flat_map(|f| f.loops.iter().flatten().flat_map(|e| e.pts.iter())).copied().max_by(|a, b| axis.zr(*a).y.total_cmp(&axis.zr(*b).y))?;
    let v = p.sub(axis.o);
    Some(v.dot(ey).atan2(v.dot(ex)) + 1e-4)
}

/// Hat die Fläche einen Rand, der schräg um die Achse läuft (Wendel)?
fn schraeg(axis: &Axis, f: &FaceInfo) -> bool {
    f.loops.iter().flatten().any(|e| {
        let (lo, hi) = e.weg.iter().map(|p| axis.zr(*p).x).fold((f64::INFINITY, f64::NEG_INFINITY), |m, z| (m.0.min(z), m.1.max(z)));
        hi - lo > 1e-3 && !same_azimuth(axis, &e.weg)
    })
}

/// Schnitt mit der Halbebene unter `phi` um die Achse. Flächen, die ganz herumgehen, sind schon bekannt (`fertig`), die anderen
/// (Gewindeflanken, von der Wendel zerschnittene Zylinder) werden an ihren Rändern geschnitten.
fn halbschnitt(faces: &[FaceInfo], fertig: &[Option<Vec<PSeg>>], axis: &Axis, phi: f64) -> Profile {
    let (ex, ey) = quer(axis);
    let (sn, cs) = phi.sin_cos();
    // Winkel zur Halbebene
    let wi = |p: V3| {
        let v = p.sub(axis.o);
        let (x, y) = (v.dot(ex), v.dot(ey));
        (y * cs - x * sn).atan2(x * cs + y * sn)
    };
    let mut segs = Vec::new();
    for (f, fertig) in faces.iter().zip(fertig) {
        // Stirnfläche am Gewindeauslauf: steht längs zur Achse und wird nur geschnitten
        let laengs = matches!(&f.surf, Surf::Plane(pl) if pl.d.cross(axis.d).len() >= 1e-4);
        if let (false, Some(s)) = (laengs || schraeg(axis, f), fertig) {
            segs.extend(s.iter().copied());
            continue;
        }
        let mut q: Vec<P> = Vec::new();
        for e in f.loops.iter().flatten() {
            if e.weg.len() < 2 {
                if let EdgeGeom::Circle(pl, r) = &e.geom {
                    if axis.coaxial(pl, 1e-3) {
                        q.push(P::new(pl.o.sub(axis.o).dot(axis.d), *r));
                    }
                }
                continue;
            }
            for w in e.weg.windows(2) {
                let (a, b) = (wi(w[0]), wi(w[1]));
                if (a >= 0.0) != (b >= 0.0) && (a - b).abs() < 1.5 {
                    q.push(axis.zr(w[0]).lerp(axis.zr(w[1]), a / (a - b)));
                }
            }
        }
        let eben = matches!(&f.surf, Surf::Plane(pl) if pl.d.cross(axis.d).len() < 1e-4);
        if eben {
            q.sort_by(|a, b| a.y.total_cmp(&b.y));
            if q.len() % 2 == 1 {
                q.insert(0, P::new(q[0].x, 0.0));
            }
        } else {
            q.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        }
        segs.extend(q.chunks_exact(2).map(|w| PSeg::line(w[0], w[1])));
    }
    Profile::from_segments(segs)
}

/// STEP einlesen und Halbprofil bestimmen
pub fn import_step(text: &str) -> Result<StepResult, String> {
    let ents = parse_entities(text);
    if ents.is_empty() {
        return Err("Keine STEP-Daten gefunden".into());
    }
    let scale = einheit(&ents);
    let m = Model { e: &ents, scale };
    let mut face_ids: Vec<u64> = ents.iter().filter(|(_, e)| e.name == "ADVANCED_FACE" || e.name == "FACE_SURFACE").map(|(id, _)| *id).collect();
    face_ids.sort();
    if face_ids.is_empty() {
        return Err("Keine Flächen im STEP gefunden (nur Volumenmodelle werden unterstützt)".into());
    }
    let faces: Vec<FaceInfo> = face_ids.iter().filter_map(|&id| m.face(id)).collect();

    // --- Drehachse: Kandidaten aus rotationssymmetrischen Flächen, gewichtet nach Anzahl
    let mut cands: Vec<(Axis, usize)> = Vec::new();
    for f in &faces {
        let pl = match &f.surf {
            Surf::Cyl(p, _) | Surf::Cone(p, _, _) | Surf::Torus(p, _, _) | Surf::Rev(p, _) => *p,
            _ => continue,
        };
        let ax = Axis { o: pl.o, d: pl.d };
        if let Some(c) = cands.iter_mut().find(|(a, _)| a.coaxial(&pl, 1e-3)) {
            c.1 += 1;
        } else {
            cands.push((ax, 1));
        }
        let _ = ax;
    }
    if cands.is_empty() {
        // Fallback: Kreise, die als Splines gespeichert sind
        for f in &faces {
            for l in &f.loops {
                for e in l {
                    if let Some((c, n, _)) = fit_circle3(&e.samples) {
                        let pl = Placement { o: c, d: n };
                        if let Some(cd) = cands.iter_mut().find(|(a, _)| a.coaxial(&pl, 1e-3)) {
                            cd.1 += 1;
                        } else {
                            cands.push((Axis { o: c, d: n }, 1));
                        }
                    }
                }
            }
        }
    }
    let Some(&(mut axis, cnt)) = cands.iter().max_by_key(|c| c.1) else {
        return Err("Keine zylindrischen Flächen gefunden – ist das ein Drehteil?".into());
    };
    // Achsrichtung normieren (positiv entlang der größten Komponente)
    let d = axis.d;
    let big = if d.x.abs() >= d.y.abs() && d.x.abs() >= d.z.abs() { d.x } else if d.y.abs() >= d.z.abs() { d.y } else { d.z };
    if big < 0.0 {
        axis.d = d.mul(-1.0);
    }

    // --- Profilsegmente je Fläche
    let mut segs: Vec<PSeg> = Vec::new();
    let mut ignored = 0;
    // Freiform mit schrägem Rand rund um die Achse: vermutlich die Flanke eines Gewindes
    let wendel = faces.iter().any(|f| matches!(f.surf, Surf::BSpl(_) | Surf::Rev(..) | Surf::Other(_)) && schraeg(&axis, f));
    // Segmente je Fläche; None = nicht rotationssymmetrisch
    let mut je_flaeche: Vec<Option<Vec<PSeg>>> = Vec::new();
    let mut stand = (0, 0);
    let tol = 1e-3;
    for (fi, f) in faces.iter().enumerate() {
        if fi > 0 {
            je_flaeche.push((ignored == stand.1).then(|| segs[stand.0..].to_vec()));
            stand = (segs.len(), ignored);
        }
        // alle Randpunkte in (z, r); Kreise koaxial -> exakter (z, r)
        let mut loop_pts: Vec<Vec<P>> = Vec::new();
        for l in &f.loops {
            let mut v = Vec::new();
            for e in l {
                for p in &e.pts {
                    v.push(axis.zr(*p));
                }
                if let EdgeGeom::Circle(pl, r) = &e.geom {
                    if axis.coaxial(pl, tol) {
                        let c = axis.zr(pl.o);
                        v.push(P::new(c.x, *r));
                    }
                }
            }
            loop_pts.push(v);
        }
        let all: Vec<P> = loop_pts.iter().flatten().copied().collect();
        if all.is_empty() {
            ignored += 1;
            continue;
        }
        let zmin = all.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let zmax = all.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        match &f.surf {
            Surf::Cyl(pl, r) if axis.coaxial(pl, tol) => {
                if zmax - zmin > 1e-6 {
                    segs.push(PSeg::line(P::new(zmin, *r), P::new(zmax, *r)));
                }
            }
            Surf::Plane(pl) if pl.d.cross(axis.d).len() < 1e-4 => {
                let z = axis.zr(pl.o).x * if pl.o.sub(axis.o).dot(axis.d) >= 0.0 { 1.0 } else { 1.0 };
                let z = {
                    let v = pl.o.sub(axis.o);
                    let _ = z;
                    v.dot(axis.d)
                };
                // Rotationssymmetrisch nur, wenn jeder Rand ein koaxialer Kreis ist
                // (als CIRCLE oder als Spline/Teilkurven mit konstantem Radius)
                let round = f.loops.iter().all(|l| {
                    let all_circ = l.iter().all(|e| match &e.geom {
                        EdgeGeom::Circle(pl, _) => axis.coaxial(pl, tol),
                        EdgeGeom::Other => e.pts.len() == 1 && axis.zr(e.pts[0]).y < tol,
                    });
                    if all_circ {
                        return true;
                    }
                    // keine Geraden zulassen; alle Punkte gleicher Radius
                    let mut rs: Vec<f64> = Vec::new();
                    for e in l {
                        if let EdgeGeom::Circle(pl, r) = &e.geom {
                            if !axis.coaxial(pl, tol) {
                                return false;
                            }
                            rs.push(*r);
                            continue;
                        }
                        if e.samples.is_empty() && e.pts.len() == 2 && e.pts[0].sub(e.pts[1]).len() > 1e-6 {
                            return false; // Gerade
                        }
                        rs.extend(e.pts.iter().chain(e.samples.iter()).map(|p| axis.zr(*p).y));
                    }
                    let lo = rs.iter().copied().fold(f64::INFINITY, f64::min);
                    let hi = rs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    hi - lo < 1e-3
                });
                if !round {
                    ignored += 1;
                    continue;
                }
                let maxes: Vec<f64> = loop_pts.iter().map(|l| l.iter().map(|p| p.y).fold(0.0, f64::max)).collect();
                let r_hi = maxes.iter().copied().fold(0.0, f64::max);
                let r_lo = if loop_pts.len() >= 2 { maxes.iter().copied().fold(f64::INFINITY, f64::min) } else { 0.0 };
                if r_hi - r_lo > 1e-6 {
                    segs.push(PSeg::line(P::new(z, r_lo), P::new(z, r_hi)));
                }
            }
            Surf::Cone(pl, _, _) if axis.coaxial(pl, tol) => {
                let a = all.iter().copied().min_by(|p, q| p.x.partial_cmp(&q.x).unwrap()).unwrap();
                let b = all.iter().copied().max_by(|p, q| p.x.partial_cmp(&q.x).unwrap()).unwrap();
                if a.dist(b) > 1e-6 {
                    segs.push(PSeg::line(a, b));
                }
            }
            Surf::Torus(pl, maj, min) if axis.coaxial(pl, tol) => {
                let zc = axis.zr(pl.o).x;
                let c = P::new(zc, *maj);
                // Endpunkte: die zwei am weitesten auseinanderliegenden Randpunkte auf dem Kreis
                let on: Vec<P> = all.iter().copied().filter(|p| (p.dist(c) - min).abs() < 1e-2).collect();
                if let Some((a, b)) = farthest_pair(&on) {
                    segs.push(PSeg::arc_minor(a, b, c));
                } else {
                    ignored += 1;
                }
            }
            Surf::Sphere(pl, rad) => {
                let cz = axis.zr(pl.o);
                if cz.y > tol {
                    ignored += 1;
                    continue;
                }
                let c = P::new(cz.x, 0.0);
                let on: Vec<P> = all.iter().copied().filter(|p| (p.dist(c) - rad).abs() < 1e-2).collect();
                if let Some((a, b)) = farthest_pair(&on) {
                    segs.push(PSeg::arc_minor(a, b, c));
                } else if let Some(a) = on.first() {
                    // Kugelkappe bis zur Achse
                    let pole = if a.x >= c.x { P::new(c.x + rad, 0.0) } else { P::new(c.x - rad, 0.0) };
                    segs.push(PSeg::arc_minor(*a, pole, c));
                }
            }
            Surf::Rev(pl, curve) if axis.coaxial(pl, tol) => {
                // Kreisbogen oder Gerade als Erzeugende: der Rand der Fläche, der in einer Ebene durch die Achse liegt
                if curve.len() < 5 {
                    let rand = f.loops.iter().flatten().find(|e| e.weg.len() > 1 && same_azimuth(&axis, &e.weg) && axis.zr(e.weg[0]).dist(axis.zr(e.weg[e.weg.len() / 2])) > 1e-6);
                    let Some(e) = rand else {
                        ignored += 1;
                        continue;
                    };
                    let w: Vec<P> = e.weg.iter().map(|p| axis.zr(*p)).collect();
                    let (a, m, b) = (w[0], w[w.len() / 2], w[w.len() - 1]);
                    match &e.geom {
                        EdgeGeom::Circle(k, _) => {
                            let c = P::new(k.o.sub(axis.o).dot(axis.d), axis.zr(k.o).y);
                            // liegt die Mitte jenseits der Achse, zeigt ihr Radius nach unten
                            let c = if (a.dist(c) - b.dist(c)).abs() + (a.dist(c) - m.dist(c)).abs() < 1e-3 { c } else { P::new(c.x, -c.y) };
                            // über die Mitte, damit auch Bögen über 180° stimmen
                            for (p, q) in [(a, m), (m, b)] {
                                segs.push(PSeg::arc_minor(p, q, c));
                            }
                        }
                        _ => segs.extend(w.windows(2).filter(|w| w[0].dist(w[1]) > 1e-6).map(|w| PSeg::line(w[0], w[1]))),
                    }
                    continue;
                }
                // Erzeugende auf den z-Bereich der Fläche beschneiden
                let mut zr: Vec<P> = curve.iter().map(|p| axis.zr(*p)).filter(|p| p.x >= zmin - 1e-6 && p.x <= zmax + 1e-6).collect();
                zr.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
                if zr.len() >= 2 {
                    for w in zr.windows(2) {
                        if w[0].dist(w[1]) > 1e-6 {
                            segs.push(PSeg::line(w[0], w[1]));
                        }
                    }
                } else {
                    ignored += 1;
                }
            }
            Surf::BSpl(bs) if bspline_profile(bs, &axis, zmin, zmax, &all).is_some() => {
                let pts = bspline_profile(bs, &axis, zmin, zmax, &all).unwrap();
                for w in pts.windows(2) {
                    if w[0].dist(w[1]) > 1e-6 {
                        segs.push(PSeg::line(w[0], w[1]));
                    }
                }
            }
            _ => {
                // Unbekannte Fläche (z. B. B-Spline): Kanten, die in einer Ebene durch die Achse liegen,
                // sind Erzeugende und gehören zum Profil
                let mut used = false;
                for l in &f.loops {
                    for e in l {
                        let mut pts: Vec<V3> = e.pts.clone();
                        pts.extend(e.samples.iter().copied());
                        if pts.len() < 2 {
                            continue;
                        }
                        let zrs: Vec<P> = pts.iter().map(|p| axis.zr(*p)).collect();
                        let spread = zrs.iter().map(|q| q.dist(zrs[0])).fold(0.0, f64::max);
                        if spread < 1e-4 {
                            continue; // koaxialer Kreis -> Punkt
                        }
                        if !same_azimuth(&axis, &pts) {
                            continue;
                        }
                        let mut ord = e.samples.iter().map(|p| axis.zr(*p)).collect::<Vec<_>>();
                        if ord.len() < 2 {
                            ord = zrs.clone();
                        }
                        for w in ord.windows(2) {
                            if w[0].dist(w[1]) > 1e-6 {
                                segs.push(PSeg::line(w[0], w[1]));
                                used = true;
                            }
                        }
                    }
                }
                if !used {
                    // Flächen nur mit Kreisrändern: Scheibe/Ring (gleiches z) oder Zylinder/Kegel (zwei z)
                    let circ: Vec<Option<P>> = f
                        .loops
                        .iter()
                        .map(|l| {
                            let pts: Vec<P> = l.iter().flat_map(|e| e.pts.iter().chain(e.samples.iter())).map(|p| axis.zr(*p)).collect();
                            let first = *pts.first()?;
                            if pts.iter().all(|q| q.dist(first) < 1e-3) {
                                Some(first)
                            } else {
                                None
                            }
                        })
                        .collect();
                    if !circ.is_empty() && circ.iter().all(|c| c.is_some()) {
                        let mut cs: Vec<P> = circ.into_iter().flatten().collect();
                        cs.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
                        let same_z = cs.iter().all(|c| (c.x - cs[0].x).abs() < 1e-4);
                        if same_z {
                            let lo = if cs.len() >= 2 { cs[0].y } else { 0.0 };
                            let hi = cs.last().unwrap().y;
                            segs.push(PSeg::line(P::new(cs[0].x, lo), P::new(cs[0].x, hi)));
                            used = true;
                        } else if cs.len() == 2 {
                            segs.push(PSeg::line(cs[0], cs[1]));
                            used = true;
                        }
                    }
                }
                if !used {
                    ignored += 1;
                }
            }
        }
        let _ = (zmin, zmax);
    }
    if segs.is_empty() {
        return Err("Kein rotationssymmetrisches Profil gefunden".into());
    }
    je_flaeche.push((ignored == stand.1).then(|| segs[stand.0..].to_vec()));
    let mut profile = Profile::from_segments(segs);
    let mut gewinde = Vec::new();
    if wendel {
        // echte Wendel: Schnitt mit einer Halbebene durch die Achse
        if let Some((p, g)) = crate::gewinde::aus_wendel(&|phi| halbschnitt(&faces, &je_flaeche, &axis, phi), eck_winkel(&faces, &axis)) {
            profile = p;
            gewinde = g;
            ignored = 0;
        }
    } else if !profile.loops.is_empty() {
        gewinde = crate::gewinde::finden(&profile);
    }
    if profile.loops.is_empty() {
        return Err("Profil konnte nicht geschlossen werden".into());
    }
    let len = profile.bbox().max.x - profile.bbox().min.x;
    let dmax = profile.bbox().max.y * 2.0;
    Ok(StepResult {
        info: format!("Drehachse aus {} Flächen erkannt · Länge {:.2} mm · größter Ø {:.2} mm", cnt, len, dmax),
        profile,
        ignored_faces: ignored,
        gewinde,
    })
}

/// Rotationssymmetrische B-Spline-Fläche: Erzeugende als (z, r)-Punktfolge.
/// None, wenn die Fläche nicht um die Achse rotationssymmetrisch ist.
fn bspline_profile(bs: &BSurf, axis: &Axis, zmin: f64, zmax: f64, rim: &[P]) -> Option<Vec<P>> {
    let (u0, u1) = bs.urange();
    let (v0, v1) = bs.vrange();
    let n = 24;
    let grid: Vec<Vec<P>> = (0..=n)
        .map(|i| {
            let u = u0 + (u1 - u0) * i as f64 / n as f64;
            (0..=n).map(|j| axis.zr(bs.eval(u, v0 + (v1 - v0) * j as f64 / n as f64))).collect()
        })
        .collect();
    let spread = |pts: &[P]| -> f64 {
        let mut m: f64 = 0.0;
        for a in pts {
            for b in pts {
                m = m.max(a.dist(*b));
            }
        }
        m
    };
    // Streuung entlang v bei festem u (Zeilen) bzw. entlang u bei festem v (Spalten)
    let along_v = (0..=n).map(|i| spread(&grid[i])).fold(0.0, f64::max);
    let along_u = (0..=n).map(|j| spread(&(0..=n).map(|i| grid[i][j]).collect::<Vec<_>>())).fold(0.0, f64::max);
    let size = along_u.max(along_v);
    if size < 1e-6 {
        return None;
    }
    // Umfangsrichtung: dort ändert sich (z, r) praktisch nicht
    let tol = (size * 0.002).max(0.02);
    let profile_u = if along_v <= tol {
        true
    } else if along_u <= tol {
        false
    } else {
        return None;
    };
    let m = 160;
    let mut out: Vec<P> = (0..=m)
        .map(|k| {
            let t = k as f64 / m as f64;
            if profile_u {
                axis.zr(bs.eval(u0 + (u1 - u0) * t, 0.5 * (v0 + v1)))
            } else {
                axis.zr(bs.eval(0.5 * (u0 + u1), v0 + (v1 - v0) * t))
            }
        })
        .filter(|p| p.x >= zmin - 1e-3 && p.x <= zmax + 1e-3)
        .collect();
    if out.len() < 2 {
        return None;
    }
    // Enden exakt auf die Randkreise setzen
    for idx in [0, out.len() - 1] {
        if let Some(q) = rim.iter().min_by(|a, b| a.dist(out[idx]).partial_cmp(&b.dist(out[idx])).unwrap()) {
            if q.dist(out[idx]) < 0.5 {
                out[idx] = *q;
            }
        }
    }
    Some(out)
}

fn farthest_pair(pts: &[P]) -> Option<(P, P)> {
    let mut best: Option<(P, P, f64)> = None;
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            let d = pts[i].dist(pts[j]);
            if d > 1e-6 && best.map_or(true, |b| d > b.2) {
                best = Some((pts[i], pts[j], d));
            }
        }
    }
    best.map(|b| (b.0, b.1))
}

#[allow(dead_code)]
fn unused(_: &Val) -> bool {
    Val::Null.is_true()
}

fn bspline_samples(deg: usize, ctrl: &[V3], mults: &[usize], knots: &[f64], w: &[f64], n: usize) -> Vec<V3> {
    if ctrl.len() <= deg || mults.len() != knots.len() || deg == 0 {
        return Vec::new();
    }
    let mut kv = Vec::new();
    for (k, m) in knots.iter().zip(mults.iter()) {
        for _ in 0..*m {
            kv.push(*k);
        }
    }
    if kv.len() != ctrl.len() + deg + 1 {
        return Vec::new();
    }
    let t0 = kv[deg];
    let t1 = kv[ctrl.len()];
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = t0 + (t1 - t0) * i as f64 / n as f64;
        let t = t.min(t1 - 1e-12 * (t1 - t0).abs().max(1e-12));
        let mut k = deg;
        while k < ctrl.len() - 1 && t >= kv[k + 1] {
            k += 1;
        }
        let mut d: Vec<(V3, f64)> = (0..=deg)
            .map(|j| {
                let idx = j + k - deg;
                let wi = w.get(idx).copied().unwrap_or(1.0);
                (ctrl[idx].mul(wi), wi)
            })
            .collect();
        for r in 1..=deg {
            for j in (r..=deg).rev() {
                let i2 = j + k - deg;
                let den = kv[j + 1 + k - r] - kv[i2];
                let a = if den.abs() < 1e-14 { 0.0 } else { (t - kv[i2]) / den };
                let (p0, w0) = d[j - 1];
                let (p1, w1) = d[j];
                d[j] = (p0.mul(1.0 - a).add(p1.mul(a)), w0 * (1.0 - a) + w1 * a);
            }
        }
        let (p, wt) = d[deg];
        out.push(if wt.abs() > 1e-14 { p.mul(1.0 / wt) } else { p });
    }
    out
}

/// Liegen alle Punkte in derselben Halbebene durch die Achse?
fn same_azimuth(axis: &Axis, pts: &[V3]) -> bool {
    let mut dir: Option<V3> = None;
    for p in pts {
        let v = p.sub(axis.o);
        let radial = v.sub(axis.d.mul(v.dot(axis.d)));
        if radial.len() < 1e-6 {
            continue; // auf der Achse
        }
        let rn = radial.norm();
        match dir {
            None => dir = Some(rn),
            Some(d) => {
                if d.dot(rn) < 0.99999 {
                    return false;
                }
            }
        }
    }
    true
}

/// Kreis durch Punkte im Raum (Mitte, Normale, Radius)
fn fit_circle3(p: &[V3]) -> Option<(V3, V3, f64)> {
    if p.len() < 6 {
        return None;
    }
    let n = p.len();
    let (a, b, c) = (p[0], p[n / 3], p[2 * n / 3]);
    let ab = b.sub(a);
    let ac = c.sub(a);
    let nn = ab.cross(ac);
    if nn.len() < 1e-9 {
        return None;
    }
    let nrm = nn.norm();
    // Umkreismittelpunkt
    let d = 2.0 * nn.dot(nn);
    let center = a.add((ac.mul(ab.dot(ab)).sub(ab.mul(ac.dot(ac)))).cross(nn).mul(1.0 / d));
    let r = center.sub(a).len();
    for q in p {
        if (q.sub(center).len() - r).abs() > 1e-3 * r.max(1.0) || q.sub(center).dot(nrm).abs() > 1e-3 {
            return None;
        }
    }
    Some((center, nrm, r))
}
