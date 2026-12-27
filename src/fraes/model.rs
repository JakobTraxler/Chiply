//! Datenmodell: Konturen, Werkzeuge, Bearbeitungen, Projekt.

use crate::fraes::dxf::RawPath;
use crate::fraes::geom::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contour {
    pub pts: Vec<P>,
    pub closed: bool,
    pub circle: Option<(P, f64)>,
    /// Verschachtelungstiefe (0 = außen, 1 = Loch, 2 = Insel im Loch …)
    #[serde(default)]
    pub depth: usize,
    /// Index der direkt umschließenden Kontur
    #[serde(default)]
    pub parent: Option<usize>,
    /// stammt aus der Fräs-Skizze (wird beim erneuten Übernehmen ersetzt)
    #[serde(default)]
    pub from_sketch: bool,
    /// Gruppe (0 = keine): ein Klick wählt alle Konturen der Gruppe
    #[serde(default)]
    pub group: u32,
    /// 3D-Fläche zu dieser Kontur (zum 3D-Fräsen). Liegt bei der Kontur, damit sie beim Kopieren und Ausrichten mitgeht.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<super::relief::Relief>,
}

impl Contour {
    pub fn bbox(&self) -> BBox {
        BBox::of(&self.pts)
    }
    pub fn center(&self) -> P {
        match self.circle {
            Some((c, _)) => c,
            None => self.bbox().center(),
        }
    }
    pub fn describe(&self) -> String {
        if let Some((_, r)) = self.circle {
            format!("Kreis Ø{:.2}", 2.0 * r)
        } else if self.closed {
            let b = self.bbox();
            format!("geschlossen {:.1}×{:.1}", b.max.x - b.min.x, b.max.y - b.min.y)
        } else {
            format!("offen, Länge {:.1}", perimeter(&self.pts, false))
        }
    }
}

