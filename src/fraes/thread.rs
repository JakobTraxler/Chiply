//! Gewindefräsen: Gewindetabelle, Geometrie und Helix-Bahnen.

use crate::fraes::cam::{Em, P3};
use crate::fraes::geom::P;
use crate::fraes::model::{Operation, Tool};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct ThreadSpec {
    pub name: &'static str,
    pub major: f64,
    pub pitch: f64,
    pub angle: f64,
}

const fn m(name: &'static str, major: f64, pitch: f64) -> ThreadSpec {
    ThreadSpec { name, major, pitch, angle: 60.0 }
}
const fn tpi(name: &'static str, major_inch: f64, tpi: f64, angle: f64) -> ThreadSpec {
    ThreadSpec { name, major: major_inch * 25.4, pitch: 25.4 / tpi, angle }
}

pub const TABLE: &[ThreadSpec] = &[
    m("M2", 2.0, 0.4),
    m("M2.5", 2.5, 0.45),
    m("M3", 3.0, 0.5),
    m("M4", 4.0, 0.7),
    m("M5", 5.0, 0.8),
    m("M6", 6.0, 1.0),
    m("M8", 8.0, 1.25),
    m("M10", 10.0, 1.5),
    m("M12", 12.0, 1.75),
    m("M14", 14.0, 2.0),
    m("M16", 16.0, 2.0),
    m("M18", 18.0, 2.5),
    m("M20", 20.0, 2.5),
    m("M22", 22.0, 2.5),
    m("M24", 24.0, 3.0),
    m("M27", 27.0, 3.0),
    m("M30", 30.0, 3.5),
    m("M36", 36.0, 4.0),
    m("M42", 42.0, 4.5),
    m("M48", 48.0, 5.0),
    m("M8x1", 8.0, 1.0),
    m("M10x1", 10.0, 1.0),
    m("M10x1.25", 10.0, 1.25),
    m("M12x1", 12.0, 1.0),
    m("M12x1.25", 12.0, 1.25),
    m("M12x1.5", 12.0, 1.5),
    m("M14x1.5", 14.0, 1.5),
    m("M16x1.5", 16.0, 1.5),
    m("M18x1.5", 18.0, 1.5),
    m("M20x1.5", 20.0, 1.5),
    m("M22x1.5", 22.0, 1.5),
    m("M24x1.5", 24.0, 1.5),
    m("M24x2", 24.0, 2.0),
    m("M30x1.5", 30.0, 1.5),
    m("M30x2", 30.0, 2.0),
    tpi("G1/8", 0.383, 28.0, 55.0),
    tpi("G1/4", 0.518, 19.0, 55.0),
    tpi("G3/8", 0.656, 19.0, 55.0),
    tpi("G1/2", 0.825, 14.0, 55.0),
    tpi("G3/4", 1.041, 14.0, 55.0),
    tpi("G1", 1.309, 11.0, 55.0),
    tpi("1/4-20 UNC", 0.25, 20.0, 60.0),
    tpi("5/16-18 UNC", 0.3125, 18.0, 60.0),
    tpi("3/8-16 UNC", 0.375, 16.0, 60.0),
    tpi("1/2-13 UNC", 0.5, 13.0, 60.0),
];

#[allow(dead_code)]
pub fn find(name: &str) -> Option<ThreadSpec> {
    TABLE.iter().copied().find(|t| t.name == name)
}

/// Gewinde aus der Tabelle, das am besten zu einem gezeichneten Kreis passt
/// (Kreis = Nenndurchmesser oder Kernloch).
pub fn guess(diameter: f64, internal: bool) -> Option<ThreadSpec> {
    let mut best: Option<(ThreadSpec, f64)> = None;
    // nur Regelgewinde (erste 20 Einträge) und Rohrgewinde
    for t in TABLE.iter().filter(|t| !t.name.contains('x') && !t.name.contains("UNC")) {
        let mut cands = vec![t.major];
        if internal {
            cands.push(core_drill(t.major, t.pitch, t.angle));
        }
        for c in cands {
            let e = (c - diameter).abs();
            if e < 0.3 && best.map_or(true, |b| e < b.1) {
                best = Some((*t, e));
            }
        }
    }
    best.map(|b| b.0)
}

/// Gängige Kernlochgröße
pub fn core_drill(major: f64, pitch: f64, angle: f64) -> f64 {
    if angle < 57.5 {
        major - 1.2806 * pitch + 0.1
    } else {
        major - pitch
    }
}

