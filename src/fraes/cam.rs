//! Werkzeugwege erzeugen.

use std::sync::Arc;
use crate::fraes::geom::*;
use crate::fraes::laufweg::{order_items, order_points};
use crate::fraes::model::*;
use crate::fraes::raeumen::{adaptive, nachraeumen, nearest_s, nest_order, plan, rotate_to_point, route, spiral, troch_air, Ctx, Cut, Enter, Step};
use crate::fraes::thread;
use crate::fraes::vcarve;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct P3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl P3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        P3 { x, y, z }
    }
    pub fn xy(&self) -> P {
        P::new(self.x, self.y)
    }
    pub fn dist(&self, o: P3) -> f64 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2) + (self.z - o.z).powi(2)).sqrt()
    }
}

#[derive(Clone, Debug)]
pub enum Mv {
    Rapid(P3),
    Feed { to: P3, f: f64 },
    /// Kreisbogen / Helix in der XY-Ebene, Mittelpunkt absolut
    Arc { to: P3, c: P, ccw: bool, f: f64 },
    Comment(String),
    ToolChange(Tool),
    Spindle { rpm: f64, delay: f64 },
    SpindleOff,
    Dwell(f64),
    /// Markiert den Beginn einer Bearbeitung (Index in Project.ops)
    OpStart(usize),
}

/// Sammelt Bewegungen und merkt sich die aktuelle Position
pub struct Em {
    pub mv: Vec<Mv>,
    pub pos: P3,
    pub safe_z: f64,
    pub clearance: f64,
    /// Bearbeitung, die gerade erzeugt wird (Index in Project.ops)
    pub oi: usize,
    pub stege: Vec<Steg>,
}

/// Lage eines Haltestegs (für Anzeige und Verschieben)
#[derive(Clone, Copy, Debug)]
pub struct Steg {
    pub op: usize,
    pub contour: usize,
    /// Punkt auf der Kontur und Mitte der Bahn dort
    pub p: P,
    pub q: P,
    pub z: f64,
}

/// Kontur als Linienzug, auf der dieser Punkt liegt?
pub fn auf_kontur(c: &Contour, q: P) -> bool {
    let b = c.bbox();
    q.x > b.min.x - 0.1 && q.x < b.max.x + 0.1 && q.y > b.min.y - 0.1 && q.y < b.max.y + 0.1 && (0..c.pts.len()).any(|k| dist_point_seg(q, c.pts[k], c.pts[(k + 1) % c.pts.len()]) < 0.05)
}

/// nächster Punkt auf der Kontur
pub fn naechster(c: &Contour, q: P) -> P {
    let n = c.pts.len();
    let mut best = (f64::INFINITY, q);
    for k in 0..n {
        let (a, b) = (c.pts[k], c.pts[(k + 1) % n]);
        let d = b.sub(a);
        let l = d.dot(d);
        let t = if l > 1e-18 { (q.sub(a).dot(d) / l).clamp(0.0, 1.0) } else { 0.0 };
        let p = a.lerp(b, t);
        if p.dist(q) < best.0 {
            best = (p.dist(q), p);
        }
    }
    best.1
}

impl Em {
    pub fn new(safe_z: f64, clearance: f64) -> Self {
        Em { mv: Vec::new(), pos: P3::new(0.0, 0.0, safe_z), safe_z, clearance, oi: 0, stege: Vec::new() }
    }
    pub fn comment(&mut self, s: String) {
        self.mv.push(Mv::Comment(s));
    }
    pub fn rapid(&mut self, p: P3) {
        if p.dist(self.pos) > 1e-9 {
            self.mv.push(Mv::Rapid(p));
            self.pos = p;
        }
    }
    pub fn feed(&mut self, p: P3, f: f64) {
        if p.dist(self.pos) > 1e-9 {
            self.mv.push(Mv::Feed { to: p, f });
            self.pos = p;
        }
    }
    pub fn arc(&mut self, to: P3, c: P, ccw: bool, f: f64) {
        self.mv.push(Mv::Arc { to, c, ccw, f });
        self.pos = to;
    }
    pub fn retract_safe(&mut self) {
        if self.pos.z < self.safe_z - 1e-9 {
            self.rapid(P3::new(self.pos.x, self.pos.y, self.safe_z));
        }
    }
    /// Auf Sicherheitshöhe zur Position fahren und bis kurz über `z_air` absenken
    pub fn go_above_z(&mut self, p: P, z_air: f64) {
        let same_xy = self.pos.xy().dist(p) < 1e-6;
        if !same_xy {
            self.retract_safe();
            self.rapid(P3::new(p.x, p.y, self.pos.z.max(self.safe_z)));
        }
        if self.pos.z > z_air {
            self.rapid(P3::new(p.x, p.y, z_air));
        }
    }
    /// Zur Position über der Oberfläche (z_top + Sicherheitsabstand)
    pub fn go_above(&mut self, p: P, z_top: f64) {
        let za = z_top + self.clearance;
        self.go_above_z(p, za);
    }
    pub fn retract_clear(&mut self, z_top: f64) {
        let za = z_top + self.clearance;
        if self.pos.z < za {
            self.rapid(P3::new(self.pos.x, self.pos.y, za));
        }
    }
}

pub struct Program {
    pub moves: Vec<Mv>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
    pub stege: Vec<Steg>,
    /// so viele Teile haben Bearbeitungen
    pub teile: usize,
}

/// Tiefenstufen von z_top bis z_bottom
fn layers(z_top: f64, depth: f64, step: f64) -> Vec<f64> {
    let step = if step <= 0.0 { depth } else { step };
    let n = (depth / step - 1e-9).ceil().max(1.0) as usize;
    (1..=n).map(|i| z_top - depth * i as f64 / n as f64).collect()
}

/// Geschlossene Schleife mit Bogenlängen-Parametrisierung
pub struct LoopWalker<'a> {
    pub pts: &'a [P],
    pub cum: Vec<f64>,
    pub per: f64,
}

impl<'a> LoopWalker<'a> {
    pub fn new(pts: &'a [P]) -> Self {
        let n = pts.len();
        let mut cum = vec![0.0; n + 1];
        for i in 0..n {
            cum[i + 1] = cum[i] + pts[i].dist(pts[(i + 1) % n]);
        }
        let per = cum[n];
        LoopWalker { pts, cum, per }
    }
    pub fn at(&self, s: f64) -> P {
        let n = self.pts.len();
        let s = s.rem_euclid(self.per);
        // binäre Suche
        let i = match self.cum.binary_search_by(|v| v.partial_cmp(&s).unwrap()) {
            Ok(i) => i.min(n - 1),
            Err(i) => (i - 1).min(n - 1),
        };
        let l = self.cum[i + 1] - self.cum[i];
        let t = if l > 1e-12 { (s - self.cum[i]) / l } else { 0.0 };
        self.pts[i].lerp(self.pts[(i + 1) % n], t)
    }
    /// Bruchstellen (Eckpunkte) im Intervall (s0, s1)
    fn vertices_between(&self, s0: f64, s1: f64) -> Vec<f64> {
        let mut v = Vec::new();
        if self.per <= 0.0 {
            return v;
        }
        let k0 = (s0 / self.per).floor() as i64;
        let k1 = (s1 / self.per).floor() as i64;
        for k in k0..=k1 {
            let base = k as f64 * self.per;
            for c in &self.cum[..self.pts.len()] {
                let s = base + c;
                if s > s0 + 1e-9 && s < s1 - 1e-9 {
                    v.push(s);
                }
            }
        }
        v
    }
}

struct Tabs {
    /// Intervalle auf [0, per)
    spans: Vec<(f64, f64)>,
    z: f64,
    /// dreieckige Haltestege: Mitten, halbe Länge des flachen Stücks (Werkzeugradius), Länge der Schräge
    tri: bool,
    centers: Vec<f64>,
    flat: f64,
    slope: f64,
    zb: f64,
    /// alle Knickstellen (für die Zerlegung der Bahn)
    marks: Vec<f64>,
}

impl Tabs {
    fn none() -> Tabs {
        Tabs { spans: Vec::new(), z: f64::NEG_INFINITY, tri: false, centers: Vec::new(), flat: 0.0, slope: 1.0, zb: f64::NEG_INFINITY, marks: Vec::new() }
    }
    fn contains(&self, s: f64, per: f64) -> bool {
        let s = s.rem_euclid(per);
        self.spans.iter().any(|&(a, b)| {
            if a <= b {
                s > a && s < b
            } else {
                s > a || s < b
            }
        })
    }
    /// Höhe der Werkzeugspitze über einem dreieckigen Steg an der Stelle s (−∞ außerhalb)
    fn tri_z(&self, s: f64, per: f64) -> f64 {
        let mut best = f64::NEG_INFINITY;
        for &c in &self.centers {
            let mut d = (s - c).rem_euclid(per);
            if d > per / 2.0 {
                d = per - d;
            }
            let t = 1.0 - (d - self.flat).max(0.0) / self.slope.max(1e-6);
            if t > 0.0 {
                best = best.max(self.zb + (self.z - self.zb) * t.min(1.0));
            }
        }
        best
    }
    fn bounds_between(&self, s0: f64, s1: f64, per: f64) -> Vec<f64> {
        let mut v = Vec::new();
        let k0 = (s0 / per).floor() as i64;
        let k1 = (s1 / per).floor() as i64;
        for k in k0..=k1 {
            for &x in &self.marks {
                let s = k as f64 * per + x;
                if s > s0 + 1e-9 && s < s1 - 1e-9 {
                    v.push(s);
                }
            }
        }
        v
    }
}

/// Entlang der Schleife von s0 über `len` fahren; Z linear von z0 nach z1, Haltestege berücksichtigen
fn walk(em: &mut Em, w: &LoopWalker, s0: f64, len: f64, z0: f64, z1: f64, tabs: &Tabs, tool: &Tool) {
    walk_r(em, w, s0, len, z0, z1, tabs, tool, 0.0);
}

/// wie `walk`; `ramp` (Grad) = nach einem rechteckigen Haltesteg schräg hin und her eintauchen
#[allow(clippy::too_many_arguments)]
fn walk_r(em: &mut Em, w: &LoopWalker, s0: f64, len: f64, z0: f64, z1: f64, tabs: &Tabs, tool: &Tool, ramp: f64) {
    if len <= 1e-9 {
        return;
    }
    // schräg abwärts nie schneller in Z als der Eintauchvorschub
    let go = |em: &mut Em, p: P3| {
        let d = p.dist(em.pos);
        let dz = em.pos.z - p.z;
        let f = if dz > 1e-9 { tool.feed.min(tool.plunge * d / dz) } else { tool.feed };
        em.feed(p, f);
    };
    let s1 = s0 + len;
    let mut bps = w.vertices_between(s0, s1);
    let tab_b = tabs.bounds_between(s0, s1, w.per);
    bps.extend(tab_b.iter().copied());
    bps.push(s1);
    bps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let zbase = |s: f64| z0 + (z1 - z0) * ((s - s0) / len).clamp(0.0, 1.0);
    let has_tabs = !tabs.spans.is_empty();
    let mut prev_s = s0;
    for s in bps {
        if s - prev_s < 1e-9 && s < s1 - 1e-9 {
            continue;
        }
        let p = w.at(s);
        let zb = zbase(s);
        if has_tabs && tabs.tri {
            // dreieckiger Steg: Werkzeug fährt schräg darüber
            go(em, P3::new(p.x, p.y, zb.max(tabs.tri_z(s, w.per))));
        } else if has_tabs {
            let mid_in = tabs.contains((prev_s + s) / 2.0, w.per);
            let z_here = if mid_in { zb.max(tabs.z) } else { zb };
            // Steg-Grenze: senkrecht hoch
            if mid_in && em.pos.z < tabs.z - 1e-9 {
                em.feed(P3::new(em.pos.x, em.pos.y, tabs.z), tool.feed);
            }
            go(em, P3::new(p.x, p.y, z_here));
            let next_in = tabs.contains(s + 1e-6, w.per);
            if mid_in && !next_in && zb < tabs.z {
                // hinter dem Steg wieder hinunter: Rampe hin und zurück bis zum nächsten Steg
                let mut room = w.per;
                for &(a, _) in &tabs.spans {
                    let d = (a - s).rem_euclid(w.per);
                    if d > 1e-6 {
                        room = room.min(d);
                    }
                }
                if ramp > 0.1 && ramp < 89.0 && room > 0.5 {
                    let need = (tabs.z - zb) / ramp.to_radians().tan();
                    let reach = (need / 2.0).min(room);
                    let trips = (need / (2.0 * reach) - 1e-9).ceil().max(1.0) as usize;
                    let mut vs = w.vertices_between(s, s + reach);
                    vs.insert(0, s);
                    vs.push(s + reach);
                    let dz = (tabs.z - zb) / (2.0 * trips as f64 * reach);
                    for t in 0..trips {
                        let base = 2.0 * t as f64 * reach;
                        for v in &vs[1..] {
                            let q = w.at(*v);
                            go(em, P3::new(q.x, q.y, tabs.z - dz * (base + v - s)));
                        }
                        for v in vs.iter().rev().skip(1) {
                            let q = w.at(*v);
                            go(em, P3::new(q.x, q.y, tabs.z - dz * (base + 2.0 * reach - (v - s))));
                        }
                    }
                    go(em, P3::new(p.x, p.y, zb));
                } else {
                    em.feed(P3::new(p.x, p.y, zb), tool.plunge);
                }
            }
        } else {
            go(em, P3::new(p.x, p.y, zb));
        }
        prev_s = s;
    }
}

/// Geschlossene Schleife auf allen Tiefen fräsen (mit Rampe), Start bei loop[0]
#[allow(clippy::too_many_arguments)]
fn cut_loop_layers(em: &mut Em, lp: &[P], zs: &[f64], z_start: f64, tool: &Tool, ramp_deg: f64, durch: bool, tabs: &Tabs) {
    let w = LoopWalker::new(lp);
    if w.per < 1e-6 {
        return;
    }
    em.go_above(lp[0], z_start);
    em.feed(P3::new(lp[0].x, lp[0].y, z_start), tool.plunge);
    let mut s = 0.0;
    let mut zp = z_start;
    if let (true, Some(&grund)) = (durch && ramp_deg > 0.1, zs.last()) {
        // eine Schräge bis zum Grund: je Runde höchstens die Zustellung und nie steiler als eingestellt
        let runden = (zs.len() as f64).max((z_start - grund) / (w.per * ramp_deg.min(45.0).to_radians().tan()));
        walk_r(em, &w, 0.0, runden * w.per, z_start, grund, tabs, tool, ramp_deg);
        walk_r(em, &w, runden * w.per, w.per, grund, grund, tabs, tool, ramp_deg);
        return;
    }
    for &z in zs {
        if ramp_deg > 0.1 && ramp_deg < 89.0 {
            let len = (zp - z) / ramp_deg.to_radians().tan();
            walk(em, &w, s, len, zp, z, tabs, tool);
            s += len;
        } else {
            em.feed(P3::new(em.pos.x, em.pos.y, z), tool.plunge);
        }
        walk_r(em, &w, s, w.per, z, z, tabs, tool, ramp_deg);
        s += w.per;
        zp = z;
    }
}

/// Werkzeug mit den Werten für die Schlichtbahn
pub(super) fn fin_tool(t: &Tool) -> Tool {
    let mut f = t.clone();
    if t.fin_feed > 0.0 {
        f.feed = if t.max_feed > 0.0 { t.fin_feed.min(t.max_feed) } else { t.fin_feed };
    }
    f
}

/// Drehzahl fürs Schlichten umstellen bzw. zurück
pub(super) fn fin_speed(em: &mut Em, t: &Tool, on: bool) {
    if t.fin_rpm > 0.0 && (t.fin_rpm - t.rpm).abs() > 0.5 {
        let lim = |v: f64| if t.max_rpm > 0.0 { v.min(t.max_rpm) } else { v };
        em.retract_safe();
        em.mv.push(Mv::Spindle { rpm: lim(if on { t.fin_rpm } else { t.rpm }), delay: 1.0 });
    }
}

