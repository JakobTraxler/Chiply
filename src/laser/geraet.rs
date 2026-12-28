//! Geräteprofil: Bauraum, Geschwindigkeiten, Laserleistung, Tisch, Zubehör.
//!
//! Alle Wege im Laser-Bereich sind Feld-Koordinaten: Null vorne links, X nach rechts, Y nach hinten, in mm.
//! Nach der Referenzfahrt setzt Chiply die Werkstück-Koordinaten des Boards so, dass sie genau dazu passen.

use serde::{Deserialize, Serialize};

/// Ecke, in die die Referenzfahrt führt (von vorne gesehen)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Ecke {
    HintenLinks,
    HintenRechts,
    VorneLinks,
    VorneRechts,
}

impl Ecke {
    pub const ALLE: [Ecke; 4] = [Ecke::HintenLinks, Ecke::HintenRechts, Ecke::VorneLinks, Ecke::VorneRechts];
    pub fn name(self) -> &'static str {
        match self {
            Ecke::HintenLinks => "hinten links",
            Ecke::HintenRechts => "hinten rechts",
            Ecke::VorneLinks => "vorne links",
            Ecke::VorneRechts => "vorne rechts",
        }
    }
    pub fn rechts(self) -> bool {
        matches!(self, Ecke::HintenRechts | Ecke::VorneRechts)
    }
    pub fn hinten(self) -> bool {
        matches!(self, Ecke::HintenLinks | Ecke::HintenRechts)
    }
}

