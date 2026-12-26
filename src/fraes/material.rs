//! Schnittwerte je Material: Startwerte aus Richtwerttabellen, dazu merkt sich jedes Werkzeug seine eigenen Werte je Material.
//!
//! Zahnvorschub als Anteil vom Durchmesser und Zustellung nach Steifigkeit der Maschine. Grundlage sind die Richtwerte von
//! Stepcraft und Sorotec (NE-Metalle, Holz, Kunststoff), Mekanika (Holzwerkstoffe) und University of Pennsylvania (Hartmetall,
//! Alu bis Stahl) – eher vorsichtig gewählt, für einen Fräser im vollen Eingriff.

use super::model::{Schnitt, Tool, ToolKind, WorkArea};

pub struct Material {
    /// steht in den Dateien, nie ändern
    pub key: &'static str,
    pub name: &'static str,
    /// Schnittgeschwindigkeit VHM in m/min
    vc: f64,
    /// Zahnvorschub geteilt durch Durchmesser
    fz: f64,
    /// Zustellung geteilt durch Durchmesser: leichte, mittlere, stabile Fräse
    ap: [f64; 3],
    /// Bohren mit HSS: Schnittgeschwindigkeit, Vorschub je Umdrehung geteilt durch Durchmesser
    bohren: (f64, f64),
    pub tipp: &'static str,
}

pub const LISTE: [Material; 10] = [
    Material { key: "weichholz", name: "Weichholz", vc: 400.0, fz: 0.010, ap: [0.5, 0.8, 1.0], bohren: (60.0, 0.03), tipp: "Fichte, Kiefer. Scharfe Fräser, sonst franst es aus." },
    Material { key: "hartholz", name: "Hartholz", vc: 400.0, fz: 0.007, ap: [0.35, 0.6, 0.8], bohren: (45.0, 0.025), tipp: "Buche, Eiche. Riecht es verbrannt: Vorschub höher oder Drehzahl kleiner." },
    Material { key: "sperrholz", name: "Sperrholz", vc: 400.0, fz: 0.008, ap: [0.4, 0.7, 0.9], bohren: (45.0, 0.025), tipp: "Der Leim macht Fräser schnell stumpf." },
    Material { key: "mdf", name: "MDF", vc: 400.0, fz: 0.009, ap: [0.5, 0.8, 1.0], bohren: (45.0, 0.03), tipp: "Sehr feiner Staub: Absaugung und Maske." },
    Material { key: "acryl", name: "Acryl (Plexiglas)", vc: 200.0, fz: 0.007, ap: [0.3, 0.5, 0.7], bohren: (30.0, 0.015), tipp: "Einschneider nehmen. Schmilzt es, Drehzahl kleiner oder Vorschub höher." },
    Material { key: "kunststoff", name: "Kunststoff (POM, PE, PA)", vc: 300.0, fz: 0.010, ap: [0.4, 0.7, 1.0], bohren: (50.0, 0.025), tipp: "Dicke Späne statt Staub, dann bleibt es kühl." },
    Material { key: "gfk", name: "GFK, Leiterplatte", vc: 150.0, fz: 0.005, ap: [0.15, 0.25, 0.4], bohren: (30.0, 0.01), tipp: "Staub ist gesundheitsschädlich: absaugen und Maske. Fräser verschleißen schnell." },
    Material { key: "alu", name: "Alu", vc: 200.0, fz: 0.006, ap: [0.05, 0.2, 0.3], bohren: (50.0, 0.02), tipp: "Ein- oder Zweischneider, etwas Spiritus oder Sprühnebel, damit nichts anklebt." },
    Material { key: "messing", name: "Messing", vc: 150.0, fz: 0.006, ap: [0.05, 0.2, 0.3], bohren: (45.0, 0.02), tipp: "Trocken möglich, kurze Späne." },
    Material { key: "stahl", name: "Baustahl", vc: 80.0, fz: 0.004, ap: [0.03, 0.06, 0.1], bohren: (22.0, 0.015), tipp: "Nur für steife Maschinen. Beschichteter Fräser, am besten Adaptiv mit wenig Eingriff." },
];

pub fn von(key: &str) -> Option<&'static Material> {
    LISTE.iter().find(|m| m.key == key)
}
pub fn name(key: &str) -> &'static str {
    von(key).map_or("eigene Werte", |m| m.name)
}

/// Dichte in g/cm³ (Mittelwerte)
pub fn dichte(key: &str) -> Option<f64> {
    Some(match key {
        "weichholz" => 0.47,
        "hartholz" => 0.70,
        "sperrholz" => 0.65,
        "mdf" => 0.75,
        "acryl" => 1.19,
        "kunststoff" => 1.25,
        "gfk" => 1.85,
        "alu" => 2.70,
        "messing" => 8.45,
        "stahl" => 7.85,
        _ => return None,
    })
}

