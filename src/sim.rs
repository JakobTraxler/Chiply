//! G-Code-Simulation Drehen: G-Code einlesen, Zeitachse, Materialabtrag im Halbschnitt.

use crate::geom::P;
use crate::lathe::{LTool, LToolKind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SKind {
    Rapid,
    Feed,
    Thread,
}

#[derive(Clone, Debug)]
pub struct SimSeg {
    /// (z, r)
    pub a: P,
    pub b: P,
    pub kind: SKind,
    pub line: usize,
    pub tool: u32,
    pub t0: f64,
    pub dur: f64,
    /// Bahnvorschub mm/min (Eilgang: Eilganggeschwindigkeit)
    pub feed: f64,
    /// Solldrehzahl (0 = Spindel aus); bei G96: Schnittgeschwindigkeit in `css`
    pub rpm: f64,
    pub ccw: bool,
    /// G96 aktiv: (vc m/min, max. Drehzahl)
    pub css: Option<(f64, f64)>,
}

impl SimSeg {
    /// Solldrehzahl an Position p (bei G96 abhängig vom Durchmesser)
    pub fn rpm_at(&self, p: P) -> f64 {
        match self.css {
            Some((vc, max)) if self.rpm > 0.0 => {
                let d = (2.0 * p.y).abs().max(0.01);
                let n = vc * 1000.0 / (std::f64::consts::PI * d);
                if max > 0.0 {
                    n.min(max)
                } else {
                    n
                }
            }
            _ => self.rpm,
        }
    }
}

pub struct SimProgram {
    pub segs: Vec<SimSeg>,
    pub lines: Vec<String>,
    pub total: f64,
    pub errors: Vec<String>,
}

fn words(line: &str) -> Vec<(char, f64)> {
    let mut s = String::new();
    let mut depth = 0;
    for ch in line.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            ';' if depth == 0 => break,
            c if depth == 0 => s.push(c.to_ascii_uppercase()),
            _ => {}
        }
    }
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

/// G-Code einer Drehmaschine einlesen (G7 Durchmesser / G8 Radius, G0/G1/G33)
pub fn parse(code: &str, rapid: f64, start: P) -> SimProgram {
    let mut segs = Vec::new();
    let mut errors = Vec::new();
    let mut pos = start;
    let mut motion = 0;
    let mut diameter = true;
    let mut abs = true;
    let mut feed = 100.0;
    let mut rpm = 500.0;
    let mut css = false;
    let mut vc = 0.0;
    let mut css_max = 0.0;
    let mut spin_on = false;
    let mut ccw = false;
    let mut tool = 0u32;
    let mut t = 0.0;
    let lines: Vec<String> = code.lines().map(|s| s.to_string()).collect();
    for (ln, line) in lines.iter().enumerate() {
        let ws = words(line);
        if ws.is_empty() {
            continue;
        }
        let mut k = None;
        let mut tgt = pos;
        let mut has = false;
        let mut skip = false;
        for &(c, v) in &ws {
            match c {
                'G' => match (v * 10.0).round() as i32 {
                    0 => motion = 0,
                    10 => motion = 1,
                    330 => motion = 33,
                    70 => diameter = true,
                    80 => diameter = false,
                    900 => abs = true,
                    910 => abs = false,
                    960 => css = true,
                    970 => css = false,
                    40 => {
                        if let Some(p) = ws.iter().find(|w| w.0 == 'P') {
                            t += p.1;
                        }
                        skip = true;
                    }
                    100 | 280 | 300 | 530 | 920 => skip = true,
                    _ => {}
                },
                'F' => feed = v.max(0.001),
                'S' => {
                    if css {
                        vc = v;
                    } else {
                        rpm = v.max(1.0);
                    }
                }
                'D' if css => css_max = v,
                'M' => match v.round() as i32 {
                    3 => {
                        spin_on = true;
                        ccw = false;
                    }
                    4 => {
                        spin_on = true;
                        ccw = true;
                    }
                    5 | 30 | 2 => spin_on = false,
                    _ => {}
                },
                'T' => tool = v as u32,
                'K' => k = Some(v),
                _ => {}
            }
        }
        for &(c, v) in &ws {
            match c {
                'X' => {
                    let r = if diameter { v / 2.0 } else { v };
                    tgt.y = if abs { r } else { pos.y + r };
                    has = true;
                }
                'Z' => {
                    tgt.x = if abs { v } else { pos.x + v };
                    has = true;
                }
                _ => {}
            }
        }
        if skip || !has {
            continue;
        }
        let len = pos.dist(tgt);
        let (kind, dur) = match motion {
            0 => (SKind::Rapid, len / rapid.max(1.0) * 60.0),
            1 => (SKind::Feed, len / feed * 60.0),
            33 => {
                let pitch = k.unwrap_or(1.0).max(0.001);
                (SKind::Thread, len / (pitch * rpm) * 60.0)
            }
            _ => {
                errors.push(format!("Zeile {}: Bewegungsart wird nicht simuliert", ln + 1));
                (SKind::Feed, len / feed * 60.0)
            }
        };
        if len > 1e-9 {
            let fv = match kind {
                SKind::Rapid => rapid,
                SKind::Feed => feed,
                SKind::Thread => k.unwrap_or(1.0) * rpm,
            };
            segs.push(SimSeg {
                a: pos,
                b: tgt,
                kind,
                line: ln,
                tool,
                t0: t,
                dur,
                feed: fv,
                rpm: if spin_on { rpm } else { 0.0 },
                ccw,
                css: if css { Some((vc, css_max)) } else { None },
            });
            t += dur;
        }
        pos = tgt;
    }
    SimProgram { segs, lines, total: t, errors }
}