/// Eigener Knopf im Gerätefenster
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Taste {
    pub name: String,
    pub befehle: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Geraet {
    pub name: String,
    pub port: String,
    pub baud: u32,
    /// Empfangspuffer des Boards in Byte
    pub puffer: usize,
    /// Bauraum in mm
    pub feld: [f64; 2],
    /// Endschalter: Referenzfahrt möglich
    pub endschalter: bool,
    pub ecke: Ecke,
    /// so weit fährt das Board nach dem Endschalter zurück ($27)
    pub rueckzug: f64,
    pub parken: bool,
    pub park: [f64; 2],
    /// größte Geschwindigkeit in mm/s (X, Y, Tisch)
    pub v_max: [f64; 3],
    /// Beschleunigung in mm/s²
    pub a_max: [f64; 3],
    /// S-Wert für 100 % ($30)
    pub s_max: f64,
    /// höchste erlaubte Leistung in %, schont die Röhre
    pub grenze: f64,
    /// darunter zündet die Röhre nicht (Graustufen beginnen hier)
    pub zuend: f64,
    /// Tisch mit Motor an der Z-Achse
    pub tisch: bool,
    pub hub: f64,
    /// Tischhöhe Z, bei der die Tischfläche selbst im Brennpunkt liegt
    pub fokus: f64,
    pub fokus_da: bool,
    /// beim Schneiden auf die Mitte des Materials scharf stellen
    pub fokus_mitte: bool,
    /// Z wird größer, wenn der Tisch nach unten fährt
    pub z_unten: bool,
    /// Stufen der Verfahrpfeile in mm/s
    pub stufen: [f64; 4],
    pub stufen_z: [f64; 3],
    /// Weg beim kurzen Antippen in mm
    pub schritt: f64,
    /// Druckluft am Ausgang für Kühlmittel (M8/M9)
    pub luft: bool,
    /// Kühlwasser- oder Deckelschalter am Tür-Eingang des Boards
    pub wache: bool,
    /// Zeilen in beide Richtungen gravieren
    pub beide: bool,
    /// Versatz der Rückwärtszeilen in mm
    pub versatz: f64,
    pub tasten: Vec<Taste>,
    pub kamera: super::kamera::KameraEin,
}

impl Default for Geraet {
    fn default() -> Self {
        Geraet {
            name: "K40".into(),
            port: String::new(),
            baud: 115200,
            puffer: 120,
            feld: [300.0, 200.0],
            endschalter: true,
            ecke: Ecke::HintenLinks,
            rueckzug: 1.0,
            parken: true,
            park: [0.0, 200.0],
            v_max: [300.0, 300.0, 5.0],
            a_max: [1500.0, 1000.0, 20.0],
            s_max: 1000.0,
            grenze: 80.0,
            zuend: 10.0,
            tisch: false,
            hub: 40.0,
            fokus: 0.0,
            fokus_da: false,
            fokus_mitte: false,
            z_unten: false,
            stufen: [1.0, 10.0, 50.0, 150.0],
            stufen_z: [0.2, 1.0, 4.0],
            schritt: 0.1,
            luft: false,
            wache: false,
            beide: true,
            versatz: 0.0,
            tasten: vec![Taste { name: "Werte lesen".into(), befehle: "$$".into() }, Taste { name: "Entsperren".into(), befehle: "$X".into() }],
            kamera: Default::default(),
        }
    }
}

impl Geraet {
    /// Feld-Koordinaten des Kopfs direkt nach der Referenzfahrt
    pub fn ref_punkt(&self) -> [f64; 2] {
        let r = self.rueckzug.max(0.0);
        [if self.ecke.rechts() { self.feld[0] - r } else { r }, if self.ecke.hinten() { self.feld[1] - r } else { r }]
    }

    /// S-Wert zu einer Leistung in %, nie über der Leistungsgrenze
    pub fn s(&self, prozent: f64) -> f64 {
        (prozent.clamp(0.0, self.grenze.clamp(0.0, 100.0)) / 100.0 * self.s_max.max(1.0)).round()
    }

    /// Tischhöhe Z, damit die Oberfläche (oder die Mitte) des Materials im Brennpunkt liegt
    pub fn tisch_fuer(&self, staerke: f64, schneiden: bool) -> Option<f64> {
        if !self.tisch || !self.fokus_da {
            return None;
        }
        let d = if schneiden && self.fokus_mitte { staerke / 2.0 } else { staerke };
        // dickeres Material: Tisch weiter hinunter
        Some(self.fokus + if self.z_unten { d } else { -d })
    }

    /// Liegt der Punkt im Bauraum?
    pub fn drin(&self, x: f64, y: f64) -> bool {
        x >= -1e-6 && y >= -1e-6 && x <= self.feld[0] + 1e-6 && y <= self.feld[1] + 1e-6
    }

    /// Zahlen, mit denen sich nicht rechnen lässt, wieder brauchbar machen
    pub fn ordnen(&mut self) {
        let gut = |v: &mut f64, lo: f64, hi: f64, st: f64| *v = if v.is_finite() { v.clamp(lo, hi) } else { st };
        let d = Geraet::default();
        for i in 0..2 {
            gut(&mut self.feld[i], 10.0, 5000.0, d.feld[i]);
            let f = self.feld[i];
            gut(&mut self.park[i], 0.0, f, 0.0);
        }
        for i in 0..3 {
            gut(&mut self.v_max[i], 0.05, 5000.0, d.v_max[i]);
            gut(&mut self.a_max[i], 1.0, 100_000.0, d.a_max[i]);
            gut(&mut self.stufen_z[i], 0.01, 100.0, d.stufen_z[i]);
        }
        for i in 0..4 {
            gut(&mut self.stufen[i], 0.05, 2000.0, d.stufen[i]);
        }
        gut(&mut self.s_max, 1.0, 100_000.0, d.s_max);
        gut(&mut self.grenze, 1.0, 100.0, d.grenze);
        let g = self.grenze;
        gut(&mut self.zuend, 0.0, g, 0.0);
        gut(&mut self.rueckzug, 0.0, 50.0, d.rueckzug);
        gut(&mut self.schritt, 0.001, 50.0, d.schritt);
        gut(&mut self.versatz, -5.0, 5.0, 0.0);
        gut(&mut self.fokus, -1000.0, 1000.0, 0.0);
        gut(&mut self.hub, 0.0, 1000.0, d.hub);
        self.puffer = self.puffer.clamp(64, 16384);
    }
}
