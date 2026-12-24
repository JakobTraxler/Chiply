//! Text in Konturen umwandeln: TrueType/OpenType-Schriften oder eine einlinige Schrift zum Gravieren.

use crate::fraes::geom::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Name der einlinigen Schrift
pub const EINLINIG: &str = "Einlinig (Gravur)";
/// eingebaute Umriss-Schrift
pub const EINGEBAUT: &str = "Ubuntu (eingebaut)";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Align {
    #[default]
    Links,
    Mitte,
    Rechts,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextObj {
    /// Gruppe der Konturen dieses Textes
    pub group: u32,
    pub text: String,
    pub font: String,
    /// Höhe der Großbuchstaben in mm
    pub height: f64,
    /// zusätzlicher Abstand der Buchstaben in % der Höhe
    pub spacing: f64,
    /// Zeilenabstand in % der Höhe
    pub line: f64,
    /// Bezugspunkt (Grundlinie der ersten Zeile)
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub align: Align,
}

impl Default for TextObj {
    fn default() -> Self {
        TextObj { group: 0, text: "Text".into(), font: EINGEBAUT.into(), height: 10.0, spacing: 0.0, line: 160.0, x: 0.0, y: 0.0, angle: 0.0, align: Align::Links }
    }
}

type Fonts = Vec<(String, PathBuf, u32)>;
static FONTS: OnceLock<Fonts> = OnceLock::new();

/// Schriften des Rechners (Name, Datei, Nummer in der Sammlung); wird beim ersten Aufruf gesucht
pub fn system_fonts() -> &'static Fonts {
    FONTS.get_or_init(|| {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if cfg!(windows) {
            dirs.push(PathBuf::from(std::env::var("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts"));
            if let Ok(l) = std::env::var("LOCALAPPDATA") {
                dirs.push(PathBuf::from(l).join("Microsoft\\Windows\\Fonts"));
            }
        } else {
            dirs.push("/usr/share/fonts".into());
        }
        let mut out: Fonts = Vec::new();
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                    continue;
                }
                let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                if !matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
                    continue;
                }
                let Ok(data) = std::fs::read(&p) else { continue };
                for i in 0..ttf_parser::fonts_in_collection(&data).unwrap_or(1) {
                    let Ok(f) = ttf_parser::Face::parse(&data, i) else { continue };
                    // Schriften ohne lateinische Buchstaben weglassen (Symbole)
                    if f.glyph_index('a').and_then(|g| f.glyph_bounding_box(g)).is_none() {
                        continue;
                    }
                    let name = f.names().into_iter().filter(|n| n.name_id == ttf_parser::name_id::FULL_NAME).find_map(|n| n.to_string());
                    if let Some(n) = name.filter(|n| !n.trim().is_empty()) {
                        if !out.iter().any(|o| o.0 == n) {
                            out.push((n, p.clone(), i));
                        }
                    }
                }
            }
        }
        out.sort_by_key(|x| x.0.to_lowercase());
        out
    })
}

fn font_data(name: &str) -> Result<(Vec<u8>, u32), String> {
    if name == EINGEBAUT {
        let d = egui::FontDefinitions::default();
        return d.font_data.get("Ubuntu-Light").map(|f| (f.font.to_vec(), 0)).ok_or("eingebaute Schrift fehlt".into());
    }
    let f = system_fonts().iter().find(|f| f.0 == name).ok_or(format!("Schrift „{}“ ist auf diesem Rechner nicht installiert", name))?;
    std::fs::read(&f.1).map(|d| (d, f.2)).map_err(|e| format!("Schrift nicht lesbar: {}", e))
}

struct Pen {
    out: Vec<Vec<P>>,
    cur: Vec<P>,
    s: f64,
    off: P,
    tol: f64,
}

impl Pen {
    fn p(&self, x: f32, y: f32) -> P {
        P::new(self.off.x + x as f64 * self.s, self.off.y + y as f64 * self.s)
    }
    fn curve(&mut self, a: P, b: P, e: P) {
        let p = *self.cur.last().unwrap_or(&e);
        let d = p.sub(a.mul(2.0)).add(b).len().max(a.sub(b.mul(2.0)).add(e).len());
        let n = ((0.75 * d / self.tol).sqrt().ceil() as usize).clamp(1, 60);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let u = 1.0 - t;
            self.cur.push(p.mul(u * u * u).add(a.mul(3.0 * u * u * t)).add(b.mul(3.0 * u * t * t)).add(e.mul(t * t * t)));
        }
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cur = vec![self.p(x, y)];
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.cur.push(p);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p, c, e) = (*self.cur.last().unwrap_or(&P::new(0.0, 0.0)), self.p(x1, y1), self.p(x, y));
        self.curve(p.lerp(c, 2.0 / 3.0), e.lerp(c, 2.0 / 3.0), e);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, e) = (self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        self.curve(a, b, e);
    }
    fn close(&mut self) {
        let mut l = std::mem::take(&mut self.cur);
        while l.len() > 1 && l.last().unwrap().dist(l[0]) < 1e-6 {
            l.pop();
        }
        if l.len() > 2 {
            self.out.push(simplify(&l, true, self.tol * 0.2));
        }
    }
}