/// Startwerte für ein Werkzeug
pub fn vorschlag(t: &Tool, m: &Material, a: &WorkArea) -> Schnitt {
    let rund = |v: f64, s: f64| (v / s).round().max(1.0) * s;
    let d = t.diameter.max(0.1);
    let hss = t.tool_mat.to_uppercase().contains("HSS");
    // Spindelgrenzen; ohne Angabe wie eine übliche Frässpindel
    let max = [a.max_rpm, t.max_rpm].into_iter().filter(|v| *v > 0.0).fold(24000.0f64.max(a.max_rpm), f64::min);
    let min = a.min_rpm.max(0.0).min(max);
    let steif = a.steif.min(2) as usize;
    if t.kind == ToolKind::Bohrer {
        // immer HSS-Werte: der Schneidstoff ist bei Bohrern selten eingetragen
        let vc = m.bohren.0;
        let rpm = rund((vc * 1000.0 / (std::f64::consts::PI * d)).min(12000.0), 50.0).clamp(min, max);
        let f = rund((rpm * m.bohren.1 * d).max(10.0), 5.0);
        return Schnitt { material: m.key.into(), rpm, feed: f, plunge: f, stepdown: d.min(5.0), vc: 0.0, fz: 0.0, fin_feed: 0.0, fin_rpm: 0.0, drill_feed: 0.0 };
    }
    // Stichel schneiden nahe der Spitze: wirksamer Durchmesser ist kleiner
    let dw = if t.kind.is_vbit() { (t.tip_d + d) / 2.0 } else { d };
    let mut vc = m.vc;
    if hss {
        vc *= 0.35;
    }
    let rpm = rund(vc * 1000.0 / (std::f64::consts::PI * dw), 100.0).clamp(min, max);
    // sehr dünne Fräser brechen, sehr dicke überfordern die Spindel
    let mut fz = m.fz * dw.min(12.0);
    let mut ap = m.ap[steif] * d.min(12.0);
    match t.kind {
        ToolKind::Gravierstichel | ToolKind::Fasenfraeser => ap *= 0.5,
        ToolKind::Gewindefraeser => fz *= 0.5,
        // breit, dafür flach
        ToolKind::Planfraeser => ap = (ap * 0.4).min(1.0),
        _ => {}
    }
    if t.max_stepdown > 0.0 {
        ap = ap.min(t.max_stepdown);
    }
    ap = ap.min(t.flute_len_eff());
    let mut feed = rpm * fz * t.flutes.max(1) as f64 * [0.8, 1.0, 1.0][steif];
    for g in [a.max_feed, t.max_feed] {
        if g > 0.0 {
            feed = feed.min(g);
        }
    }
    let feed = rund(feed.max(20.0), if feed > 200.0 { 10.0 } else { 5.0 });
    Schnitt { material: m.key.into(), rpm, feed, plunge: rund(feed * 0.3, 5.0), stepdown: ((ap * 100.0).round() / 100.0).max(0.02), vc: 0.0, fz: 0.0, fin_feed: 0.0, fin_rpm: 0.0, drill_feed: 0.0 }
}

fn jetzt(t: &Tool) -> Schnitt {
    Schnitt { material: t.material.clone(), rpm: t.rpm, feed: t.feed, plunge: t.plunge, stepdown: t.stepdown, vc: t.vc, fz: t.fz, fin_feed: t.fin_feed, fin_rpm: t.fin_rpm, drill_feed: t.drill_feed }
}
fn nehmen(t: &mut Tool, s: &Schnitt) {
    (t.rpm, t.feed, t.plunge, t.stepdown) = (s.rpm, s.feed, s.plunge, s.stepdown);
    (t.vc, t.fz, t.fin_feed, t.fin_rpm, t.drill_feed) = (s.vc, s.fz, s.fin_feed, s.fin_rpm, s.drill_feed);
    t.material = s.material.clone();
}

/// Alle Werkzeuge auf ein Material umstellen. Die bisherigen Werte bleiben beim alten Material gespeichert.
/// `key` leer = eigene Werte. Liefert, wie viele Werkzeuge neue Startwerte bekommen haben.
pub fn umstellen(tools: &mut [Tool], key: &str, a: &WorkArea) -> usize {
    let mut n = 0;
    for t in tools {
        if t.material == key {
            continue;
        }
        let alt = jetzt(t);
        t.schnitt.retain(|s| s.material != alt.material);
        t.schnitt.push(alt.clone());
        let neu = match t.schnitt.iter().find(|s| s.material == key) {
            Some(s) => s.clone(),
            None => match von(key) {
                Some(m) => {
                    n += 1;
                    vorschlag(t, m, a)
                }
                // noch nie eigene Werte gehabt: die jetzigen behalten
                None => Schnitt { material: key.into(), ..alt },
            },
        };
        t.schnitt.retain(|s| s.material != key);
        nehmen(t, &neu);
    }
    n
}

/// Startwerte für das jetzige Material neu berechnen (eigene Änderungen daran gehen verloren)
pub fn neu_berechnen(tools: &mut [Tool], a: &WorkArea) {
    for t in tools {
        if let Some(m) = von(&t.material) {
            let s = vorschlag(t, m, a);
            nehmen(t, &s);
        }
    }
}