/// Offene Pfade zu Konturen verketten, Kreise erkennen, Verschachtelung bestimmen.
pub fn build_contours(raw: Vec<RawPath>, join_tol: f64) -> Vec<Contour> {
    let mut out: Vec<Contour> = Vec::new();
    let mut open: Vec<Vec<P>> = Vec::new();
    for r in raw {
        if r.pts.len() < 2 {
            continue;
        }
        if r.closed {
            out.push(Contour { pts: r.pts, closed: true, circle: r.circle, depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
        } else if r.pts.len() > 2 && r.pts[0].dist(*r.pts.last().unwrap()) <= join_tol {
            let mut p = r.pts;
            p.pop();
            out.push(Contour { pts: p, closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
        } else {
            open.push(r.pts);
        }
    }
    // Endpunkte in Raster einsortieren
    let cell = join_tol.max(1e-6) * 2.0;
    let key = |p: P| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
    // leere und doppelt gezeichnete Linien weglassen (auch in Gegenrichtung) – sonst schließt sich die Kontur nicht
    let mut seen: HashMap<(i64, i64), Vec<(P, P, P, f64)>> = HashMap::new();
    open.retain(|o| {
        let len = perimeter(o, false);
        if len <= join_tol {
            return false;
        }
        let (a, b) = (o[0], o[o.len() - 1]);
        // Punkt auf halber Länge, damit gleiche Enden mit anderem Bogen nicht als doppelt gelten
        let (mut rest, mut mid) = (len / 2.0, a);
        for w in o.windows(2) {
            let d = w[0].dist(w[1]);
            if rest <= d {
                mid = w[0].lerp(w[1], if d > 0.0 { rest / d } else { 0.0 });
                break;
            }
            rest -= d;
        }
        let near = |p: P, q: P| p.dist(q) <= join_tol;
        let (kx, ky) = key(mid);
        let double = (-1..=1).flat_map(|x| (-1..=1).map(move |y| (kx + x, ky + y))).filter_map(|k| seen.get(&k)).flatten().any(|s| near(s.2, mid) && (s.3 - len).abs() <= 2.0 * join_tol && (near(s.0, a) && near(s.1, b) || near(s.0, b) && near(s.1, a)));
        if !double {
            seen.entry((kx, ky)).or_default().push((a, b, mid, len));
        }
        !double
    });
    let mut grid: HashMap<(i64, i64), Vec<(usize, bool)>> = HashMap::new();
    for (i, p) in open.iter().enumerate() {
        grid.entry(key(p[0])).or_default().push((i, false));
        grid.entry(key(*p.last().unwrap())).or_default().push((i, true));
    }
    let mut used = vec![false; open.len()];
    let find = |p: P, used: &Vec<bool>| -> Option<(usize, bool)> {
        let (kx, ky) = key(p);
        let mut best: Option<((usize, bool), f64)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(v) = grid.get(&(kx + dx, ky + dy)) {
                    for &(i, at_end) in v {
                        if used[i] {
                            continue;
                        }
                        let q = if at_end { *open[i].last().unwrap() } else { open[i][0] };
                        let d = q.dist(p);
                        if d <= join_tol && best.map_or(true, |b| d < b.1) {
                            best = Some(((i, at_end), d));
                        }
                    }
                }
            }
        }
        best.map(|b| b.0)
    };
    for i in 0..open.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut chain: Vec<P> = open[i].clone();
        // nach vorne verlängern
        loop {
            let end = *chain.last().unwrap();
            if chain.len() > 2 && end.dist(chain[0]) <= join_tol {
                break;
            }
            match find(end, &used) {
                Some((j, at_end)) => {
                    used[j] = true;
                    let mut seg = open[j].clone();
                    if at_end {
                        seg.reverse();
                    }
                    chain.extend_from_slice(&seg[1..]);
                }
                None => break,
            }
        }
        // nach hinten verlängern
        loop {
            let st = chain[0];
            if chain.len() > 2 && st.dist(*chain.last().unwrap()) <= join_tol {
                break;
            }
            match find(st, &used) {
                Some((j, at_end)) => {
                    used[j] = true;
                    let mut seg = open[j].clone();
                    if !at_end {
                        seg.reverse();
                    }
                    seg.pop();
                    seg.extend_from_slice(&chain);
                    chain = seg;
                }
                None => break,
            }
        }
        let closed = chain.len() > 2 && chain[0].dist(*chain.last().unwrap()) <= join_tol;
        if closed {
            chain.pop();
        }
        let chain = simplify(&chain, closed, 1e-5);
        if chain.len() >= 2 {
            out.push(Contour { pts: chain, closed, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
        }
    }
    // Kreise erkennen
    for c in out.iter_mut() {
        if c.closed && c.circle.is_none() {
            c.circle = fit_circle(&c.pts, 0.01);
        }
    }
    // doppelte Konturen entfernen (häufig in DXF-Exporten)
    let mut keep: Vec<Contour> = Vec::new();
    'outer: for c in out {
        for k in &keep {
            if k.closed == c.closed && k.pts.len() == c.pts.len() {
                let bk = k.bbox();
                let bc = c.bbox();
                if bk.min.dist(bc.min) < 1e-4 && bk.max.dist(bc.max) < 1e-4 && (area(&k.pts) - area(&c.pts)).abs() < 1e-3 {
                    continue 'outer;
                }
            }
            // derselbe Umriss, nur anders aufgeteilt
            if k.closed && c.closed && k.circle.is_none() {
                let (bk, bc, ak, ac) = (k.bbox(), c.bbox(), area(&k.pts).abs(), area(&c.pts).abs());
                if bk.min.dist(bc.min) < 0.02 && bk.max.dist(bc.max) < 0.02 && (ak - ac).abs() < 0.002 * ak && c.pts.iter().step_by((c.pts.len() / 40).max(1)).all(|q| (0..k.pts.len()).any(|i| dist_point_seg(*q, k.pts[i], k.pts[(i + 1) % k.pts.len()]) < 0.02)) {
                    continue 'outer;
                }
            }
        }
        keep.push(c);
    }
    // hin und denselben Weg zurück (doppelt gezeichneter Umriss): Fläche null, liegt ganz auf einer richtigen Kontur
    let leer = |c: &Contour| {
        let b = c.bbox();
        c.closed && c.circle.is_none() && area(&c.pts).abs() < 0.0005 * (b.max.x - b.min.x) * (b.max.y - b.min.y)
    };
    let weg: Vec<bool> = keep.iter().map(|c| {
        leer(c) && keep.iter().any(|k| k.closed && !leer(k) && k.bbox().min.dist(c.bbox().min) < 1.0 && c.pts.iter().step_by((c.pts.len() / 60).max(1)).all(|q| (0..k.pts.len()).any(|i| dist_point_seg(*q, k.pts[i], k.pts[(i + 1) % k.pts.len()]) < 0.02)))
    }).collect();
    let mut w = weg.iter();
    keep.retain(|_| !w.next().unwrap());
    analyze_nesting(&mut keep);
    keep
}

/// Verschachtelung neu berechnen
/// Konturen aus der Fräs-Skizze (noch ohne Verschachtelung – danach `analyze_nesting`)
pub fn contours_from_sketch(sk: &crate::sketch::Sketch) -> Vec<Contour> {
    sk.mill_loops(0.01)
        .into_iter()
        .map(|(pts, closed, circle)| {
            let pts: Vec<P> = pts.iter().map(|q| P::new(q.x, q.y)).collect();
            let circle = circle.map(|(c, r)| (P::new(c.x, c.y), r)).or_else(|| if closed { crate::fraes::geom::fit_circle(&pts, 0.01) } else { None });
            Contour { pts, closed, circle, depth: 0, parent: None, from_sketch: true, group: 0, relief: None }
        })
        .collect()
}

pub fn analyze_nesting(cs: &mut [Contour]) {
    let n = cs.len();
    let areas: Vec<f64> = cs.iter().map(|c| if c.closed { area(&c.pts).abs() } else { 0.0 }).collect();
    let boxes: Vec<BBox> = cs.iter().map(|c| c.bbox()).collect();
    // ein Punkt drin genügt nicht: übereinander liegende Teile sind nicht ineinander verschachtelt
    let innen: Vec<Vec<P>> = cs.iter().map(|c| c.pts.iter().step_by((c.pts.len() / 48).max(1)).copied().collect()).collect();
    let formen: Vec<Vec<P>> = cs.iter().map(|c| c.pts.clone()).collect();
    let ganz_drin = |i: usize, j: usize| {
        let (a, b) = (&boxes[i], &boxes[j]);
        let k = &formen[j];
        a.min.x > b.min.x - 0.02 && a.min.y > b.min.y - 0.02 && a.max.x < b.max.x + 0.02 && a.max.y < b.max.y + 0.02
            && innen[i].iter().all(|q| point_in_poly(*q, k) || (0..k.len()).any(|x| dist_point_seg(*q, k[x], k[(x + 1) % k.len()]) < 0.02))
    };
    for i in 0..n {
        let probe = cs[i].pts[0];
        let mut depth = 0;
        let mut parent: Option<usize> = None;
        for j in 0..n {
            if i == j || !cs[j].closed || areas[j] <= areas[i] {
                continue;
            }
            let b = boxes[j];
            if probe.x < b.min.x || probe.x > b.max.x || probe.y < b.min.y || probe.y > b.max.y {
                continue;
            }
            if point_in_poly(probe, &cs[j].pts) && ganz_drin(i, j) {
                depth += 1;
                if parent.map_or(true, |p| areas[j] < areas[p]) {
                    parent = Some(j);
                }
            }
        }
        cs[i].depth = depth;
        cs[i].parent = parent;
    }
}

// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolKind {
    Schaftfraeser,
    Bohrer,
    Gravierstichel,
    Gewindefraeser,
    /// Kugelfräser (Eckenradius = halber Ø)
    Kugelfraeser,
    /// Torusfräser (Schaftfräser mit Eckenradius)
    Torusfraeser,
    /// Fasenfräser / Senker (Winkel, kleiner Spitzen-Ø)
    Fasenfraeser,
    /// Planfräser / Flächenfräser (großer Ø, kurze Schneide)
    Planfraeser,
}

impl ToolKind {
    pub fn label(&self) -> &'static str {
        match self {
            ToolKind::Schaftfraeser => "Schaftfräser",
            ToolKind::Bohrer => "Bohrer",
            ToolKind::Gravierstichel => "Gravierstichel (V)",
            ToolKind::Gewindefraeser => "Gewindefräser",
            ToolKind::Kugelfraeser => "Kugelfräser",
            ToolKind::Torusfraeser => "Torusfräser (Eckenradius)",
            ToolKind::Fasenfraeser => "Fasenfräser / Senker",
            ToolKind::Planfraeser => "Planfräser",
        }
    }
    pub const ALL: [ToolKind; 8] = [
        ToolKind::Schaftfraeser,
        ToolKind::Kugelfraeser,
        ToolKind::Torusfraeser,
        ToolKind::Planfraeser,
        ToolKind::Bohrer,
        ToolKind::Gravierstichel,
        ToolKind::Fasenfraeser,
        ToolKind::Gewindefraeser,
    ];
    /// fräst mit der Stirn wie ein Schaftfräser (Taschen, Konturen)
    pub fn is_endmill(&self) -> bool {
        matches!(self, ToolKind::Schaftfraeser | ToolKind::Kugelfraeser | ToolKind::Torusfraeser | ToolKind::Planfraeser)
    }
    /// spitz (V-Form)
    pub fn is_vbit(&self) -> bool {
        matches!(self, ToolKind::Gravierstichel | ToolKind::Fasenfraeser)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tool {
    pub id: u32,
    pub name: String,
    pub kind: ToolKind,
    /// Schneidendurchmesser (beim Gewindefräser: Durchmesser an der Zahnspitze)
    pub diameter: f64,
    pub flutes: u32,
    pub rpm: f64,
    /// Vorschub mm/min
    pub feed: f64,
    /// Eintauchvorschub mm/min
    pub plunge: f64,
    /// Zustellung je Durchgang mm
    pub stepdown: f64,
    /// Spitzenwinkel (V-Stichel / Bohrer) in Grad
    #[serde(default)]
    pub angle: f64,
    /// Gewindefräser: Anzahl Zahnreihen (1 = Einzahn/Single-Point)
    #[serde(default = "one")]
    pub teeth: u32,
    /// Schneidenlänge (0 = automatisch 3 × Ø)
    #[serde(default)]
    pub flute_len: f64,
    /// Schaft-Ø (0 = wie Schneiden-Ø)
    #[serde(default)]
    pub shank_d: f64,
    /// Ausspannlänge ab Spannzange (0 = automatisch)
    #[serde(default)]
    pub stickout: f64,
    /// Eckenradius (Torus-/Kugelfräser)
    #[serde(default)]
    pub corner_r: f64,
    /// Spitzen-Ø (V-Stichel, Fasenfräser)
    #[serde(default)]
    pub tip_d: f64,
    /// Schnittgeschwindigkeit m/min (0 = Drehzahl fest)
    #[serde(default)]
    pub vc: f64,
    /// Vorschub je Zahn mm (0 = Vorschub fest)
    #[serde(default)]
    pub fz: f64,
    /// Schneidstoff (z. B. VHM, HSS)
    #[serde(default)]
    pub tool_mat: String,
    /// Notiz (Hersteller, Bestellnummer …)
    #[serde(default)]
    pub note: String,
    /// größter Eintauchwinkel in Grad (90 = senkrecht erlaubt, z. B. Planfräser 10°; 0 = keine Angabe)
    #[serde(default)]
    pub max_ramp: f64,
    /// größte Zustellung in mm (Schutz vor Tippfehlern; 0 = keine Grenze)
    #[serde(default)]
    pub max_stepdown: f64,
    /// größter Vorschub in mm/min (0 = keine Grenze)
    #[serde(default)]
    pub max_feed: f64,
    /// größte Drehzahl in U/min (0 = keine Grenze)
    #[serde(default)]
    pub max_rpm: f64,
    /// Schlichtbahn: eigener Vorschub mm/min und eigene Drehzahl (0 = wie sonst)
    #[serde(default)]
    pub fin_feed: f64,
    #[serde(default)]
    pub fin_rpm: f64,
    /// Bohren mit diesem Werkzeug: eigener Vorschub mm/min (0 = Eintauchvorschub)
    #[serde(default)]
    pub drill_feed: f64,
    /// Material, zu dem die Werte oben gehören (leer = eigene Werte)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// Werte für andere Materialien
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schnitt: Vec<Schnitt>,
}

/// Schnittwerte eines Werkzeugs für ein Material
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Schnitt {
    pub material: String,
    pub rpm: f64,
    pub feed: f64,
    pub plunge: f64,
    pub stepdown: f64,
    #[serde(default)]
    pub vc: f64,
    #[serde(default)]
    pub fz: f64,
    #[serde(default)]
    pub fin_feed: f64,
    #[serde(default)]
    pub fin_rpm: f64,
    #[serde(default)]
    pub drill_feed: f64,
}

impl Default for Tool {
    fn default() -> Self {
        Tool {
            id: 1,
            name: "Fräser".into(),
            kind: ToolKind::Schaftfraeser,
            diameter: 6.0,
            flutes: 2,
            rpm: 15000.0,
            feed: 1000.0,
            plunge: 300.0,
            stepdown: 1.0,
            angle: 0.0,
            teeth: 1,
            flute_len: 0.0,
            shank_d: 0.0,
            stickout: 0.0,
            corner_r: 0.0,
            tip_d: 0.0,
            vc: 0.0,
            fz: 0.0,
            tool_mat: "VHM".into(),
            note: String::new(),
            max_ramp: 0.0,
            max_stepdown: 0.0,
            max_feed: 0.0,
            max_rpm: 0.0,
            fin_feed: 0.0,
            fin_rpm: 0.0,
            drill_feed: 0.0,
            material: String::new(),
            schnitt: Vec::new(),
        }
    }
}

fn one() -> u32 {
    1
}

impl Tool {
    pub fn label(&self) -> String {
        format!("T{} {} Ø{}", self.id, self.name, fmt_num(self.diameter))
    }
    pub fn flute_len_eff(&self) -> f64 {
        if self.flute_len > 0.0 {
            self.flute_len
        } else {
            match self.kind {
                ToolKind::Planfraeser => (self.diameter * 0.2).max(3.0),
                ToolKind::Gravierstichel | ToolKind::Fasenfraeser => self.cone_len().max(1.0),
                ToolKind::Gewindefraeser => self.diameter.max(4.0),
                _ => self.diameter * 3.0,
            }
        }
    }
    pub fn shank_d_eff(&self) -> f64 {
        if self.shank_d > 0.0 {
            self.shank_d
        } else if self.kind == ToolKind::Gravierstichel {
            self.diameter
        } else {
            self.diameter.min(20.0).max(3.0)
        }
    }
    pub fn stickout_eff(&self) -> f64 {
        if self.stickout > 0.0 {
            self.stickout
        } else {
            self.flute_len_eff() + self.shank_d_eff() * 2.0 + 10.0
        }
    }
    /// Eckenradius (Kugelfräser: halber Ø)
    pub fn corner_r_eff(&self) -> f64 {
        match self.kind {
            ToolKind::Kugelfraeser => self.diameter / 2.0,
            ToolKind::Torusfraeser => self.corner_r.min(self.diameter / 2.0).max(0.0),
            _ => 0.0,
        }
    }
    /// Länge des Kegels (V-Stichel/Bohrer/Senker) von der Spitze bis zum vollen Ø
    pub fn cone_len(&self) -> f64 {
        let a = if self.angle > 1.0 && self.angle < 179.0 { self.angle } else { 118.0 };
        ((self.diameter - self.tip_d.max(0.0)) / 2.0).max(0.0) / (a / 2.0).to_radians().tan()
    }
    /// Umriss halb (Höhe über Spitze, Radius) – für Zeichnung und 3D
    pub fn profile(&self) -> Vec<(f64, f64)> {
        let r = (self.diameter / 2.0).max(0.05);
        let fl = self.flute_len_eff();
        let sr = self.shank_d_eff() / 2.0;
        let total = self.stickout_eff().max(fl + 2.0);
        let mut v = vec![(0.0, 0.0)];
        match self.kind {
            ToolKind::Bohrer | ToolKind::Gravierstichel | ToolKind::Fasenfraeser => {
                let tip = (self.tip_d / 2.0).max(0.0).min(r);
                if tip > 0.0 {
                    v.push((0.0, tip));
                }
                v.push((self.cone_len(), r));
            }
            ToolKind::Kugelfraeser | ToolKind::Torusfraeser => {
                let cr = self.corner_r_eff().max(0.01);
                if r - cr > 1e-6 {
                    v.push((0.0, r - cr));
                }
                for k in 1..=12 {
                    let a = std::f64::consts::FRAC_PI_2 * k as f64 / 12.0;
                    v.push((cr - cr * a.cos(), r - cr + cr * a.sin()));
                }
            }
            _ => v.push((0.0, r)),
        }
        let last = *v.last().unwrap();
        if fl > last.0 {
            v.push((fl, r));
        }
        // Übergang zum Schaft
        let h = v.last().unwrap().0;
        if (sr - r).abs() > 1e-6 {
            v.push((h + (sr - r).abs() * 0.6 + 0.5, sr));
        }
        v.push((total, sr));
        v.push((total, 0.0));
        v
    }
}

pub fn fmt_num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

pub fn default_tools() -> Vec<Tool> {
    vec![
        Tool { id: 1, name: "VHM 1-Schneider".into(), kind: ToolKind::Schaftfraeser, diameter: 3.0, flutes: 1, rpm: 18000.0, feed: 900.0, plunge: 300.0, stepdown: 1.0, angle: 0.0, teeth: 1, ..Tool::default() },
        Tool { id: 2, name: "VHM 3-Schneider".into(), kind: ToolKind::Schaftfraeser, diameter: 6.0, flutes: 3, rpm: 15000.0, feed: 1200.0, plunge: 300.0, stepdown: 1.5, angle: 0.0, teeth: 1, ..Tool::default() },
        Tool { id: 3, name: "Bohrer".into(), kind: ToolKind::Bohrer, diameter: 5.0, flutes: 2, rpm: 3000.0, feed: 300.0, plunge: 150.0, stepdown: 2.0, angle: 118.0, teeth: 1, ..Tool::default() },
        Tool { id: 4, name: "Gravierstichel 60°".into(), kind: ToolKind::Gravierstichel, diameter: 3.175, flutes: 1, rpm: 18000.0, feed: 600.0, plunge: 200.0, stepdown: 0.3, angle: 60.0, teeth: 1, ..Tool::default() },
        Tool { id: 5, name: "Gewindefräser Einzahn".into(), kind: ToolKind::Gewindefraeser, diameter: 6.0, flutes: 3, rpm: 10000.0, feed: 400.0, plunge: 200.0, stepdown: 1.0, angle: 60.0, teeth: 1, ..Tool::default() },
        Tool { id: 6, name: "Kugelfräser".into(), kind: ToolKind::Kugelfraeser, diameter: 6.0, flutes: 2, rpm: 16000.0, feed: 1200.0, plunge: 400.0, stepdown: 1.0, teeth: 1, ..Tool::default() },
        Tool { id: 7, name: "Kugelfräser".into(), kind: ToolKind::Kugelfraeser, diameter: 3.0, flutes: 2, rpm: 18000.0, feed: 900.0, plunge: 300.0, stepdown: 0.5, teeth: 1, ..Tool::default() },
        Tool { id: 10, name: "Fasenfräser 90°".into(), kind: ToolKind::Fasenfraeser, diameter: 10.0, flutes: 2, rpm: 12000.0, feed: 800.0, plunge: 250.0, stepdown: 1.0, angle: 90.0, teeth: 1, tip_d: 0.5, ..Tool::default() },
    ]
}

// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpKind {
    KonturAussen,
    KonturInnen,
    AufLinie,
    Tasche,
    Bohren,
    GewindeInnen,
    GewindeAussen,
    /// Kreistasche (wie Estlcam): Loch größer als der Fräser per Helix
    Kreistasche,
    /// Fase an einer Kante mit Fasenfräser oder Gravierstichel
    Fase,
    /// V-Carving: Tiefe folgt der Breite der Form
    VCarve,
    /// 3D-Fläche ebenenweise ausräumen
    Schruppen3d,
    /// 3D-Fläche glatt nachfahren
    Schlichten3d,
}

impl OpKind {
    pub fn label(&self) -> &'static str {
        match self {
            OpKind::KonturAussen => "Außen",
            OpKind::KonturInnen => "Innen",
            OpKind::AufLinie => "Auf Linie / Gravur",
            OpKind::Tasche => "Tasche",
            OpKind::Bohren => "Bohren",
            OpKind::GewindeInnen => "Gewinde innen",
            OpKind::GewindeAussen => "Gewinde außen",
            OpKind::Kreistasche => "Kreistasche",
            OpKind::Fase => "Fase",
            OpKind::VCarve => "V-Carving",
            OpKind::Schruppen3d => "3D Schruppen",
            OpKind::Schlichten3d => "3D Schlichten",
        }
    }
    pub fn help(&self) -> &'static str {
        match self {
            OpKind::KonturAussen => "Das Werkzeug fährt außen um die Kontur (Werkzeugradius wird automatisch berücksichtigt). Zum Ausschneiden von Teilen – mit Haltestegen, damit das Teil nicht wegfliegt.",
            OpKind::KonturInnen => "Das Werkzeug fährt innen an der Kontur entlang. Für Durchbrüche und Bohrungen, die größer als das Werkzeug sind (bei Kreisen entsteht mit Rampe eine Helix-Bohrung).",
            OpKind::AufLinie => "Werkzeugmitte fährt genau auf der Linie. Für Gravuren, Nuten und offene Linien.",
            OpKind::Tasche => "Räumt die Fläche innerhalb der Kontur komplett aus. Soll innen etwas stehen bleiben: innere Kontur mit „Außen“ belegen und bei der Tasche „Insel“ einschalten – oder die Inseln direkt anklicken.",
            OpKind::Bohren => "Bohrt in der Kreismitte (bei anderen Konturen in der Mitte des Umrisses). Optional mit Spanbrechen/Entspanen.",
            OpKind::GewindeInnen => "Fräst ein Innengewinde per Helix-Interpolation in eine vorgebohrte Bohrung (Kernloch). Gewählter Kreis = Lage der Bohrung.",
            OpKind::GewindeAussen => "Fräst ein Außengewinde an einem Zapfen. Gewählter Kreis = Lage des Zapfens.",
            OpKind::Kreistasche => "Wie in Estlcam: Bohrungen, die größer als der Fräser sind. Helix nach unten und Kreisbahnen nach außen – schneller und schonender als Kontur innen + Tasche. Kleine Löcher in einer durchgehenden Helix bis zum Grund.",
            OpKind::Fase => "Fase an der Oberkante mit dem Fasenfräser (oder Gravierstichel). Außenkonturen werden außen, Löcher und Taschen innen angefast. Fasenbreite eintragen – Lage und Tiefe rechnet das Programm aus Spitzenwinkel und Spitzen-Ø.",
            OpKind::VCarve => "Schriften und Verzierungen mit dem V-Stichel: Wo die Form breit ist, fährt er tief, in den Ecken läuft er spitz nach oben aus – wie mit dem Schnitzmesser gemacht. Bei Buchstaben alle Konturen wählen, auch die Innenteile.",
            OpKind::Schruppen3d => "Räumt eine 3D-Fläche (aus STEP oder STL) Ebene für Ebene aus und lässt ein Aufmaß stehen. Am besten mit einem Schaftfräser. Umriss des 3D-Teils anklicken.",
            OpKind::Schlichten3d => "Fährt die 3D-Fläche glatt ab, am besten mit einem Kugelfräser. Flache Bereiche in Zeilen, steile in Höhenlinien. Vorher mit „3D Schruppen“ ausräumen.",
        }
    }
    pub const ALL: [OpKind; 12] = [
        OpKind::KonturAussen,
        OpKind::KonturInnen,
        OpKind::AufLinie,
        OpKind::Tasche,
        OpKind::Bohren,
        OpKind::GewindeInnen,
        OpKind::GewindeAussen,
        OpKind::Kreistasche,
        OpKind::Fase,
        OpKind::VCarve,
        OpKind::Schruppen3d,
        OpKind::Schlichten3d,
    ];
    pub fn ist_3d(&self) -> bool {
        matches!(self, OpKind::Schruppen3d | OpKind::Schlichten3d)
    }
    pub fn is_thread(&self) -> bool {
        matches!(self, OpKind::GewindeInnen | OpKind::GewindeAussen)
    }
    pub fn color(&self) -> [u8; 3] {
        match self {
            // Gleiche Farben wie LOpKind::color beim Drehen
            OpKind::KonturAussen => [40, 190, 95],
            OpKind::KonturInnen => [140, 210, 30],
            OpKind::AufLinie => [155, 110, 255],
            OpKind::Tasche => [255, 128, 32],
            OpKind::Kreistasche => [245, 175, 20],
            OpKind::Bohren => [59, 140, 255],
            OpKind::GewindeInnen | OpKind::GewindeAussen => [236, 72, 153],
            OpKind::Fase => [20, 184, 166],
            OpKind::VCarve => [110, 120, 250],
            OpKind::Schruppen3d => [214, 106, 60],
            OpKind::Schlichten3d => [30, 176, 220],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThreadParams {
    /// Name aus der Gewindetabelle oder "Benutzerdefiniert"
    pub standard: String,
    pub major: f64,
    pub pitch: f64,
    /// Flankenwinkel (60 metrisch/UNC, 55 Whitworth)
    pub angle: f64,
    pub right_hand: bool,
    pub passes: u32,
    pub spring_passes: u32,
    /// Radiale Korrektur in mm (+ = tiefer schneiden)
    pub correction: f64,
    /// Vorschub auf die Schneide beziehen (Mittelpunktsvorschub umrechnen)
    pub feed_comp: bool,
}

impl Default for ThreadParams {
    fn default() -> Self {
        ThreadParams {
            standard: "M10".into(),
            major: 10.0,
            pitch: 1.5,
            angle: 60.0,
            right_hand: true,
            passes: 2,
            spring_passes: 0,
            correction: 0.0,
            feed_comp: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Operation {
    pub name: String,
    pub kind: OpKind,
    pub enabled: bool,
    pub tool_id: u32,
    pub contours: Vec<usize>,
    /// Werkstückoberfläche (Z)
    pub z_top: f64,
    /// Tiefe (positiv, ab Oberfläche)
    pub depth: f64,
    /// 0 = vom Werkzeug übernehmen
    pub stepdown: f64,
    /// Gleichlauf (true) oder Gegenlauf
    pub climb: bool,
    /// Aufmaß (bleibt stehen)
    pub allowance: f64,
    /// Rampenwinkel in Grad (0 = senkrecht eintauchen)
    pub ramp_angle: f64,
    pub tabs: bool,
    pub tab_count: u32,
    pub tab_width: f64,
    pub tab_height: f64,
    /// Haltestege von Hand: Punkte auf den Konturen. Konturen ohne eigene Punkte bekommen sie gleichmäßig verteilt.
    #[serde(default)]
    pub tab_at: Vec<P>,
    /// Bahnüberlappung Tasche in % vom Durchmesser
    pub stepover_pct: f64,
    /// Bohren: Zustellung je Hub (0 = durchbohren)
    pub peck: f64,
    pub dwell: f64,
    pub thread: ThreadParams,
    // ---- Estlcam-ähnliche Optionen ----
    /// Tasche: Räumstrategie
    #[serde(default)]
    pub strategy: PocketStrategy,
    /// Tasche „Zeilen“: Winkel der Bahnen in Grad (0 = parallel zu X)
    #[serde(default)]
    pub line_angle: f64,
    /// Eintauchen: senkrecht, Rampe oder Helix (Helix nur Tasche)
    #[serde(default)]
    pub entry: Entry,
    /// Helix-Durchmesser in % vom Werkzeug-Ø
    #[serde(default = "helix_default")]
    pub helix_pct: f64,
    /// Schlichtbahn: erst mit Schlichtzugabe schruppen, dann in voller Tiefe schlichten
    #[serde(default)]
    pub finish_pass: bool,
    #[serde(default = "finish_allow_default")]
    pub finish_allow: f64,
    /// Ecken räumen (Dogbone / T-Bone) für Steckverbindungen
    #[serde(default)]
    pub corners: bool,
    #[serde(default)]
    pub corner_style: CornerStyle,
    /// Wirbelfräsen (trochoidal) für Konturen / Nuten
    #[serde(default)]
    pub troch: bool,
    /// Nutbreite beim Wirbelfräsen (0 = 1,6 × Werkzeug-Ø)
    #[serde(default)]
    pub troch_width: f64,
    /// Vorschub je Wirbel in % vom Werkzeug-Ø
    #[serde(default = "troch_step_default")]
    pub troch_step: f64,
    /// Startpunkt (Klick auf die Kontur); None = automatisch
    #[serde(default)]
    pub start_pt: Option<P>,
    /// Dreieckige Haltestege (3D-Haltestege)
    #[serde(default)]
    pub tab_tri: bool,
    /// Tasche: nur Restmaterial, das ein größeres Werkzeug (Nummer) stehen ließ; 0 = aus
    #[serde(default)]
    pub rest_tool: u32,
    /// Fase: Breite an der Oberfläche
    #[serde(default = "chamfer_default")]
    pub chamfer: f64,
    /// Fase: Spitze so weit unter die Fasenkante (saubere Kante)
    #[serde(default = "chamfer_extra_default")]
    pub chamfer_extra: f64,
    /// Tasche adaptiv: seitlicher Eingriff in % vom Werkzeug-Ø
    #[serde(default = "adapt_default")]
    pub adapt_pct: f64,
    /// Löcher/Linien in der Reihenfolge der Auswahl statt auf kurzem Weg
    #[serde(default)]
    pub keep_order: bool,
    /// Schlichtbahn: so lang schräg zur Wand hin- und wieder wegfahren (0 = gerade eintauchen)
    #[serde(default)]
    pub lead: f64,
    /// V-Carving: ebenen Boden (wo die Form breiter ist als die größte Tiefe erlaubt) mit dem Stichel räumen
    #[serde(default)]
    pub flat: bool,
    /// Tasche mit Inseln (wie Estlcam): stehen bleiben innere Konturen, die eine Bearbeitung „Außen“ haben
    /// oder in `islands` stehen. None = Projekt aus Version ≤ 0.6 (alles Innenliegende bleibt stehen)
    #[serde(default)]
    pub insel: Option<bool>,
    #[serde(default)]
    pub islands: Vec<usize>,
    /// nur `islands` bleiben stehen, „Außen“ belegte Konturen darin nicht (G-Code automatisch)
    #[serde(default)]
    pub nur_inseln: bool,
    /// Fase: innen oder außen an der Kontur (None = nach Verschachtelung)
    #[serde(default)]
    pub fase_innen: Option<bool>,
    /// 3D Schlichten: Zeilen, Höhenlinien oder beides
    #[serde(default)]
    pub bahn3d: Bahn3d,
    /// 3D Schlichten: waagrechte Flächen auslassen
    #[serde(default)]
    pub ohne_eben: bool,
}

/// Bahnen beim 3D-Schlichten
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bahn3d {
    #[default]
    Beides,
    Zeilen,
    Hoehenlinien,
}

impl Bahn3d {
    pub const ALL: [Bahn3d; 3] = [Bahn3d::Beides, Bahn3d::Zeilen, Bahn3d::Hoehenlinien];
    pub fn label(&self) -> &'static str {
        match self {
            Bahn3d::Beides => "Automatisch",
            Bahn3d::Zeilen => "Zeilen",
            Bahn3d::Hoehenlinien => "Höhenlinien",
        }
    }
    pub fn help(&self) -> &'static str {
        match self {
            Bahn3d::Beides => "Flache Bereiche in Zeilen, steile in Höhenlinien. Überall gleichmäßig glatt.",
            Bahn3d::Zeilen => "Parallele Bahnen über die ganze Fläche. Gut für flache Reliefs; an steilen Wänden bleiben Rillen.",
            Bahn3d::Hoehenlinien => "Rundherum auf gleicher Höhe, Ebene für Ebene. Gut für steile Wände; flache Bereiche werden grob.",
        }
    }
}

fn adapt_default() -> f64 {
    20.0
}

fn chamfer_default() -> f64 {
    1.0
}
fn chamfer_extra_default() -> f64 {
    0.2
}

fn helix_default() -> f64 {
    60.0
}
fn finish_allow_default() -> f64 {
    0.2
}
fn troch_step_default() -> f64 {
    10.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PocketStrategy {
    /// Bahnen parallel zur Kontur (von innen nach außen)
    #[default]
    Konturparallel,
    /// Zick-Zack-Zeilen unter einem Winkel, am Ende eine Konturbahn
    Zeilen,
    /// Zeilen immer in derselben Richtung (nur Gleich- bzw. Gegenlauf), dazwischen kurz abheben
    ZeilenEinseitig,
    /// Wirbelfräsen: konturparallele Bahnen mit kleinen Kreisen – wenig Umschlingung, große Zustellung
    Wirbel,
    /// durchgehende Spirale von innen nach außen
    Spirale,
    /// gleichbleibender Eingriff: wenig seitlich, dafür tief
    Adaptiv,
    /// wie Adaptiv, aber hin und her: am Bogenende direkt seitlich ins Material, kaum Leerwege
    AdaptivSpeed,
}

impl PocketStrategy {
    pub fn label(&self) -> &'static str {
        match self {
            PocketStrategy::Konturparallel => "Konturparallel",
            PocketStrategy::Zeilen => "Zeilen (Zick-Zack)",
            PocketStrategy::ZeilenEinseitig => "Zeilen einseitig",
            PocketStrategy::Wirbel => "Wirbelfräsen (trochoidal)",
            PocketStrategy::Spirale => "Spirale",
            PocketStrategy::Adaptiv => "Adaptiv (Schälen)",
            PocketStrategy::AdaptivSpeed => "Adaptiv Speed (hin und her)",
        }
    }
    /// kurzer Name für schmale Felder
    pub fn short(&self) -> &'static str {
        match self {
            PocketStrategy::Konturparallel => "Konturparallel",
            PocketStrategy::Zeilen => "Zickzack",
            PocketStrategy::ZeilenEinseitig => "Einseitig",
            PocketStrategy::Wirbel => "Wirbelfräsen",
            PocketStrategy::Spirale => "Spirale",
            PocketStrategy::Adaptiv => "Adaptiv",
            PocketStrategy::AdaptivSpeed => "Adaptiv Speed",
        }
    }
    /// gleichbleibender seitlicher Eingriff (Adaptiv und Adaptiv Speed)
    pub fn adaptiv(&self) -> bool {
        matches!(self, PocketStrategy::Adaptiv | PocketStrategy::AdaptivSpeed)
    }
    pub fn help(&self) -> &'static str {
        match self {
            PocketStrategy::Konturparallel => "Bahnen parallel zur Kontur, von innen nach außen. Der Allrounder.",
            PocketStrategy::Spirale => "Wie konturparallel, aber ohne Absatz zwischen den Bahnen: eine durchgehende Spirale nach außen. Gut für runde und offene Taschen.",
            PocketStrategy::Adaptiv => "Wie „Schälen“ in Estlcam: Der Eingriff bleibt überall gleich, auch in Ecken. Wenig seitliche Zustellung, dafür tief, immer in dieselbe Richtung – schont den Fräser in hartem Material.",
            PocketStrategy::AdaptivSpeed => "Wie Adaptiv, aber ohne Rückweg: Am Ende jedes Bogens geht es direkt seitlich ins Material und in Gegenrichtung weiter, also abwechselnd Gleichlauf und Gegenlauf. Deutlich schneller, vor allem in eckigen Taschen. Belastet Fräser und Maschine etwas mehr.",
            PocketStrategy::Wirbel => "Kleine Kreise entlang der Bahn. Für schmale Bereiche und harte Werkstoffe.",
            PocketStrategy::Zeilen => "Gerade Bahnen hin und her, am Ende einmal an der Kontur entlang. Für große Flächen.",
            PocketStrategy::ZeilenEinseitig => "Gerade Bahnen immer in dieselbe Richtung (nur Gleichlauf). Schönere Fläche, dauert länger.",
        }
    }
    pub const ALL: [PocketStrategy; 7] = [
        PocketStrategy::Konturparallel,
        PocketStrategy::Spirale,
        PocketStrategy::Adaptiv,
        PocketStrategy::AdaptivSpeed,
        PocketStrategy::Zeilen,
        PocketStrategy::ZeilenEinseitig,
        PocketStrategy::Wirbel,
    ];
}

/// Wie Innenecken geräumt werden
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CornerStyle {
    /// schräg in die Ecke (Dogbone)
    #[default]
    Diagonal,
    /// seitlich in X-Richtung (T-Bone)
    X,
    /// seitlich in Y-Richtung (T-Bone)
    Y,
    /// entlang der längeren Kante, Ausbuchtung in die kürzere
    LangeKante,
}

impl CornerStyle {
    pub fn label(&self) -> &'static str {
        match self {
            CornerStyle::Diagonal => "diagonal (Dogbone)",
            CornerStyle::X => "seitlich in X (T-Bone)",
            CornerStyle::Y => "seitlich in Y (T-Bone)",
            CornerStyle::LangeKante => "entlang der längeren Kante",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Entry {
    Senkrecht,
    #[default]
    Rampe,
    Helix,
    /// durch ein vorgebohrtes Loch
    Vorgebohrt,
    /// Kontur: eine durchgehende Schräge rund um das Teil bis zum Grund
    Kontur,
}

impl Entry {
    pub fn label(&self) -> &'static str {
        match self {
            Entry::Senkrecht => "senkrecht",
            Entry::Rampe => "Rampe",
            Entry::Helix => "Helix",
            Entry::Vorgebohrt => "vorgebohrt",
            Entry::Kontur => "mit der Kontur",
        }
    }
    pub fn help(&self) -> &'static str {
        match self {
            Entry::Senkrecht => "Gerade nach unten mit dem Eintauchvorschub. Nur mit Fräsern, die über die Mitte schneiden.",
            Entry::Rampe => "Schräg entlang der Bahn nach unten, dann eine ebene Runde. So geht es Ebene für Ebene weiter.",
            Entry::Kontur => "Eine durchgehende Schräge rund um die Kontur bis zum Grund, dann eine ebene Runde. Der Fräser bleibt nie stehen: schneller und schonender als Ebene für Ebene. Je Runde geht es höchstens um die Zustellung tiefer.",
            Entry::Helix => "Im Kreis nach unten (Schraubenlinie). Schont den Fräser; wo kein Platz ist, wird eine Rampe gefahren.",
            Entry::Vorgebohrt => "In ein vorhandenes Loch eintauchen: vorher in der Tasche bohren (mindestens so groß wie der Fräser) oder mit „Start“ die Stelle setzen.",
        }
    }
}

impl Operation {
    pub fn new(kind: OpKind, tool_id: u32, contours: Vec<usize>) -> Self {
        Operation {
            name: kind.label().to_string(),
            kind,
            enabled: true,
            tool_id,
            contours,
            z_top: 0.0,
            depth: match kind {
                OpKind::AufLinie => 0.5,
                OpKind::GewindeInnen | OpKind::GewindeAussen => 10.0,
                OpKind::Fase => 0.0,
                OpKind::VCarve => 5.0,
                OpKind::Schruppen3d | OpKind::Schlichten3d => 10.0,
                _ => 3.0,
            },
            stepdown: 0.0,
            climb: true,
            allowance: if kind == OpKind::Schruppen3d { 0.3 } else { 0.0 },
            ramp_angle: 3.0,
            tabs: false,
            tab_count: 4,
            tab_width: 4.0,
            tab_height: 1.0,
            tab_at: Vec::new(),
            stepover_pct: if kind == OpKind::Schlichten3d { 8.0 } else { 45.0 },
            peck: 0.0,
            dwell: 0.0,
            thread: ThreadParams::default(),
            strategy: PocketStrategy::Konturparallel,
            line_angle: 0.0,
            entry: if matches!(kind, OpKind::Tasche | OpKind::Kreistasche | OpKind::Schruppen3d) { Entry::Helix } else { Entry::Rampe },
            helix_pct: helix_default(),
            finish_pass: false,
            finish_allow: finish_allow_default(),
            corners: false,
            corner_style: CornerStyle::Diagonal,
            troch: false,
            troch_width: 0.0,
            troch_step: troch_step_default(),
            start_pt: None,
            tab_tri: false,
            rest_tool: 0,
            chamfer: chamfer_default(),
            chamfer_extra: chamfer_extra_default(),
            adapt_pct: adapt_default(),
            keep_order: false,
            lead: 5.0,
            flat: false,
            insel: Some(false),
            islands: Vec::new(),
            nur_inseln: false,
            fase_innen: None,
            bahn3d: Bahn3d::Beides,
            ohne_eben: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolChangeMode {
    /// T.. M6 (grblHAL, LinuxCNC, ioSender, eingebauter Sender)
    M6,
    /// M5 + M0 Pause mit Hinweis (Grbl 1.1)
    M0,
    /// pro Werkzeug eine eigene Datei
    Dateien,
}

/// Für welches Steuerprogramm der G-Code geschrieben wird
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Target {
    /// grblHAL (eingebauter Sender, ioSender, gSender …)
    #[default]
    GrblHal,
    /// Estlcam-Steuerprogramm (z. B. Rocketronics Klemmenadapter / Controller XL)
    Estlcam,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    /// Steuerprogramm, das den G-Code abfährt
    #[serde(default)]
    pub target: Target,
    pub safe_z: f64,
    pub clearance: f64,
    pub tool_change: ToolChangeMode,
    pub spindle_delay: f64,
    pub arc_fit: bool,
    pub arc_tol: f64,
    pub rapid_feed: f64,
    pub join_tol: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            target: Target::GrblHal,
            safe_z: 5.0,
            clearance: 1.0,
            tool_change: ToolChangeMode::M6,
            spindle_delay: 3.0,
            arc_fit: true,
            arc_tol: 0.005,
            rapid_feed: 3000.0,
            join_tol: 0.02,
        }
    }
}

/// Arbeitsbereich der Fräse (gilt für alle Projekte, wird in maschine.json gespeichert)
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WorkArea {
    /// prüfen und anzeigen
    pub enabled: bool,
    /// Verfahrwege
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Lage des Werkstück-Nullpunkts, gemessen von der linken vorderen Ecke des Arbeitsbereichs (None = nur die Größe prüfen)
    #[serde(default)]
    pub zero: Option<P>,
    /// Name der Fräse (nur Anzeige)
    #[serde(default)]
    pub name: String,
    /// Spindel: höchste / kleinste Drehzahl (0 = keine Prüfung)
    #[serde(default)]
    pub max_rpm: f64,
    #[serde(default)]
    pub min_rpm: f64,
    /// Spindelleistung in kW (nur Hinweis)
    #[serde(default)]
    pub spindle_kw: f64,
    /// höchster Arbeitsvorschub mm/min (0 = keine Prüfung)
    #[serde(default)]
    pub max_feed: f64,
    /// Steifigkeit für die Schnittwert-Vorschläge: 0 leicht, 1 mittel, 2 stabil
    #[serde(default = "mittel")]
    pub steif: u8,
}

fn mittel() -> u8 {
    1
}

impl Default for WorkArea {
    fn default() -> Self {
        WorkArea { enabled: false, x: 600.0, y: 400.0, z: 100.0, zero: None, name: "Meine Fräse".into(), max_rpm: 0.0, min_rpm: 0.0, spindle_kw: 0.0, max_feed: 0.0, steif: 1 }
    }
}

/// Lage des Werkstück-Nullpunkts X0 Y0 beim Fräsen
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ZeroPos {
    #[default]
    LinksVorne,
    Vorne,
    RechtsVorne,
    Links,
    Mitte,
    Rechts,
    LinksHinten,
    Hinten,
    RechtsHinten,
    /// Ursprung der Zeichnung (DXF/Skizze)
    Zeichnung,
    /// angeklickter Punkt
    Punkt,
}

impl ZeroPos {
    pub const GRID: [[ZeroPos; 3]; 3] = [
        [ZeroPos::LinksHinten, ZeroPos::Hinten, ZeroPos::RechtsHinten],
        [ZeroPos::Links, ZeroPos::Mitte, ZeroPos::Rechts],
        [ZeroPos::LinksVorne, ZeroPos::Vorne, ZeroPos::RechtsVorne],
    ];
    pub fn label(&self) -> &'static str {
        match self {
            ZeroPos::LinksVorne => "links vorne",
            ZeroPos::Vorne => "vorne Mitte",
            ZeroPos::RechtsVorne => "rechts vorne",
            ZeroPos::Links => "links Mitte",
            ZeroPos::Mitte => "Mitte",
            ZeroPos::Rechts => "rechts Mitte",
            ZeroPos::LinksHinten => "links hinten",
            ZeroPos::Hinten => "hinten Mitte",
            ZeroPos::RechtsHinten => "rechts hinten",
            ZeroPos::Zeichnung => "wie Zeichnung",
            ZeroPos::Punkt => "angeklickter Punkt",
        }
    }
    /// Anteil (x, y) am Teil-Rahmen, None für Zeichnung/Punkt
    pub fn frac(&self) -> Option<(f64, f64)> {
        Some(match self {
            ZeroPos::LinksVorne => (0.0, 0.0),
            ZeroPos::Vorne => (0.5, 0.0),
            ZeroPos::RechtsVorne => (1.0, 0.0),
            ZeroPos::Links => (0.0, 0.5),
            ZeroPos::Mitte => (0.5, 0.5),
            ZeroPos::Rechts => (1.0, 0.5),
            ZeroPos::LinksHinten => (0.0, 1.0),
            ZeroPos::Hinten => (0.5, 1.0),
            ZeroPos::RechtsHinten => (1.0, 1.0),
            _ => return None,
        })
    }
}

/// Werkstück-Nullpunkt: X0 Y0 am Teil, Z0 an der Ober- oder Unterkante
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Zero {
    pub pos: ZeroPos,
    /// Punkt in Zeichnungskoordinaten (bei „angeklickter Punkt“)
    #[serde(default)]
    pub pt: P,
    /// Z0 an der Unterkante (Tisch / Opferplatte) statt an der Oberkante
    #[serde(default)]
    pub bottom: bool,
    /// Materialstärke für Z0 unten (0 = tiefste Bearbeitung)
    #[serde(default)]
    pub thickness: f64,
    /// X0 Y0 am eingezeichneten Rohteil statt am Teil
    #[serde(default)]
    pub rohteil: bool,
}

/// Rohteil in der Draufsicht: Rechteck oder Kreis
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rohteil {
    pub rund: bool,
    /// Mitte in Zeichnungskoordinaten
    pub c: P,
    /// Breite und Höhe, beim Kreis beide = Durchmesser
    pub w: f64,
    pub h: f64,
    /// Dicke (0 = so tief wie gefräst wird)
    #[serde(default)]
    pub z: f64,
}

impl Rohteil {
    pub fn bbox(&self) -> BBox {
        let d = P::new(self.w / 2.0, self.h / 2.0);
        BBox { min: self.c.sub(d), max: self.c.add(d) }
    }
    /// Abstand eines Punkts zum Rand (positiv = innerhalb)
    pub fn margin(&self, p: P) -> f64 {
        if self.rund {
            self.w / 2.0 - self.c.dist(p)
        } else {
            (self.w / 2.0 - (p.x - self.c.x).abs()).min(self.h / 2.0 - (p.y - self.c.y).abs())
        }
    }
    /// Aus zwei Punkten aufgezogen: Rechteck von Ecke zu Ecke, Kreis aus der Mitte
    pub fn aus(rund: bool, a: P, b: P, z: f64) -> Self {
        let g = |v: f64| (v * 2.0).round() / 2.0;
        if rund {
            let d = (2.0 * g(a.dist(b))).max(1.0);
            Rohteil { rund, c: P::new(g(a.x), g(a.y)), w: d, h: d, z }
        } else {
            let (x0, x1, y0, y1) = (g(a.x.min(b.x)), g(a.x.max(b.x)), g(a.y.min(b.y)), g(a.y.max(b.y)));
            Rohteil { rund, c: P::new((x0 + x1) / 2.0, (y0 + y1) / 2.0), w: (x1 - x0).max(1.0), h: (y1 - y0).max(1.0), z }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Project {
    pub contours: Vec<Contour>,
    pub ops: Vec<Operation>,
    pub tools: Vec<Tool>,
    pub settings: Settings,
    #[serde(default)]
    pub source_name: String,
    /// Fräs-Skizze (zum erneuten Bearbeiten)
    #[serde(default)]
    pub sketch: Option<crate::sketch::Sketch>,
    /// Konturen, die gerade als Skizze umgezeichnet werden: beim Übernehmen ersetzt die Skizze sie
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub umzeichnen: Vec<usize>,
    /// Werkstück-Nullpunkt (Standard: links vorne, Z0 oben)
    #[serde(default)]
    pub zero: Zero,
    /// Texte (zum erneuten Bearbeiten)
    #[serde(default)]
    pub texts: Vec<crate::fraes::schrift::TextObj>,
    /// eingezeichnetes Rohteil
    #[serde(default)]
    pub stock: Option<Rohteil>,
    /// mehrere Teile: jedes fertig fräsen, bevor das nächste kommt (soweit es ohne Werkzeugwechsel geht)
    #[serde(default)]
    pub teilweise: bool,
    /// nur in gespeicherten Dateien: die Netze der 3D-Flächen (siehe `relief`)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub netze: Vec<super::relief::NetzDatei>,
}

impl Project {
    /// Rahmen um alle Konturen (das Teil)
    pub fn part_bbox(&self) -> BBox {
        let mut bb = BBox::empty();
        for c in &self.contours {
            for q in &c.pts {
                bb.add(*q);
            }
        }
        bb
    }
    /// Kleinster Abstand der Konturen zum Rand des Rohteils (negativ = ragt hinaus)
    pub fn stock_margin(&self) -> Option<f64> {
        let s = self.stock.as_ref()?;
        self.contours.iter().flat_map(|c| c.pts.iter()).map(|p| s.margin(*p)).min_by(f64::total_cmp)
    }
    /// Rohteil passend um das Teil, mit Platz für den Fräser außen herum (mindestens 5 mm)
    pub fn stock_around(&self, rund: bool) -> Rohteil {
        let bb = self.part_bbox();
        let z = self.stock.as_ref().map_or(0.0, |s| s.z);
        if !bb.is_valid() {
            return Rohteil { rund, c: P::new(50.0, 50.0), w: 100.0, h: 100.0, z };
        }
        let c = P::new((bb.min.x + bb.max.x) / 2.0, (bb.min.y + bb.max.y) / 2.0);
        let cut = self.ops.iter().filter(|o| o.enabled && o.kind == OpKind::KonturAussen).filter_map(|o| self.tool(o.tool_id)).map(|t| t.diameter + 2.0).fold(5.0, f64::max);
        if rund {
            let r = self.contours.iter().flat_map(|k| k.pts.iter()).map(|p| p.dist(c)).fold(0.0, f64::max);
            let d = (2.0 * (r + cut)).ceil();
            Rohteil { rund, c, w: d, h: d, z }
        } else {
            Rohteil { rund, c, w: (bb.max.x - bb.min.x + 2.0 * cut).ceil(), h: (bb.max.y - bb.min.y + 2.0 * cut).ceil(), z }
        }
    }
    /// Materialstärke für „Z0 unten“: eingetragen oder die tiefste Bearbeitung
    pub fn thickness(&self) -> f64 {
        if self.zero.thickness > 0.0 {
            self.zero.thickness
        } else if let Some(s) = self.stock.as_ref().filter(|s| s.z > 0.0) {
            s.z
        } else {
            self.ops.iter().filter(|o| o.enabled).map(|o| o.depth - o.z_top).fold(0.0, f64::max)
        }
    }
    /// Nullpunkt in Zeichnungskoordinaten und Z-Verschiebung: Ausgabe = (x − o.x, y − o.y, z + dz)
    pub fn zero_xyz(&self) -> (P, f64) {
        let o = match self.zero.pos {
            ZeroPos::Zeichnung => P::new(0.0, 0.0),
            ZeroPos::Punkt => self.zero.pt,
            pos => {
                let bb = match self.stock.as_ref().filter(|_| self.zero.rohteil) {
                    Some(s) => s.bbox(),
                    None => self.part_bbox(),
                };
                match pos.frac() {
                    Some((fx, fy)) if bb.is_valid() => P::new(bb.min.x + fx * (bb.max.x - bb.min.x), bb.min.y + fy * (bb.max.y - bb.min.y)),
                    _ => P::new(0.0, 0.0),
                }
            }
        };
        let dz = if self.zero.bottom { self.thickness() } else { 0.0 };
        (o, dz)
    }

    pub fn tool(&self, id: u32) -> Option<&Tool> {
        self.tools.iter().find(|t| t.id == id)
    }
}

/// liegt Kontur `i` innerhalb von `outer`?
pub fn is_inside(p: &Project, mut i: usize, outer: usize) -> bool {
    for _ in 0..64 {
        match p.contours.get(i).and_then(|c| c.parent) {
            Some(a) if a == outer => return true,
            Some(a) => i = a,
            None => return false,
        }
    }
    false
}

/// Taschen einer Bearbeitung: je äußere Kontur die Konturen, die als Insel stehen bleiben
pub fn pocket_areas(p: &Project, op: &Operation) -> Vec<(usize, Vec<usize>)> {
    // mitgewählte Konturen innerhalb einer gewählten: abwechselnd Insel und wieder Tasche
    let level = |mut i: usize| -> usize {
        let mut n = 0;
        for _ in 0..64 {
            match p.contours.get(i).and_then(|c| c.parent) {
                Some(a) => {
                    if op.contours.contains(&a) {
                        n += 1;
                    }
                    i = a;
                }
                None => break,
            }
        }
        n
    };
    let closed = |i: usize| p.contours.get(i).map_or(false, |c| c.closed);
    let mut out = Vec::new();
    for &ci in op.contours.iter().filter(|&&i| closed(i)) {
        let lv = level(ci);
        let isl: Vec<usize> = match op.insel {
            None => {
                // alte Projekte: direkte Kinder bleiben stehen
                let mut a = ci;
                let mut island = false;
                while let Some(par) = p.contours[a].parent.filter(|q| op.contours.contains(q)) {
                    island = !island;
                    a = par;
                }
                if island {
                    continue;
                }
                (0..p.contours.len())
                    .filter(|&j| {
                        let o = &p.contours[j];
                        let text = o.group != 0 && p.texts.iter().any(|t| t.group == o.group) && !op.contours.contains(&j);
                        o.closed && o.parent == Some(ci) && !text
                    })
                    .collect()
            }
            Some(false) => {
                // ohne Insel wird alles innerhalb der äußeren Kontur geräumt
                if lv > 0 {
                    continue;
                }
                Vec::new()
            }
            Some(true) => {
                if lv % 2 == 1 {
                    continue;
                }
                let stays = |j: usize| -> bool {
                    if op.contours.contains(&j) {
                        return level(j) == lv + 1;
                    }
                    op.islands.contains(&j) || !op.nur_inseln && p.ops.iter().any(|o| o.enabled && o.kind == OpKind::KonturAussen && o.contours.contains(&j))
                };
                // Gewählte Inseln nach der Geometrie: Liegen gleiche Umrisse übereinander, kennt die Verschachtelung nur einen davon
                let drin = |j: usize, k: usize| is_inside(p, j, k) || op.islands.contains(&j) && j != k && {
                    let (a, b) = (&p.contours[j], &p.contours[k]);
                    area(&a.pts).abs() < area(&b.pts).abs() && a.pts.iter().step_by((a.pts.len() / 24).max(1)).all(|q| point_in_poly(*q, &b.pts) || (0..b.pts.len()).any(|x| dist_point_seg(*q, b.pts[x], b.pts[(x + 1) % b.pts.len()]) < 0.02))
                };
                let all: Vec<usize> = (0..p.contours.len()).filter(|&j| closed(j) && drin(j, ci) && stays(j)).collect();
                // Insel in einer Insel zählt nicht
                all.iter().copied().filter(|&j| !all.iter().any(|&k| k != j && drin(j, k))).collect()
            }
        };
        out.push((ci, isl));
    }
    out
}

/// Projekte bis 0.6: die damals automatischen Inseln als gewählte Inseln eintragen
pub fn fix_islands(p: &mut Project) {
    for i in 0..p.ops.len() {
        if p.ops[i].insel.is_some() {
            continue;
        }
        let isl: Vec<usize> = if p.ops[i].kind == OpKind::Tasche { pocket_areas(p, &p.ops[i]).into_iter().flat_map(|a| a.1).collect() } else { Vec::new() };
        let o = &mut p.ops[i];
        o.insel = Some(!isl.is_empty());
        o.islands = isl.into_iter().filter(|j| !o.contours.contains(j)).collect();
    }
}

/// passt das Werkzeug zu dieser Bearbeitung?
pub fn tool_fits(k: OpKind, t: &Tool) -> bool {
    match k {
        OpKind::Bohren => t.kind == ToolKind::Bohrer || t.kind.is_endmill(),
        OpKind::GewindeInnen | OpKind::GewindeAussen => t.kind == ToolKind::Gewindefraeser,
        OpKind::Fase => t.kind.is_vbit() || t.kind == ToolKind::Bohrer,
        OpKind::VCarve => t.kind.is_vbit(),
        OpKind::Schruppen3d | OpKind::Schlichten3d => matches!(t.kind, ToolKind::Schaftfraeser | ToolKind::Kugelfraeser | ToolKind::Torusfraeser),
        OpKind::AufLinie => !matches!(t.kind, ToolKind::Gewindefraeser | ToolKind::Bohrer),
        _ => t.kind.is_endmill(),
    }
}