impl SimProgram {
    /// Index des Segments zum Zeitpunkt t und Position
    pub fn at(&self, t: f64) -> Option<(usize, P)> {
        if self.segs.is_empty() {
            return None;
        }
        let i = match self.segs.binary_search_by(|s| s.t0.partial_cmp(&t).unwrap()) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let s = &self.segs[i];
        let f = if s.dur > 0.0 { ((t - s.t0) / s.dur).clamp(0.0, 1.0) } else { 1.0 };
        Some((i, s.a.lerp(s.b, f)))
    }
}

/// Halbschnitt des Rohteils als Raster
pub struct StockGrid {
    pub z0: f64,
    pub z1: f64,
    pub rmax: f64,
    pub cell: f64,
    pub nz: usize,
    pub nr: usize,
    pub cells: Vec<u8>,
    pub stamped_until: f64,
    pub dirty: bool,
    /// abgetragenes Volumen in mm³ (für die Leistungsabschätzung)
    pub removed: f64,
}

impl StockGrid {
    pub fn new(z0: f64, z1: f64, r_in: f64, r_out: f64) -> Self {
        Self::with_res(z0, z1, r_in, r_out, 1400.0)
    }
    /// gröberes Raster (z. B. 350 Zellen über die größte Ausdehnung) für schnelle Berechnungen
    pub fn with_res(z0: f64, z1: f64, r_in: f64, r_out: f64, res: f64) -> Self {
        let span = (z1 - z0).max(1.0).max(r_out * 2.0);
        let cell = (span / res).max(0.01);
        let nz = ((z1 - z0) / cell).ceil() as usize + 1;
        let rmax = r_out + 2.0;
        let nr = (rmax / cell).ceil() as usize + 1;
        let mut cells = vec![0u8; nz * nr];
        for j in 0..nr {
            let r = (j as f64 + 0.5) * cell;
            if r >= r_in && r <= r_out {
                for i in 0..nz {
                    cells[j * nz + i] = 1;
                }
            }
        }
        StockGrid { z0, z1, rmax, cell, nz, nr, cells, stamped_until: 0.0, dirty: true, removed: 0.0 }
    }