/// Schlichtbahn an der Wand: im schon freien Spalt (Breite `gap` = Schlichtzugabe) eintauchen,
/// über `lead` mm schräg an die Wand heran, eine Runde mit etwas Überlappung und schräg wieder weg.
/// `free` = Seite, auf der frei ist (+1 links der Fahrtrichtung, −1 rechts)
#[allow(clippy::too_many_arguments)]
fn finish_loop(em: &mut Em, lp: &[P], zs: &[f64], z_start: f64, tool: &Tool, tabs: &Tabs, lead: f64, gap: f64, free: f64) {
    let w = LoopWalker::new(lp);
    if lead <= 0.05 || gap <= 0.005 || w.per < 4.0 * lead {
        cut_loop_layers(em, lp, zs, z_start, tool, 0.0, false, tabs);
        return;
    }
    let n = ((lead / 0.5).ceil() as usize).max(6);
    // Punkt neben der Wandbahn; weich ein- und ausschwenken
    let beside = |s: f64, k: f64| {
        let (a, b) = (w.at(s - 1e-3), w.at(s + 1e-3));
        let t = b.sub(a).norm();
        w.at(s).add(t.left().mul(free * gap * 0.95 * k * k))
    };
    for &z in zs {
        let p0 = beside(-lead, 1.0);
        em.retract_clear(z_start);
        em.go_above(p0, z_start);
        em.feed(P3::new(p0.x, p0.y, z), tool.plunge);
        for i in 1..=n {
            let k = 1.0 - i as f64 / n as f64;
            let q = beside(-lead * k, k);
            em.feed(P3::new(q.x, q.y, z), tool.feed);
        }
        walk_r(em, &w, 0.0, w.per + 0.5, z, z, tabs, tool, 0.0);
        for i in 1..=n {
            let k = i as f64 / n as f64;
            let q = beside(0.5 + lead * k, k);
            let zt = if tabs.spans.is_empty() || !tabs.contains(0.5 + lead * k, w.per) { z } else { z.max(tabs.z) };
            if zt > em.pos.z + 1e-9 {
                em.feed(P3::new(em.pos.x, em.pos.y, zt), tool.feed);
            }
            em.feed(P3::new(q.x, q.y, zt.max(em.pos.z)), tool.feed);
        }
    }
}

fn op_vcarve(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    let a = tool.angle;
    if !(tool.kind.is_vbit() || tool.kind == ToolKind::Bohrer) || !(a > 1.0 && a < 179.0) {
        warn.push(format!("{}: für V-Carving einen Gravierstichel (V) mit Spitzenwinkel wählen", op.name));
        return;
    }
    let region: Vec<Vec<P>> = op.contours.iter().filter_map(|&i| p.contours.get(i)).filter(|c| c.closed).map(|c| c.pts.clone()).collect();
    if region.len() < op.contours.len() {
        warn.push(format!("{}: offene Linien übersprungen (dafür „Gravur auf Linie“)", op.name));
    }
    if region.is_empty() {
        return;
    }
    let ta = (a / 2.0).to_radians().tan();
    let tip = tool.tip_d.max(0.0) / 2.0;
    let r_tool = tool.diameter / 2.0;
    let r_depth = tip + op.depth * ta;
    let rmax = r_depth.min(r_tool);
    let (paths, big) = vcarve::paths(&region, a / 2.0, tip, rmax);
    if r_tool < r_depth - 1e-6 && big >= rmax - 1e-6 {
        warn.push(format!("{}: {} ist nur bis {} mm Tiefe kegelig – tiefer wird nicht gefräst", op.name, tool.label(), fmt_num(((r_tool - tip) / ta * 100.0).round() / 100.0)));
    }
    let step = if op.stepdown > 0.0 { op.stepdown } else { tool.stepdown }.max(0.02);
    let go = |em: &mut Em, q: P3| {
        let d = q.dist(em.pos);
        let dz = em.pos.z - q.z;
        em.feed(q, if dz > 1e-9 { tool.feed.min(tool.plunge * d / dz) } else { tool.feed });
    };
    let z_full = -(rmax - tip) / ta;
    let ends: Vec<(P, P)> = paths.iter().map(|l| (l[0].xy(), l[0].xy())).collect();
    let order = order_items(&ends, false, em.pos.xy());
    // ebener Boden: Form ist breiter, als die Tiefe erlaubt
    let floor = if big >= rmax - 1e-6 { offset_region(&region, rmax, p.settings.arc_tol) } else { Vec::new() };
    if !floor.is_empty() && !op.flat && floor.iter().map(|l| area(l)).sum::<f64>().abs() > 0.5 {
        warn.push(format!("{}: die Form ist breiter als bei {} mm Tiefe möglich – in der Mitte bleibt Material stehen („Boden räumen“ einschalten oder tiefer)", op.name, fmt_num((-z_full * 100.0).round() / 100.0)));
    }
    if op.flat && !floor.is_empty() {
        let so = (tool.tip_d * 0.8).clamp(0.15, 5.0);
        let mut levels = Vec::new();
        for k in 0..4000 {
            let l = offset_region(&region, rmax + k as f64 * so, p.settings.arc_tol);
            if l.is_empty() {
                break;
            }
            levels.push(l);
        }
        let len: f64 = levels.iter().flatten().map(|l| perimeter(l, true)).sum();
        if len > 30_000.0 {
            warn.push(format!("{}: der Boden braucht {:.0} m Weg mit dem Stichel – schneller geht es mit einer Tasche (Schaftfräser, Aufmaß {} mm, Tiefe {} mm) davor", op.name, len / 1000.0, fmt_num((rmax * 100.0).round() / 100.0), fmt_num((-z_full * 100.0).round() / 100.0)));
        }
        let idx = EdgeIndex::new(&orient_region(&region), 1.0);
        let order = nest_order(levels, em.pos.xy());
        for z in layers(op.z_top, -z_full, step) {
            for (l, _) in &order {
                let l = rotate_to_point(l, em.pos.xy());
                let q = l[0];
                let near = em.pos.z <= z + 1e-9 && em.pos.xy().dist(q) < 4.0 * so && (0..=8).all(|k| idx.clear_of(em.pos.xy().lerp(q, k as f64 / 8.0), rmax - 0.02));
                if !near {
                    em.retract_clear(op.z_top);
                    em.go_above(q, op.z_top);
                }
                em.feed(P3::new(q.x, q.y, z), if near { tool.feed } else { tool.plunge });
                for r in l[1..].iter().chain([&l[0]]) {
                    em.feed(P3::new(r.x, r.y, z), tool.feed);
                }
            }
            em.retract_clear(op.z_top);
        }
        em.retract_safe();
    }
    for (i, _) in order {
        let l = &paths[i];
        let deep = l.iter().map(|q| q.z).fold(0.0, f64::min);
        let n = ((-deep / step) - 1e-6).ceil().max(1.0) as usize;
        for k in 1..=n {
            // Vorschnitte in Stufen: nur dort, wo es noch tiefer geht als im Durchgang davor
            let zl = if k == n { f64::NEG_INFINITY } else { -step * k as f64 };
            let zv = -step * (k - 1) as f64;
            let want: Vec<bool> = l.iter().map(|q| k == 1 || q.z < zv - 1e-6).collect();
            let mut down = false;
            for j in 0..l.len() {
                let use_it = want[j] || j > 0 && want[j - 1] || j + 1 < l.len() && want[j + 1];
                if !use_it {
                    if down {
                        em.retract_clear(op.z_top);
                        down = false;
                    }
                    continue;
                }
                let q = P3::new(l[j].x, l[j].y, op.z_top + l[j].z.max(zl));
                if !down {
                    em.go_above(q.xy(), op.z_top);
                    em.feed(P3::new(q.x, q.y, (q.z + 0.3).min(op.z_top + 0.3)), tool.plunge);
                    down = true;
                }
                go(em, q);
            }
            em.retract_clear(op.z_top);
        }
        em.retract_safe();
    }
}

fn order_nearest<T, F: Fn(&T) -> P>(items: Vec<T>, start: P, pos: F) -> Vec<T> {
    let mut rest = items;
    let mut out = Vec::with_capacity(rest.len());
    let mut cur = start;
    while !rest.is_empty() {
        let mut bi = 0;
        let mut bd = f64::INFINITY;
        for (i, it) in rest.iter().enumerate() {
            let d = pos(it).dist(cur);
            if d < bd {
                bd = d;
                bi = i;
            }
        }
        let it = rest.swap_remove(bi);
        cur = pos(&it);
        out.push(it);
    }
    out
}

fn reversed(l: &[P]) -> Vec<P> {
    let mut v = l.to_vec();
    v.reverse();
    v
}

/// Haltestege auf einer Schleife: gleichmäßig verteilt oder an vorgegebenen Stellen (Punkte nahe der Bahn)
fn make_tabs(op: &Operation, tool: &Tool, w: &LoopWalker, z_bottom: f64, at: &[P], maxd: f64) -> Tabs {
    if !op.tabs || op.tab_count == 0 || op.tab_height <= 0.0 || w.per < 1e-6 {
        return Tabs::none();
    }
    let per = w.per;
    let len = op.tab_width + tool.diameter;
    let centers: Vec<f64> = if at.is_empty() {
        if len * op.tab_count as f64 > per * 0.8 {
            return Tabs::none();
        }
        let n = op.tab_count as usize;
        (0..n).map(|i| per * (i as f64 + 0.5) / n as f64).collect()
    } else {
        at.iter()
            .filter_map(|&q| {
                let s = nearest_s(w, q);
                (w.at(s).dist(q) < maxd).then_some(s)
            })
            .collect()
    };
    if centers.is_empty() {
        return Tabs::none();
    }
    let spans: Vec<(f64, f64)> = centers.iter().map(|&c| ((c - len / 2.0).rem_euclid(per), (c + len / 2.0).rem_euclid(per))).collect();
    let r = tool.diameter / 2.0;
    let mut marks: Vec<f64> = spans.iter().flat_map(|&(a, b)| [a, b]).collect();
    if op.tab_tri {
        for &c in &centers {
            marks.push((c - r).rem_euclid(per));
            marks.push((c + r).rem_euclid(per));
        }
    }
    Tabs { spans, z: z_bottom + op.tab_height, tri: op.tab_tri, centers, flat: r, slope: (op.tab_width / 2.0).max(0.05), zb: z_bottom, marks }
}

/// Ecken räumen: an scharfen Ecken der Werkzeugbahn bis an die Konturecke hinein- und zurückfahren.
/// Diagonal (Dogbone) oder seitlich entlang einer Wand (T-Bone). `wall` = Abstand Werkzeugmitte–Wand (Radius + Aufmaß).
fn dogbone(l: &[P], region: &[Vec<P>], wall: f64, style: CornerStyle) -> Vec<P> {
    let n = l.len();
    if n < 3 {
        return l.to_vec();
    }
    let mut out = Vec::with_capacity(n + 16);
    for i in 0..n {
        let prev = l[(i + n - 1) % n];
        let v = l[i];
        let next = l[(i + 1) % n];
        out.push(v);
        let d1 = v.sub(prev).norm();
        let d2 = next.sub(v).norm();
        let turn = d1.cross(d2).atan2(d1.dot(d2)).abs();
        if turn < 15f64.to_radians() || turn > 170f64.to_radians() {
            continue;
        }
        // nächste Ecke der Kontur (mit Nachbarpunkten für die Wandrichtungen)
        let mut best = (f64::INFINITY, v, v, v);
        for lp in region {
            let m = lp.len();
            for (k, q) in lp.iter().enumerate() {
                let dd = q.dist(v);
                if dd < best.0 {
                    best = (dd, *q, lp[(k + m - 1) % m], lp[(k + 1) % m]);
                }
            }
        }
        let (dd, c, ca, cb) = best;
        // echte Ecke: Abstand passt zum Knickwinkel und liegt außen am Knick
        let expect = wall / (turn / 2.0).cos();
        let u = c.sub(v).norm();
        let outward = d1.sub(d2).norm();
        if (dd - expect).abs() > 0.1 * wall + 0.05 || u.dot(outward) < 0.85 || dd < wall + 0.01 {
            continue;
        }
        let target = match style {
            CornerStyle::Diagonal => v.add(u.mul(dd - wall)),
            _ => {
                // entlang einer Wand: Mitte bleibt im Abstand `wall` zu dieser Wand und berührt die Ecke
                let e1 = c.sub(ca).norm();
                let e2 = cb.sub(c).norm();
                let n_of = |e: P| {
                    let w = v.sub(c);
                    w.sub(e.mul(w.dot(e))).norm()
                };
                let along1 = match style {
                    CornerStyle::X => e1.x.abs() >= e2.x.abs(),
                    CornerStyle::Y => e1.y.abs() >= e2.y.abs(),
                    _ => c.dist(ca) >= c.dist(cb),
                };
                let e = if along1 { e1 } else { e2 };
                c.add(n_of(e).mul(wall))
            }
        };
        out.push(target);
        out.push(v);
    }
    out
}

/// Kreisförmig (Helix) vom Punkt p0 um c auf Tiefe z, Boden glätten, endet bei p0
#[allow(clippy::too_many_arguments)]
fn helix_at(em: &mut Em, c: P, p0: P, zp: f64, z: f64, ang_deg: f64, ccw: bool, f: f64) {
    let rh = c.dist(p0);
    let dz = (2.0 * PI * rh * ang_deg.to_radians().tan()).max(0.01);
    let turns = ((zp - z) / dz).ceil().clamp(1.0, 500.0) as usize;
    for i in 1..=turns {
        em.arc(P3::new(p0.x, p0.y, zp - (zp - z) * i as f64 / turns as f64), c, ccw, f);
    }
    em.arc(P3::new(p0.x, p0.y, z), c, ccw, f);
}

/// Rampe hin und her auf dem Anfang einer offenen Bahn; endet am Bahnanfang auf Tiefe z
fn ramp_line(em: &mut Em, l: &[P], zp: f64, z: f64, ang_deg: f64, tool: &Tool) {
    let total: f64 = l.windows(2).map(|w| w[0].dist(w[1])).sum();
    let len = (zp - z) / ang_deg.to_radians().tan();
    if total < 0.1 || len / total > 400.0 {
        em.feed(P3::new(l[0].x, l[0].y, z), tool.plunge);
        return;
    }
    let reach = (len / 2.0).min(total);
    // Stück der Bahn bis `reach`
    let mut piece = vec![l[0]];
    let mut s = 0.0;
    for w in l.windows(2) {
        let d = w[0].dist(w[1]);
        if s + d >= reach - 1e-9 {
            piece.push(w[0].lerp(w[1], ((reach - s) / d.max(1e-12)).min(1.0)));
            break;
        }
        s += d;
        piece.push(w[1]);
    }
    let trips = (len / (2.0 * reach) - 1e-9).ceil().max(1.0) as usize;
    let dz = (zp - z) / (2.0 * trips as f64 * reach);
    let mut run = 0.0;
    for _ in 0..trips {
        for w in piece.windows(2) {
            run += w[0].dist(w[1]);
            em.feed(P3::new(w[1].x, w[1].y, (zp - dz * run).max(z)), tool.feed);
        }
        for w in piece.windows(2).rev() {
            run += w[0].dist(w[1]);
            em.feed(P3::new(w[0].x, w[0].y, (zp - dz * run).max(z)), tool.feed);
        }
    }
    em.feed(P3::new(l[0].x, l[0].y, z), tool.feed);
}

/// Vorschub beim Absenken in schon freiem Bereich
fn air_down(tool: &Tool) -> f64 {
    tool.feed.min(3.0 * tool.plunge).max(tool.plunge)
}

/// Vorschub auf der Rückseite der Wirbel (in der Luft)
fn troch_back(tool: &Tool, rapid: f64) -> f64 {
    let f = (tool.feed * 2.0).min(rapid.max(tool.feed));
    if tool.max_feed > 0.0 { f.min(tool.max_feed).max(tool.feed) } else { f }
}

/// Wirbelbahn auf Tiefe z ab dem zweiten Punkt fahren, Rückseiten schneller
fn troch_run(em: &mut Em, pts: &[P], z: f64, tool: &Tool, fast: f64) {
    for (j, q) in pts.iter().enumerate().skip(1) {
        em.feed(P3::new(q.x, q.y, z), if troch_air(j) { fast } else { tool.feed });
    }
}

