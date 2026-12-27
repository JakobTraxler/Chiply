//! DXF-Import: LINE, ARC, CIRCLE, LWPOLYLINE, POLYLINE, ELLIPSE, SPLINE, INSERT (Blöcke).
//! Alles wird in Polylinien umgewandelt; Kreise behalten Mittelpunkt und Radius.

use crate::geom::*;
use std::collections::HashMap;
use std::f64::consts::PI;

#[derive(Clone, Debug)]
pub struct RawPath {
    pub pts: Vec<P>,
    pub closed: bool,
    pub circle: Option<(P, f64)>,
}

#[derive(Clone, Debug, Default)]
struct Entity {
    kind: String,
    codes: Vec<(i32, String)>,
    vertices: Vec<Entity>, // für POLYLINE
}

impl Entity {
    fn f(&self, code: i32) -> Option<f64> {
        self.codes.iter().find(|(c, _)| *c == code).and_then(|(_, v)| v.trim().parse().ok())
    }
    fn fd(&self, code: i32, def: f64) -> f64 {
        self.f(code).unwrap_or(def)
    }
    fn i(&self, code: i32) -> i64 {
        self.codes
            .iter()
            .find(|(c, _)| *c == code)
            .and_then(|(_, v)| v.trim().parse::<i64>().ok())
            .unwrap_or(0)
    }
    fn s(&self, code: i32) -> String {
        self.codes.iter().find(|(c, _)| *c == code).map(|(_, v)| v.trim().to_string()).unwrap_or_default()
    }
    fn all(&self, code: i32) -> Vec<f64> {
        self.codes.iter().filter(|(c, _)| *c == code).filter_map(|(_, v)| v.trim().parse().ok()).collect()
    }
}