    fn clear_box(&mut self, za: f64, zb: f64, ra: f64, rb: f64, circle: Option<(P, f64)>) {
        let i0 = (((za.min(zb) - self.z0) / self.cell).floor().max(0.0)) as usize;
        let i1 = ((((za.max(zb) - self.z0) / self.cell).ceil()) as isize).clamp(0, self.nz as isize - 1) as usize;
        let j0 = ((ra.min(rb) / self.cell).floor().max(0.0)) as usize;
        let j1 = (((ra.max(rb) / self.cell).ceil()) as isize).clamp(0, self.nr as isize - 1) as usize;
        if i0 > i1 || j0 > j1 || i0 >= self.nz {
            return;
        }
        for j in j0..=j1 {
            let r = (j as f64 + 0.5) * self.cell;
            for i in i0..=i1 {
                let z = self.z0 + (i as f64 + 0.5) * self.cell;
                if let Some((c, rad)) = circle {
                    if (z - c.x).powi(2) + (r - c.y).powi(2) > rad * rad {
                        continue;
                    }
                } else if z < za.min(zb) || z > za.max(zb) || r < ra.min(rb) || r > ra.max(rb) {
                    continue;
                }
                let k = j * self.nz + i;
                if self.cells[k] != 0 {
                    self.cells[k] = 0;
                    self.dirty = true;
                    self.removed += 2.0 * std::f64::consts::PI * r * self.cell * self.cell;
                }
            }
        }
    }

    /// Werkzeugform an der Spitzenposition p abtragen
    pub fn stamp(&mut self, tool: Option<&LTool>, p: P) {
        let big = self.rmax + 5.0;
        match tool.map(|t| t.kind) {
            Some(LToolKind::Aussen) | None => {
                let rn = tool.map(|t| t.nose_r).unwrap_or(0.4).max(0.15);
                let off = tool.map(|t| t.nose_offset()).unwrap_or(P::new(rn, rn));
                let c = P::new(p.x + off.x, p.y + off.y);
                self.clear_box(c.x - rn, c.x + rn, c.y - rn, c.y + rn, Some((c, rn)));
                self.clear_box(c.x - rn, c.x + rn, c.y, big, None);
            }
            Some(LToolKind::Innen) => {
                let rn = tool.map(|t| t.nose_r).unwrap_or(0.4).max(0.15);
                let off = tool.map(|t| t.nose_offset()).unwrap_or(P::new(rn, -rn));
                let c = P::new(p.x + off.x, p.y + off.y);
                self.clear_box(c.x - rn, c.x + rn, c.y - rn, c.y + rn, Some((c, rn)));
                self.clear_box(c.x - rn, c.x + rn, 0.0, c.y, None);
            }
            Some(LToolKind::Stech) => {
                let w = tool.map(|t| t.width).unwrap_or(2.0);
                self.clear_box(p.x, p.x + w, p.y, big, None);
            }
            Some(LToolKind::Bohrer) => {
                let r = tool.map(|t| t.diameter / 2.0).unwrap_or(2.5);
                // Spitze als Kegel (Spitzenwinkel), dahinter voller Ø
                let ang = tool.map(|t| t.tip_angle).filter(|a| *a > 1.0 && *a < 179.0).unwrap_or(118.0);
                let tip_len = r / (ang / 2.0).to_radians().tan();
                let n = ((tip_len / self.cell).ceil() as usize).clamp(1, 400);
                for k in 0..n {
                    let z1 = p.x + tip_len * k as f64 / n as f64;
                    let z2 = p.x + tip_len * (k + 1) as f64 / n as f64;
                    let rr = r * (k + 1) as f64 / n as f64;
                    self.clear_box(z1, z2, 0.0, rr, None);
                }
                self.clear_box(p.x + tip_len, p.x + 1000.0, 0.0, r, None);
            }
            Some(LToolKind::GewindeAussen) => {
                self.clear_box(p.x - 0.15, p.x + 0.15, p.y, big, None);
            }
            Some(LToolKind::GewindeInnen) => {
                self.clear_box(p.x - 0.15, p.x + 0.15, 0.0, p.y, None);
            }
        }
    }

