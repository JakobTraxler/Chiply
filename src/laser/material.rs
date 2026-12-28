//! Materialliste: je Material Leistung und Geschwindigkeit zum Schneiden und Gravieren.

use serde::{Deserialize, Serialize};

/// Leistung in %, Geschwindigkeit in mm/s, Durchgänge
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Wert {
    pub leistung: f64,
    pub tempo: f64,
    pub n: u32,
}

impl Default for Wert {
    fn default() -> Self {
        Wert { leistung: 20.0, tempo: 50.0, n: 1 }
    }
}

pub fn wert(leistung: f64, tempo: f64, n: u32) -> Wert {
    Wert { leistung, tempo, n }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Material {
    pub name: String,
    /// Stärke in mm und Schnittwerte, nach Stärke sortiert
    pub schneiden: Vec<(f64, Wert)>,
    pub linie: Wert,
    pub flaeche: Wert,
    pub bild: Wert,
    /// Zeilenabstand beim Gravieren in mm
    pub zeile: f64,
    /// Breite der Schnittfuge in mm
    pub fuge: f64,
    /// gleichbleibende Leistung (M3), auch in Ecken
    pub konstant: bool,
    /// Startwerte, noch nicht selbst getestet
    pub start: bool,
}

impl Default for Material {
    fn default() -> Self {
        Material { name: "Neues Material".into(), schneiden: vec![(3.0, wert(50.0, 10.0, 1))], linie: wert(20.0, 50.0, 1), flaeche: wert(20.0, 200.0, 1), bild: wert(25.0, 200.0, 1), zeile: 0.15, fuge: 0.15, konstant: false, start: true }
    }
}

/// Woher die Schnittwerte kommen
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quelle {
    /// für genau diese Stärke eingetragen
    Liste,
    /// zwischen zwei Stärken gerechnet
    Zwischen,
    /// dicker oder dünner als alles in der Liste
    Geschaetzt,
    Keine,
}

impl Material {
    pub fn ordnen(&mut self) {
        self.schneiden.retain(|s| s.0.is_finite() && s.0 > 0.0);
        self.schneiden.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.zeile = if self.zeile.is_finite() { self.zeile.clamp(0.03, 2.0) } else { 0.15 };
        self.fuge = if self.fuge.is_finite() { self.fuge.clamp(0.0, 2.0) } else { 0.0 };
    }

    /// Schnittwerte für eine Stärke
    pub fn schnitt(&self, d: f64) -> (Wert, Quelle) {
        let l = &self.schneiden;
        if let Some(s) = l.iter().find(|s| (s.0 - d).abs() < 0.05) {
            return (s.1, Quelle::Liste);
        }
        // Streckenenergie: das, was am Ende durchs Material muss
        let e = |w: &Wert| w.leistung * w.n.max(1) as f64 / w.tempo.max(0.01);
        let mit = |w: &Wert, ziel: f64| Wert { tempo: (w.leistung * w.n.max(1) as f64 / ziel.max(1e-9)).clamp(0.5, 1000.0), ..*w };
        let unter = l.iter().filter(|s| s.0 < d).last();
        let ueber = l.iter().find(|s| s.0 > d);
        match (unter, ueber) {
            (Some(a), Some(b)) => {
                let t = (d - a.0) / (b.0 - a.0);
                (mit(&b.1, e(&a.1) + (e(&b.1) - e(&a.1)) * t), Quelle::Zwischen)
            }
            // dicker: mehr als verhältnismäßig langsamer
            (Some(a), None) => (mit(&a.1, e(&a.1) * (d / a.0).powf(1.3)), Quelle::Geschaetzt),
            // dünner: nur vorsichtig schneller
            (None, Some(b)) => (mit(&b.1, e(&b.1) * (d / b.0).max(0.25)), Quelle::Geschaetzt),
            (None, None) => (Wert { leistung: 50.0, tempo: 5.0, n: 1 }, Quelle::Keine),
        }
    }

    /// Schnittwert für eine Stärke eintragen oder ersetzen
    pub fn eintragen(&mut self, d: f64, w: Wert) {
        self.schneiden.retain(|s| (s.0 - d).abs() >= 0.05);
        self.schneiden.push((d, w));
        self.ordnen();
    }

    /// Warnung bei Stoffen, die im Laser giftig oder gefährlich sind
    pub fn gefahr(&self) -> Option<&'static str> {
        let n = self.name.to_lowercase();
        let hat = |l: &[&str]| l.iter().any(|w| n.contains(w));
        if hat(&["pvc", "vinyl", "forex", "kunstleder"]) {
            Some("Kein PVC lasern: Dabei entsteht Chlorwasserstoff. Das ist giftig und zerfrisst Optik und Mechanik.")
        } else if hat(&["abs"]) && n.split(|c: char| !c.is_alphanumeric()).any(|w| w == "abs") {
            Some("ABS brennt leicht, schmilzt und gibt dabei Blausäure ab. Besser nicht lasern.")
        } else if hat(&["polycarbonat", "lexan", "makrolon"]) {
            Some("Polycarbonat verfärbt sich, brennt leicht und gibt giftige Dämpfe ab. Besser nicht lasern.")
        } else if hat(&["teflon", "ptfe"]) {
            Some("PTFE gibt beim Lasern sehr giftige Fluorverbindungen ab. Nicht lasern.")
        } else if hat(&["carbon", "cfk", "gfk"]) {
            Some("Verbundstoffe mit Harz geben giftige Dämpfe und feinen Faserstaub ab. Nicht lasern.")
        } else {
            None
        }
    }
}