#[derive(Clone, Copy)]
struct Xf {
    // x' = a*x + b*y + tx ; y' = c*x + d*y + ty
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Xf {
    fn id() -> Xf {
        Xf { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 }
    }
    fn apply(&self, p: P) -> P {
        P::new(self.a * p.x + self.b * p.y + self.tx, self.c * p.x + self.d * p.y + self.ty)
    }
    fn then(&self, outer: &Xf) -> Xf {
        // outer(self(p))
        Xf {
            a: outer.a * self.a + outer.b * self.c,
            b: outer.a * self.b + outer.b * self.d,
            c: outer.c * self.a + outer.d * self.c,
            d: outer.c * self.b + outer.d * self.d,
            tx: outer.a * self.tx + outer.b * self.ty + outer.tx,
            ty: outer.c * self.tx + outer.d * self.ty + outer.ty,
        }
    }
    fn uniform_scale(&self) -> Option<f64> {
        let sx = self.a.hypot(self.c);
        let sy = self.b.hypot(self.d);
        let det = self.a * self.d - self.b * self.c;
        if (sx - sy).abs() < 1e-9 * sx.max(1.0) && det > 0.0 {
            Some(sx)
        } else {
            None
        }
    }
}

/// Text in Zeilen teilen. Manche Programme schreiben DXF mit dem alten Mac-Zeilenende (nur CR), auch gemischt mit CR LF.
pub fn zeilen(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let lf = b.iter().filter(|c| **c == b'\n').count();
    // CR allein; „CR CR LF“ ist nur ein doppelt umgewandeltes Zeilenende
    let cr = (0..b.len()).filter(|&i| b[i] == b'\r' && b.get(i + 1) != Some(&b'\n') && !b[i + 1..].starts_with(b"\r\n")).count();
    if cr <= lf {
        return text.lines().collect();
    }
    let mut out = Vec::with_capacity(cr + lf);
    let (mut a, mut i) = (0, 0);
    while i < b.len() {
        if b[i] == b'\r' || b[i] == b'\n' {
            out.push(&text[a..i]);
            i += if b[i..].starts_with(b"\r\n") { 2 } else { 1 };
            a = i;
        } else {
            i += 1;
        }
    }
    if a < b.len() {
        out.push(&text[a..]);
    }
    out
}

fn read_pairs(text: &str) -> Vec<(i32, String)> {
    let lines = zeilen(text);
    let mut out = Vec::with_capacity(lines.len() / 2);
    let mut i = 0;
    while i + 1 < lines.len() {
        if let Ok(c) = lines[i].trim().parse::<i32>() {
            out.push((c, lines[i + 1].trim_end_matches('\r').to_string()));
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

/// Liest Entities aus einer Folge von Gruppen bis zum Ende der Sektion/des Blocks
fn collect_entities(pairs: &[(i32, String)], mut i: usize, stop: &[&str]) -> (Vec<Entity>, usize) {
    let mut ents: Vec<Entity> = Vec::new();
    let mut cur: Option<Entity> = None;
    let mut in_polyline = false;
    while i < pairs.len() {
        let (c, v) = &pairs[i];
        if *c == 0 {
            let name = v.trim().to_uppercase();
            if let Some(e) = cur.take() {
                if in_polyline && e.kind == "VERTEX" {
                    if let Some(last) = ents.last_mut() {
                        last.vertices.push(e);
                    }
                } else {
                    ents.push(e);
                }
            }
            if stop.contains(&name.as_str()) {
                return (ents, i);
            }
            if name == "SEQEND" {
                in_polyline = false;
                i += 1;
                continue;
            }
            if name == "POLYLINE" {
                in_polyline = true;
            }
            cur = Some(Entity { kind: name, codes: Vec::new(), vertices: Vec::new() });
        } else if let Some(e) = cur.as_mut() {
            e.codes.push((*c, v.clone()));
        }
        i += 1;
    }
    if let Some(e) = cur.take() {
        ents.push(e);
    }
    (ents, i)
}

fn bulge_points(a: P, b: P, bulge: f64, tol: f64, out: &mut Vec<P>) {
    if bulge.abs() < 1e-9 {
        out.push(b);
        return;
    }
    let theta = 4.0 * bulge.atan();
    let chord = a.dist(b);
    let r = chord / (2.0 * (theta / 2.0).sin()).abs();
    let mid = a.lerp(b, 0.5);
    let dir = b.sub(a).norm();
    // Abstand Mittelpunkt zur Sehne
    let h = (r * r - chord * chord / 4.0).max(0.0).sqrt();
    // Bogenmittelpunkt liegt links der Sehne bei positivem bulge < 1 (Winkel < 180)
    let side = if (bulge > 0.0) == (theta.abs() < PI) { 1.0 } else { -1.0 };
    let c = mid.add(dir.left().mul(h * side));
    let a0 = a.sub(c).angle();
    let a1 = b.sub(c).angle();
    let pts = arc_points(c, r, a0, a1, bulge > 0.0, tol);
    out.extend_from_slice(&pts[1..]);
}

fn bspline_eval(deg: usize, knots: &[f64], ctrl: &[P], w: &[f64], t: f64) -> P {
    let n = ctrl.len();
    // Knotenspanne k mit knots[k] <= t < knots[k+1], deg <= k <= n-1
    let mut k = deg;
    while k < n - 1 && t >= knots[k + 1] {
        k += 1;
    }
    let mut dx: Vec<(f64, f64, f64)> = (0..=deg)
        .map(|j| {
            let idx = j + k - deg;
            let wi = w.get(idx).copied().unwrap_or(1.0);
            (ctrl[idx].x * wi, ctrl[idx].y * wi, wi)
        })
        .collect();
    for r in 1..=deg {
        for j in (r..=deg).rev() {
            let i = j + k - deg;
            let denom = knots[j + 1 + k - r] - knots[i];
            let alpha = if denom.abs() < 1e-14 { 0.0 } else { (t - knots[i]) / denom };
            let a = dx[j - 1];
            let b = dx[j];
            dx[j] = (
                (1.0 - alpha) * a.0 + alpha * b.0,
                (1.0 - alpha) * a.1 + alpha * b.1,
                (1.0 - alpha) * a.2 + alpha * b.2,
            );
        }
    }
    let r = dx[deg];
    if r.2.abs() < 1e-14 {
        P::new(r.0, r.1)
    } else {
        P::new(r.0 / r.2, r.1 / r.2)
    }
}

fn entity_paths(
    e: &Entity,
    xf: &Xf,
    blocks: &HashMap<String, Vec<Entity>>,
    tol: f64,
    depth: usize,
    out: &mut Vec<RawPath>,
) {
    match e.kind.as_str() {
        "LINE" => {
            let a = P::new(e.fd(10, 0.0), e.fd(20, 0.0));
            let b = P::new(e.fd(11, 0.0), e.fd(21, 0.0));
            if a.dist(b) > 1e-9 {
                out.push(RawPath { pts: vec![xf.apply(a), xf.apply(b)], closed: false, circle: None });
            }
        }
        "CIRCLE" => {
            let c = P::new(e.fd(10, 0.0), e.fd(20, 0.0));
            let r = e.fd(40, 0.0);
            if r > 1e-9 {
                let mut pts = circle_points(c, r, tol);
                // Extrusionsrichtung -Z (gespiegelt)
                if e.fd(230, 1.0) < 0.0 {
                    for p in pts.iter_mut() {
                        p.x = -p.x;
                    }
                }
                let pts: Vec<P> = pts.into_iter().map(|p| xf.apply(p)).collect();
                let circle = xf.uniform_scale().map(|s| {
                    let mut cc = c;
                    if e.fd(230, 1.0) < 0.0 {
                        cc.x = -cc.x;
                    }
                    (xf.apply(cc), r * s)
                });
                out.push(RawPath { pts, closed: true, circle });
            }
        }
        "ARC" => {
            let c = P::new(e.fd(10, 0.0), e.fd(20, 0.0));
            let r = e.fd(40, 0.0);
            let a0 = e.fd(50, 0.0).to_radians();
            let a1 = e.fd(51, 360.0).to_radians();
            let mut pts = arc_points(c, r, a0, a1, true, tol);
            if e.fd(230, 1.0) < 0.0 {
                for p in pts.iter_mut() {
                    p.x = -p.x;
                }
            }
            out.push(RawPath { pts: pts.into_iter().map(|p| xf.apply(p)).collect(), closed: false, circle: None });
        }
        "LWPOLYLINE" => {
            let closed = e.i(70) & 1 == 1;
            // Vertices in Reihenfolge: 10,20 dann optional 42
            let mut verts: Vec<(P, f64)> = Vec::new();
            let mut cx: Option<f64> = None;
            for (c, v) in &e.codes {
                let val: f64 = v.trim().parse().unwrap_or(0.0);
                match c {
                    10 => cx = Some(val),
                    20 => {
                        if let Some(x) = cx.take() {
                            verts.push((P::new(x, val), 0.0));
                        }
                    }
                    42 => {
                        if let Some(l) = verts.last_mut() {
                            l.1 = val;
                        }
                    }
                    _ => {}
                }
            }
            polyline_from_verts(&verts, closed, e.fd(230, 1.0) < 0.0, xf, tol, out);
        }
        "POLYLINE" => {
            let flags = e.i(70);
            if flags & (16 | 64) != 0 {
                return; // 3D-Netze ignorieren
            }
            let closed = flags & 1 == 1;
            let verts: Vec<(P, f64)> =
                e.vertices.iter().map(|v| (P::new(v.fd(10, 0.0), v.fd(20, 0.0)), v.fd(42, 0.0))).collect();
            polyline_from_verts(&verts, closed, e.fd(230, 1.0) < 0.0, xf, tol, out);
        }
        "ELLIPSE" => {
            let c = P::new(e.fd(10, 0.0), e.fd(20, 0.0));
            let maj = P::new(e.fd(11, 1.0), e.fd(21, 0.0));
            let ratio = e.fd(40, 1.0);
            let t0 = e.fd(41, 0.0);
            let mut t1 = e.fd(42, 2.0 * PI);
            while t1 <= t0 {
                t1 += 2.0 * PI;
            }
            let a = maj.len();
            let b = a * ratio;
            let rot = maj.angle();
            let n = arc_steps(b.min(a).max(1e-6), t1 - t0, tol).max(arc_steps(a, t1 - t0, tol)).max(16);
            let closed = (t1 - t0 - 2.0 * PI).abs() < 1e-6;
            let cnt = if closed { n } else { n + 1 };
            let pts: Vec<P> = (0..cnt)
                .map(|i| {
                    let t = t0 + (t1 - t0) * i as f64 / n as f64;
                    let lx = a * t.cos();
                    let ly = b * t.sin();
                    let p = P::new(c.x + lx * rot.cos() - ly * rot.sin(), c.y + lx * rot.sin() + ly * rot.cos());
                    xf.apply(p)
                })
                .collect();
            out.push(RawPath { pts, closed, circle: None });
        }
        "SPLINE" => {
            let deg = e.i(71).max(1) as usize;
            let knots = e.all(40);
            let w = e.all(41);
            let xs = e.all(10);
            let ys = e.all(20);
            let ctrl: Vec<P> = xs.iter().zip(ys.iter()).map(|(x, y)| P::new(*x, *y)).collect();
            let closed_flag = e.i(70) & 1 == 1;
            let mut pts: Vec<P> = Vec::new();
            if ctrl.len() > deg && knots.len() == ctrl.len() + deg + 1 {
                let t0 = knots[deg];
                let t1 = knots[ctrl.len()];
                let n = (ctrl.len() * 24).clamp(48, 4000);
                for i in 0..=n {
                    let t = t0 + (t1 - t0) * i as f64 / n as f64;
                    let t = t.min(t1 - 1e-12 * (t1 - t0).abs()).max(t0);
                    pts.push(bspline_eval(deg, &knots, &ctrl, &w, t));
                }
                // Endpunkt exakt
                if let Some(l) = pts.last_mut() {
                    if !closed_flag {
                        *l = bspline_eval(deg, &knots, &ctrl, &w, t1 - 1e-9 * (t1 - t0).abs());
                    }
                }
            } else {
                let fx = e.all(11);
                let fy = e.all(21);
                pts = fx.iter().zip(fy.iter()).map(|(x, y)| P::new(*x, *y)).collect();
            }
            if pts.len() >= 2 {
                let closed = closed_flag || pts[0].dist(*pts.last().unwrap()) < 1e-6;
                if closed && pts[0].dist(*pts.last().unwrap()) < 1e-6 {
                    pts.pop();
                }
                out.push(RawPath { pts: pts.into_iter().map(|p| xf.apply(p)).collect(), closed, circle: None });
            }
        }
        "INSERT" => {
            if depth > 8 {
                return;
            }
            let name = e.s(2);
            if let Some(ents) = blocks.get(&name) {
                let ip = P::new(e.fd(10, 0.0), e.fd(20, 0.0));
                let sx = e.fd(41, 1.0);
                let sy = e.fd(42, 1.0);
                let rot = e.fd(50, 0.0).to_radians();
                let (s, c) = rot.sin_cos();
                let local = Xf { a: c * sx, b: -s * sy, c: s * sx, d: c * sy, tx: ip.x, ty: ip.y };
                let total = local.then(xf);
                // Array-Inserts (70/71 Spalten/Zeilen)
                let cols = e.i(70).max(1);
                let rows = e.i(71).max(1);
                let cs = e.fd(44, 0.0);
                let rs = e.fd(45, 0.0);
                for ci in 0..cols {
                    for ri in 0..rows {
                        let off = Xf { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: ci as f64 * cs, ty: ri as f64 * rs };
                        let t = off.then(&total);
                        for be in ents {
                            entity_paths(be, &t, blocks, tol, depth + 1, out);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn polyline_from_verts(verts: &[(P, f64)], closed: bool, mirror: bool, xf: &Xf, tol: f64, out: &mut Vec<RawPath>) {
    if verts.len() < 2 {
        return;
    }
    let mut pts = vec![verts[0].0];
    let n = verts.len();
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let a = verts[i].0;
        let b = verts[(i + 1) % n].0;
        bulge_points(a, b, verts[i].1, tol, &mut pts);
    }
    if closed {
        pts.pop(); // letzter Punkt == erster
    }
    if mirror {
        for p in pts.iter_mut() {
            p.x = -p.x;
        }
    }
    let pts: Vec<P> = pts.into_iter().map(|p| xf.apply(p)).collect();
    out.push(RawPath { pts, closed, circle: None });
}

/// DXF-Text einlesen. Liefert Pfade in mm.
pub fn parse_dxf(text: &str, tol: f64) -> Result<Vec<RawPath>, String> {
    if text.starts_with("AutoCAD Binary DXF") {
        return Err("Das ist eine binäre DXF. Bitte im CAD als ASCII-DXF (Text) speichern.".into());
    }
    let pairs = read_pairs(text);
    if pairs.is_empty() {
        return Err("Keine gültige DXF-Datei".into());
    }
    // Einheiten
    let mut scale = 1.0;
    for (k, (c, v)) in pairs.iter().enumerate() {
        if *c == 9 && v.trim() == "$INSUNITS" {
            if let Some((_, val)) = pairs.get(k + 1) {
                scale = match val.trim().parse::<i32>().unwrap_or(4) {
                    1 => 25.4,
                    2 => 304.8,
                    5 => 10.0,
                    6 => 1000.0,
                    _ => 1.0,
                };
            }
        }
    }
    // Blöcke
    let mut blocks: HashMap<String, Vec<Entity>> = HashMap::new();
    let mut entities: Vec<Entity> = Vec::new();
    let mut i = 0;
    while i < pairs.len() {
        let (c, v) = &pairs[i];
        if *c == 2 && i > 0 && pairs[i - 1].0 == 0 && pairs[i - 1].1.trim() == "SECTION" {
            let sec = v.trim().to_uppercase();
            if sec == "BLOCKS" {
                let mut j = i + 1;
                while j < pairs.len() {
                    if pairs[j].0 == 0 && pairs[j].1.trim() == "ENDSEC" {
                        break;
                    }
                    if pairs[j].0 == 0 && pairs[j].1.trim() == "BLOCK" {
                        // Name suchen
                        let mut k = j + 1;
                        let mut name = String::new();
                        while k < pairs.len() && pairs[k].0 != 0 {
                            if pairs[k].0 == 2 {
                                name = pairs[k].1.trim().to_string();
                            }
                            k += 1;
                        }
                        let (ents, end) = collect_entities(&pairs, k, &["ENDBLK"]);
                        blocks.insert(name, ents);
                        j = end + 1;
                        continue;
                    }
                    j += 1;
                }
                i = j;
                continue;
            } else if sec == "ENTITIES" {
                let (ents, end) = collect_entities(&pairs, i + 1, &["ENDSEC"]);
                entities = ents;
                i = end;
                continue;
            }
        }
        i += 1;
    }
    let xf = Xf { a: scale, b: 0.0, c: 0.0, d: scale, tx: 0.0, ty: 0.0 };
    let _ = Xf::id();
    let mut out = Vec::new();
    for e in &entities {
        entity_paths(e, &xf, &blocks, tol / scale, 0, &mut out);
    }
    if out.is_empty() {
        return Err("Keine 2D-Geometrie gefunden (unterstützt: Linie, Bogen, Kreis, Polylinie, Ellipse, Spline, Block)".into());
    }
    Ok(out)
}