/// Geplante Ebene auf allen Tiefen abfahren
#[allow(clippy::too_many_arguments)]
fn run_plan(em: &mut Em, op: &Operation, tool: &Tool, steps: &[Step], zs: &[f64], safe_link: &dyn Fn(P, P) -> bool, rapid: f64) {
    let ang = op.ramp_angle.clamp(0.5, 89.0);
    let mut zp = op.z_top;
    let mut wege: std::collections::HashMap<(usize, bool), Option<Vec<P>>> = Default::default();
    for (li, &z) in zs.iter().enumerate() {
        for (si, st) in steps.iter().enumerate() {
            // über schon geräumter Ebene zur Stelle q
            let mut over = |em: &mut Em, q: P| {
                if li == 0 && si == 0 {
                    em.go_above(q, op.z_top);
                } else if safe_link(em.pos.xy(), q) {
                    let zh = (zp + 0.5).max(em.pos.z);
                    em.rapid(P3::new(em.pos.x, em.pos.y, zh));
                    em.rapid(P3::new(q.x, q.y, zh));
                } else {
                    // um die Ecke oder Insel herum knapp über dem Material, wenn das kürzer als ganz abheben ist.
                    // Nie über Inseln oder den Rand hinweg: dort können Schrauben und Spannpratzen sitzen.
                    let p = em.pos.xy();
                    let umweg = wege.entry((si, li == 0)).or_insert_with(|| {
                        let hub = 2.0 * (em.safe_z - zp).max(0.0);
                        route(p, q, tool.diameter / 5.0, safe_link, p.dist(q) + hub)
                    });
                    match umweg {
                        Some(w) => {
                            let zh = (zp + 0.5).max(em.pos.z);
                            em.rapid(P3::new(p.x, p.y, zh));
                            for c in w.iter() {
                                em.rapid(P3::new(c.x, c.y, zh));
                            }
                            em.rapid(P3::new(q.x, q.y, zh));
                        }
                        None => {
                            em.retract_clear(op.z_top);
                            em.go_above_z(q, zp + 0.5);
                        }
                    }
                }
            };
            match st {
                Step::Enter { start, how } => {
                    let feed_to = |em: &mut Em, q: P, z: f64, f: f64| em.feed(P3::new(q.x, q.y, z), f);
                    match how {
                        Enter::Helix(c, rh) => {
                            let p0 = P::new(c.x + rh, c.y);
                            over(em, p0);
                            feed_to(em, p0, zp, tool.plunge);
                            helix_at(em, *c, p0, zp, z, ang, op.climb, tool.feed);
                            if c.dist(*start) > 1e-9 {
                                feed_to(em, *c, z, tool.feed);
                            }
                            feed_to(em, *start, z, tool.feed);
                        }
                        Enter::Wirbel(c) => {
                            over(em, *start);
                            feed_to(em, *start, zp, tool.plunge);
                            helix_at(em, *c, *start, zp, z, ang, op.climb, tool.feed);
                        }
                        Enter::RampLoop(l) => {
                            let w = LoopWalker::new(l);
                            let len = (zp - z) / ang.to_radians().tan();
                            let s0 = -len;
                            let q = w.at(s0);
                            over(em, q);
                            feed_to(em, q, zp, tool.plunge);
                            if w.per < 0.05 || len / w.per > 400.0 {
                                feed_to(em, *start, z, tool.plunge);
                            } else {
                                walk(em, &w, s0, len, zp, z, &Tabs::none(), tool);
                            }
                        }
                        Enter::RampLine(l) => {
                            over(em, *start);
                            feed_to(em, *start, zp, tool.plunge);
                            ramp_line(em, l, zp, z, ang, tool);
                        }
                        Enter::Senkrecht => {
                            over(em, *start);
                            feed_to(em, *start, zp, tool.plunge);
                            feed_to(em, *start, z, tool.plunge);
                        }
                        Enter::Loch(d, w) => {
                            over(em, *d);
                            feed_to(em, *d, z, air_down(tool));
                            for q in w {
                                feed_to(em, *q, z, tool.feed);
                            }
                        }
                    }
                }
                Step::Hop(q) => {
                    over(em, *q);
                    em.feed(P3::new(q.x, q.y, z), air_down(tool));
                }
                Step::Go(l) => {
                    for q in l {
                        em.feed(P3::new(q.x, q.y, z), tool.feed);
                    }
                }
                // seitlich ins Material für den nächsten Bogen: kurz rundum im Eingriff, darum halber Vorschub
                Step::Seite(q) => em.feed(P3::new(q.x, q.y, z), tool.feed * 0.5),
                Step::Luft(l) => {
                    for q in l {
                        em.feed(P3::new(q.x, q.y, z), troch_back(tool, rapid));
                    }
                }
                Step::Frei(l) => {
                    let zf = (z + 0.2).min(zp + 0.5);
                    em.rapid(P3::new(em.pos.x, em.pos.y, zf));
                    for q in l {
                        em.rapid(P3::new(q.x, q.y, zf));
                    }
                    em.feed(P3::new(em.pos.x, em.pos.y, z), air_down(tool));
                }
                Step::Troch(l) => troch_run(em, l, z, tool, troch_back(tool, rapid)),
            }
        }
        zp = z;
    }
}

/// Freie Stücke einer Zeile zwischen den Schnittpunkten `xs`. Jedes Stück wird in seiner Mitte geprüft:
/// Berühren sich Teile der Bahnbegrenzung, stimmt das bloße Abzählen der Schnittpunkte nicht mehr.
fn row_spans(xs: &[f64], ok: &dyn Fn(f64) -> bool) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for w in xs.windows(2) {
        if w[1] - w[0] <= 1e-6 || !ok(0.5 * (w[0] + w[1])) {
            continue;
        }
        match out.last_mut() {
            Some(l) if (l.1 - w[0]).abs() < 1e-6 && ok(w[0]) => l.1 = w[1],
            _ => out.push((w[0], w[1])),
        }
    }
    out
}

