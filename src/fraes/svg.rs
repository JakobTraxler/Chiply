//! SVG-Import: path, rect, circle, ellipse, line, polyline, polygon mit Transformationen.
//! Ergebnis in mm, Y nach oben (SVG zeichnet nach unten).

use crate::fraes::dxf::RawPath;
use crate::fraes::geom::*;
use std::f64::consts::PI;

#[derive(Clone, Copy)]
struct M([f64; 6]);

impl M {
    const ID: M = M([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    fn mul(self, o: M) -> M {
        let (a, b) = (self.0, o.0);
        M([a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3], a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5]])
    }
    fn at(self, p: P) -> P {
        let m = self.0;
        P::new(m[0] * p.x + m[2] * p.y + m[4], m[1] * p.x + m[3] * p.y + m[5])
    }
    fn scale(self) -> f64 {
        let m = self.0;
        (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
    }
}

/// Zahlen aus einem Text (auch „1.5-2“, „.5.5“, „1e-3“)
struct Num<'a> {
    b: &'a [u8],
    i: usize,
}

impl Num<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && (self.b[self.i].is_ascii_whitespace() || self.b[self.i] == b',') {
            self.i += 1;
        }
    }
    fn next(&mut self) -> Option<f64> {
        self.ws();
        let s = self.i;
        let b = self.b;
        let mut i = s;
        if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
            i += 1;
        }
        let (mut dot, mut dig) = (false, false);
        while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && !dot)) {
            dot |= b[i] == b'.';
            dig |= b[i].is_ascii_digit();
            i += 1;
        }
        if !dig {
            return None;
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            let mut j = i + 1;
            if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
                j += 1;
            }
            if j < b.len() && b[j].is_ascii_digit() {
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        self.i = i;
        std::str::from_utf8(&b[s..i]).ok()?.parse().ok()
    }
    /// Schalter in Bögen: genau eine Ziffer 0 oder 1 („0 01“ darf zusammenstehen)
    fn flag(&mut self) -> Option<bool> {
        self.ws();
        let c = *self.b.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }
}

fn nums(s: &str) -> Vec<f64> {
    let mut n = Num { b: s.as_bytes(), i: 0 };
    let mut v = Vec::new();
    while let Some(x) = n.next() {
        v.push(x);
    }
    v
}

