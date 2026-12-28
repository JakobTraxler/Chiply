//! Einstellungen auf dem GRBL-Board: Namen, Abgleich mit dem Geräteprofil, Sicherung.

use super::geraet::{Ecke, Geraet};
use std::collections::BTreeMap;

pub type Werte = BTreeMap<u32, String>;

pub fn name(n: u32) -> &'static str {
    match n {
        0 => "Schrittimpuls (µs)",
        1 => "Motoren halten nach (ms)",
        2 => "Schrittsignal umkehren",
        3 => "Achsrichtung umkehren",
        4 => "Freigabe umkehren",
        5 => "Endschalter umkehren",
        6 => "Messtaster umkehren",
        10 => "Statusmeldung",
        11 => "Abweichung in Ecken (mm)",
        12 => "Bogengenauigkeit (mm)",
        13 => "Zoll statt mm melden",
        20 => "Bauraum überwachen (0/1)",
        21 => "Not-Stopp an Endschaltern (0/1)",
        22 => "Referenzfahrt (0/1)",
        23 => "Richtung der Referenzfahrt",
        24 => "Referenzfahrt langsam (mm/min)",
        25 => "Referenzfahrt schnell (mm/min)",
        26 => "Endschalter entprellen (ms)",
        27 => "Rückzug nach Endschalter (mm)",
        30 => "S-Wert für 100 %",
        31 => "Kleinster S-Wert",
        32 => "Lasermodus (0/1)",
        100 => "X: Schritte je mm",
        101 => "Y: Schritte je mm",
        102 => "Z: Schritte je mm",
        110 => "X: höchste Geschwindigkeit (mm/min)",
        111 => "Y: höchste Geschwindigkeit (mm/min)",
        112 => "Z: höchste Geschwindigkeit (mm/min)",
        120 => "X: Beschleunigung (mm/s²)",
        121 => "Y: Beschleunigung (mm/s²)",
        122 => "Z: Beschleunigung (mm/s²)",
        130 => "X: Fahrweg (mm)",
        131 => "Y: Fahrweg (mm)",
        132 => "Z: Fahrweg (mm)",
        _ => "",
    }
}

pub fn wert(w: &Werte, n: u32) -> Option<f64> {
    w.get(&n).and_then(|v| v.parse().ok()).filter(|v: &f64| v.is_finite())
}

/// Lasermodus an? Ohne ihn bliebe der Laser in Eilgängen und beim Anhalten an.
pub fn lasermodus(w: &Werte) -> Option<bool> {
    wert(w, 32).map(|v| v == 1.0)
}

/// Werte des Boards ins Profil übernehmen
pub fn ins_profil(w: &Werte, g: &mut Geraet) {
    let setze = |n: u32, z: &mut f64, k: f64| {
        if let Some(v) = wert(w, n).filter(|v| *v > 0.0) {
            *z = v * k;
        }
    };
    for i in 0..3 {
        setze(110 + i as u32, &mut g.v_max[i], 1.0 / 60.0);
        setze(120 + i as u32, &mut g.a_max[i], 1.0);
    }
    setze(130, &mut g.feld[0], 1.0);
    setze(131, &mut g.feld[1], 1.0);
    setze(132, &mut g.hub, 1.0);
    setze(30, &mut g.s_max, 1.0);
    setze(27, &mut g.rueckzug, 1.0);
    if let Some(v) = wert(w, 22) {
        g.endschalter = v as i64 & 1 == 1;
    }
    if let Some(v) = wert(w, 23) {
        // Bit gesetzt = Referenz am negativen Ende der Achse
        let (x, y) = (v as i64 & 1 == 0, v as i64 & 2 == 0);
        g.ecke = match (x, y) {
            (true, true) => Ecke::HintenRechts,
            (true, false) => Ecke::VorneRechts,
            (false, true) => Ecke::HintenLinks,
            (false, false) => Ecke::VorneLinks,
        };
    }
    let (a, b) = (g.feld[0], g.feld[1]);
    if g.park[0] > a || g.park[1] > b {
        g.park = [if g.ecke.rechts() { a } else { 0.0 }, if g.ecke.hinten() { b } else { 0.0 }];
    }
    g.ordnen();
}

/// Was am Board anders sein müsste, damit es zum Profil passt: (Nummer, jetzt, neu)
pub fn abweichung(w: &Werte, g: &Geraet) -> Vec<(u32, String, String)> {
    let mut soll: Vec<(u32, f64)> = vec![(30, g.s_max), (32, 1.0), (130, g.feld[0]), (131, g.feld[1])];
    for i in 0..if g.tisch { 3 } else { 2 } {
        soll.push((110 + i as u32, (g.v_max[i] * 60.0).round()));
        soll.push((120 + i as u32, g.a_max[i]));
    }
    if g.tisch {
        soll.push((132, g.hub));
    }
    if g.endschalter {
        soll.push((27, g.rueckzug));
        let alt = wert(w, 23).unwrap_or(0.0) as i64;
        soll.push((23, ((alt & !3) | (!g.ecke.rechts()) as i64 | ((!g.ecke.hinten()) as i64) << 1) as f64));
        soll.push((22, (wert(w, 22).unwrap_or(0.0) as i64 | 1) as f64));
    } else {
        soll.push((22, 0.0));
    }
    soll.sort_by_key(|s| s.0);
    soll.into_iter().filter_map(|(n, s)| {
        let ist = wert(w, n)?;
        ((ist - s).abs() > 0.005 * s.abs().max(0.2)).then(|| (n, w[&n].clone(), format!("{}", (s * 1000.0).round() / 1000.0)))
    }).collect()
}

/// Neue Schritte je mm: `soll` gefahren, `ist` gemessen
pub fn kalibriert(alt: f64, soll: f64, ist: f64) -> Option<f64> {
    if !(alt > 0.0 && soll > 0.0 && ist > 0.0) {
        return None;
    }
    let f = soll / ist;
    // mehr als das Dreifache ist ein Tippfehler
    (0.33..3.0).contains(&f).then(|| (alt * f * 1000.0).round() / 1000.0)
}

pub fn sichern(w: &Werte) -> String {
    let mut s = String::from("; Board-Einstellungen, gesichert mit Chiply\n");
    for (n, v) in w {
        s += &format!("${n}={v}\n");
    }
    s
}

pub fn lesen(t: &str) -> Werte {
    t.lines().filter_map(|l| {
        let (n, v) = l.trim().strip_prefix('$')?.split_once('=')?;
        let v = v.split_whitespace().next()?;
        v.parse::<f64>().ok()?;
        Some((n.parse().ok()?, v.to_string()))
    }).collect()
}