    /// Liegt in diesem Bereich noch Material? (Rand um `m` geschrumpft)
    fn any_box(&self, za: f64, zb: f64, ra: f64, rb: f64, circle: Option<(P, f64)>, m: f64) -> bool {
        let (za, zb) = (za.min(zb) + m, za.max(zb) - m);
        let (ra, rb) = (ra.min(rb) + m, ra.max(rb) - m);
        if za > zb || ra > rb {
            return false;
        }
        let i0 = (((za - self.z0) / self.cell).floor().max(0.0)) as usize;
        let i1 = ((((zb - self.z0) / self.cell).ceil()) as isize).clamp(-1, self.nz as isize - 1);
        let j0 = ((ra.max(0.0) / self.cell).floor().max(0.0)) as usize;
        let j1 = (((rb / self.cell).ceil()) as isize).clamp(-1, self.nr as isize - 1);
        if i1 < 0 || j1 < 0 {
            return false;
        }
        for j in j0..=(j1 as usize) {
            let r = (j as f64 + 0.5) * self.cell;
            for i in i0..=(i1 as usize) {
                let z = self.z0 + (i as f64 + 0.5) * self.cell;
                if let Some((c, rad)) = circle {
                    if (z - c.x).powi(2) + (r - c.y).powi(2) > (rad - m).max(0.0).powi(2) {
                        continue;
                    }
                } else if z < za || z > zb || r < ra || r > rb {
                    continue;
                }
                if self.cells[j * self.nz + i] != 0 {
                    return true;
                }
            }
        }
        false
    }

    /// Material an (z, r)?
    pub fn at(&self, z: f64, r: f64) -> bool {
        let i = ((z - self.z0) / self.cell).floor();
        let j = (r / self.cell).floor();
        if i < 0.0 || j < 0.0 || i >= self.nz as f64 || j >= self.nr as f64 {
            return false;
        }
        self.cells[j as usize * self.nz + i as usize] != 0
    }

    /// Bohrstange: berührt der Stangenrücken (nicht die Schneide) Material?
    pub fn bar_hits(&self, tool: &LTool, p: P) -> bool {
        if tool.kind != LToolKind::Innen {
            return false;
        }
        let m = self.cell * 1.5;
        let rn = tool.nose_r.max(0.15);
        let off = tool.nose_offset();
        let c = P::new(p.x + off.x, p.y + off.y);
        let tw = if tool.total_width() > 0.0 { tool.total_width() } else { 8.0 };
        let back = c.y - tw;
        // nur der Teil jenseits der Achse (gegenüberliegende Wand)
        back < 0.0 && self.any_box(c.x - rn, c.x + 1000.0, 0.0, (-back).min(c.y - rn - 0.05).max(0.0), None, m)
    }