/// Startwerte für eine CO2-Röhre mit 40 W. Sie sind vorsichtig gewählt und sollen mit der Testlaserung geprüft werden.
pub fn vorgaben() -> Vec<Material> {
    let m = |name: &str, schneiden: &[(f64, f64, f64, u32)], linie: Wert, flaeche: Wert, bild: Wert, fuge: f64| Material {
        name: name.into(),
        schneiden: schneiden.iter().map(|s| (s.0, wert(s.1, s.2, s.3))).collect(),
        linie,
        flaeche,
        bild,
        zeile: 0.15,
        fuge,
        konstant: false,
        start: true,
    };
    vec![
        m("Pappelsperrholz", &[(3.0, 50.0, 12.0, 1), (4.0, 55.0, 9.0, 1), (6.0, 65.0, 10.0, 2)], wert(15.0, 60.0, 1), wert(18.0, 200.0, 1), wert(22.0, 200.0, 1), 0.15),
        m("Birkensperrholz", &[(3.0, 60.0, 8.0, 1), (4.0, 65.0, 6.0, 1), (6.0, 70.0, 6.0, 2)], wert(18.0, 60.0, 1), wert(22.0, 200.0, 1), wert(26.0, 200.0, 1), 0.15),
        m("Hartholz (Buche, Eiche)", &[(3.0, 60.0, 7.0, 1), (5.0, 70.0, 6.0, 2)], wert(20.0, 60.0, 1), wert(25.0, 200.0, 1), wert(28.0, 200.0, 1), 0.15),
        m("MDF", &[(3.0, 60.0, 8.0, 1), (6.0, 70.0, 6.0, 2)], wert(18.0, 60.0, 1), wert(22.0, 200.0, 1), wert(25.0, 200.0, 1), 0.15),
        m("Acryl (gegossen)", &[(3.0, 55.0, 8.0, 1), (5.0, 65.0, 4.0, 1)], wert(12.0, 60.0, 1), wert(15.0, 250.0, 1), wert(16.0, 250.0, 1), 0.2),
        m("Karton", &[(1.0, 18.0, 40.0, 1), (2.0, 25.0, 30.0, 1)], wert(11.0, 100.0, 1), wert(11.0, 300.0, 1), wert(12.0, 300.0, 1), 0.15),
        m("Papier", &[(0.2, 11.0, 80.0, 1)], wert(10.0, 200.0, 1), wert(10.0, 300.0, 1), wert(10.0, 300.0, 1), 0.12),
        m("Leder", &[(2.0, 45.0, 15.0, 1)], wert(12.0, 80.0, 1), wert(14.0, 250.0, 1), wert(16.0, 250.0, 1), 0.15),
        m("Filz", &[(3.0, 30.0, 25.0, 1)], wert(11.0, 120.0, 1), wert(11.0, 300.0, 1), wert(12.0, 300.0, 1), 0.2),
    ]
}