/// Konturen eines Textes: (Punkte, geschlossen)
pub fn outline(t: &TextObj) -> Result<Vec<(Vec<P>, bool)>, String> {
    let h = t.height.max(0.1);
    // je Zeile: Linien und Breite, Grundlinie bei y = 0
    let mut rows: Vec<(Vec<(Vec<P>, bool)>, f64)> = Vec::new();
    let extra = t.spacing / 100.0 * h;
    if t.font == EINLINIG {
        for line in t.text.lines() {
            let mut v = Vec::new();
            let mut x = 0.0;
            for ch in line.chars() {
                let (w, st) = strokes(ch);
                for s in st {
                    v.push((s.iter().map(|q| P::new(x + q.0 * h / 6.0, q.1 * h / 6.0)).collect(), false));
                }
                x += (w + 1.6) * h / 6.0 + extra;
            }
            rows.push((v, (x - 1.6 * h / 6.0 - extra).max(0.0)));
        }
    } else {
        let (data, idx) = font_data(&t.font)?;
        let f = ttf_parser::Face::parse(&data, idx).map_err(|e| format!("Schrift nicht lesbar: {}", e))?;
        let cap = f.capital_height().filter(|c| *c > 0).map(|c| c as f64).or_else(|| f.glyph_index('H').and_then(|g| f.glyph_bounding_box(g)).map(|b| b.y_max as f64)).unwrap_or(f.units_per_em() as f64 * 0.7);
        let s = h / cap;
        for line in t.text.lines() {
            let mut pen = Pen { out: Vec::new(), cur: Vec::new(), s, off: P::new(0.0, 0.0), tol: (h / 1500.0).clamp(0.002, 0.02) };
            let mut last: Option<ttf_parser::GlyphId> = None;
            for ch in line.chars() {
                let g = f.glyph_index(ch).or_else(|| f.glyph_index('?')).unwrap_or(ttf_parser::GlyphId(0));
                if let Some(l) = last {
                    let k: i16 = f.tables().kern.iter().flat_map(|k| k.subtables.into_iter()).filter(|s| s.horizontal && !s.variable).find_map(|s| s.glyphs_kerning(l, g)).unwrap_or(0);
                    pen.off.x += k as f64 * s;
                }
                f.outline_glyph(g, &mut pen);
                pen.off.x += f.glyph_hor_advance(g).unwrap_or(0) as f64 * s + extra;
                last = Some(g);
            }
            let w = (pen.off.x - extra).max(0.0);
            rows.push((pen.out.into_iter().map(|l| (l, true)).collect(), w));
        }
    }
    let (sa, ca) = t.angle.to_radians().sin_cos();
    let mut out = Vec::new();
    for (i, (v, w)) in rows.into_iter().enumerate() {
        let dx = match t.align {
            Align::Links => 0.0,
            Align::Mitte => -w / 2.0,
            Align::Rechts => -w,
        };
        let dy = -(i as f64) * h * t.line / 100.0;
        for (l, closed) in v {
            out.push((l.into_iter().map(|q| (q.x + dx, q.y + dy)).map(|(x, y)| P::new(t.x + x * ca - y * sa, t.y + x * sa + y * ca)).collect(), closed));
        }
    }
    if out.is_empty() {
        return Err("Der Text ist leer".into());
    }
    Ok(out)
}

/// Bogen als Stützpunkte: Mitte, Radien, Winkel von/bis in Grad
fn bow(cx: f64, cy: f64, rx: f64, ry: f64, a0: f64, a1: f64) -> Vec<(f64, f64)> {
    let n = (((a1 - a0).abs() / 12.0).ceil() as usize).max(2);
    (0..=n)
        .map(|i| {
            let (s, c) = (a0 + (a1 - a0) * i as f64 / n as f64).to_radians().sin_cos();
            (cx + rx * c, cy + ry * s)
        })
        .collect()
}