    /// Würde das Werkzeug an der Spitzenposition p Material berühren? (für Eilgang-Prüfung)
    pub fn hits(&self, tool: Option<&LTool>, p: P) -> bool {
        let m = self.cell * 1.5;
        let big = self.rmax + 5.0;
        match tool.map(|t| t.kind) {
            Some(LToolKind::Aussen) | None => {
                let rn = tool.map(|t| t.nose_r).unwrap_or(0.4).max(0.15);
                let off = tool.map(|t| t.nose_offset()).unwrap_or(P::new(rn, rn));
                let c = P::new(p.x + off.x, p.y + off.y);
                self.any_box(c.x - rn, c.x + rn, c.y - rn, c.y + rn, Some((c, rn)), m) || self.any_box(c.x - rn, c.x + rn, c.y, big, None, m)
            }
            Some(LToolKind::Innen) => {
                let rn = tool.map(|t| t.nose_r).unwrap_or(0.4).max(0.15);
                let off = tool.map(|t| t.nose_offset()).unwrap_or(P::new(rn, -rn));
                let c = P::new(p.x + off.x, p.y + off.y);
                // Bohrstange: Schneide bei c.y, Rücken der Stange bei c.y − Gesamtbreite. Liegt der Rücken
                // jenseits der Achse, reicht die Stange dort bis zum Radius |c.y − Breite|.
                let tw = tool.map(|t| t.total_width()).filter(|w| *w > 0.0).unwrap_or(8.0);
                let back = c.y - tw;
                let (r_lo, r_hi) = if back < 0.0 { (0.0, (c.y - rn).max(-back)) } else { (back, c.y - rn) };
                self.any_box(c.x - rn, c.x + rn, c.y - rn, c.y + rn, Some((c, rn)), m)
                    || self.any_box(c.x - rn, c.x + 1000.0, r_lo, r_hi, None, m)
            }
            Some(LToolKind::Stech) => {
                let w = tool.map(|t| t.width).unwrap_or(2.0);
                self.any_box(p.x, p.x + w, p.y, big, None, m)
            }
            Some(LToolKind::Bohrer) => {
                let r = tool.map(|t| t.diameter / 2.0).unwrap_or(2.5);
                let ang = tool.map(|t| t.tip_angle).filter(|a| *a > 1.0 && *a < 179.0).unwrap_or(118.0);
                let tip_len = r / (ang / 2.0).to_radians().tan();
                let n = ((tip_len / self.cell).ceil() as usize).clamp(1, 400);
                (0..n).any(|k| {
                    let z1 = p.x + tip_len * k as f64 / n as f64;
                    let z2 = p.x + tip_len * (k + 1) as f64 / n as f64;
                    self.any_box(z1, z2, 0.0, r * k as f64 / n as f64, None, m)
                }) || self.any_box(p.x + tip_len, p.x + 1000.0, 0.0, r, None, m)
            }
            Some(LToolKind::GewindeAussen) => self.any_box(p.x - 0.15, p.x + 0.15, p.y, big, None, m),
            Some(LToolKind::GewindeInnen) => self.any_box(p.x - 0.15, p.x + 0.15, 0.0, p.y, None, m),
        }
    }

    /// Alle Segmente bis Zeitpunkt t abtragen (inkrementell)
    pub fn advance(&mut self, prog: &SimProgram, tools: &[LTool], t: f64) {
        if t < self.stamped_until - 1e-9 {
            return; // Rücksprung: Aufrufer muss neu anlegen
        }
        let from = self.stamped_until;
        for s in &prog.segs {
            if s.t0 + s.dur < from - 1e-12 || s.t0 > t {
                continue;
            }
            if s.kind == SKind::Rapid {
                continue;
            }
            let f0 = if s.dur > 0.0 { ((from - s.t0) / s.dur).clamp(0.0, 1.0) } else { 0.0 };
            let f1 = if s.dur > 0.0 { ((t - s.t0) / s.dur).clamp(0.0, 1.0) } else { 1.0 };
            let a = s.a.lerp(s.b, f0);
            let b = s.a.lerp(s.b, f1);
            let tool = tools.iter().find(|x| x.id == s.tool);
            let n = ((a.dist(b) / (self.cell * 0.7)).ceil() as usize).max(1);
            for k in 0..=n {
                self.stamp(tool, a.lerp(b, k as f64 / n as f64));
            }
        }
        self.stamped_until = t;
    }

    /// Abgetragenes Volumen (mm³, aufsummiert) am Ende jedes Satzes – für die Leistungsabschätzung
    pub fn removal_profile(mut self, prog: &SimProgram, tools: &[LTool]) -> Vec<f64> {
        let mut out = Vec::with_capacity(prog.segs.len());
        for s in &prog.segs {
            if s.kind != SKind::Rapid {
                let tool = tools.iter().find(|x| x.id == s.tool);
                let n = ((s.a.dist(s.b) / (self.cell * 0.7)).ceil() as usize).max(1);
                for k in 0..=n {
                    self.stamp(tool, s.a.lerp(s.b, k as f64 / n as f64));
                }
            }
            out.push(self.removed);
        }
        out
    }