fn transform(s: &str) -> M {
    let mut m = M::ID;
    let mut rest = s;
    while let Some(a) = rest.find('(') {
        let name = rest[..a].trim().trim_start_matches(',').trim();
        let Some(e) = rest[a..].find(')') else { break };
        let v = nums(&rest[a + 1..a + e]);
        let g = |i: usize, d: f64| v.get(i).copied().unwrap_or(d);
        let t = match name {
            "matrix" if v.len() >= 6 => M([v[0], v[1], v[2], v[3], v[4], v[5]]),
            "translate" => M([1.0, 0.0, 0.0, 1.0, g(0, 0.0), g(1, 0.0)]),
            "scale" => M([g(0, 1.0), 0.0, 0.0, g(1, g(0, 1.0)), 0.0, 0.0]),
            "rotate" => {
                let (s, c) = g(0, 0.0).to_radians().sin_cos();
                let (x, y) = (g(1, 0.0), g(2, 0.0));
                M([1.0, 0.0, 0.0, 1.0, x, y]).mul(M([c, s, -s, c, 0.0, 0.0])).mul(M([1.0, 0.0, 0.0, 1.0, -x, -y]))
            }
            "skewX" => M([1.0, 0.0, g(0, 0.0).to_radians().tan(), 1.0, 0.0, 0.0]),
            "skewY" => M([1.0, g(0, 0.0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            _ => M::ID,
        };
        m = m.mul(t);
        rest = &rest[a + e + 1..];
    }
    m
}

/// Länge mit Einheit in mm (ohne Einheit und px: 96 je Zoll)
fn mm(s: &str) -> Option<f64> {
    let mut n = Num { b: s.as_bytes(), i: 0 };
    let v = n.next()?;
    let f = match s[n.i..].trim() {
        "mm" => 1.0,
        "cm" => 10.0,
        "in" => 25.4,
        "pt" => 25.4 / 72.0,
        "pc" => 25.4 / 6.0,
        "%" => return None,
        _ => 25.4 / 96.0,
    };
    Some(v * f)
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut i = 0;
    while let Some(k) = tag[i..].find(name) {
        let s = i + k;
        let before = tag[..s].chars().last();
        let after = tag[s + name.len()..].trim_start();
        if before.map_or(false, |c| c.is_whitespace()) && after.starts_with('=') {
            let v = after[1..].trim_start();
            let q = v.chars().next()?;
            if q == '"' || q == '\'' {
                return v[1..].split(q).next();
            }
        }
        i = s + name.len();
    }
    None
}

fn hidden(tag: &str) -> bool {
    let st: String = attr(tag, "style").unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
    attr(tag, "display") == Some("none") || attr(tag, "visibility") == Some("hidden") || st.contains("display:none") || st.contains("visibility:hidden")
}

fn bezier(out: &mut Vec<P>, p: [P; 4], tol: f64) {
    let d = (p[0].sub(p[1].mul(2.0)).add(p[2])).len().max((p[1].sub(p[2].mul(2.0)).add(p[3])).len());
    let n = ((0.75 * d / tol).sqrt().ceil() as usize).clamp(1, 400);
    for k in 1..=n {
        let t = k as f64 / n as f64;
        let u = 1.0 - t;
        out.push(p[0].mul(u * u * u).add(p[1].mul(3.0 * u * u * t)).add(p[2].mul(3.0 * u * t * t)).add(p[3].mul(t * t * t)));
    }
}

#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<P>, p0: P, rx: f64, ry: f64, phi: f64, large: bool, sweep: bool, p1: P, tol: f64) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-12 || ry < 1e-12 || p0.dist(p1) < 1e-12 {
        out.push(p1);
        return;
    }
    let (s, c) = phi.to_radians().sin_cos();
    let d = p0.sub(p1).mul(0.5);
    let (x, y) = (c * d.x + s * d.y, -s * d.x + c * d.y);
    let l = x * x / (rx * rx) + y * y / (ry * ry);
    if l > 1.0 {
        rx *= l.sqrt();
        ry *= l.sqrt();
    }
    let num = (rx * rx * ry * ry - rx * rx * y * y - ry * ry * x * x).max(0.0);
    let k = (num / (rx * rx * y * y + ry * ry * x * x)).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let m = p0.lerp(p1, 0.5);
    let cen = P::new(c * cx - s * cy + m.x, s * cx + c * cy + m.y);
    let a0 = ((y - cy) / ry).atan2((x - cx) / rx);
    let a1 = ((-y - cy) / ry).atan2((-x - cx) / rx);
    let mut da = a1 - a0;
    if sweep && da < 0.0 {
        da += 2.0 * PI;
    }
    if !sweep && da > 0.0 {
        da -= 2.0 * PI;
    }
    let n = arc_steps(rx.max(ry), da, tol).max(1);
    for i in 1..n {
        let (sa, ca) = (a0 + da * i as f64 / n as f64).sin_cos();
        out.push(P::new(cen.x + c * rx * ca - s * ry * sa, cen.y + s * rx * ca + c * ry * sa));
    }
    out.push(p1);
}

/// Pfaddaten in Linienzüge (Punkte, geschlossen) in Zeichnungseinheiten
pub(crate) fn path(d: &str, tol: f64) -> Vec<(Vec<P>, bool)> {
    let mut n = Num { b: d.as_bytes(), i: 0 };
    let mut out: Vec<(Vec<P>, bool)> = Vec::new();
    let mut cur: Vec<P> = Vec::new();
    let (mut p, mut start) = (P::new(0.0, 0.0), P::new(0.0, 0.0));
    let mut ctrl: Option<(u8, P)> = None;
    let mut cmd = b' ';
    loop {
        n.ws();
        let Some(&c) = n.b.get(n.i) else { break };
        if c.is_ascii_alphabetic() {
            cmd = c;
            n.i += 1;
        } else if cmd == b' ' || cmd == b'z' || cmd == b'Z' {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { p } else { P::new(0.0, 0.0) };
        let k = cmd.to_ascii_uppercase();
        if k == b'Z' {
            if cur.len() > 1 {
                if cur.last().unwrap().dist(cur[0]) < 1e-9 {
                    cur.pop();
                }
                out.push((std::mem::take(&mut cur), true));
            }
            cur.clear();
            p = start;
            ctrl = None;
            continue;
        }
        let pt = |n: &mut Num| -> Option<P> { Some(P::new(n.next()? + base.x, n.next()? + base.y)) };
        if k != b'M' && cur.is_empty() {
            cur.push(p);
        }
        let mut nc = None;
        let ok = (|| -> Option<()> {
            match k {
                b'M' => {
                    let q = pt(&mut n)?;
                    if cur.len() > 1 {
                        out.push((std::mem::take(&mut cur), false));
                    }
                    cur = vec![q];
                    p = q;
                    start = q;
                    cmd = if rel { b'l' } else { b'L' };
                }
                b'L' => {
                    p = pt(&mut n)?;
                    cur.push(p);
                }
                b'H' => {
                    p = P::new(n.next()? + base.x, p.y);
                    cur.push(p);
                }
                b'V' => {
                    p = P::new(p.x, n.next()? + base.y);
                    cur.push(p);
                }
                b'C' | b'S' => {
                    let a = if k == b'C' { pt(&mut n)? } else { ctrl.filter(|c| c.0 == b'C').map_or(p, |c| p.mul(2.0).sub(c.1)) };
                    let b = pt(&mut n)?;
                    let e = pt(&mut n)?;
                    bezier(&mut cur, [p, a, b, e], tol);
                    nc = Some((b'C', b));
                    p = e;
                }
                b'Q' | b'T' => {
                    let a = if k == b'Q' { pt(&mut n)? } else { ctrl.filter(|c| c.0 == b'Q').map_or(p, |c| p.mul(2.0).sub(c.1)) };
                    let e = pt(&mut n)?;
                    bezier(&mut cur, [p, p.lerp(a, 2.0 / 3.0), e.lerp(a, 2.0 / 3.0), e], tol);
                    nc = Some((b'Q', a));
                    p = e;
                }
                b'A' => {
                    let (rx, ry, ph) = (n.next()?, n.next()?, n.next()?);
                    let (l, s) = (n.flag()?, n.flag()?);
                    let e = pt(&mut n)?;
                    arc(&mut cur, p, rx, ry, ph, l, s, e, tol);
                    p = e;
                }
                _ => return None,
            }
            Some(())
        })();
        if ok.is_none() {
            break;
        }
        ctrl = nc;
    }
    if cur.len() > 1 {
        out.push((cur, false));
    }
    out
}

/// SVG lesen; liefert Linienzüge in mm und Hinweise
pub fn parse_svg(txt: &str, tol: f64) -> Result<(Vec<RawPath>, Vec<String>), String> {
    let mut out: Vec<RawPath> = Vec::new();
    let mut hints: Vec<String> = Vec::new();
    // Kommentare und CDATA entfernen
    let mut s = String::with_capacity(txt.len());
    let mut rest = txt;
    while let Some(a) = rest.find("<!--") {
        s.push_str(&rest[..a]);
        match rest[a..].find("-->") {
            Some(e) => rest = &rest[a + e + 3..],
            None => rest = "",
        }
    }
    s.push_str(rest);
    // (Matrix, nicht zeichnen)
    let mut stack: Vec<(M, bool)> = vec![(M::ID, false)];
    let mut root = false;
    let mut i = 0;
    let mut texts = 0;
    while let Some(k) = s[i..].find('<') {
        let a = i + k + 1;
        // Ende des Tags, Anführungszeichen beachten
        let mut q: Option<u8> = None;
        let mut e = a;
        for (j, c) in s.as_bytes()[a..].iter().enumerate() {
            match (q, *c) {
                (Some(x), c) if c == x => q = None,
                (None, b'"' | b'\'') => q = Some(*c),
                (None, b'>') => {
                    e = a + j;
                    break;
                }
                _ => {}
            }
        }
        if e == a {
            break;
        }
        let tag = &s[a..e];
        i = e + 1;
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if tag.starts_with('/') {
            if stack.len() > 1 {
                stack.pop();
            }
            continue;
        }
        let closed = tag.trim_end().ends_with('/');
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        let name = name.rsplit(':').next().unwrap_or(name);
        let (m0, off0) = *stack.last().unwrap();
        let mut m = m0;
        let mut off = off0 || hidden(tag) || matches!(name, "defs" | "clipPath" | "mask" | "symbol" | "pattern" | "marker" | "metadata" | "style" | "script" | "title" | "desc");
        if name == "svg" && !root {
            root = true;
            // Größe: Breite/Höhe mit Einheit und viewBox ergeben den Maßstab
            let vb = attr(tag, "viewBox").map(nums).filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
            let (w, h) = (attr(tag, "width").and_then(mm), attr(tag, "height").and_then(mm));
            let px = 25.4 / 96.0;
            let (sx, sy, x0, y1) = match (&vb, w, h) {
                (Some(v), Some(w), Some(h)) => {
                    let f = (w / v[2]).min(h / v[3]);
                    (f, f, v[0], v[1] + v[3])
                }
                (Some(v), Some(w), None) => (w / v[2], w / v[2], v[0], v[1] + v[3]),
                (Some(v), None, Some(h)) => (h / v[3], h / v[3], v[0], v[1] + v[3]),
                (Some(v), None, None) => (px, px, v[0], v[1] + v[3]),
                (None, _, h) => (px, px, 0.0, h.unwrap_or(0.0) / px),
            };
            m = M([sx, 0.0, 0.0, -sy, -x0 * sx, y1 * sy]);
        }
        if let Some(t) = attr(tag, "transform") {
            m = m.mul(transform(t));
        }
        if !off {
            let tl = tol / m.scale().max(1e-9);
            let f = |n: &str| attr(tag, n).and_then(|v| nums(v).first().copied()).unwrap_or(0.0);
            let mut shapes: Vec<(Vec<P>, bool)> = Vec::new();
            let mut circle = None;
            match name {
                "path" => shapes = path(attr(tag, "d").unwrap_or(""), tl),
                "line" => shapes.push((vec![P::new(f("x1"), f("y1")), P::new(f("x2"), f("y2"))], false)),
                "polyline" | "polygon" => {
                    let v = nums(attr(tag, "points").unwrap_or(""));
                    shapes.push((v.chunks_exact(2).map(|c| P::new(c[0], c[1])).collect(), name == "polygon"));
                }
                "rect" => {
                    let (x, y, w, h) = (f("x"), f("y"), f("width"), f("height"));
                    let (mut rx, mut ry) = (f("rx"), f("ry"));
                    if rx <= 0.0 {
                        rx = ry;
                    }
                    if ry <= 0.0 {
                        ry = rx;
                    }
                    let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
                    if w > 0.0 && h > 0.0 {
                        if rx > 0.0 {
                            let d = format!("M{} {}h{}a{} {} 0 0 1 {} {}v{}a{} {} 0 0 1 {} {}h{}a{} {} 0 0 1 {} {}v{}a{} {} 0 0 1 {} {}z", x + rx, y, w - 2.0 * rx, rx, ry, rx, ry, h - 2.0 * ry, rx, ry, -rx, ry, -(w - 2.0 * rx), rx, ry, -rx, -ry, -(h - 2.0 * ry), rx, ry, rx, -ry);
                            shapes = path(&d, tl);
                        } else {
                            shapes.push((vec![P::new(x, y), P::new(x + w, y), P::new(x + w, y + h), P::new(x, y + h)], true));
                        }
                    }
                }
                "circle" | "ellipse" => {
                    let c = P::new(f("cx"), f("cy"));
                    let (rx, ry) = if name == "circle" { (f("r"), f("r")) } else { (f("rx"), f("ry")) };
                    if rx > 0.0 && ry > 0.0 {
                        let n = arc_steps(rx.max(ry), 2.0 * PI, tl).max(16);
                        shapes.push(((0..n).map(|i| P::new(c.x + rx * (2.0 * PI * i as f64 / n as f64).cos(), c.y + ry * (2.0 * PI * i as f64 / n as f64).sin())).collect(), true));
                        // nur ein Kreis, wenn gleichmäßig skaliert wird
                        let a = m.at(P::new(c.x + rx, c.y)).dist(m.at(c));
                        let b = m.at(P::new(c.x, c.y + ry)).dist(m.at(c));
                        if (a - b).abs() < 1e-6 * a.max(1.0) {
                            circle = Some((m.at(c), a));
                        }
                    }
                }
                "text" => texts += 1,
                "use" | "image" => {
                    let t = format!("„{}“ wird nicht übernommen", name);
                    if !hints.contains(&t) {
                        hints.push(t);
                    }
                }
                _ => {}
            }
            for (pts, cl) in shapes {
                let pts: Vec<P> = pts.into_iter().map(|q| m.at(q)).collect();
                if pts.len() > 1 {
                    out.push(RawPath { pts, closed: cl, circle });
                }
            }
        }
        if name == "text" {
            off = true;
        }
        if !closed {
            stack.push((m, off));
        }
    }
    if !root {
        return Err("Das ist keine SVG-Datei".into());
    }
    if texts > 0 {
        hints.push(format!("{} Textfeld(er) übersprungen – im Zeichenprogramm in Pfade umwandeln oder „Text“ in Chiply nehmen", texts));
    }
    if out.is_empty() {
        return Err(if texts > 0 { "In der SVG-Datei ist nur Text – im Zeichenprogramm in Pfade umwandeln".into() } else { "Keine Linien in der SVG-Datei gefunden".into() });
    }
    Ok((out, hints))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_shapes_and_transforms() {
        let s = r#"<?xml version="1.0"?><!-- <rect width="5" height="5"/> --><svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 200 100">
        <defs><rect width="9" height="9"/></defs>
        <rect x="0" y="0" width="200" height="100"/>
        <g transform="translate(100,50) rotate(90)"><circle cx="20" cy="0" r="10"/></g>
        <path d="M10 10h20v20h-20zM50 50l10,0 0 10-10 0z m30-30 a5 5 0 1 0 10 0a5 5 0 10-10 0z"/>
        <path style="display : none" d="M0 0L1 1"/><path d="M0 0C0 10 10 10 10 0S20-10 20 0Q25 5 30 0T40 0"/><text x="1">Hallo</text></svg>"#;
        let (v, h) = parse_svg(s, 0.01).unwrap();
        assert_eq!(v.len(), 6, "{:?}", v.iter().map(|x| (x.pts.len(), x.closed)).collect::<Vec<_>>());
        let b = BBox::of(&v[0].pts);
        assert!((b.max.x - 100.0).abs() < 1e-9 && (b.max.y - 50.0).abs() < 1e-9 && b.min.x.abs() < 1e-9);
        // Kreis: (100, 50+20) in der Zeichnung = 50 mm / 25 − 10 mm
        let (c, r) = v[1].circle.unwrap();
        assert!(c.dist(P::new(50.0, 15.0)) < 1e-9 && (r - 5.0).abs() < 1e-9, "{:?} {}", c, r);
        assert!((area(&v[2].pts).abs() - 100.0).abs() < 1e-6);
        assert!((area(&v[3].pts).abs() - 25.0).abs() < 1e-6);
        // zwei Halbkreise r 5 → 2,5 mm
        assert!((area(&v[4].pts).abs() - PI * 6.25).abs() < 0.1, "{}", area(&v[4].pts));
        assert!(!v[5].closed && v[5].pts.last().unwrap().dist(P::new(20.0, 50.0)) < 1e-9);
        assert!(h[0].contains("Textfeld"));
        assert!(parse_svg("<html></html>", 0.01).is_err());
    }
}