/// einlinige Buchstaben auf 6 Einheiten Höhe: (Breite, Striche)
fn strokes(ch: char) -> (f64, Vec<Vec<(f64, f64)>>) {
    let cat = |v: Vec<Vec<(f64, f64)>>| -> Vec<(f64, f64)> { v.into_iter().flatten().collect() };
    let up: String = ch.to_uppercase().collect();
    let c = if ch == 'ß' { 'ß' } else { up.chars().next().unwrap_or(ch) };
    let dots = |v: &mut Vec<Vec<(f64, f64)>>| {
        v.push(vec![(1.2, 7.0), (1.2, 7.35)]);
        v.push(vec![(2.8, 7.0), (2.8, 7.35)]);
    };
    match c {
        ' ' => (2.4, vec![]),
        'A' => (4.0, vec![vec![(0.0, 0.0), (2.0, 6.0), (4.0, 0.0)], vec![(0.7, 2.1), (3.3, 2.1)]]),
        'Ä' => {
            let mut v = strokes('A').1;
            dots(&mut v);
            (4.0, v)
        }
        'B' => (3.8, vec![cat(vec![vec![(2.2, 3.2), (0.0, 3.2), (0.0, 6.0), (2.2, 6.0)], bow(2.2, 4.6, 1.4, 1.4, 90.0, -90.0), bow(2.2, 1.6, 1.6, 1.6, 90.0, -90.0), vec![(0.0, 0.0), (0.0, 3.2)]])]),
        'C' => (4.0, vec![cat(vec![bow(2.2, 3.8, 2.2, 2.2, 35.0, 180.0), bow(2.2, 2.2, 2.2, 2.2, 180.0, 325.0)])]),
        'D' => (4.0, vec![cat(vec![vec![(0.0, 0.0), (0.0, 6.0), (1.6, 6.0)], bow(1.6, 3.0, 2.4, 3.0, 90.0, -90.0), vec![(0.0, 0.0)]])]),
        'E' => (3.6, vec![vec![(3.6, 6.0), (0.0, 6.0), (0.0, 0.0), (3.6, 0.0)], vec![(0.0, 3.1), (2.9, 3.1)]]),
        'F' => (3.6, vec![vec![(3.6, 6.0), (0.0, 6.0), (0.0, 0.0)], vec![(0.0, 3.1), (2.9, 3.1)]]),
        'G' => (4.2, vec![cat(vec![bow(2.2, 3.8, 2.2, 2.2, 35.0, 180.0), bow(2.2, 2.2, 2.2, 2.2, 180.0, 300.0), vec![(4.2, 1.0), (4.2, 2.8), (2.5, 2.8)]])]),
        'H' => (4.0, vec![vec![(0.0, 0.0), (0.0, 6.0)], vec![(4.0, 0.0), (4.0, 6.0)], vec![(0.0, 3.1), (4.0, 3.1)]]),
        'I' => (0.6, vec![vec![(0.3, 0.0), (0.3, 6.0)]]),
        'J' => (3.0, vec![cat(vec![vec![(3.0, 6.0)], bow(1.5, 1.5, 1.5, 1.5, 0.0, -180.0)])]),
        'K' => (3.9, vec![vec![(0.0, 0.0), (0.0, 6.0)], vec![(3.7, 6.0), (0.0, 2.3)], vec![(1.4, 3.7), (3.9, 0.0)]]),
        'L' => (3.4, vec![vec![(0.0, 6.0), (0.0, 0.0), (3.4, 0.0)]]),
        'M' => (4.6, vec![vec![(0.0, 0.0), (0.0, 6.0), (2.3, 2.2), (4.6, 6.0), (4.6, 0.0)]]),
        'N' => (4.0, vec![vec![(0.0, 0.0), (0.0, 6.0), (4.0, 0.0), (4.0, 6.0)]]),
        'O' => (4.4, vec![cat(vec![bow(2.2, 3.8, 2.2, 2.2, 0.0, 180.0), bow(2.2, 2.2, 2.2, 2.2, 180.0, 360.0), vec![(4.4, 3.8)]])]),
        'Ö' => {
            let (w, mut v) = strokes('O');
            dots(&mut v);
            (w, v)
        }
        'P' => (3.8, vec![cat(vec![vec![(0.0, 0.0), (0.0, 6.0), (2.1, 6.0)], bow(2.1, 4.3, 1.7, 1.7, 90.0, -90.0), vec![(0.0, 2.6)]])]),
        'Q' => {
            let (w, mut v) = strokes('O');
            v.push(vec![(2.7, 1.5), (4.4, -0.3)]);
            (w, v)
        }
        'R' => (3.9, vec![cat(vec![vec![(0.0, 0.0), (0.0, 6.0), (2.1, 6.0)], bow(2.1, 4.4, 1.6, 1.6, 90.0, -90.0), vec![(0.0, 2.8)]]), vec![(2.1, 2.8), (3.9, 0.0)]]),
        'S' => (3.8, vec![cat(vec![bow(1.9, 4.55, 1.75, 1.45, 30.0, 270.0), bow(1.9, 1.6, 1.9, 1.5, 90.0, -150.0)])]),
        'T' => (4.0, vec![vec![(0.0, 6.0), (4.0, 6.0)], vec![(2.0, 6.0), (2.0, 0.0)]]),
        'U' => (4.0, vec![cat(vec![vec![(0.0, 6.0)], bow(2.0, 2.0, 2.0, 2.0, 180.0, 360.0), vec![(4.0, 6.0)]])]),
        'Ü' => {
            let (w, mut v) = strokes('U');
            dots(&mut v);
            (w, v)
        }
        'V' => (4.0, vec![vec![(0.0, 6.0), (2.0, 0.0), (4.0, 6.0)]]),
        'W' => (5.6, vec![vec![(0.0, 6.0), (1.4, 0.0), (2.8, 4.4), (4.2, 0.0), (5.6, 6.0)]]),
        'X' => (4.0, vec![vec![(0.0, 0.0), (4.0, 6.0)], vec![(0.0, 6.0), (4.0, 0.0)]]),
        'Y' => (4.0, vec![vec![(0.0, 6.0), (2.0, 3.0), (4.0, 6.0)], vec![(2.0, 3.0), (2.0, 0.0)]]),
        'Z' => (3.8, vec![vec![(0.0, 6.0), (3.8, 6.0), (0.0, 0.0), (3.8, 0.0)]]),
        'ß' => (3.8, vec![cat(vec![vec![(0.0, 0.0)], bow(1.7, 4.4, 1.7, 1.6, 180.0, -90.0), bow(1.9, 1.4, 1.9, 1.4, 90.0, -110.0)])]),
        '0' => (3.8, vec![cat(vec![bow(1.9, 4.1, 1.9, 1.9, 0.0, 180.0), bow(1.9, 1.9, 1.9, 1.9, 180.0, 360.0), vec![(3.8, 4.1)]])]),
        '1' => (2.0, vec![vec![(0.0, 4.6), (1.6, 6.0), (1.6, 0.0)]]),
        '2' => (3.8, vec![cat(vec![bow(1.9, 4.2, 1.8, 1.8, 165.0, -35.0), vec![(0.0, 0.0), (3.8, 0.0)]])]),
        '3' => (3.8, vec![cat(vec![bow(1.8, 4.55, 1.6, 1.45, 150.0, -90.0), bow(1.8, 1.55, 2.0, 1.55, 90.0, -150.0)])]),
        '4' => (4.0, vec![vec![(3.0, 0.0), (3.0, 6.0), (0.0, 1.6), (4.0, 1.6)]]),
        '5' => (3.8, vec![cat(vec![vec![(3.4, 6.0), (0.5, 6.0), (0.2, 3.1)], bow(1.8, 1.9, 2.0, 1.9, 125.0, -145.0)])]),
        '6' => (3.8, vec![cat(vec![vec![(3.0, 6.0), (0.35, 2.9)], bow(1.9, 1.9, 1.9, 1.9, 150.0, 510.0)])]),
        '7' => (3.8, vec![vec![(0.0, 6.0), (3.8, 6.0), (1.2, 0.0)]]),
        '8' => (3.8, vec![cat(vec![bow(1.9, 4.6, 1.5, 1.4, -90.0, 270.0), bow(1.9, 1.6, 1.9, 1.6, 90.0, -270.0)])]),
        '9' => (3.8, vec![cat(vec![vec![(0.8, 0.0), (3.45, 3.1)], bow(1.9, 4.1, 1.9, 1.9, -30.0, 330.0)])]),
        '.' => (0.6, vec![vec![(0.3, 0.0), (0.3, 0.35)]]),
        ',' => (0.8, vec![vec![(0.6, 0.4), (0.1, -0.9)]]),
        ':' => (0.6, vec![vec![(0.3, 0.6), (0.3, 0.95)], vec![(0.3, 3.4), (0.3, 3.75)]]),
        '!' => (0.6, vec![vec![(0.3, 6.0), (0.3, 1.7)], vec![(0.3, 0.0), (0.3, 0.35)]]),
        '?' => (3.4, vec![cat(vec![bow(1.7, 4.4, 1.6, 1.6, 165.0, -60.0), vec![(1.7, 2.3), (1.7, 1.6)]]), vec![(1.7, 0.0), (1.7, 0.35)]]),
        '-' | '–' => (2.6, vec![vec![(0.0, 2.7), (2.6, 2.7)]]),
        '_' => (4.0, vec![vec![(0.0, -0.6), (4.0, -0.6)]]),
        '+' => (3.4, vec![vec![(0.0, 2.7), (3.4, 2.7)], vec![(1.7, 1.0), (1.7, 4.4)]]),
        '=' => (3.0, vec![vec![(0.0, 2.0), (3.0, 2.0)], vec![(0.0, 3.5), (3.0, 3.5)]]),
        '/' => (3.0, vec![vec![(0.0, -0.4), (3.0, 6.4)]]),
        '(' => (1.4, vec![bow(3.6, 3.0, 3.5, 4.2, 135.0, 225.0)]),
        ')' => (1.4, vec![bow(-2.2, 3.0, 3.5, 4.2, 45.0, -45.0)]),
        '&' => (4.4, vec![cat(vec![vec![(4.4, 0.0), (0.9, 4.2)], bow(1.9, 4.8, 1.1, 1.2, 210.0, -40.0), vec![(0.6, 2.5)], bow(1.7, 1.5, 1.7, 1.5, 140.0, 300.0), vec![(4.2, 2.8)]])]),
        '°' => (1.8, vec![bow(0.9, 5.1, 0.9, 0.9, 0.0, 360.0)]),
        'Ø' => {
            let (w, mut v) = strokes('O');
            v.push(vec![(0.2, -0.4), (4.2, 6.4)]);
            (w, v)
        }
        '\'' | '’' => (0.6, vec![vec![(0.3, 6.0), (0.3, 4.6)]]),
        '"' | '“' | '”' | '„' => (1.6, vec![vec![(0.3, 6.0), (0.3, 4.6)], vec![(1.3, 6.0), (1.3, 4.6)]]),
        '#' => (4.0, vec![vec![(0.9, 0.0), (1.7, 6.0)], vec![(2.4, 0.0), (3.2, 6.0)], vec![(0.0, 2.0), (3.9, 2.0)], vec![(0.2, 4.0), (4.1, 4.0)]]),
        '@' => (4.4, vec![cat(vec![bow(2.2, 2.6, 0.9, 1.0, 0.0, 360.0), bow(2.2, 2.7, 2.2, 2.7, -10.0, 300.0)])]),
        // unbekannt: Kästchen
        _ => (3.0, vec![vec![(0.0, 0.0), (3.0, 0.0), (3.0, 6.0), (0.0, 6.0), (0.0, 0.0)]]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_and_single_line_text() {
        let t = TextObj { text: "HO8\nÄß".into(), height: 12.0, ..Default::default() };
        let v = outline(&t).unwrap();
        // H 1, O 2, 8 3, Ä 4 (Umriss, Loch, 2 Punkte), ß mindestens 1
        assert!(v.len() >= 11 && v.iter().all(|x| x.1), "{}", v.len());
        let mut b = BBox::empty();
        for p in &v[0].0 {
            b.add(*p);
        }
        assert!((b.max.y - b.min.y - 12.0).abs() < 0.05, "Höhe H {}", b.max.y - b.min.y);
        let e = outline(&TextObj { font: EINLINIG.into(), text: "ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÜß0123456789.,:!?-_+=/()&°Ø'\"#@".into(), align: Align::Mitte, ..t.clone() }).unwrap();
        assert!(e.iter().all(|x| !x.1 && x.0.len() > 1));
        for (l, _) in &e {
            for q in l {
                assert!(q.y > -3.0 && q.y < 16.0);
            }
        }
        // gedreht: gleiche Größe
        let r = outline(&TextObj { angle: 90.0, text: "H".into(), ..t }).unwrap();
        let mut b = BBox::empty();
        for p in &r[0].0 {
            b.add(*p);
        }
        assert!((b.max.x - b.min.x - 12.0).abs() < 0.05);
        assert!(outline(&TextObj { text: " ".into(), ..Default::default() }).is_err());
        println!("{} Schriften gefunden", system_fonts().len());
    }
}