    /// Maske „gehört zum Fertigteil“ je Zelle
    pub fn part_mask(&self, inside: &dyn Fn(P) -> bool) -> Vec<bool> {
        let mut m = vec![false; self.nz * self.nr];
        for j in 0..self.nr {
            for i in 0..self.nz {
                let z = self.z0 + (i as f64 + 0.5) * self.cell;
                let r = (j as f64 + 0.5) * self.cell;
                m[j * self.nz + i] = inside(P::new(z, r));
            }
        }
        m
    }

    pub fn image(&self, mask: &[bool]) -> egui::ColorImage {
        let mut img = egui::ColorImage::new([self.nz, self.nr], vec![egui::Color32::TRANSPARENT; self.nz * self.nr]);
        for j in 0..self.nr {
            let row = self.nr - 1 - j; // oben = großer Radius
            for i in 0..self.nz {
                if self.cells[j * self.nz + i] != 0 {
                    // Fertigteil golden mit Schraffur, Restmaterial kupferbraun
                    let col = if mask.get(j * self.nz + i).copied().unwrap_or(false) {
                        if (i + row) % 9 < 2 { egui::Color32::from_rgb(178, 136, 52) } else { egui::Color32::from_rgb(222, 178, 84) }
                    } else {
                        egui::Color32::from_rgb(158, 92, 58)
                    };
                    img.pixels[row * self.nz + i] = col;
                }
            }
        }
        img
    }
}


/// Zerspanleistung an der Spindel (kW) um Zeitpunkt t: kc · Zeitspanvolumen / Wirkungsgrad.
/// Gemittelt über `w` Sekunden, damit kurze Sätze nicht springen.
pub fn power_at(prog: &SimProgram, vcum: &[f64], t: f64, w: f64, kc: f64, eta: f64) -> f64 {
    if vcum.len() != prog.segs.len() || prog.segs.is_empty() {
        return 0.0;
    }
    let vol = |t: f64| -> f64 {
        // Satz suchen (binär nach t0)
        let segs = &prog.segs;
        let i = match segs.binary_search_by(|s| s.t0.partial_cmp(&t).unwrap_or(std::cmp::Ordering::Less)) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let s = &segs[i.min(segs.len() - 1)];
        let v0 = if i == 0 { 0.0 } else { vcum[i - 1] };
        let v1 = vcum[i.min(vcum.len() - 1)];
        let f = if s.dur > 0.0 { ((t - s.t0) / s.dur).clamp(0.0, 1.0) } else { 1.0 };
        if t < s.t0 { v0 } else { v0 + (v1 - v0) * f }
    };
    let ta = (t - w).max(0.0);
    let dt = (t - ta).max(1e-6);
    let q = (vol(t) - vol(ta)).max(0.0) / dt; // mm³/s
    kc * q * 1e-6 / eta.clamp(0.05, 1.0)
}


/// Material als Höhenfeld je z: zwischen `inner` (Bohrung) und `outer` (Außen-Ø).
/// Außen-Werkzeuge räumen immer alles über der Schneide weg, Innen-Werkzeuge alles darunter –
/// deshalb ist das exakt und ohne Rasterstufen (für die Leistungsabschätzung).
pub struct RadField {
    pub z0: f64,
    pub dz: f64,
    pub outer: Vec<f64>,
    pub inner: Vec<f64>,
    pub removed: f64,
}

