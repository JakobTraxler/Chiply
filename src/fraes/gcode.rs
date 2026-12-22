//! G-Code-Ausgabe (grblHAL / LinuxCNC / Grbl 1.1) mit Bogenerkennung, plus einfacher Parser.

use crate::fraes::cam::{arc3, Mv, PreviewSeg, P3};
use crate::fraes::geom::*;
use crate::fraes::model::*;

fn f3(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s
    }
}
fn f4(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s
    }
}

/// Kommentare: keine Klammern im Text, nur ASCII-nahe Zeichen (grbl verträgt keine Umlaute zuverlässig)
pub fn sanitize(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'Ä' => out.push_str("Ae"),
            'Ö' => out.push_str("Oe"),
            'Ü' => out.push_str("Ue"),
            'ß' => out.push_str("ss"),
            'Ø' | 'ø' => out.push_str("D"),
            '×' => out.push('x'),
            '–' | '—' => out.push('-'),
            '(' | ')' => out.push(' '),
            '°' => out.push_str("deg"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

struct Writer {
    lines: Vec<String>,
    pos: P3,
    feed: f64,
    known: bool,
}

impl Writer {
    fn push(&mut self, s: String) {
        self.lines.push(s);
    }
    fn fword(&mut self, f: f64) -> String {
        if (f - self.feed).abs() > 0.05 {
            self.feed = f;
            format!(" F{}", f3(f.round()))
        } else {
            String::new()
        }
    }
    fn axes(&self, p: P3) -> String {
        let mut s = String::new();
        if !self.known || (p.x - self.pos.x).abs() > 1e-7 {
            s += &format!(" X{}", f3(p.x));
        }
        if !self.known || (p.y - self.pos.y).abs() > 1e-7 {
            s += &format!(" Y{}", f3(p.y));
        }
        if !self.known || (p.z - self.pos.z).abs() > 1e-7 {
            s += &format!(" Z{}", f3(p.z));
        }
        s
    }
    fn rapid(&mut self, p: P3) {
        if !self.known {
            // erste Bewegung: zuerst Z hoch, dann XY – nie schräg aus unbekannter Lage
            self.push(format!("G0 Z{}", f3(p.z)));
            self.push(format!("G0 X{} Y{}", f3(p.x), f3(p.y)));
            self.pos = p;
            self.known = true;
            return;
        }
        let a = self.axes(p);
        if !a.is_empty() {
            self.push(format!("G0{}", a));
        }
        self.pos = p;
        self.known = true;
    }
    fn line(&mut self, p: P3, f: f64) {
        let a = self.axes(p);
        if !a.is_empty() {
            let fw = self.fword(f);
            self.push(format!("G1{}{}", a, fw));
        }
        self.pos = p;
    }
    fn arc(&mut self, to: P3, c: P, ccw: bool, f: f64) {
        let i = c.x - self.pos.x;
        let j = c.y - self.pos.y;
        let mut s = format!("{}", if ccw { "G3" } else { "G2" });
        // Bei Vollkreisen müssen X/Y trotzdem stehen
        s += &format!(" X{} Y{}", f3(to.x), f3(to.y));
        if (to.z - self.pos.z).abs() > 1e-7 {
            s += &format!(" Z{}", f3(to.z));
        }
        s += &format!(" I{} J{}", f4(i), f4(j));
        s += &self.fword(f);
        self.push(s);
        self.pos = to;
    }
}

/// Bögen in Punktfolgen erkennen
fn fit_and_write(w: &mut Writer, pts: &[P3], f: f64, tol: f64) {
    // pts[0] = aktuelle Position
    let n = pts.len();
    let mut i = 0;
    while i + 1 < n {
        let mut best: Option<(usize, P, bool)> = None;
        let mut j = i + 3;
        while j < n && j - i <= 400 {
            match check_arc(&pts[i..=j], tol) {
                Some((c, ccw)) => {
                    best = Some((j, c, ccw));
                    j += 1;
                }
                None => break,
            }
        }
        if let Some((j, c, ccw)) = best {
            w.arc(pts[j], c, ccw, f);
            i = j;
        } else {
            w.line(pts[i + 1], f);
            i += 1;
        }
    }
}

fn check_arc(p: &[P3], tol: f64) -> Option<(P, bool)> {
    let n = p.len();
    let a = p[0].xy();
    let b = p[n / 2].xy();
    let e = p[n - 1].xy();
    let (c, r) = circumcircle(a, b, e)?;
    if !(0.05..=2000.0).contains(&r) {
        return None;
    }
    // Richtung und Winkel
    let mut sweep = 0.0;
    let mut sign = 0.0;
    let mut angs = Vec::with_capacity(n);
    angs.push(0.0);
    for k in 1..n {
        let q0 = p[k - 1].xy();
        let q1 = p[k].xy();
        if (q1.dist(c) - r).abs() > tol {
            return None;
        }
        let chord = q0.dist(q1);
        if chord < 1e-6 {
            return None;
        }
        // Sehnenpfeil: Abweichung Polygon <-> Bogen
        let sag = r - (r * r - chord * chord / 4.0).max(0.0).sqrt();
        if sag > tol {
            return None;
        }
        let cr = q0.sub(c).cross(q1.sub(c));
        let s = cr.signum();
        if sign == 0.0 {
            sign = s;
        } else if s != sign {
            return None;
        }
        let da = 2.0 * (chord / (2.0 * r)).min(1.0).asin();
        sweep += da;
        angs.push(sweep);
    }
    if sweep > 1.9 * std::f64::consts::PI || sweep < 0.02 {
        return None;
    }
    // Z muss linear mit dem Winkel laufen (Helix) oder konstant sein
    let z0 = p[0].z;
    let z1 = p[n - 1].z;
    for k in 0..n {
        let zz = z0 + (z1 - z0) * angs[k] / sweep;
        if (p[k].z - zz).abs() > tol {
            return None;
        }
    }
    Some((c, sign > 0.0))
}

pub struct Output {
    /// (Name-Zusatz, G-Code)
    pub files: Vec<(String, String)>,
}

fn header(title: &str) -> Vec<String> {
    vec![
        format!("({})", sanitize(title)),
        "(erzeugt mit Chiply)".into(),
        "G90 G94 G17 G21".into(),
    ]
}

pub fn write(moves: &[Mv], s: &Settings, title: &str) -> Output {
    let mut files: Vec<(String, Vec<String>)> = Vec::new();
    let mut w = Writer { lines: header(title), pos: P3::new(0.0, 0.0, 0.0), feed: -1.0, known: false };
    let mut label = String::new();
    let mut first_tool = true;
    let mut i = 0;
    while i < moves.len() {
        match &moves[i] {
            Mv::Rapid(p) => w.rapid(*p),
            Mv::Feed { .. } => {
                // zusammenhängende Vorschubfolge mit gleichem F sammeln
                let Mv::Feed { f, .. } = moves[i] else { unreachable!() };
                let mut pts = vec![w.pos];
                let mut j = i;
                while j < moves.len() {
                    if let Mv::Feed { to, f: f2 } = moves[j] {
                        if (f2 - f).abs() < 1e-9 {
                            pts.push(to);
                            j += 1;
                            continue;
                        }
                    }
                    break;
                }
                if s.arc_fit && w.known {
                    fit_and_write(&mut w, &pts, f, s.arc_tol.max(0.002));
                } else {
                    for p in &pts[1..] {
                        w.line(*p, f);
                    }
                }
                i = j;
                continue;
            }
            Mv::Arc { to, c, ccw, f } => w.arc(*to, *c, *ccw, *f),
            Mv::Comment(t) => w.push(format!("({})", sanitize(t))),
            Mv::ToolChange(t) => match s.tool_change {
                ToolChangeMode::M6 => {
                    if !first_tool {
                        w.push("M5".into());
                    }
                    w.push(format!("(Werkzeug: {})", sanitize(&t.label())));
                    w.push(format!("T{} M6", t.id));
                    w.feed = -1.0;
                }
                ToolChangeMode::M0 => {
                    if first_tool {
                        w.push(format!("(Werkzeug: {})", sanitize(&t.label())));
                    } else {
                        w.push("M5".into());
                        w.push(format!("(Werkzeug wechseln: {} - danach Z neu nullen)", sanitize(&t.label())));
                        w.push("M0".into());
                    }
                }
                ToolChangeMode::Dateien => {
                    if !first_tool {
                        w.push("M5".into());
                        w.push("M30".into());
                        let lines = std::mem::replace(&mut w.lines, header(title));
                        files.push((label.clone(), lines));
                        w.known = false;
                        w.feed = -1.0;
                    }
                    label = format!("T{}", t.id);
                    w.push(format!("(Werkzeug: {})", sanitize(&t.label())));
                }
            },
            Mv::Spindle { rpm, delay } => {
                w.push(format!("S{} M3", f3(rpm.round())));
                if *delay > 0.0 {
                    w.push(format!("G4 P{}", f3(*delay)));
                }
            }
            Mv::SpindleOff => w.push("M5".into()),
            Mv::Dwell(d) => w.push(format!("G4 P{}", f3(*d))),
            Mv::OpStart(_) => {}
        }
        if let Mv::ToolChange(_) = &moves[i] {
            first_tool = false;
        }
        i += 1;
    }
    w.push("M5".into());
    w.push("M30".into());
    files.push((label, w.lines));
    let est = s.target == Target::Estlcam;
    Output {
        files: files
            .into_iter()
            .map(|(l, v)| {
                let code = v.join("\n") + "\n";
                (l, if est { to_estlcam(&code) } else { code })
            })
            .collect(),
    }
}

/// G-Code für das Estlcam-Steuerprogramm umschreiben.
/// Estlcam versteht laut Hersteller nur G00–G03 (je Zeile ein G-Wort, immer ausgeschrieben, Bögen nur mit I/J,
/// keine Vollkreise), M00/M01/M03/M05/M06/M08–M11 (je Zeile ein M-Wort), S, F und Kommentare in Klammern.
pub fn to_estlcam(code: &str) -> String {
    let mut out: Vec<String> = vec!["(fuer das Estlcam-Steuerprogramm - nur G00-G03, M00/M03/M05/M06)".into()];
    let (mut x, mut y, mut z) = (0.0f64, 0.0f64, 0.0f64);
    let num = |line: &str, c: char| -> Option<f64> {
        let u = line.to_uppercase();
        let mut it = u.split(|ch: char| ch.is_whitespace());
        it.find_map(|w| w.strip_prefix(c).and_then(|v| v.replace(',', ".").parse::<f64>().ok()))
    };
    let f = |v: f64| -> String {
        let s = format!("{:.4}", v);
        let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        if s == "-0" { "0".into() } else { s }
    };
    for raw in code.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('(') {
            out.push(line.to_string());
            continue;
        }
        let u = line.to_uppercase();
        let first = u.split_whitespace().next().unwrap_or("");
        match first {
            // Modus-Befehle: Estlcam arbeitet immer absolut in mm/XY – weglassen
            "G90" | "G94" | "G17" | "G21" | "G54" => continue,
            "M30" | "M2" => continue,
            _ => {}
        }
        if first.starts_with("G4") {
            // Verweilen kennt Estlcam nicht – die Hochlaufzeit der Spindel wird in Estlcam eingestellt
            out.push("(Verweilzeit entfernt - Spindel-Hochlaufzeit in Estlcam einstellen)".into());
            continue;
        }
        if u.contains("M6") && u.starts_with('T') {
            let t = first.trim_start_matches('T');
            out.push(format!("(Werkzeugwechsel auf T{})", t));
            out.push("M06".into());
            continue;
        }
        if first.starts_with('S') && u.contains("M3") {
            out.push(format!("M03 {}", first));
            continue;
        }
        if first == "M5" {
            out.push("M05".into());
            continue;
        }
        if first == "M0" {
            out.push("M00".into());
            continue;
        }
        let g = match first {
            "G0" | "G00" => Some(0),
            "G1" | "G01" => Some(1),
            "G2" | "G02" => Some(2),
            "G3" | "G03" => Some(3),
            _ => None,
        };
        let Some(g) = g else {
            out.push(line.to_string());
            continue;
        };
        let nx = num(line, 'X').unwrap_or(x);
        let ny = num(line, 'Y').unwrap_or(y);
        let nz = num(line, 'Z').unwrap_or(z);
        let feed = num(line, 'F');
        let fw = feed.map(|v| format!(" F{}", f(v))).unwrap_or_default();
        if g >= 2 {
            let i = num(line, 'I').unwrap_or(0.0);
            let j = num(line, 'J').unwrap_or(0.0);
            let gw = if g == 2 { "G02" } else { "G03" };
            if (nx - x).abs() < 1e-6 && (ny - y).abs() < 1e-6 {
                // Vollkreis in zwei Halbkreise teilen
                let (cx, cy) = (x + i, y + j);
                let (mx, my) = (2.0 * cx - x, 2.0 * cy - y);
                let mz = 0.5 * (z + nz);
                out.push(format!("{} X{} Y{} Z{} I{} J{}{}", gw, f(mx), f(my), f(mz), f(i), f(j), fw));
                out.push(format!("{} X{} Y{} Z{} I{} J{}", gw, f(nx), f(ny), f(nz), f(cx - mx), f(cy - my)));
            } else {
                let zw = if (nz - z).abs() > 1e-9 { format!(" Z{}", f(nz)) } else { String::new() };
                out.push(format!("{} X{} Y{}{} I{} J{}{}", gw, f(nx), f(ny), zw, f(i), f(j), fw));
            }
        } else {
            let mut s = if g == 0 { "G00".to_string() } else { "G01".to_string() };
            for (c, v, old) in [('X', nx, x), ('Y', ny, y), ('Z', nz, z)] {
                if num(line, c).is_some() || (v - old).abs() > 1e-9 {
                    s += &format!(" {}{}", c, f(v));
                }
            }
            out.push(s + &fw);
        }
        x = nx;
        y = ny;
        z = nz;
    }
    if out.last().map(|l| l != "M05").unwrap_or(true) {
        out.push("M05".into());
    }
    out.join("\n") + "\n"
}

// ---------------------------------------------------------------------------
// Einfacher Parser für Vorschau, Prüfung und Sender
// ---------------------------------------------------------------------------

pub struct Parsed {
    pub segs: Vec<PreviewSeg>,
    /// Zeilennummer (0-basiert) je Segment
    pub seg_line: Vec<usize>,
    pub errors: Vec<String>,
}

fn words(line: &str) -> Vec<(char, f64)> {
    // Kommentare entfernen
    let mut s = String::new();
    let mut depth = 0;
    for ch in line.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            ';' if depth == 0 => break,
            c if depth == 0 => s.push(c),
            _ => {}
        }
    }
    let s = s.to_uppercase();
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < b.len() && ((b[j] as char).is_ascii_digit() || b[j] == b'.' || b[j] == b'-' || b[j] == b'+' || b[j] == b' ') {
                j += 1;
            }
            let num: String = s[i + 1..j].chars().filter(|c| *c != ' ').collect();
            if let Ok(v) = num.parse::<f64>() {
                out.push((c, v));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

pub fn parse(text: &str) -> Parsed {
    let mut segs = Vec::new();
    let mut seg_line = Vec::new();
    let mut errors = Vec::new();
    let mut pos = P3::new(0.0, 0.0, 0.0);
    let mut motion = 0;
    let mut abs = true;
    let mut inch = false;
    for (ln, line) in text.lines().enumerate() {
        let ws = words(line);
        if ws.is_empty() {
            continue;
        }
        let mut target = pos;
        let mut has_axis = false;
        let mut ij = (0.0, 0.0);
        let mut has_ij = false;
        let mut skip_motion = false;
        for &(c, v) in &ws {
            match c {
                'G' => {
                    let g = (v * 10.0).round() as i32;
                    match g {
                        0 => motion = 0,
                        10 => motion = 1,
                        20 => motion = 2,
                        30 => motion = 3,
                        900 => abs = true,
                        910 => abs = false,
                        200 => inch = true,
                        210 => inch = false,
                        100 | 280 | 300 | 530 | 920 | 40 => skip_motion = true,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        let sc = if inch { 25.4 } else { 1.0 };
        for &(c, v) in &ws {
            let v = v * sc;
            match c {
                'X' => {
                    target.x = if abs { v } else { pos.x + v };
                    has_axis = true;
                }
                'Y' => {
                    target.y = if abs { v } else { pos.y + v };
                    has_axis = true;
                }
                'Z' => {
                    target.z = if abs { v } else { pos.z + v };
                    has_axis = true;
                }
                'I' => {
                    ij.0 = v;
                    has_ij = true;
                }
                'J' => {
                    ij.1 = v;
                    has_ij = true;
                }
                _ => {}
            }
        }
        if skip_motion || !has_axis {
            continue;
        }
        match motion {
            0 | 1 => {
                segs.push(PreviewSeg { a: pos, b: target, rapid: motion == 0, op: None });
                seg_line.push(ln);
            }
            2 | 3 => {
                if !has_ij {
                    errors.push(format!("Zeile {}: Bogen ohne I/J (R-Format wird nicht angezeigt)", ln + 1));
                } else {
                    let c = P::new(pos.x + ij.0, pos.y + ij.1);
                    let r0 = pos.xy().dist(c);
                    let r1 = target.xy().dist(c);
                    let dr = (r0 - r1).abs();
                    if dr > 0.005 && (dr > 0.5 || dr > 0.001 * r0) {
                        errors.push(format!("Zeile {}: Bogenradius passt nicht (Δ{:.4} mm) – grbl meldet error:33", ln + 1, dr));
                    }
                    for wv in arc3(pos, target, c, motion == 3, 0.02).windows(2) {
                        segs.push(PreviewSeg { a: wv[0], b: wv[1], rapid: false, op: None });
                        seg_line.push(ln);
                    }
                }
            }
            _ => {}
        }
        pos = target;
    }
    Parsed { segs, seg_line, errors }
}