#[derive(Clone, Debug, Default)]
pub struct ThreadCalc {
    /// Nenn-/Außendurchmesser
    pub major: f64,
    /// Kerndurchmesser (Mutter D1 bzw. Bolzen d3)
    pub minor: f64,
    /// Profiltiefe radial
    pub h: f64,
    pub core_drill: f64,
    /// Bahnradius der Werkzeugmitte (letzter Durchgang)
    pub r_final: f64,
    /// Bahnradien aller Durchgänge
    pub radii: Vec<f64>,
    pub revolutions: u32,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn calc(op: &Operation, tool: &Tool, internal: bool) -> ThreadCalc {
    let tp = &op.thread;
    let p = tp.pitch.max(0.01);
    let d = tp.major;
    let whit = tp.angle < 57.5;
    let rt = tool.diameter / 2.0;
    let mut c = ThreadCalc { major: d, ..Default::default() };
    if internal {
        // Mutter: D1 = D - 1.0825 P (ISO), Whitworth D1 = D - 1.2806 P
        c.minor = if whit { d - 1.2806 * p } else { d - 1.0825 * p };
        c.h = (d - c.minor) / 2.0;
        c.core_drill = core_drill(d, p, tp.angle);
        c.r_final = d / 2.0 - rt + tp.correction;
        if tool.diameter >= c.minor - 0.1 {
            c.errors.push(format!(
                "Werkzeug Ø{:.2} ist zu groß für das Kernloch (Ø{:.2}). Kleineren Gewindefräser wählen.",
                tool.diameter, c.minor
            ));
        }
    } else {
        // Bolzen: d3 = d - 1.2269 P (ISO), Whitworth d1 = d - 1.2806 P
        c.minor = if whit { d - 1.2806 * p } else { d - 1.2269 * p };
        c.h = (d - c.minor) / 2.0;
        c.core_drill = 0.0;
        c.r_final = c.minor / 2.0 + rt - tp.correction;
    }
    if c.r_final <= 0.05 {
        c.errors.push("Bahnradius ≤ 0 – Werkzeug passt nicht zum Gewinde.".into());
    }
    let n = tp.passes.max(1);
    for i in 1..=n {
        let f = i as f64 / n as f64;
        let r = if internal { c.r_final - c.h * (1.0 - f) } else { c.r_final + c.h * (1.0 - f) };
        c.radii.push(r.max(0.01));
    }
    for _ in 0..tp.spring_passes {
        c.radii.push(c.r_final);
    }
    let teeth = tool.teeth.max(1) as f64;
    c.revolutions = if teeth <= 1.0 { ((op.depth / p + 0.5) - 1e-9).ceil().max(1.0) as u32 } else { 1 };
    if tool.kind != crate::fraes::model::ToolKind::Gewindefraeser {
        c.warnings.push("Gewählt ist kein Gewindefräser – bitte prüfen.".into());
    }
    if (tool.angle - tp.angle).abs() > 0.5 && tool.kind == crate::fraes::model::ToolKind::Gewindefraeser {
        c.warnings.push(format!("Profilwinkel Werkzeug {}° ≠ Gewinde {}°.", tool.angle, tp.angle));
    }
    c
}

/// Erzeugt die Bahnen für ein Gewinde an Position `center`.
pub fn thread_moves(em: &mut Em, op: &Operation, tool: &Tool, center: P, internal: bool, calc: &ThreadCalc, cored: bool) {
    let tp = &op.thread;
    let p = tp.pitch.max(0.01);
    let rt = tool.diameter / 2.0;
    // Drehrichtung: innen + Gleichlauf = CCW (G3), außen + Gleichlauf = CW (G2)
    let ccw = internal == op.climb;
    // Rechtsgewinde: CCW -> Z steigt, CW -> Z fällt. Linksgewinde umgekehrt.
    let up = ccw == tp.right_hand;
    let sgn = if up { 1.0 } else { -1.0 };
    let z_bottom = op.z_top - op.depth;
    let teeth = tool.teeth.max(1);

    // Ein-/Ausfahrt ändern Z mit gleicher Steigung wie die Helix. Damit die tiefste
    // Stelle der Bahn genau auf der Gewindetiefe liegt, wird alles um `off` angehoben.
    let lead_len = |r: f64| -> f64 {
        if internal {
            PI * r / 2.0
        } else {
            let need = op.thread.major / 2.0 + 0.5 + rt;
            (need * need - r * r).max(0.0).sqrt().max(rt + 1.0)
        }
    };
    let off = calc
        .radii
        .iter()
        .map(|&r| p / (2.0 * PI * r) * lead_len(r))
        .fold(0.0, f64::max);
    let z_bottom = z_bottom + off;

    // Z-Abschnitte: (z_start, Umdrehungen)
    let mut segments: Vec<(f64, u32)> = Vec::new();
    if teeth <= 1 {
        // nur so weit hinauf, bis der Zahn über der Oberfläche frei ist
        let n = (((op.z_top - z_bottom) / p + 0.5 - 1e-9).ceil().max(1.0) as u32).min(calc.revolutions.max(1));
        let z_low = z_bottom;
        let z_high = z_bottom + n as f64 * p;
        segments.push((if up { z_low } else { z_high }, n));
    } else {
        // Mehrzahn: je Abschnitt eine Umdrehung, Versatz um ganze Steigungen
        let span = teeth as f64 * p;
        let mut zs = Vec::new();
        let mut z = z_bottom;
        loop {
            zs.push(z);
            if z + span >= op.z_top - 1e-9 {
                break;
            }
            z += ((span / p).floor().max(1.0)) * p;
            if zs.len() > 500 {
                break;
            }
        }
        if !up {
            zs.reverse();
        }
        for z in zs {
            let z0 = if up { z } else { z + p };
            segments.push((z0, 1));
        }
    }

    // außerhalb des Materials schneller absenken
    let air = tool.feed.min(3.0 * tool.plunge).max(tool.plunge);
    for (pi, &r) in calc.radii.iter().enumerate() {
        // Vorschub an der Schneide -> Mittelpunktsvorschub
        let f = if tp.feed_comp {
            let contact = if internal { r + rt } else { (r - rt).max(0.1) };
            tool.feed * r / contact
        } else {
            tool.feed
        };
        em.comment(format!("Gewinde Durchgang {} / {}  Bahnradius {:.3}", pi + 1, calc.radii.len(), r));
        for &(z0, revs) in &segments {
            let start = P::new(center.x + r, center.y);
            let dz_per_len = p / (2.0 * PI * r); // Z-Änderung pro mm Bahn
            if internal {
                // Einfahrt: Halbkreis von der Mitte, Radius r/2
                let dz_lead = sgn * dz_per_len * lead_len(r);
                let down = P3::new(center.x, center.y, z0 - dz_lead);
                if em.pos.xy().dist(center) > 1e-6 || em.pos.z > op.z_top + em.clearance {
                    em.go_above(center, op.z_top);
                    if !cored {
                        em.feed(down, air);
                    }
                }
                // schon in der Mitte des Lochs: ohne Umweg über die Oberfläche zum nächsten Durchgang
                em.rapid(down);
                let lc = P::new(center.x + r / 2.0, center.y);
                em.arc(P3::new(start.x, start.y, z0), lc, ccw, f);
                // Helix in halben Umdrehungen
                let mut z = z0;
                for _ in 0..revs {
                    let opp = P::new(center.x - r, center.y);
                    em.arc(P3::new(opp.x, opp.y, z + sgn * p / 2.0), center, ccw, f);
                    em.arc(P3::new(start.x, start.y, z + sgn * p), center, ccw, f);
                    z += sgn * p;
                }
                // Ausfahrt zurück zur Mitte
                em.arc(P3::new(center.x, center.y, z + dz_lead), lc, ccw, f);
            } else {
                // Außen: tangential auf einer Geraden ein- und ausfahren
                let tdir = if ccw { 1.0 } else { -1.0 }; // Tangente bei Winkel 0: CCW -> +Y
                let l = lead_len(r);
                let dz_lead = sgn * dz_per_len * l;
                let s = P::new(start.x, start.y - tdir * l);
                em.go_above(s, op.z_top);
                em.feed(P3::new(s.x, s.y, z0 - dz_lead), air);
                em.feed(P3::new(start.x, start.y, z0), f);
                let mut z = z0;
                for _ in 0..revs {
                    let opp = P::new(center.x - r, center.y);
                    em.arc(P3::new(opp.x, opp.y, z + sgn * p / 2.0), center, ccw, f);
                    em.arc(P3::new(start.x, start.y, z + sgn * p), center, ccw, f);
                    z += sgn * p;
                }
                let e = P::new(start.x, start.y + tdir * l);
                em.feed(P3::new(e.x, e.y, z + dz_lead), f);
                em.retract_clear(op.z_top);
            }
        }
    }
}