impl RadField {
    pub fn new(z0: f64, z1: f64, r_in: f64, r_out: f64, face: f64) -> Self {
        let dz = 0.02;
        let n = (((z1 - z0) / dz).ceil() as usize).max(2);
        let mut f = RadField { z0, dz, outer: vec![r_out; n], inner: vec![r_in; n], removed: 0.0 };
        for i in 0..n {
            if f.z(i) > face {
                f.outer[i] = r_in;
            }
        }
        f
    }
    pub fn z(&self, i: usize) -> f64 {
        self.z0 + (i as f64 + 0.5) * self.dz
    }
    fn range(&self, a: f64, b: f64) -> std::ops::Range<usize> {
        let n = self.outer.len() as f64;
        let i0 = ((a - self.z0) / self.dz).floor().clamp(0.0, n) as usize;
        let i1 = ((b - self.z0) / self.dz).ceil().clamp(0.0, n) as usize;
        i0..i1
    }
    /// Außen: Material oberhalb `top(z)` entfernen
    fn cut_outer(&mut self, a: f64, b: f64, top: &dyn Fn(f64) -> f64) {
        for i in self.range(a, b) {
            let z = self.z(i);
            let t = top(z).max(self.inner[i]);
            if t < self.outer[i] {
                self.removed += std::f64::consts::PI * (self.outer[i] * self.outer[i] - t * t) * self.dz;
                self.outer[i] = t;
            }
        }
    }
    /// Innen: Material unterhalb `bot(z)` entfernen
    fn cut_inner(&mut self, a: f64, b: f64, bot: &dyn Fn(f64) -> f64) {
        for i in self.range(a, b) {
            let z = self.z(i);
            let t = bot(z).min(self.outer[i]);
            if t > self.inner[i] {
                self.removed += std::f64::consts::PI * (t * t - self.inner[i] * self.inner[i]) * self.dz;
                self.inner[i] = t;
            }
        }
    }
    pub fn stamp(&mut self, tool: Option<&LTool>, p: P) {
        match tool.map(|t| t.kind) {
            Some(LToolKind::Aussen) | None => {
                let rn = tool.map(|t| t.nose_r).unwrap_or(0.4).max(0.05);
                let off = tool.map(|t| t.nose_offset()).unwrap_or(P::new(rn, rn));
                let c = P::new(p.x + off.x, p.y + off.y);
                self.cut_outer(c.x - rn, c.x + rn, &|z| c.y - (rn * rn - (z - c.x) * (z - c.x)).max(0.0).sqrt());
            }
            Some(LToolKind::Innen) => {
                let rn = tool.map(|t| t.nose_r).unwrap_or(0.4).max(0.05);
                let off = tool.map(|t| t.nose_offset()).unwrap_or(P::new(rn, -rn));
                let c = P::new(p.x + off.x, p.y + off.y);
                self.cut_inner(c.x - rn, c.x + rn, &|z| c.y + (rn * rn - (z - c.x) * (z - c.x)).max(0.0).sqrt());
            }
            Some(LToolKind::Stech) => {
                let w = tool.map(|t| t.width).unwrap_or(2.0);
                self.cut_outer(p.x, p.x + w, &|_| p.y);
            }
            Some(LToolKind::Bohrer) => {
                let r = tool.map(|t| t.diameter / 2.0).unwrap_or(2.5);
                self.cut_inner(p.x, p.x + 10000.0, &|_| r);
            }
            Some(LToolKind::GewindeAussen) => {
                // Gewindeprofil: Dreieck mit Flankenwinkel
                let half = tool.map(|t| (t.flank_angle / 2.0).to_radians().tan()).unwrap_or(0.577);
                self.cut_outer(p.x - 3.0, p.x + 3.0, &|z| p.y + (z - p.x).abs() / half.max(0.05));
            }
            Some(LToolKind::GewindeInnen) => {
                let half = tool.map(|t| (t.flank_angle / 2.0).to_radians().tan()).unwrap_or(0.577);
                self.cut_inner(p.x - 3.0, p.x + 3.0, &|z| p.y - (z - p.x).abs() / half.max(0.05));
            }
        }
    }
    /// Abgetragenes Volumen (mm³, aufsummiert) am Ende jedes Satzes
    pub fn removal_profile(mut self, prog: &SimProgram, tools: &[LTool]) -> Vec<f64> {
        let mut out = Vec::with_capacity(prog.segs.len());
        for s in &prog.segs {
            if s.kind != SKind::Rapid {
                let tool = tools.iter().find(|x| x.id == s.tool);
                let n = ((s.a.dist(s.b) / 0.04).ceil() as usize).max(1);
                for k in 0..=n {
                    self.stamp(tool, s.a.lerp(s.b, k as f64 / n as f64));
                }
            }
            out.push(self.removed);
        }
        out
    }
}