/// Zick-Zack-Zeilen innerhalb der Bahnbegrenzung `bnd` (Werkzeugmitte), Winkel in Grad
fn zigzag_chains(bnd: &[Vec<P>], angle_deg: f64, stepover: f64, safe: &dyn Fn(P, P) -> bool) -> Vec<Vec<P>> {
    let (sa, ca) = angle_deg.to_radians().sin_cos();
    let rot = |p: P| P::new(p.x * ca + p.y * sa, -p.x * sa + p.y * ca);
    let unrot = |p: P| P::new(p.x * ca - p.y * sa, p.x * sa + p.y * ca);
    let loops: Vec<Vec<P>> = bnd.iter().map(|l| l.iter().map(|&p| rot(p)).collect()).collect();
    let (mut ymin, mut ymax) = (f64::INFINITY, f64::NEG_INFINITY);
    for l in &loops {
        for p in l {
            ymin = ymin.min(p.y);
            ymax = ymax.max(p.y);
        }
    }
    let h = ymax - ymin;
    if !(h > 1e-6) {
        return Vec::new();
    }
    let n = (h / stepover).ceil().max(1.0) as usize;
    let sp = h / n as f64;
    let ys: Vec<f64> = if n <= 1 { vec![(ymin + ymax) / 2.0] } else { (1..n).map(|i| ymin + sp * i as f64).collect() };
    let mut rows: Vec<Vec<(f64, f64)>> = Vec::new();
    for &y in &ys {
        let mut xs: Vec<f64> = Vec::new();
        for l in &loops {
            let m = l.len();
            for i in 0..m {
                let a = l[i];
                let b = l[(i + 1) % m];
                if (a.y > y) != (b.y > y) {
                    xs.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
                }
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        rows.push(row_spans(&xs, &|x| { let q = unrot(P::new(x, y)); safe(q, q) }));
    }
    let mut used: Vec<Vec<bool>> = rows.iter().map(|r| vec![false; r.len()]).collect();
    let mut chains = Vec::new();
    loop {
        let Some((mut i, mut j)) = (0..rows.len()).find_map(|i| used[i].iter().position(|u| !u).map(|j| (i, j))) else { break };
        let mut chain: Vec<P> = Vec::new();
        let mut fwd = true;
        loop {
            used[i][j] = true;
            let (x0, x1) = rows[i][j];
            let (a, b) = if fwd { (x0, x1) } else { (x1, x0) };
            chain.push(unrot(P::new(a, ys[i])));
            chain.push(unrot(P::new(b, ys[i])));
            if i + 1 >= rows.len() {
                break;
            }
            let mut best: Option<(usize, f64)> = None;
            for (k, &(u0, u1)) in rows[i + 1].iter().enumerate() {
                if used[i + 1][k] {
                    continue;
                }
                let e = if fwd { u1 } else { u0 };
                let d = (e - b).abs();
                if best.map_or(true, |bb| d < bb.1) {
                    best = Some((k, d));
                }
            }
            let Some((k, _)) = best else { break };
            let e = if fwd { rows[i + 1][k].1 } else { rows[i + 1][k].0 };
            if !safe(unrot(P::new(b, ys[i])), unrot(P::new(e, ys[i + 1]))) {
                break;
            }
            i += 1;
            j = k;
            fwd = !fwd;
        }
        chains.push(chain);
    }
    chains
}

/// Bahnpunkte beim Wirbelfräsen entlang einer Mittellinie: Kreise mit Radius `rho`, je Kreis `step` weiter.
/// Beginnt bei Mittellinie(0) + rho zur Seite; offene Linien enden mit einem vollen Kreis.
fn troch_points(path: &[P], closed: bool, rho: f64, step: f64, climb: bool) -> Vec<P> {
    let n = path.len();
    if n == 0 {
        return Vec::new();
    }
    let segs = if closed { n } else { n.saturating_sub(1) };
    let mut cum = vec![0.0];
    for i in 0..segs {
        cum.push(cum[i] + path[i].dist(path[(i + 1) % n]));
    }
    let per = cum[segs];
    let at = |s: f64| -> (P, P) {
        if segs == 0 || per < 1e-9 {
            return (path[0], P::new(1.0, 0.0));
        }
        let s = if closed { s.rem_euclid(per) } else { s.clamp(0.0, per) };
        let i = cum.partition_point(|&v| v <= s).saturating_sub(1).min(segs - 1);
        let a = path[i];
        let b = path[(i + 1) % n];
        let l = cum[i + 1] - cum[i];
        let t = if l > 1e-12 { (s - cum[i]) / l } else { 0.0 };
        (a.lerp(b, t), b.sub(a).norm())
    };
    // Gleichlauf: Kreise gegen den Uhrzeiger (Seite = rechte Normale)
    let side = |t: P| if climb { P::new(t.y, -t.x) } else { t.left() };
    let k = 24usize;
    let step = step.max(0.01);
    let nloops = ((per / step).ceil() as usize).max(1);
    let (c0, t0) = at(0.0);
    let mut out = vec![c0.add(side(t0).mul(rho))];
    for j in 1..=nloops * k {
        let th = 2.0 * PI * j as f64 / k as f64;
        let s = (step * th / (2.0 * PI)).min(per);
        let (c, t) = at(s);
        let a = side(t);
        out.push(c.add(a.mul(rho * th.cos())).add(t.mul(rho * th.sin())));
    }
    if !closed {
        // offenes Ende rund ausfräsen
        let (c, t) = at(per);
        let a = side(t);
        for j in 1..=k {
            let th = 2.0 * PI * j as f64 / k as f64;
            out.push(c.add(a.mul(rho * th.cos())).add(t.mul(rho * th.sin())));
        }
    }
    out
}

/// Wirbelfräsen entlang einer Mittellinie in Ebenen, Eintauchen per Helix auf dem ersten Kreis
#[allow(clippy::too_many_arguments)]
fn troch_path(em: &mut Em, path: &[P], closed: bool, zs: &[f64], op: &Operation, tool: &Tool, rho: f64, step: f64, rapid: f64) {
    let pts = troch_points(path, closed, rho, step, op.climb);
    if pts.is_empty() {
        return;
    }
    let p0 = pts[0];
    // Kreismitte des ersten Kreises und Lage auf dem Kreis
    let c0 = path[0];
    let a0 = p0.sub(c0);
    let t0 = if path.len() > 1 { path[1].sub(path[0]).norm() } else { P::new(1.0, 0.0) };
    let k = 24usize;
    let ang = if op.entry == Entry::Senkrecht { 0.0 } else { op.ramp_angle };
    let mut zp = op.z_top;
    for (li, &z) in zs.iter().enumerate() {
        if li == 0 {
            em.go_above(p0, op.z_top);
        } else {
            em.retract_clear(op.z_top);
            em.go_above_z(p0, zp + 0.5);
        }
        em.feed(P3::new(p0.x, p0.y, zp), tool.plunge);
        // Eintauchen: Helix auf dem ersten Kreis
        if ang > 0.1 && ang < 89.0 && rho > 1e-6 {
            let dz_rad = (rho * ang.to_radians().tan()).max(1e-4);
            let total = (zp - z) / dz_rad;
            let m = (((total / (2.0 * PI)).ceil().max(1.0) * k as f64) as usize).min(500 * k);
            for j in 1..=m {
                let th = 2.0 * PI * j as f64 / k as f64;
                let q = c0.add(a0.mul(th.cos())).add(t0.mul(rho * th.sin()));
                em.feed(P3::new(q.x, q.y, (zp - dz_rad * th).max(z)), tool.feed);
            }
        } else {
            em.feed(P3::new(p0.x, p0.y, z), tool.plunge);
        }
        troch_run(em, &pts, z, tool, troch_back(tool, rapid));
        zp = z;
    }
    em.retract_safe();
}

/// Zeilen, alle in derselben Richtung (Gleichlauf: Material rechts), Winkel in Grad
fn oneway_rows(bnd: &[Vec<P>], angle_deg: f64, stepover: f64, climb: bool, safe: &dyn Fn(P, P) -> bool) -> Vec<Vec<P>> {
    let (sa, ca) = angle_deg.to_radians().sin_cos();
    let rot = |p: P| P::new(p.x * ca + p.y * sa, -p.x * sa + p.y * ca);
    let unrot = |p: P| P::new(p.x * ca - p.y * sa, p.x * sa + p.y * ca);
    let loops: Vec<Vec<P>> = bnd.iter().map(|l| l.iter().map(|&p| rot(p)).collect()).collect();
    let (mut ymin, mut ymax) = (f64::INFINITY, f64::NEG_INFINITY);
    for l in &loops {
        for p in l {
            ymin = ymin.min(p.y);
            ymax = ymax.max(p.y);
        }
    }
    let h = ymax - ymin;
    if !(h > 1e-6) {
        return Vec::new();
    }
    let n = (h / stepover).ceil().max(1.0) as usize;
    let sp = h / n as f64;
    let ys: Vec<f64> = if n <= 1 { vec![(ymin + ymax) / 2.0] } else { (1..n).map(|i| ymin + sp * i as f64).collect() };
    // Zeilenstücke mit den Stücken der vorigen Zeile, die vorher gefahren sein müssen
    let mut rows: Vec<(f64, f64, Vec<P>, Vec<usize>)> = Vec::new();
    let mut prev = 0..0;
    for &y in &ys {
        let first = rows.len();
        let mut xs: Vec<f64> = Vec::new();
        for l in &loops {
            let m = l.len();
            for i in 0..m {
                let (a, b) = (l[i], l[(i + 1) % m]);
                if (a.y > y) != (b.y > y) {
                    xs.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
                }
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for c in row_spans(&xs, &|x| { let q = unrot(P::new(x, y)); safe(q, q) }) {
            // Zeilen werden von unten nach oben abgearbeitet: noch stehendes Material liegt bei +y.
            // Gleichlauf = Material rechts der Fahrtrichtung → in −x fahren.
            let (a, b) = if climb { (c.1, c.0) } else { (c.0, c.1) };
            let (lo, hi) = (c.0.min(c.1), c.0.max(c.1));
            let need = prev.clone().filter(|&k: &usize| rows[k].0 < hi + stepover && rows[k].1 > lo - stepover).collect();
            rows.push((lo, hi, vec![unrot(P::new(a, y)), unrot(P::new(b, y))], need));
        }
        prev = first..rows.len();
    }
    // Arm für Arm statt Zeile für Zeile quer über die ganze Tasche: immer das nächste freie Stück
    let mut out: Vec<Vec<P>> = Vec::with_capacity(rows.len());
    let mut offen: Vec<usize> = rows.iter().map(|r| r.3.len()).collect();
    let mut folge: Vec<Vec<usize>> = vec![Vec::new(); rows.len()];
    for (k, r) in rows.iter().enumerate() {
        for &n in &r.3 {
            folge[n].push(k);
        }
    }
    let mut bereit: Vec<usize> = (0..rows.len()).filter(|&k| offen[k] == 0).collect();
    let mut cur: Option<P> = None;
    while !bereit.is_empty() {
        let i = match cur {
            None => 0,
            Some(c) => (0..bereit.len()).min_by(|&a, &b| rows[bereit[a]].2[0].dist(c).total_cmp(&rows[bereit[b]].2[0].dist(c))).unwrap(),
        };
        let k = bereit.swap_remove(i);
        for &f in &folge[k] {
            offen[f] -= 1;
            if offen[f] == 0 {
                bereit.push(f);
            }
        }
        cur = Some(rows[k].2[1]);
        out.push(std::mem::take(&mut rows[k].2));
    }
    out
}

fn op_contour(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    let r = tool.diameter / 2.0;
    let tol = p.settings.arc_tol;
    let inside = op.kind == OpKind::KonturInnen;
    let sgn = if inside { 1.0 } else { -1.0 };
    let fa = if op.finish_pass { op.finish_allow.max(0.0) } else { 0.0 };
    let step = if op.stepdown > 0.0 { op.stepdown } else { tool.stepdown };
    let zs = layers(op.z_top, op.depth, step);
    let z_bottom = op.z_top - op.depth;
    let fin_zs = layers(op.z_top, op.depth, tool.flute_len_eff().max(0.1));
    let ramp = if op.entry == Entry::Senkrecht { 0.0 } else { op.ramp_angle };
    let tw = if op.troch_width > 0.0 { op.troch_width } else { tool.diameter * 1.6 };
    let troch = op.troch && tw > tool.diameter * 1.05;
    if op.troch && !troch {
        warn.push(format!("{}: Wirbelfräsen – Nutbreite muss größer als der Werkzeug-Ø sein", op.name));
    }
    if troch && op.tabs {
        warn.push(format!("{}: Haltestege werden beim Wirbelfräsen nur in der Schlichtbahn berücksichtigt", op.name));
    }
    let rho = (tw - tool.diameter) / 2.0;
    let troch_zs = layers(op.z_top, op.depth, if op.stepdown > 0.0 { op.stepdown } else { tool.flute_len_eff().max(0.1) });
    let orient = |l: Vec<P>, d: f64| if (d > 0.0) == op.climb { l } else { reversed(&l) };
    struct Job {
        rough: Vec<Vec<P>>,
        fin: Vec<Vec<P>>,
        region: Vec<Vec<P>>,
        ci: usize,
    }
    let mut jobs: Vec<Job> = Vec::new();
    for &ci in &op.contours {
        let Some(c) = p.contours.get(ci) else { continue };
        if !c.closed {
            warn.push(format!("{}: offene Kontur übersprungen (nur „Auf Linie“ möglich)", op.name));
            continue;
        }
        let region = vec![c.pts.clone()];
        let dw = sgn * (r + op.allowance);
        let wall = offset_region(&region, dw, tol);
        if wall.is_empty() {
            warn.push(format!("{}: Werkzeug Ø{} passt nicht in Kontur ({})", op.name, fmt_num(tool.diameter), c.describe()));
            continue;
        }
        let dr = sgn * (r + op.allowance + fa + if troch { rho } else { 0.0 });
        let rough = if (dr - dw).abs() > 1e-9 { offset_region(&region, dr, tol) } else { wall.clone() };
        if rough.is_empty() {
            warn.push(format!("{}: Nut/Schlichtzugabe zu groß für Kontur ({})", op.name, c.describe()));
            continue;
        }
        let rough = rough.into_iter().map(|l| orient(l, dr)).collect();
        let fin = if fa > 0.0 || troch { wall.into_iter().map(|l| orient(l, dw)).collect() } else { Vec::new() };
        jobs.push(Job { rough, fin, region, ci });
    }
    let refp = op.start_pt.unwrap_or(em.pos.xy());
    let jobs = order_nearest(jobs, refp, |j| {
        let mut best = j.rough[0][0];
        for q in &j.rough[0] {
            if q.dist(refp) < best.dist(refp) {
                best = *q;
            }
        }
        best
    });
    for job in jobs {
        let refp = op.start_pt.unwrap_or(em.pos.xy());
        let mut rough: Vec<Vec<P>> = job.rough.iter().map(|l| rotate_to_point(l, refp)).collect();
        let mut fin: Vec<Vec<P>> = job.fin.iter().map(|l| rotate_to_point(l, refp)).collect();
        // ohne Schlichtzugabe beim Wirbelfräsen: Wandbahn nur für Ecken/Stege nötig
        let fin_needed = fa > 0.0 || (troch && (op.corners || op.tabs));
        if !fin_needed {
            fin.clear();
        }
        if op.corners {
            if !troch {
                rough = rough.iter().map(|l| dogbone(l, &job.region, r + op.allowance + fa, op.corner_style)).collect();
            }
            fin = fin.iter().map(|l| dogbone(l, &job.region, r + op.allowance, op.corner_style)).collect();
        }
        // Lage der Haltestege aus der letzten Wandbahn (bei Schruppen + Schlichten an gleicher Stelle)
        let wall_loops = if !fin.is_empty() { &fin } else { &rough };
        let mut tab_pts: Vec<P> = Vec::new();
        for l in wall_loops {
            let w = LoopWalker::new(l);
            // von Hand gesetzte Stege dieser Kontur, sonst gleichmäßig verteilt
            let c = &p.contours[job.ci];
            let hand: Vec<P> = if op.tabs { op.tab_at.iter().copied().filter(|q| auf_kontur(c, *q)).collect() } else { Vec::new() };
            let t = make_tabs(op, tool, &w, z_bottom, &hand, 4.0 * r + op.allowance.abs() + 1.0);
            for q in t.centers.iter().map(|&c| w.at(c)) {
                em.stege.push(Steg { op: em.oi, contour: job.ci, p: naechster(c, q), q, z: z_bottom + op.tab_height });
                tab_pts.push(q);
            }
        }
        let maxd = 2.0 * (fa + rho) + 0.5;
        for l in &rough {
            if troch {
                troch_path(em, l, true, &troch_zs, op, tool, rho, op.troch_step.clamp(1.0, 100.0) / 100.0 * tool.diameter, p.settings.rapid_feed);
            } else {
                let w = LoopWalker::new(l);
                let tabs = make_tabs(op, tool, &w, z_bottom, &tab_pts, maxd);
                cut_loop_layers(em, l, &zs, op.z_top, tool, ramp, op.entry == Entry::Kontur, &tabs);
            }
            em.retract_safe();
        }
        // Schlichtbahn in voller Tiefe (so tief die Schneide reicht), senkrecht im geschruppten Spalt eintauchen
        if !fin.is_empty() {
            fin_speed(em, tool, true);
        }
        let ft = fin_tool(tool);
        for l in &fin {
            let w = LoopWalker::new(l);
            let tabs = make_tabs(op, tool, &w, z_bottom, &tab_pts, maxd);
            em.comment("Schlichtbahn".into());
            finish_loop(em, l, &fin_zs, op.z_top, &ft, &tabs, if op.corners { 0.0 } else { op.lead }, fa, if op.climb { 1.0 } else { -1.0 });
            em.retract_safe();
        }
        if !fin.is_empty() {
            fin_speed(em, tool, false);
        }
    }
}

fn op_on_line(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    let step = if op.stepdown > 0.0 { op.stepdown } else { tool.stepdown };
    let zs = layers(op.z_top, op.depth, step);
    let tw = if op.troch_width > 0.0 { op.troch_width } else { tool.diameter * 1.6 };
    let troch = op.troch && tw > tool.diameter * 1.05;
    if op.troch && !troch {
        warn.push(format!("{}: Wirbelfräsen – Nutbreite muss größer als der Werkzeug-Ø sein", op.name));
    }
    let troch_zs = layers(op.z_top, op.depth, if op.stepdown > 0.0 { op.stepdown } else { tool.flute_len_eff().max(0.1) });
    let items: Vec<&Contour> = op.contours.iter().filter_map(|&i| p.contours.get(i)).collect();
    let refp = op.start_pt.unwrap_or(em.pos.xy());
    let ends: Vec<(P, P)> = items.iter().map(|c| if c.closed { (c.pts[0], c.pts[0]) } else { (c.pts[0], *c.pts.last().unwrap()) }).collect();
    let order = if op.keep_order { (0..items.len()).map(|i| (i, false)).collect() } else { order_items(&ends, true, refp) };
    for (ii, _) in order {
        let c = items[ii];
        let refp = op.start_pt.unwrap_or(em.pos.xy());
        if c.closed {
            let mut l = c.pts.clone();
            if area(&l) < 0.0 {
                l.reverse();
            }
            let l = rotate_to_point(&l, refp);
            if troch {
                troch_path(em, &l, true, &troch_zs, op, tool, (tw - tool.diameter) / 2.0, op.troch_step.clamp(1.0, 100.0) / 100.0 * tool.diameter, p.settings.rapid_feed);
            } else {
                cut_loop_layers(em, &l, &zs, op.z_top, tool, 0.0, false, &Tabs::none());
            }
        } else {
            let mut path = c.pts.clone();
            // am näheren Ende beginnen
            if path.last().unwrap().dist(refp) < path[0].dist(refp) {
                path.reverse();
            }
            if troch {
                troch_path(em, &path, false, &troch_zs, op, tool, (tw - tool.diameter) / 2.0, op.troch_step.clamp(1.0, 100.0) / 100.0 * tool.diameter, p.settings.rapid_feed);
            } else {
                em.go_above(path[0], op.z_top);
                for &z in &zs {
                    em.feed(P3::new(em.pos.x, em.pos.y, z), tool.plunge);
                    for q in &path[1..] {
                        em.feed(P3::new(q.x, q.y, z), tool.feed);
                    }
                    path.reverse();
                }
            }
        }
        em.retract_safe();
    }
}

pub(super) fn op_pocket(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    let r = tool.diameter / 2.0;
    let tol = p.settings.arc_tol;
    let fa = if op.finish_pass { op.finish_allow.max(0.0) } else { 0.0 };
    let d0 = r + op.allowance + fa;
    let stepover = (tool.diameter * op.stepover_pct.clamp(5.0, 95.0) / 100.0).max(0.01);
    let step = if op.stepdown > 0.0 { op.stepdown } else { tool.stepdown };
    let zs = layers(op.z_top, op.depth, step);
    let fin_zs = layers(op.z_top, op.depth, tool.flute_len_eff().max(0.1));
    for &ci in &op.contours {
        if p.contours.get(ci).map_or(false, |c| !c.closed) {
            warn.push(format!("{}: offene Kontur übersprungen", op.name));
        }
    }
    let areas = pocket_areas(p, op);
    if op.insel == Some(true) && areas.iter().all(|a| a.1.is_empty()) {
        warn.push(format!("{}: „Insel“ ist an, aber es ist keine gewählt – innere Kontur mit „Außen“ belegen oder „Inseln wählen“", op.name));
    }
    for (ci, islands) in areas {
        let c = &p.contours[ci];
        let mut region = vec![c.pts.clone()];
        region.extend(islands.iter().map(|&j| p.contours[j].pts.clone()));
        let oriented = orient_region(&region);
        let idx = EdgeIndex::new(&oriented, r.max(0.5));
        let safe_link = |a: P, b: P| -> bool {
            let n = ((a.dist(b) / 0.3f64.min(r * 0.4)).ceil() as usize).max(1);
            (0..=n).all(|i| {
                let q = a.lerp(b, i as f64 / n as f64);
                idx.inside(q) && idx.clear_of(q, d0 - 1e-3)
            })
        };
        let helix_fits = |q: P, rh: f64| idx.inside(q) && idx.clear_of(q, d0 + rh - 1e-3);
        let dir = |l: Vec<P>| if op.climb { l } else { reversed(&l) };
        let oi = em.oi;
        // vorgebohrt: Startpunkt der Bearbeitung oder ein früher gebohrtes Loch in der Tasche
        let drill = if op.entry == Entry::Vorgebohrt {
            let ok = |q: P| idx.inside(q) && idx.clear_of(q, d0 - 1e-3);
            let hole = op.start_pt.filter(|q| ok(*q)).or_else(|| {
                p.ops[..oi.min(p.ops.len())]
                    .iter()
                    .filter(|o| o.enabled && o.kind == OpKind::Bohren && o.depth + 1e-6 >= op.depth && p.tool(o.tool_id).map_or(false, |t| t.diameter + 0.05 >= tool.diameter))
                    .flat_map(|o| o.contours.iter())
                    .filter_map(|&i| p.contours.get(i).map(|c| c.center()))
                    .find(|q| ok(*q))
            });
            if hole.is_none() {
                warn.push(format!("{}: kein vorgebohrtes Loch in der Tasche gefunden (Startpunkt setzen oder vorher bohren) – taucht mit Helix ein", op.name));
            }
            hole
        } else {
            None
        };
        let wand = |q: P| !idx.clear_of(q, d0 + 0.02);
        let helix_on = matches!(op.entry, Entry::Helix | Entry::Vorgebohrt) && op.ramp_angle > 0.1;
        let mk = |pre: Option<&dyn Fn(P) -> bool>, seq: Vec<Cut>, depth: f64| -> Vec<Step> {
            let cx = Ctx {
                bb: BBox::of(&c.pts),
                r,
                stepover,
                safe: &safe_link,
                helix_fits: &helix_fits,
                helix: helix_on.then_some(op.helix_pct.clamp(10.0, 95.0) / 100.0 * r),
                ramp: op.entry != Entry::Senkrecht && op.ramp_angle > 0.1 && op.ramp_angle < 89.0,
                drill,
                direkt: if op.strategy == PocketStrategy::AdaptivSpeed { 2.0 * tool.diameter * op.adapt_pct.clamp(3.0, 60.0) / 100.0 } else { 0.0 },
                pre,
                s_per_mm: 60.0 / tool.feed.max(1.0),
                hop_s: (depth + 0.5) / air_down(tool).max(1.0) * 60.0 + 0.5,
                s_rapid: 60.0 / p.settings.rapid_feed.max(tool.feed).max(1.0),
                wand: &wand,
            };
            plan(seq, &cx)
        };
        // Schlichtbahn an Wand und Inseln in voller Tiefe
        let schlichten = |em: &mut Em, region: &Vec<Vec<P>>| {
            if fa > 0.0 {
                let fin = offset_region(region, r + op.allowance, tol);
                fin_speed(em, tool, true);
                let ft = fin_tool(tool);
                for l in order_nearest(fin.into_iter().map(dir).collect(), em.pos.xy(), |l| l[0]) {
                    let l = rotate_to_nearest(&l, op.start_pt.unwrap_or(em.pos.xy()));
                    let l = if op.corners { dogbone(&l, region, r + op.allowance, op.corner_style) } else { l };
                    em.comment("Schlichtbahn".into());
                    finish_loop(em, &l, &fin_zs, op.z_top, &ft, &Tabs::none(), if op.corners { 0.0 } else { op.lead }, fa, if op.climb { 1.0 } else { -1.0 });
                    em.retract_safe();
                }
                fin_speed(em, tool, false);
            }
        };
        let mut seq: Vec<Cut> = Vec::new();
        let mut cur = em.pos.xy();
        // Restmaterial: nur dort fräsen, wo ein größeres Werkzeug nicht hinkam
        if op.rest_tool != 0 {
            let Some(big) = p.tools.iter().find(|t| t.id == op.rest_tool) else {
                warn.push(format!("{}: Werkzeug T{} für das Restmaterial fehlt", op.name, op.rest_tool));
                continue;
            };
            let rb = big.diameter / 2.0;
            if rb <= r + 1e-6 {
                warn.push(format!("{}: Restmaterial – T{} ist nicht größer als das eigene Werkzeug", op.name, big.id));
                continue;
            }
            let db = rb + op.allowance + fa;
            let cbig = offset_region(&region, db, tol);
            let cidx = if cbig.is_empty() { None } else { Some(EdgeIndex::new(&orient_region(&cbig), rb.max(0.5))) };
            // Werkzeugmitte q schneidet Restmaterial, wenn die kleine Scheibe nicht in der Bahn des großen liegt
            let rest_at = |q: P| -> bool {
                match &cidx {
                    None => true,
                    Some(ci) => !(ci.inside(q) || ci.min_dist(q) <= rb - r - 0.02),
                }
            };
            let mut levels: Vec<Vec<Vec<P>>> = Vec::new();
            let mut k = 0;
            loop {
                let dd = d0 + k as f64 * stepover;
                if dd > db + stepover || k > 3000 {
                    break;
                }
                let res = offset_region(&region, dd, tol);
                if res.is_empty() {
                    break;
                }
                levels.push(res);
                k += 1;
            }
            for lev in levels.into_iter().rev() {
                for l in lev.into_iter().map(dir) {
                    let l = if op.corners { dogbone(&l, &region, d0, op.corner_style) } else { l };
                    // Schleife fein abtasten und in Stücke mit Restmaterial teilen
                    let w = LoopWalker::new(&l);
                    let n = ((w.per / 0.2).ceil() as usize).max(8);
                    let flags: Vec<bool> = (0..n).map(|i| rest_at(w.at(w.per * i as f64 / n as f64))).collect();
                    if !flags.iter().any(|f| *f) {
                        continue;
                    }
                    if flags.iter().all(|f| *f) {
                        seq.push(Cut::Loop(rotate_to_nearest(&l, cur)));
                        continue;
                    }
                    // Anfang an einer Stelle ohne Rest, dann Stücke sammeln (eine Stützstelle Zugabe je Seite)
                    let s0 = flags.iter().position(|f| !*f).unwrap();
                    let mut i = 0;
                    while i < n {
                        let idx0 = (s0 + i) % n;
                        if flags[idx0] {
                            let a = i;
                            while i < n && flags[(s0 + i) % n] {
                                i += 1;
                            }
                            let (sa, sb) = ((s0 + a) as f64 - 1.0, (s0 + i) as f64);
                            let mut run = vec![w.at(w.per * sa / n as f64)];
                            let m = ((sb - sa) * 2.0).ceil().max(1.0) as usize;
                            for q in 1..=m {
                                run.push(w.at(w.per * (sa + (sb - sa) * q as f64 / m as f64) / n as f64));
                            }
                            cur = *run.last().unwrap();
                            seq.push(Cut::Row(simplify(&run, false, 0.002)));
                        } else {
                            i += 1;
                        }
                    }
                }
            }
            if seq.is_empty() {
                warn.push(format!("{}: kein Restmaterial – T{} kommt überall hin", op.name, big.id));
                continue;
            }
            // im Restmaterial unten ist es frei (großes Werkzeug war schon da): senkrecht eintauchen
            let mut op2 = op.clone();
            op2.entry = Entry::Senkrecht;
            let big_was = |q: P| match &cidx {
                None => false,
                Some(ci) => ci.inside(q) || ci.min_dist(q) <= rb,
            };
            let steps = mk(Some(&big_was), seq, op.depth / zs.len() as f64);
            run_plan(em, &op2, tool, &steps, &zs, &safe_link, p.settings.rapid_feed);
            em.retract_safe();
            continue;
        }
        match op.strategy {
            PocketStrategy::Konturparallel | PocketStrategy::Spirale => {
                // Bahnen von innen nach außen sammeln
                let mut levels: Vec<Vec<Vec<P>>> = Vec::new();
                let mut k = 0;
                loop {
                    let dd = d0 + k as f64 * stepover;
                    let res = offset_region(&region, dd, tol);
                    if res.is_empty() || k > 3000 {
                        break;
                    }
                    levels.push(res);
                    k += 1;
                }
                if levels.is_empty() {
                    warn.push(format!("{}: Werkzeug Ø{} zu groß für Tasche ({})", op.name, fmt_num(tool.diameter), c.describe()));
                    continue;
                }
                if op.corners {
                    levels[0] = levels[0].iter().map(|l| dogbone(l, &region, d0, op.corner_style)).collect();
                }
                // von innen nach außen, Arm für Arm
                let levels: Vec<Vec<Vec<P>>> = levels.into_iter().map(|lev| lev.into_iter().map(dir).collect()).collect();
                let order = nest_order(levels, cur);
                if op.strategy == PocketStrategy::Spirale {
                    seq = spiral(order, stepover, &safe_link);
                } else {
                    seq.extend(order.into_iter().map(|(l, _)| Cut::Loop(l)));
                }
            }
            PocketStrategy::Adaptiv | PocketStrategy::AdaptivSpeed => {
                let bnd = offset_region(&region, d0, tol);
                if bnd.is_empty() {
                    warn.push(format!("{}: Werkzeug Ø{} zu groß für Tasche ({})", op.name, fmt_num(tool.diameter), c.describe()));
                    continue;
                }
                let ae = (tool.diameter * op.adapt_pct.clamp(3.0, 60.0) / 100.0).max(0.02);
                let rh = op.helix_pct.clamp(10.0, 95.0) / 100.0 * r;
                // runde Tasche ohne Insel: eine einzige Spirale von der Mitte bis zur Wand, am Schluss ein voller Kreis
                if let Some((m, rad)) = c.circle.filter(|k| islands.is_empty() && drill.map_or(true, |q| q.dist(k.0) < 0.05) && k.1 - d0 > rh + 0.01) {
                    seq.push(Cut::Line(schaelspirale(m, if helix_on || drill.is_some() { rh } else { 0.0 }, rad - d0, ae, op.climb)));
                    let zs_used = if op.stepdown <= 0.0 { layers(op.z_top, op.depth, tool.flute_len_eff().min(1.5 * tool.diameter).max(0.1)) } else { zs.clone() };
                    let steps = mk(None, seq, op.depth / zs_used.len() as f64);
                    run_plan(em, op, tool, &steps, &zs_used, &safe_link, p.settings.rapid_feed);
                    em.retract_safe();
                    schlichten(em, &region);
                    continue;
                }
                // etwas Luft zur Wand für die Sehnen der Bahn, die Wandbahn am Schluss nimmt den Rest mit
                let inside = |q: P| idx.inside(q) && idx.clear_of(q, d0 + 0.01);
                let room = |q: P, m: f64| idx.inside(q) && idx.clear_of(q, d0 + m);
                for (fresh, l) in adaptive(&bnd, BBox::of(&c.pts), r, ae, rh, op.climb, op.strategy == PocketStrategy::AdaptivSpeed, drill, &inside, &room) {
                    if l.len() > 1 {
                        seq.push(if fresh { Cut::Line(l) } else { Cut::Row(l) });
                    }
                }
                // lauter ganz kurze Bögen = enge Kanäle: da ist man mehr unterwegs als am Schneiden
                let len: Vec<f64> = seq.iter().filter_map(|c| if let Cut::Row(l) = c { Some(perimeter(l, false)) } else { None }).collect();
                if len.len() > 200 && len.iter().filter(|l| **l < 3.0 * r).count() * 3 > len.len() * 2 {
                    warn.push(format!("{}: enge Kanäle – hier ist „Wirbelfräsen“ oder „Konturparallel“ deutlich schneller als „{}“", op.name, op.strategy.short()));
                }
                let bnd: Vec<Vec<P>> = bnd.into_iter().map(dir).map(|l| if op.corners { dogbone(&l, &region, d0, op.corner_style) } else { l }).collect();
                for l in order_nearest(bnd, cur, |l| l[0]) {
                    seq.push(Cut::Loop(l));
                }
            }
            PocketStrategy::ZeilenEinseitig => {
                let bnd = offset_region(&region, d0, tol);
                if bnd.is_empty() {
                    warn.push(format!("{}: Werkzeug Ø{} zu groß für Tasche ({})", op.name, fmt_num(tool.diameter), c.describe()));
                    continue;
                }
                for row in oneway_rows(&bnd, op.line_angle, stepover, op.climb, &safe_link) {
                    cur = row[1];
                    seq.push(Cut::Row(row));
                }
                let bnd: Vec<Vec<P>> = bnd.into_iter().map(dir).map(|l| if op.corners { dogbone(&l, &region, d0, op.corner_style) } else { l }).collect();
                for l in order_nearest(bnd, cur, |l| l[0]) {
                    let l = rotate_to_nearest(&l, cur);
                    cur = l[0];
                    seq.push(Cut::Loop(l));
                }
            }
            PocketStrategy::Wirbel => {
                let tw = if op.troch_width > 0.0 { op.troch_width } else { tool.diameter * 1.6 };
                if tw <= tool.diameter * 1.05 {
                    warn.push(format!("{}: Wirbelfräsen – Bahnbreite muss größer als der Werkzeug-Ø sein", op.name));
                    continue;
                }
                let rho = (tw - tool.diameter) / 2.0;
                let spacing = 2.0 * rho + 0.8 * tool.diameter;
                let step_t = op.troch_step.clamp(1.0, 100.0) / 100.0 * tool.diameter;
                // Mittellinien der Wirbelgänge: am Rand beginnend nach innen, zuletzt eine halbe Stufe extra
                let mut levels: Vec<Vec<Vec<P>>> = Vec::new();
                let mut dd = d0 + rho;
                loop {
                    let res = offset_region(&region, dd, tol);
                    if res.is_empty() || levels.len() > 2000 {
                        break;
                    }
                    levels.push(res);
                    dd += spacing;
                }
                if levels.is_empty() {
                    warn.push(format!("{}: Tasche zu schmal für Wirbelfräsen mit {} mm Bahnbreite – kleinere Bahnbreite oder Konturparallel", op.name, fmt_num(tw)));
                    continue;
                }
                let extra = offset_region(&region, dd - spacing / 2.0, tol);
                if !extra.is_empty() {
                    levels.push(extra);
                }
                // von innen nach außen, Arm für Arm: ein Bereich wird fertig, bevor es zum nächsten geht
                let levels: Vec<Vec<Vec<P>>> = levels.into_iter().map(|lev| lev.into_iter().map(dir).collect()).collect();
                for (l, _) in nest_order(levels, cur) {
                    let l = rotate_to_nearest(&l, cur);
                    let pts = troch_points(&l, true, rho, step_t, op.climb);
                    if let Some(last) = pts.last() {
                        cur = *last;
                    }
                    seq.push(Cut::Troch(pts, l[0]));
                }
                // Wand am Ende jeder Ebene glatt nachfahren
                let bnd: Vec<Vec<P>> = offset_region(&region, d0, tol).into_iter().map(dir).map(|l| if op.corners { dogbone(&l, &region, d0, op.corner_style) } else { l }).collect();
                for l in order_nearest(bnd, cur, |l| l[0]) {
                    let l = rotate_to_nearest(&l, cur);
                    cur = l[0];
                    seq.push(Cut::Loop(l));
                }
            }
            PocketStrategy::Zeilen => {
                let bnd = offset_region(&region, d0, tol);
                if bnd.is_empty() {
                    warn.push(format!("{}: Werkzeug Ø{} zu groß für Tasche ({})", op.name, fmt_num(tool.diameter), c.describe()));
                    continue;
                }
                let chains = zigzag_chains(&bnd, op.line_angle, stepover, &safe_link);
                let chains = order_nearest(chains, cur, |ch| ch[0]);
                for ch in chains {
                    cur = *ch.last().unwrap();
                    seq.push(Cut::Line(ch));
                }
                // am Ende jeder Ebene einmal an der Kontur entlang (Restmaterial an den Rändern)
                let bnd: Vec<Vec<P>> = bnd.into_iter().map(dir).map(|l| if op.corners { dogbone(&l, &region, d0, op.corner_style) } else { l }).collect();
                for l in order_nearest(bnd, cur, |l| l[0]) {
                    let l = rotate_to_nearest(&l, cur);
                    cur = l[0];
                    seq.push(Cut::Loop(l));
                }
            }
        }
        // was die Bahnen stehen lassen (große Überlappung, schmale Arme), noch nachräumen
        if !seq.is_empty() && (op.strategy == PocketStrategy::Wirbel || op.stepover_pct > 50.0) && !op.strategy.adaptiv() {
            nachraeumen(&mut seq, BBox::of(&c.pts), r, stepover, &|off| offset_region(&region, d0 + off, tol).into_iter().map(dir).collect());
        }
        let zs_used = match op.strategy {
            PocketStrategy::Wirbel if op.stepdown <= 0.0 => layers(op.z_top, op.depth, tool.flute_len_eff().max(0.1)),
            // wenig seitliche Zustellung, dafür tief – aber nicht tiefer als 1,5 × Ø
            PocketStrategy::Adaptiv | PocketStrategy::AdaptivSpeed if op.stepdown <= 0.0 => layers(op.z_top, op.depth, tool.flute_len_eff().min(1.5 * tool.diameter).max(0.1)),
            _ => zs.clone(),
        };
        let steps = mk(None, seq, op.depth / zs_used.len() as f64);
        run_plan(em, op, tool, &steps, &zs_used, &safe_link, p.settings.rapid_feed);
        em.retract_safe();
        schlichten(em, &region);
    }
}

/// Schälen in einer runden Tasche: Spirale von `r0` bis `r1`, je Umdrehung um `ae` weiter, dann der ganze Kreis an der Wand
fn schaelspirale(m: P, r0: f64, r1: f64, ae: f64, ccw: bool) -> Vec<P> {
    let sgn = if ccw { 1.0 } else { -1.0 };
    let mut l = vec![m];
    let mut w = 0.0f64;
    let mut rho = r0;
    let schritt = |rho: f64| (2.0 * (1.0 - 0.002 / rho.max(0.05)).max(0.0).acos()).clamp(0.01, 0.25);
    loop {
        l.push(P::polar(m, rho, sgn * w));
        if rho >= r1 - 1e-9 {
            break;
        }
        let d = schritt(rho);
        w += d;
        rho = (rho + ae * d / (2.0 * PI)).min(r1);
    }
    // voller Kreis mit ein paar Grad Überlappung
    let ganz = 2.0 * PI + 0.05;
    let n = (ganz / schritt(r1)).ceil() as usize;
    l.extend((1..=n).map(|k| P::polar(m, r1, sgn * (w + ganz * k as f64 / n as f64))));
    l
}

/// Fase: Abstand Werkzeugmitte–Kante (zur Luftseite) und Tiefe der Spitze; None ohne Spitzenwinkel
pub fn chamfer_geom(op: &Operation, tool: &Tool) -> Option<(f64, f64)> {
    let a = tool.angle;
    if !(tool.kind.is_vbit() || tool.kind == ToolKind::Bohrer) || !(a > 1.0 && a < 179.0) {
        return None;
    }
    let ta = (a / 2.0).to_radians().tan();
    let h = op.chamfer.max(0.0) / ta;
    let zt = h + op.chamfer_extra.max(0.0);
    let o = tool.tip_d.max(0.0) / 2.0 + op.chamfer_extra.max(0.0) * ta;
    Some((o, zt))
}

fn op_chamfer(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    let Some((o, zt)) = chamfer_geom(op, tool) else {
        warn.push(format!("{}: für eine Fase einen Fasenfräser oder Gravierstichel (mit Spitzenwinkel) wählen", op.name));
        return;
    };
    let ta = (tool.angle / 2.0).to_radians().tan();
    if tool.tip_d.max(0.0) / 2.0 + zt * ta > tool.diameter / 2.0 + 1e-6 {
        warn.push(format!("{}: Fase {} mm ist zu breit für {} (Kegel zu kurz)", op.name, fmt_num(op.chamfer), tool.label()));
    }
    let tol = p.settings.arc_tol;
    let zs = if op.stepdown > 0.0 { layers(op.z_top, zt, op.stepdown) } else { vec![op.z_top - zt] };
    let items: Vec<&Contour> = op.contours.iter().filter_map(|&i| p.contours.get(i)).collect();
    let refp = op.start_pt.unwrap_or(em.pos.xy());
    let items = order_nearest(items, refp, |c| c.pts[0]);
    for c in items {
        if !c.closed {
            warn.push(format!("{}: offene Kontur übersprungen (Fase nur an geschlossenen Konturen)", op.name));
            continue;
        }
        // Außenkonturen außen, Löcher/Taschen (ungerade Verschachtelung) innen anfasen
        let inside = op.fase_innen.unwrap_or(c.depth % 2 == 1);
        let d = if inside { o } else { -o };
        let loops = if o < 1e-6 {
            let mut l = c.pts.clone();
            if area(&l) < 0.0 {
                l.reverse();
            }
            vec![l]
        } else {
            offset_region(&[c.pts.clone()], d, tol)
        };
        if loops.is_empty() {
            warn.push(format!("{}: Fase passt nicht in Kontur ({})", op.name, c.describe()));
            continue;
        }
        let sgn = if inside { 1.0 } else { -1.0 };
        for l in loops {
            let l = if (sgn > 0.0) == op.climb { l } else { reversed(&l) };
            let l = rotate_to_point(&l, op.start_pt.unwrap_or(em.pos.xy()));
            cut_loop_layers(em, &l, &zs, op.z_top, tool, 0.0, false, &Tabs::none());
            em.retract_safe();
        }
    }
}

/// Kreistasche wie in Estlcam: Helix nach unten, dann Kreisbahnen nach außen
fn op_circle_pocket(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    let r = tool.diameter / 2.0;
    let fa = if op.finish_pass { op.finish_allow.max(0.0) } else { 0.0 };
    let step = if op.stepdown > 0.0 { op.stepdown } else { tool.stepdown };
    let so = (tool.diameter * op.stepover_pct.clamp(5.0, 95.0) / 100.0).max(0.01);
    let z_bottom = op.z_top - op.depth;
    let ang = if op.entry == Entry::Senkrecht { 0.0 } else { op.ramp_angle.max(0.5) };
    let ccw = op.climb;
    let items: Vec<&Contour> = op.contours.iter().filter_map(|&i| p.contours.get(i)).collect();
    let pts: Vec<P> = items.iter().map(|c| c.center()).collect();
    let order = if op.keep_order { (0..pts.len()).collect() } else { order_points(&pts, em.pos.xy()) };
    let items: Vec<&Contour> = order.into_iter().map(|i| items[i]).collect();
    for c in items {
        let Some((cc, rad)) = c.circle else {
            warn.push(format!("{}: Kreistasche nur für Kreise – „{}“ übersprungen (Tasche verwenden)", op.name, c.describe()));
            continue;
        };
        let rw = rad - r - op.allowance;
        let rr = rw - fa;
        if rr < -1e-6 {
            warn.push(format!("{}: Fräser Ø{} ist zu groß für Ø{}", op.name, fmt_num(tool.diameter), fmt_num(2.0 * rad)));
            continue;
        }
        // Steigung je Umdrehung auf dem Kreis mit Radius rho
        let pitch = |rho: f64| -> f64 {
            if ang > 0.0 && rho > 1e-3 {
                (2.0 * PI * rho * ang.to_radians().tan()).min(step).max(0.02)
            } else {
                step
            }
        };
        let at = |rho: f64, z: f64| P3::new(cc.x + rho, cc.y, z);
        if rr < 0.02 {
            // Loch so groß wie der Fräser: senkrecht bohren
            em.go_above(cc, op.z_top);
            em.feed(P3::new(cc.x, cc.y, z_bottom), tool.plunge);
            em.retract_safe();
            continue;
        }
        let rho0 = (0.5 * r).min(rr);
        if rr <= 0.95 * r + 1e-9 {
            // Loch bis knapp 2 × Fräser-Ø: durchgehende Helix gleich an der Wand (die Mitte wird mit
            // abgetragen, weil der Bahnradius kleiner als der Fräserradius ist), dann ein Kreis am Grund
            em.go_above(P::new(cc.x + rr, cc.y), op.z_top);
            em.feed(at(rr, op.z_top), tool.plunge);
            let dz = pitch(rr);
            let turns = ((op.depth / dz).ceil() as usize).clamp(1, 5000);
            for t in 1..=turns {
                em.arc(at(rr, op.z_top - op.depth * t as f64 / turns as f64), cc, ccw, tool.feed);
            }
            em.arc(at(rr, z_bottom), cc, ccw, tool.feed);
        } else {
            let n = ((rr - rho0) / so).ceil().max(1.0) as usize;
            let rings: Vec<f64> = (0..=n).map(|k| rho0 + (rr - rho0) * k as f64 / n as f64).collect();
            let zs = layers(op.z_top, op.depth, step);
            let mut zp = op.z_top;
            for (li, &z) in zs.iter().enumerate() {
                if li == 0 {
                    em.go_above(P::new(cc.x + rho0, cc.y), op.z_top);
                    em.feed(at(rho0, op.z_top), tool.plunge);
                } else {
                    // innen über der vorigen Ebene zurück zum innersten Kreis
                    em.feed(at(rho0, zp), troch_back(tool, p.settings.rapid_feed));
                }
                let dz = pitch(rho0);
                let turns = (((zp - z) / dz).ceil() as usize).clamp(1, 5000);
                for t in 1..=turns {
                    em.arc(at(rho0, zp - (zp - z) * t as f64 / turns as f64), cc, ccw, tool.feed);
                }
                // Grund glätten: nicht nötig, wenn der nächste Kreis die Mitte mit überstreicht
                if rings[1] > 0.98 * r {
                    em.arc(at(rho0, z), cc, ccw, tool.feed);
                }
                for &rho in &rings[1..] {
                    em.feed(at(rho, z), tool.feed);
                    em.arc(at(rho, z), cc, ccw, tool.feed);
                }
                zp = z;
            }
        }
        // Schlichtbahn: Wand in voller Tiefe (so tief die Schneide reicht)
        if fa > 0.0 {
            em.comment("Schlichtbahn".into());
            for z in layers(op.z_top, op.depth, tool.flute_len_eff().max(0.1)) {
                em.feed(at(rr, z), tool.feed);
                em.feed(at(rw, z), tool.feed);
                em.arc(at(rw, z), cc, ccw, tool.feed);
                em.feed(at(rr, z), tool.feed);
            }
        }
        // zur Mitte, dann gerade hoch
        em.feed(P3::new(cc.x, cc.y, em.pos.z), tool.feed);
        em.retract_safe();
    }
}

/// Bohrungen einer oder mehrerer aufeinanderfolgender Bearbeitungen mit demselben Bohrer, in kurzer Reihenfolge
fn op_drill(em: &mut Em, p: &Project, ops: &[(usize, Operation, Tool)], warn: &mut Vec<String>) {
    let mut holes: Vec<(P, usize)> = Vec::new();
    for (k, (_, op, tool)) in ops.iter().enumerate() {
        for c in op.contours.iter().filter_map(|&ci| p.contours.get(ci)) {
            if let Some((_, r)) = c.circle {
                if tool.diameter > 2.0 * r + 0.05 {
                    warn.push(format!("{}: Bohrer Ø{} größer als Kreis Ø{:.2}", op.name, fmt_num(tool.diameter), 2.0 * r));
                }
            }
            holes.push((c.center(), k));
        }
    }
    let pts: Vec<P> = holes.iter().map(|h| h.0).collect();
    let order: Vec<usize> = if ops.iter().any(|o| o.1.keep_order) { (0..pts.len()).collect() } else { order_points(&pts, em.pos.xy()) };
    let mut last = 0;
    for i in order {
        let (q, k) = holes[i];
        let (oi, op, tool) = &ops[k];
        let fd = if tool.drill_feed > 0.0 { tool.drill_feed } else { tool.plunge };
        if k != last {
            em.mv.push(Mv::OpStart(*oi));
            last = k;
        }
        let z_bottom = op.z_top - op.depth;
        let za = op.z_top + p.settings.clearance;
        em.go_above(q, op.z_top);
        if op.peck > 0.0 {
            let mut z = op.z_top;
            while z > z_bottom + 1e-9 {
                let zn = (z - op.peck).max(z_bottom);
                if z < op.z_top {
                    em.rapid(P3::new(q.x, q.y, z + 0.3));
                }
                em.feed(P3::new(q.x, q.y, zn), fd);
                z = zn;
                if z > z_bottom + 1e-9 {
                    em.rapid(P3::new(q.x, q.y, za));
                }
            }
        } else {
            em.feed(P3::new(q.x, q.y, z_bottom), fd);
        }
        if op.dwell > 0.0 {
            em.mv.push(Mv::Dwell(op.dwell));
        }
        em.rapid(P3::new(q.x, q.y, za));
    }
    em.retract_safe();
}

fn op_thread(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>, err: &mut Vec<String>) {
    let internal = op.kind == OpKind::GewindeInnen;
    let calc = thread::calc(op, tool, internal);
    for w in &calc.warnings {
        warn.push(format!("{}: {}", op.name, w));
    }
    if !calc.errors.is_empty() {
        for e in &calc.errors {
            err.push(format!("{}: {}", op.name, e));
        }
        return;
    }
    let mut centers: Vec<P> = Vec::new();
    for &ci in &op.contours {
        if let Some(c) = p.contours.get(ci) {
            if let Some((_, r)) = c.circle {
                let dia = 2.0 * r;
                if internal && dia > op.thread.major + 0.01 {
                    warn.push(format!("{}: Kreis Ø{:.2} ist größer als das Gewinde {} – stimmt die Auswahl?", op.name, dia, op.thread.standard));
                }
                if !internal && dia + 0.01 < op.thread.major * 0.9 {
                    warn.push(format!("{}: Zapfen Ø{:.2} ist kleiner als Gewinde-Ø {:.2}", op.name, dia, op.thread.major));
                }
            } else {
                warn.push(format!("{}: Kontur ist kein Kreis – Mitte des Umrisses verwendet", op.name));
            }
            centers.push(c.center());
        }
    }
    // Kernloch in diesem Programm schon gebohrt? Dann im Loch mit Eilgang hinunter
    let cored = internal
        && op.contours.iter().all(|ci| {
            p.ops[..em.oi.min(p.ops.len())]
                .iter()
                .any(|o| o.enabled && matches!(o.kind, OpKind::Bohren | OpKind::Kreistasche | OpKind::KonturInnen | OpKind::Tasche) && o.contours.contains(ci) && o.z_top - o.depth <= op.z_top - op.depth + 1e-6)
        });
    let order = if op.keep_order { (0..centers.len()).collect() } else { order_points(&centers, em.pos.xy()) };
    for c in order.into_iter().map(|i| centers[i]) {
        em.comment(format!(
            "{} {} {}  Tiefe {}",
            if internal { "Innengewinde" } else { "Außengewinde" },
            op.thread.standard,
            if op.thread.right_hand { "rechts" } else { "links" },
            fmt_num(op.depth)
        ));
        thread::thread_moves(em, op, tool, c, internal, &calc, cored);
        em.retract_safe();
    }
}

/// Gesamtes Programm erzeugen
/// Außenkontur: andere Teile näher als der Fräser breit ist? (Anzahl der Paare, kleinster Abstand)
fn nachbar_zu_nah(p: &Project, op: &Operation, d: f64) -> Option<(usize, f64)> {
    // nur die Umrisse, die nicht in einem anderen Teil liegen; grob genügt
    let teile: Vec<(usize, Vec<P>, BBox)> = p.contours.iter().enumerate().filter(|(_, c)| c.closed && c.parent.is_none()).map(|(i, c)| (i, simplify(&c.pts, true, 0.02), c.bbox())).collect();
    let mut n = 0;
    let mut min = f64::INFINITY;
    for &i in &op.contours {
        let Some((_, a, ba)) = teile.iter().find(|t| t.0 == i) else { continue };
        for (j, b, bb) in &teile {
            // Paare nur einmal zählen
            if *j == i || *j < i && op.contours.contains(j) || bb.min.x > ba.max.x + d || bb.max.x < ba.min.x - d || bb.min.y > ba.max.y + d || bb.max.y < ba.min.y - d {
                continue;
            }
            // übereinander gezeichnet (z. B. erweiterte Taschen) ist kein Nachbar
            if b.iter().any(|q| point_in_poly(*q, a)) || a.iter().any(|q| point_in_poly(*q, b)) {
                continue;
            }
            let mut m = f64::INFINITY;
            for (x, y) in [(a, b), (b, a)] {
                for q in x.iter() {
                    for k in 0..y.len() {
                        m = m.min(dist_point_seg(*q, y[k], y[(k + 1) % y.len()]));
                    }
                }
            }
            if m > 0.01 && m < d - 0.05 {
                n += 1;
                min = min.min(m);
            }
        }
    }
    (n > 0).then_some((n, min))
}

/// Ein Stück des Ablaufs: Bearbeitung, bei „Teil für Teil“ nur ihre Konturen an einem Teil
struct Stueck {
    oi: usize,
    /// Konturen und Inseln dieses Teils, Nummer des Teils
    nur: Option<(Vec<usize>, Vec<usize>, usize)>,
}

/// In welcher Folge gefräst wird. „Teil für Teil“ gilt immer für die Bearbeitungen, die nacheinander mit demselben
/// Werkzeug laufen – so kommt kein einziger Werkzeugwechsel dazu.
fn ablauf(p: &Project) -> (Vec<Stueck>, usize) {
    let n = p.contours.len();
    let an: Vec<usize> = (0..p.ops.len()).filter(|&i| p.ops[i].enabled).collect();
    let mut plan: Vec<Stueck> = Vec::new();
    let wurzel = |mut i: usize| {
        for _ in 0..n {
            match p.contours.get(i).and_then(|c| c.parent) {
                Some(e) => i = e,
                None => break,
            }
        }
        i
    };
    let wurzeln: std::collections::BTreeSet<usize> = an.iter().flat_map(|&i| p.ops[i].contours.iter().copied()).filter(|&c| c < n).map(wurzel).filter(|&c| p.contours[c].closed).collect();
    if !p.teilweise || wurzeln.len() < 2 {
        plan.extend(an.into_iter().map(|oi| Stueck { oi, nur: None }));
        return (plan, wurzeln.len());
    }
    let teile = super::platte::teile(p, &(0..n).collect());
    let mut von = vec![usize::MAX; n];
    let mut mitte = Vec::with_capacity(teile.len());
    for (k, t) in teile.iter().enumerate() {
        let mut b = BBox::empty();
        for &c in t {
            von[c] = k;
            let x = p.contours[c].bbox();
            b.add(x.min);
            b.add(x.max);
        }
        mitte.push(b.center());
    }
    let mut pos = P::new(0.0, 0.0);
    let mut i = 0;
    while i < an.len() {
        let mut j = i + 1;
        while j < an.len() && p.ops[an[j]].tool_id == p.ops[an[i]].tool_id {
            j += 1;
        }
        let lauf = &an[i..j];
        i = j;
        if lauf.len() < 2 {
            plan.push(Stueck { oi: lauf[0], nur: None });
            continue;
        }
        // Konturen jeder Bearbeitung nach Teilen
        let mut je: std::collections::BTreeMap<usize, Vec<(usize, Vec<usize>, Vec<usize>)>> = Default::default();
        for &oi in lauf {
            for (insel, l) in [(false, &p.ops[oi].contours), (true, &p.ops[oi].islands)] {
                for &c in l.iter().filter(|c| **c < n) {
                    let v = je.entry(von[c]).or_default();
                    if v.last().map_or(true, |x| x.0 != oi) {
                        if insel {
                            continue;
                        }
                        v.push((oi, Vec::new(), Vec::new()));
                    }
                    let x = v.last_mut().unwrap();
                    if insel { x.2.push(c) } else { x.1.push(c) }
                }
            }
        }
        // leere Bearbeitungen trotzdem melden
        plan.extend(lauf.iter().filter(|&&oi| p.ops[oi].contours.is_empty()).map(|&oi| Stueck { oi, nur: None }));
        let k: Vec<usize> = je.keys().copied().collect();
        let punkte: Vec<P> = k.iter().map(|&k| mitte.get(k).copied().unwrap_or(pos)).collect();
        for (nr, x) in order_points(&punkte, pos).into_iter().enumerate() {
            for (oi, c, l) in je.remove(&k[x]).unwrap_or_default() {
                plan.push(Stueck { oi, nur: Some((c, l, nr + 1)) });
            }
            if nr + 1 == k.len() {
                pos = punkte[x];
            }
        }
    }
    (plan, wurzeln.len())
}

pub fn generate(p: &Project) -> Program {
    let mut em = Em::new(p.settings.safe_z, p.settings.clearance);
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let mut cur_tool: Option<u32> = None;
    let mut cur_rpm: f64 = -1.0;
    // Bohr-Schritte, die schon mit einem früheren zusammen gebohrt wurden
    let mut merged: Vec<usize> = Vec::new();
    let (plan, teile) = ablauf(p);
    let mut geprueft = vec![false; p.ops.len()];
    // 3D-Bahnen dauern viel länger als alles andere
    let last: Vec<f64> = plan.iter().map(|s| if p.ops[s.oi].kind.ist_3d() { 40.0 } else { 1.0 }).collect();
    let (ganz, zahl, mut getan) = (last.iter().sum::<f64>().max(1.0), plan.len(), 0.0);
    for (nr, Stueck { oi, nur }) in plan.into_iter().enumerate() {
        let (von, bis) = (getan / ganz, (getan + last[nr]) / ganz);
        getan += last[nr];
        super::stand::schritt((von * 1e6) as usize, 1_000_000);
        super::stand::text(|| format!("{} von {}: {}", nr + 1, zahl, p.ops[oi].name));
        if merged.contains(&oi) {
            continue;
        }
        let ganz = &p.ops[oi];
        let teil = nur.as_ref().map(|n| n.2);
        let stueck = nur.map(|(contours, islands, _)| {
            let mut o = Operation { contours: Vec::new(), islands: Vec::new(), ..ganz.clone() };
            o.contours = contours;
            o.islands = islands;
            o
        });
        let op = stueck.as_ref().unwrap_or(ganz);
        let erst = !std::mem::replace(&mut geprueft[oi], true);
        if p.tools.iter().filter(|t| t.id == op.tool_id).count() > 1 && !warnings.iter().any(|w: &String| w.contains(&format!("T{} ist doppelt", op.tool_id))) {
            warnings.push(format!("Werkzeugnummer T{} ist doppelt vergeben – in der Werkzeugliste eine andere Nummer geben", op.tool_id));
        }
        let Some(tool) = p.tool(op.tool_id) else {
            errors.push(format!("{}: Werkzeug T{} nicht gefunden", op.name, op.tool_id));
            continue;
        };
        if op.contours.is_empty() {
            warnings.push(format!("{}: keine Konturen zugewiesen", op.name));
            continue;
        }
        if erst && op.kind == OpKind::KonturAussen {
            if let Some((n, d)) = nachbar_zu_nah(p, ganz, tool.diameter) {
                warnings.push(format!("{}: Fräser Ø{} schneidet ins Nachbarteil – an {} {} sind es nur {} mm Abstand. Teile weiter auseinander legen oder kleineren Fräser nehmen.", op.name, fmt_num(tool.diameter), n, if n == 1 { "Stelle" } else { "Stellen" }, fmt_num((d * 100.0).round() / 100.0)));
            }
        }
        if op.depth <= 0.0 && op.kind != OpKind::Fase {
            warnings.push(format!("{}: Tiefe ist 0", op.name));
            continue;
        }
        let rpm = if tool.max_rpm > 0.0 { tool.rpm.min(tool.max_rpm) } else { tool.rpm };
        if cur_tool != Some(tool.id) {
            em.retract_safe();
            em.mv.push(Mv::ToolChange(tool.clone()));
            em.mv.push(Mv::Spindle { rpm, delay: p.settings.spindle_delay });
            cur_tool = Some(tool.id);
            cur_rpm = rpm;
        } else if (cur_rpm - rpm).abs() > 0.5 {
            em.mv.push(Mv::Spindle { rpm, delay: 1.0 });
            cur_rpm = rpm;
        }
        em.mv.push(Mv::OpStart(oi));
        em.comment(match teil {
            Some(t) => format!("--- Teil {}: {} ({}) mit {} ---", t, op.name, op.kind.label(), tool.label()),
            None => format!("--- {} ({}) mit {} ---", op.name, op.kind.label(), tool.label()),
        });
        let tool0 = tool;
        if !tool_fits(op.kind, tool) && !op.kind.is_thread() && !matches!(op.kind, OpKind::Fase | OpKind::VCarve) {
            warnings.push(format!("{}: {} ist ein {} und passt nicht zu „{}“", op.name, tool.label(), tool.kind.label(), op.kind.label()));
        }
        // tiefer anfangen geht nur, wo vorher schon geräumt wurde
        if op.z_top < -1e-6 {
            let free = |i: usize| {
                let Some(c) = p.contours.get(i) else { return true };
                p.ops[..oi].iter().any(|o| {
                    o.enabled
                        && matches!(o.kind, OpKind::Tasche | OpKind::Kreistasche | OpKind::Schruppen3d)
                        && o.z_top - o.depth <= op.z_top + 1e-6
                        && o.contours.iter().filter_map(|&k| p.contours.get(k)).any(|k| k.closed && (point_in_poly(c.pts[0], &k.pts) || point_in_poly(c.center(), &k.pts)))
                })
            };
            if !op.contours.iter().all(|&i| free(i)) {
                warnings.push(format!("{}: Starttiefe {} mm – dort räumt vorher keine Tasche so tief. Der Fräser fährt im Eilgang bis kurz darüber!", op.name, fmt_num(-op.z_top)));
            }
        }
        em.oi = oi;
        let (op_l, tool_l) = apply_limits(op, tool, &mut warnings);
        let (op, tool) = (&op_l, &tool_l);
        match op.kind {
            OpKind::KonturAussen | OpKind::KonturInnen => op_contour(&mut em, p, op, tool, &mut warnings),
            OpKind::AufLinie => op_on_line(&mut em, p, op, tool, &mut warnings),
            OpKind::Tasche => op_pocket(&mut em, p, op, tool, &mut warnings),
            OpKind::Bohren => {
                // gleich danach folgende Bohr-Schritte mit demselben Bohrer gemeinsam ordnen
                let mut group = vec![(oi, op.clone(), tool.clone())];
                if !op.keep_order && teil.is_none() {
                    for (oj, o) in p.ops.iter().enumerate().skip(oi + 1) {
                        if !o.enabled {
                            continue;
                        }
                        if o.kind != OpKind::Bohren || o.tool_id != op.tool_id || o.keep_order || o.contours.is_empty() || o.depth <= 0.0 {
                            break;
                        }
                        let (o2, t2) = apply_limits(o, tool0, &mut warnings);
                        group.push((oj, o2, t2));
                        merged.push(oj);
                    }
                }
                op_drill(&mut em, p, &group, &mut warnings)
            }
            OpKind::GewindeInnen | OpKind::GewindeAussen => {
                op_thread(&mut em, p, op, tool, &mut warnings, &mut errors)
            }
            OpKind::Kreistasche => op_circle_pocket(&mut em, p, op, tool, &mut warnings),
            OpKind::Fase => op_chamfer(&mut em, p, op, tool, &mut warnings),
            OpKind::VCarve => op_vcarve(&mut em, p, op, tool, &mut warnings),
            OpKind::Schruppen3d | OpKind::Schlichten3d => super::stand::abschnitt(von, bis, || super::relief::fahren(&mut em, p, op, tool, &mut warnings)),
        }
        em.retract_safe();
    }
    if cur_tool.is_some() {
        em.retract_safe();
        em.mv.push(Mv::SpindleOff);
    }
    let _ = PI;
    // je Teil einmal gemeldet genügt einmal
    let mut da = std::collections::HashSet::new();
    warnings.retain(|w| da.insert(w.clone()));
    da.clear();
    errors.retain(|w| da.insert(w.clone()));
    Program { moves: em.mv, warnings, errors, stege: em.stege, teile }
}

/// Grenzwerte des Werkzeugs anwenden (Schutz vor Tippfehlern): Arbeitskopien von Schritt und Werkzeug, mit Hinweisen
pub fn apply_limits(op: &Operation, tool: &Tool, warnings: &mut Vec<String>) -> (Operation, Tool) {
    let mut o = op.clone();
    let mut t = tool.clone();
    let name = &op.name;
    if t.max_feed > 0.0 {
        if t.feed > t.max_feed + 1e-9 {
            warnings.push(format!("{}: Vorschub {:.0} mm/min auf das Maximum von {} ({:.0} mm/min) begrenzt", name, t.feed, t.label(), t.max_feed));
            t.feed = t.max_feed;
        }
        t.plunge = t.plunge.min(t.max_feed);
    }
    if t.max_rpm > 0.0 && t.rpm > t.max_rpm + 0.5 {
        warnings.push(format!("{}: Drehzahl {:.0} auf das Maximum von {} ({:.0} U/min) begrenzt", name, t.rpm, t.label(), t.max_rpm));
        t.rpm = t.max_rpm;
    }
    if t.max_stepdown > 0.0 {
        let m = t.max_stepdown;
        if o.stepdown > m + 1e-9 {
            warnings.push(format!("{}: Zustellung {} mm ist größer als das Maximum von {} ({} mm) – begrenzt", name, fmt_num(o.stepdown), t.label(), fmt_num(m)));
            o.stepdown = m;
        }
        if o.stepdown <= 0.0 && t.stepdown > m + 1e-9 {
            warnings.push(format!("{}: Zustellung des Werkzeugs ({} mm) ist größer als sein Maximum ({} mm) – begrenzt", name, fmt_num(t.stepdown), fmt_num(m)));
        }
        t.stepdown = t.stepdown.min(m);
        // „ganze Schneidenlänge“ (Wirbelfräsen, Schlichtbahn) ebenfalls begrenzen
        if t.flute_len_eff() > m {
            t.flute_len = m;
        }
    }
    if t.max_ramp > 0.0 && t.max_ramp < 89.9 {
        match o.kind {
            OpKind::KonturAussen | OpKind::KonturInnen | OpKind::Tasche | OpKind::Kreistasche | OpKind::Schruppen3d => {
                if o.entry == Entry::Senkrecht && o.rest_tool == 0 {
                    o.entry = if matches!(o.kind, OpKind::Tasche | OpKind::Kreistasche | OpKind::Schruppen3d) { Entry::Helix } else { Entry::Rampe };
                    warnings.push(format!("{}: {} darf nicht senkrecht eintauchen – taucht mit {}° ein", name, t.label(), fmt_num(t.max_ramp.min(o.ramp_angle.max(0.5)))));
                }
                if o.ramp_angle > t.max_ramp + 1e-9 || o.ramp_angle <= 0.1 {
                    o.ramp_angle = t.max_ramp;
                }
            }
            OpKind::AufLinie if o.troch => {
                o.ramp_angle = if o.ramp_angle <= 0.1 { t.max_ramp } else { o.ramp_angle.min(t.max_ramp) };
                o.entry = Entry::Rampe;
            }
            OpKind::Bohren | OpKind::AufLinie => {
                warnings.push(format!("{}: {} darf laut Werkzeugdaten nur mit {}° eintauchen, hier wird senkrecht eingetaucht", name, t.label(), fmt_num(t.max_ramp)));
            }
            _ => {}
        }
    }
    (o, t)
}

/// Bewegungen auf den Werkstück-Nullpunkt umrechnen (für die G-Code-Ausgabe): x − o.x, y − o.y, z + dz
pub fn shift_moves(moves: &[Mv], o: P, dz: f64) -> Vec<Mv> {
    let sp = |q: &P3| P3::new(q.x - o.x, q.y - o.y, q.z + dz);
    moves
        .iter()
        .map(|m| match m {
            Mv::Rapid(q) => Mv::Rapid(sp(q)),
            Mv::Feed { to, f } => Mv::Feed { to: sp(to), f: *f },
            Mv::Arc { to, c, ccw, f } => Mv::Arc { to: sp(to), c: P::new(c.x - o.x, c.y - o.y), ccw: *ccw, f: *f },
            other => other.clone(),
        })
        .collect()
}

/// Prüft, ob das Programm in den Arbeitsbereich der Fräse passt (nur Hinweise, nichts wird blockiert)
pub fn check_area(segs: &[PreviewSeg], p: &Project, a: &WorkArea) -> Vec<String> {
    let mut out = Vec::new();
    // Spindel und Vorschub der Fräse (Einstellungen → Fräse) – nur Hinweise
    let mut seen = Vec::new();
    for o in p.ops.iter().filter(|o| o.enabled) {
        if seen.contains(&o.tool_id) {
            continue;
        }
        seen.push(o.tool_id);
        if let Some(t) = p.tool(o.tool_id) {
            let rpm = if t.max_rpm > 0.0 { t.rpm.min(t.max_rpm) } else { t.rpm };
            if a.max_rpm > 0.0 && rpm > a.max_rpm + 0.5 {
                out.push(format!("Spindel: {} braucht {:.0} U/min, die Fräse schafft höchstens {:.0} U/min", t.label(), rpm, a.max_rpm));
            }
            if a.min_rpm > 0.0 && rpm + 0.5 < a.min_rpm {
                out.push(format!("Spindel: {} mit {:.0} U/min liegt unter der kleinsten Drehzahl der Fräse ({:.0} U/min)", t.label(), rpm, a.min_rpm));
            }
            if a.max_feed > 0.0 && t.feed > a.max_feed + 0.5 {
                out.push(format!("Vorschub: {} mit {:.0} mm/min ist schneller als die Fräse kann ({:.0} mm/min)", t.label(), t.feed, a.max_feed));
            }
        }
    }
    if !a.enabled || segs.is_empty() {
        return out;
    }
    // in Programmkoordinaten (bezogen auf den Werkstück-Nullpunkt)
    let (zo, _) = p.zero_xyz();
    let (mut x0, mut x1, mut y0, mut y1, mut z0, mut z1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for s in segs {
        let r = s.op.and_then(|i| p.ops.get(i)).and_then(|o| p.tool(o.tool_id)).map(|t| t.diameter / 2.0).unwrap_or(0.0);
        for q in [s.a, s.b] {
            let q = P3::new(q.x - zo.x, q.y - zo.y, q.z);
            x0 = x0.min(q.x - r);
            x1 = x1.max(q.x + r);
            y0 = y0.min(q.y - r);
            y1 = y1.max(q.y + r);
            z0 = z0.min(q.z);
            z1 = z1.max(q.z);
        }
    }
    let (w, h, d) = (x1 - x0, y1 - y0, z1 - z0);
    if w > a.x + 1e-6 {
        out.push(format!("Arbeitsbereich: in X werden {} mm gebraucht, die Fräse hat {} mm – passt nicht", fmt_num(w), fmt_num(a.x)));
    }
    if h > a.y + 1e-6 {
        out.push(format!("Arbeitsbereich: in Y werden {} mm gebraucht, die Fräse hat {} mm – passt nicht", fmt_num(h), fmt_num(a.y)));
    }
    if d > a.z + 1e-6 {
        out.push(format!("Arbeitsbereich: in Z werden {} mm Weg gebraucht (Sicherheitshöhe bis tiefster Punkt), die Fräse hat {} mm", fmt_num(d), fmt_num(a.z)));
    }
    if let Some(zp) = a.zero {
        let over = |v: f64| v > 1e-6;
        if w <= a.x + 1e-6 {
            if over(-(x0 + zp.x)) {
                out.push(format!("Arbeitsbereich: ragt {} mm links (X−) hinaus – Nullpunkt weiter nach rechts legen", fmt_num(-(x0 + zp.x))));
            }
            if over(x1 + zp.x - a.x) {
                out.push(format!("Arbeitsbereich: ragt {} mm rechts (X+) hinaus – Nullpunkt weiter nach links legen", fmt_num(x1 + zp.x - a.x)));
            }
        }
        if h <= a.y + 1e-6 {
            if over(-(y0 + zp.y)) {
                out.push(format!("Arbeitsbereich: ragt {} mm vorne (Y−) hinaus – Nullpunkt weiter nach hinten legen", fmt_num(-(y0 + zp.y))));
            }
            if over(y1 + zp.y - a.y) {
                out.push(format!("Arbeitsbereich: ragt {} mm hinten (Y+) hinaus – Nullpunkt weiter nach vorne legen", fmt_num(y1 + zp.y - a.y)));
            }
        }
    }
    out
}

/// Liniensegmente für die Vorschau: (von, nach, Eilgang?, Bearbeitungsindex)
pub struct PreviewSeg {
    pub a: P3,
    pub b: P3,
    pub rapid: bool,
    pub op: Option<usize>,
}

pub fn preview(moves: &[Mv], start: P3) -> (Vec<PreviewSeg>, f64, f64) {
    let mut segs = Vec::new();
    let mut pos = start;
    let mut op = None;
    let mut cut_time = 0.0; // Minuten
    let mut rapid_len = 0.0;
    for m in moves {
        match m {
            Mv::Rapid(p) => {
                rapid_len += pos.dist(*p);
                segs.push(PreviewSeg { a: pos, b: *p, rapid: true, op });
                pos = *p;
            }
            Mv::Feed { to, f } => {
                cut_time += pos.dist(*to) / f.max(1.0);
                segs.push(PreviewSeg { a: pos, b: *to, rapid: false, op });
                pos = *to;
            }
            Mv::Arc { to, c, ccw, f } => {
                let pts = arc3(pos, *to, *c, *ccw, 0.02);
                for w in pts.windows(2) {
                    cut_time += w[0].dist(w[1]) / f.max(1.0);
                    segs.push(PreviewSeg { a: w[0], b: w[1], rapid: false, op });
                }
                pos = *to;
            }
            Mv::OpStart(i) => op = Some(*i),
            Mv::Dwell(s) => cut_time += s / 60.0,
            Mv::Spindle { delay, .. } => cut_time += delay / 60.0,
            _ => {}
        }
    }
    (segs, cut_time, rapid_len)
}

/// Bogen/Helix in Punkte zerlegen
pub fn arc3(from: P3, to: P3, c: P, ccw: bool, tol: f64) -> Vec<P3> {
    let r = from.xy().dist(c);
    let a0 = from.xy().sub(c).angle();
    let a1 = to.xy().sub(c).angle();
    let mut sweep = a1 - a0;
    if ccw {
        while sweep <= 1e-9 {
            sweep += 2.0 * PI;
        }
    } else {
        while sweep >= -1e-9 {
            sweep -= 2.0 * PI;
        }
    }
    let n = arc_steps(r, sweep, tol);
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let p = P::polar(c, r, a0 + sweep * t);
            P3::new(p.x, p.y, from.z + (to.z - from.z) * t)
        })
        .collect()
}

/// Zeitlich aufgelöste Segmente für die Simulation
#[derive(Clone)]
pub struct TimedSeg {
    pub a: P3,
    pub b: P3,
    pub rapid: bool,
    pub t0: f64,
    pub dur: f64,
    pub tool: Option<Arc<Tool>>,
    pub op: Option<usize>,
}

pub fn timed(moves: &[Mv], start: P3, rapid_feed: f64) -> (Vec<TimedSeg>, f64) {
    let mut out = Vec::new();
    let mut pos = start;
    let mut t = 0.0; // Sekunden
    let mut tool: Option<Arc<Tool>> = None;
    let mut op = None;
    for m in moves {
        match m {
            Mv::Rapid(p) => {
                let d = pos.dist(*p) / rapid_feed.max(1.0) * 60.0;
                out.push(TimedSeg { a: pos, b: *p, rapid: true, t0: t, dur: d, tool: tool.clone(), op });
                t += d;
                pos = *p;
            }
            Mv::Feed { to, f } => {
                let d = pos.dist(*to) / f.max(1.0) * 60.0;
                out.push(TimedSeg { a: pos, b: *to, rapid: false, t0: t, dur: d, tool: tool.clone(), op });
                t += d;
                pos = *to;
            }
            Mv::Arc { to, c, ccw, f } => {
                for w in arc3(pos, *to, *c, *ccw, 0.01).windows(2) {
                    let d = w[0].dist(w[1]) / f.max(1.0) * 60.0;
                    out.push(TimedSeg { a: w[0], b: w[1], rapid: false, t0: t, dur: d, tool: tool.clone(), op });
                    t += d;
                }
                pos = *to;
            }
            Mv::ToolChange(tl) => tool = Some(Arc::new(tl.clone())),
            Mv::OpStart(i) => op = Some(*i),
            Mv::Dwell(s) => t += s,
            Mv::Spindle { delay, .. } => t += delay,
            _ => {}
        }
    }
    (out, t)
}

/// Höhenfeld des Rohteils (Draufsicht)
/// Stempel innerhalb dieser Höhe gelten als „gleiche Tiefe“ (Helix, Rampen)
const LVL_TOL: f32 = 0.1;

/// Kantenlänge der Kacheln, in denen sich das Höhenfeld Änderungen merkt (Zellen)
pub const KACHEL: usize = 64;

pub struct HeightMap {
    /// eindeutige Nummer (für zwischengespeicherte Bilder und Netze)
    pub id: u64,
    /// Zähler je Kachel: steigt, wenn sich dort etwas geändert hat
    pub stand: Vec<u32>,
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
    pub top: f64,
    pub bottom: f64,
    pub h: Vec<f32>,
    /// Abstand der Zellmitte zum Rand der Fläche auf der eigenen Tiefe (negativ = innen) – für glatte Wände in 3D
    pub sd: Vec<f32>,
    /// tiefste Stufe in der Nähe, die diese Zelle nicht mehr trifft, und der Abstand dorthin (positiv)
    pub zn: Vec<f32>,
    pub sdn: Vec<f32>,
    /// Abstand zum Rand der insgesamt gefrästen Fläche (beliebige Tiefe; negativ = gefräst)
    pub sda: Vec<f32>,
    pub done_until: f64,
    pub dirty: bool,
    /// rundes Rohteil: Mitte und Radius
    pub round: Option<(P, f64)>,
    /// Dicke des Rohteils bekannt: Durchbrüche sind offen
    pub thick: bool,
}

impl HeightMap {
    /// Zurück zum unbearbeiteten Rohteil
    pub fn reset(&mut self) {
        self.h.fill(self.top as f32);
        for v in [&mut self.sd, &mut self.zn, &mut self.sdn, &mut self.sda] {
            v.fill(f32::INFINITY);
        }
        self.done_until = 0.0;
        self.dirty = true;
        for k in &mut self.stand {
            *k = k.wrapping_add(1);
        }
    }
    /// Anzahl der Kacheln in X und Y
    pub fn kacheln(&self) -> (usize, usize) {
        (self.nx.div_ceil(KACHEL), self.ny.div_ceil(KACHEL))
    }
    pub fn new(bb: BBox, top: f64, bottom: f64) -> Self {
        Self::with_res(bb, top, bottom, 900.0)
    }
    /// `res` = Zellen über die größte Ausdehnung (gröber = schneller)
    pub fn with_res(bb: BBox, top: f64, bottom: f64, res: f64) -> Self {
        let span = (bb.max.x - bb.min.x).max(bb.max.y - bb.min.y).max(1.0);
        let cell = (span / res).max(0.02);
        let nx = ((bb.max.x - bb.min.x) / cell).ceil() as usize + 1;
        let ny = ((bb.max.y - bb.min.y) / cell).ceil() as usize + 1;
        let n = nx * ny;
        static NR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stand = vec![0; nx.div_ceil(KACHEL) * ny.div_ceil(KACHEL)];
        HeightMap { id, stand, x0: bb.min.x, y0: bb.min.y, cell, nx, ny, top, bottom, h: vec![top as f32; n], sd: vec![f32::INFINITY; n], zn: vec![f32::INFINITY; n], sdn: vec![f32::INFINITY; n], sda: vec![f32::INFINITY; n], done_until: 0.0, dirty: true, round: None, thick: false }
    }
    fn whole(&mut self) -> Streifen<'_> {
        Streifen { x0: self.x0, y0: self.y0, cell: self.cell, nx: self.nx, top: self.top, from: 0, h: &mut self.h, sd: &mut self.sd, zn: &mut self.zn, sdn: &mut self.sdn, sda: &mut self.sda, dirty: false, neu: vec![false; self.stand.len()] }
    }
    fn merken(&mut self, neu: &[bool]) {
        for (k, n) in self.stand.iter_mut().zip(neu) {
            if *n {
                *k = k.wrapping_add(1);
            }
        }
    }
    pub fn advance(&mut self, segs: &[TimedSeg], t: f64) {
        let from = self.done_until;
        if t <= from {
            return;
        }
        // zeitlich geordnet: gleich an der richtigen Stelle anfangen
        let k0 = segs.partition_point(|s| s.t0 + s.dur < from);
        let k1 = k0 + segs[k0..].partition_point(|s| s.t0 <= t);
        let segs = &segs[k0..k1];
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
        if segs.len() < 3000 || cores < 2 || self.ny < 64 {
            let mut w = self.whole();
            w.run(segs, from, t);
            let (dirty, neu) = (w.dirty, w.neu);
            self.dirty |= dirty;
            self.merken(&neu);
        } else {
            // viele Bewegungen: das Feld in Streifen teilen, jeder Kern rechnet alle Bewegungen in seinen
            let rows = self.ny.div_ceil(cores * 4).max(8);
            let n = rows * self.nx;
            let kn = self.stand.len();
            let (x0, y0, cell, nx, top) = (self.x0, self.y0, self.cell, self.nx, self.top);
            let parts: Vec<Streifen> = self.h.chunks_mut(n).zip(self.sd.chunks_mut(n)).zip(self.zn.chunks_mut(n)).zip(self.sdn.chunks_mut(n)).zip(self.sda.chunks_mut(n)).enumerate()
                .map(|(i, ((((h, sd), zn), sdn), sda))| Streifen { x0, y0, cell, nx, top, from: i * rows, h, sd, zn, sdn, sda, dirty: false, neu: vec![false; kn] })
                .collect();
            let queue = std::sync::Mutex::new(parts);
            let dirty = std::sync::atomic::AtomicBool::new(false);
            let alle = std::sync::Mutex::new(vec![false; kn]);
            std::thread::scope(|sc| {
                for _ in 0..cores {
                    sc.spawn(|| loop {
                        let Some(mut w) = queue.lock().unwrap().pop() else { break };
                        w.run(segs, from, t);
                        if w.dirty {
                            dirty.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        let mut a = alle.lock().unwrap();
                        for (x, y) in a.iter_mut().zip(&w.neu) {
                            *x |= *y;
                        }
                    });
                }
            });
            self.dirty |= dirty.into_inner();
            let neu = alle.into_inner().unwrap();
            self.merken(&neu);
        }
        self.done_until = t;
    }
}

/// Zeilen `from`… des Höhenfelds, die ein Kern allein bearbeitet
struct Streifen<'a> {
    x0: f64,
    y0: f64,
    cell: f64,
    nx: usize,
    top: f64,
    from: usize,
    h: &'a mut [f32],
    sd: &'a mut [f32],
    zn: &'a mut [f32],
    sdn: &'a mut [f32],
    sda: &'a mut [f32],
    dirty: bool,
    /// Kacheln, in denen sich etwas geändert hat
    neu: Vec<bool>,
}

impl Streifen<'_> {
    fn stamp(&mut self, tool: Option<&Tool>, p: P3) {
        if p.z >= self.top {
            return;
        }
        let d = tool.map(|t| t.diameter).unwrap_or(3.0);
        let r = d / 2.0;
        // Höhe der Schneide über der Spitze im Abstand dd von der Achse (Spitze, Kegel, Kugel, Eckenradius)
        let shape = tool;
        let lift = |dd: f64| -> f64 {
            let Some(t) = shape else { return 0.0 };
            if t.kind.is_vbit() || t.kind == ToolKind::Bohrer {
                let a = if t.angle > 1.0 && t.angle < 179.0 { t.angle } else { 118.0 };
                return (dd - t.tip_d.max(0.0) / 2.0).max(0.0) / (a / 2.0).to_radians().tan();
            }
            let cr = t.corner_r_eff();
            if cr > 0.0 {
                let flat = (t.diameter / 2.0 - cr).max(0.0);
                if dd > flat {
                    let x = (dd - flat).min(cr);
                    return cr - (cr * cr - x * x).max(0.0).sqrt();
                }
            }
            0.0
        };
        // Rand der Schnittfläche an der Oberfläche (bei Kegeln kleiner als der Werkzeugradius)
        let r_edge = match shape {
            Some(t) if t.kind.is_vbit() || t.kind == ToolKind::Bohrer => {
                let a = if t.angle > 1.0 && t.angle < 179.0 { t.angle } else { 118.0 };
                (t.tip_d.max(0.0) / 2.0 + (self.top - p.z).max(0.0) * (a / 2.0).to_radians().tan()).min(r)
            }
            _ => r,
        };
        let m = 1.5 * self.cell;
        // Kegel: außerhalb des Randes an der Oberfläche wird nichts abgetragen
        let kegel = r_edge < r;
        let r = r.min(r_edge);
        let rr = r + m;
        let mut neu = false;
        let i0 = (((p.x - rr - self.x0) / self.cell).floor().max(0.0)) as usize;
        let i1 = ((((p.x + rr - self.x0) / self.cell).ceil()) as isize).clamp(-1, self.nx as isize - 1);
        let j0 = (((p.y - rr - self.y0) / self.cell).floor().max(0.0) as usize).max(self.from);
        let j1 = (((p.y + rr - self.y0) / self.cell).ceil() as isize).min((self.from + self.h.len() / self.nx) as isize - 1);
        if i1 < 0 || j1 < j0 as isize {
            return;
        }
        let zf = p.z as f32;
        for j in j0..=(j1 as usize) {
            let y = self.y0 + (j as f64 + 0.5) * self.cell;
            for i in i0..=(i1 as usize) {
                let x = self.x0 + (i as f64 + 0.5) * self.cell;
                let dd = ((x - p.x).powi(2) + (y - p.y).powi(2)).sqrt();
                let k = (j - self.from) * self.nx + i;
                let sdv = (dd - r_edge) as f32;
                if dd <= rr && sdv < self.sda[k] {
                    neu |= self.sda[k] > sdv + 1e-4;
                    self.sda[k] = sdv;
                }
                if dd > r {
                    // knapp daneben: tiefere Nachbarstufe merken (für die Lage der Wand)
                    if dd <= rr && !kegel {
                        if zf < self.zn[k] - LVL_TOL {
                            self.zn[k] = zf;
                            self.sdn[k] = sdv.max(0.0);
                        } else if (zf - self.zn[k]).abs() <= LVL_TOL {
                            self.zn[k] = self.zn[k].min(zf);
                            self.sdn[k] = self.sdn[k].min(sdv.max(0.0));
                        }
                    }
                    continue;
                }
                let z = (p.z + lift(dd)) as f32;
                if z < self.h[k] - LVL_TOL {
                    self.h[k] = z;
                    self.sd[k] = sdv;
                    self.dirty = true;
                    neu = true;
                } else if (z - self.h[k]).abs() <= LVL_TOL * 1.01 {
                    if z < self.h[k] {
                        self.h[k] = z;
                        self.dirty = true;
                    }
                    self.sd[k] = self.sd[k].min(sdv);
                }
            }
        }
        if neu {
            // Normalen und Wände schauen auf die Nachbarzellen: zwei Zellen Zugabe
            let (tx, ty) = (self.nx.div_ceil(KACHEL), self.neu.len() / self.nx.div_ceil(KACHEL));
            let (a0, a1) = (i0.saturating_sub(2) / KACHEL, ((i1 as usize + 2) / KACHEL).min(tx - 1));
            let (b0, b1) = (j0.saturating_sub(2) / KACHEL, ((j1 as usize + 2) / KACHEL).min(ty - 1));
            for b in b0..=b1 {
                self.neu[b * tx + a0..=b * tx + a1].fill(true);
            }
        }
    }
    fn run(&mut self, segs: &[TimedSeg], from: f64, t: f64) {
        let y_lo = self.y0 + self.from as f64 * self.cell;
        let y_hi = y_lo + (self.h.len() / self.nx) as f64 * self.cell;
        for s in segs {
            if s.rapid {
                continue;
            }
            let r = s.tool.as_ref().map_or(3.0, |t| t.diameter) / 2.0 + 3.0 * self.cell;
            if s.a.y.max(s.b.y) + r < y_lo || s.a.y.min(s.b.y) - r > y_hi {
                continue;
            }
            let f0 = if s.dur > 0.0 { ((from - s.t0) / s.dur).clamp(0.0, 1.0) } else { 0.0 };
            let f1 = if s.dur > 0.0 { ((t - s.t0) / s.dur).clamp(0.0, 1.0) } else { 1.0 };
            let lerp = |f: f64| P3::new(s.a.x + (s.b.x - s.a.x) * f, s.a.y + (s.b.y - s.a.y) * f, s.a.z + (s.b.z - s.a.z) * f);
            let a = lerp(f0);
            let b = lerp(f1);
            let n = ((a.dist(b) / (self.cell * 0.6)).ceil() as usize).max(1);
            for k in 0..=n {
                let q = P3::new(a.x + (b.x - a.x) * k as f64 / n as f64, a.y + (b.y - a.y) * k as f64 / n as f64, a.z + (b.z - a.z) * k as f64 / n as f64);
                self.stamp(s.tool.as_deref(), q);
            }
        }
    }
}
