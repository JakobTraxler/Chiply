//! Drehbearbeitungen: Werkzeuge, Bearbeitungen, Aufspannungen, Werkzeugwege.
//! Koordinaten der Werkzeugwege: Maschinenkoordinaten der Aufspannung, z (Z-Achse),
//! r = Radius der Werkzeug-Schneidenspitze (im G-Code als Durchmesser ausgegeben).

use crate::geom::*;
use crate::profile::Profile;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LToolKind {
    #[default]
    Aussen,
    Innen,
    Stech,
    GewindeAussen,
    GewindeInnen,
    Bohrer,
}

impl LToolKind {
    pub fn label(&self) -> &'static str {
        match self {
            LToolKind::Aussen => "Außendrehmeißel / Planplatte",
            LToolKind::Innen => "Innendrehmeißel / Bohrstange",
            LToolKind::Stech => "Stech- / Abstechmeißel",
            LToolKind::GewindeAussen => "Gewindedrehmeißel außen",
            LToolKind::GewindeInnen => "Gewindedrehmeißel innen",
            LToolKind::Bohrer => "Bohrer / Zentrierbohrer",
        }
    }
    pub fn short(&self) -> &'static str {
        match self {
            LToolKind::Aussen => "Außen",
            LToolKind::Innen => "Innen",
            LToolKind::Stech => "Stechen",
            LToolKind::GewindeAussen => "Gewinde außen",
            LToolKind::GewindeInnen => "Gewinde innen",
            LToolKind::Bohrer => "Bohrer",
        }
    }
    pub const ALL: [LToolKind; 6] =
        [LToolKind::Aussen, LToolKind::Innen, LToolKind::Stech, LToolKind::GewindeAussen, LToolKind::GewindeInnen, LToolKind::Bohrer];
}

/// Ausführung des Halters: rechts (schneidet Richtung Futter), links (Richtung Stirnseite), neutral (beide)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Hand {
    #[default]
    R,
    L,
    N,
}

impl Hand {
    pub fn label(&self) -> &'static str {
        match self {
            Hand::R => "R – rechts (dreht Richtung Futter)",
            Hand::L => "L – links (dreht Richtung Stirnseite)",
            Hand::N => "N – neutral (beide Richtungen)",
        }
    }
    pub const ALL: [Hand; 3] = [Hand::R, Hand::L, Hand::N];
}

/// Plattenform nach ISO (Eckenwinkel)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Insert {
    #[default]
    C80,
    D55,
    V35,
    T60,
    W80,
    S90,
    R,
}

impl Insert {
    pub fn angle(&self) -> f64 {
        match self {
            Insert::C80 | Insert::W80 => 80.0,
            Insert::D55 => 55.0,
            Insert::V35 => 35.0,
            Insert::T60 => 60.0,
            Insert::S90 => 90.0,
            Insert::R => 0.0,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Insert::C80 => "C – Rhombus 80° (CNMG/CCMT)",
            Insert::D55 => "D – Rhombus 55° (DNMG/DCMT)",
            Insert::V35 => "V – Rhombus 35° (VNMG/VCMT/VBMT)",
            Insert::T60 => "T – Dreieck 60° (TNMG/TCMT)",
            Insert::W80 => "W – Trigon 80° (WNMG)",
            Insert::S90 => "S – Quadrat 90° (SNMG)",
            Insert::R => "R – Rund (RCMT)",
        }
    }
    pub const ALL: [Insert; 7] = [Insert::C80, Insert::D55, Insert::V35, Insert::T60, Insert::W80, Insert::S90, Insert::R];
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LTool {
    pub id: u32,
    pub name: String,
    pub kind: LToolKind,
    // --- Drehmeißel (außen/innen)
    pub insert: Insert,
    /// Ausführung rechts/links/neutral
    pub hand: Hand,
    /// Eckenradius rε
    pub nose_r: f64,
    /// Einstellwinkel κr (zur Vorschubrichtung −Z)
    pub kappa: f64,
    /// Schneidenlänge
    pub edge_len: f64,
    // --- Stechmeißel
    pub width: f64,
    /// max. Stechtiefe / Ausspannlänge
    pub max_depth: f64,
    // --- Bohrer
    pub diameter: f64,
    pub tip_angle: f64,
    pub flutes: u32,
    /// Vorschub je Schneide (Bohrer)
    pub fz: f64,
    // --- Gewinde
    pub flank_angle: f64,
    pub pitch_min: f64,
    pub pitch_max: f64,
    // --- Innen
    pub min_bore: f64,
    pub reach: f64,
    // --- Schnittdaten
    pub vc: f64,
    pub rpm: f64,
    pub feed_rev: f64,
    pub doc: f64,
    /// Selbst gezeichnete Schneide: Polygon relativ zur Schneidenspitze (z, r)
    pub custom: Vec<P>,
    pub note: String,
    /// Schnittwerte je Werkstoff (die Grundwerte oben gelten für Baustahl)
    pub cut: Vec<CutData>,
    /// Halter-/Schaftbreite (nur Darstellung)
    pub shank: f64,
    /// Bohrstange: Gesamtbreite von der Schneidenspitze bis zur Rückseite des Schafts
    pub total_w: f64,
    /// ISO-Bezeichnung der Wendeplatte (z. B. CNMG 120408)
    pub insert_code: String,
    /// ISO-Bezeichnung des Halters (z. B. PCLNR 2020K12, S20S-SCLCR09)
    pub holder_code: String,
    /// Plattendicke (mm, 0 = 4,76)
    pub thick: f64,
    /// Freiwinkel der Platte (° – N = 0, B = 5, C = 7, P = 11)
    pub clearance: f64,
    /// Platte mit Befestigungsbohrung
    pub ins_hole: bool,
    /// Schafthöhe h (Darstellung)
    pub shank_h: f64,
    /// Gesamtlänge des Halters bzw. der Bohrstange (0 = automatisch)
    pub holder_len: f64,
    /// Durchmesser der Bohrstange (0 = automatisch aus der Gesamtbreite)
    pub bar_d: f64,
    /// Höchstdrehzahl mit diesem Werkzeug (0 = Höchstdrehzahl der Maschine)
    pub max_rpm: f64,
    /// eigene Werte fürs Schlichten: vc, Vorschub, Zustellung (0 = wie Schruppen)
    pub fin: [f64; 3],
    /// eigene Werte fürs Plandrehen: vc, Vorschub, Zustellung (0 = wie Schruppen)
    pub face: [f64; 3],
}

/// Einstellwinkel-Kennbuchstabe nach ISO 5608
fn iso_kappa(c: char) -> Option<f64> {
    Some(match c {
        'A' | 'C' | 'F' | 'G' => 90.0,
        'B' | 'K' | 'R' => 75.0,
        'D' | 'S' => 45.0,
        'E' | 'T' | 'W' => 60.0,
        'H' | 'Q' => 107.5,
        'J' | 'U' => 93.0,
        'L' => 95.0,
        'M' => 50.0,
        'N' => 63.0,
        'P' => 117.5,
        'V' => 72.5,
        'Y' => 85.0,
        _ => return None,
    })
}

fn iso_shape(c: char) -> Option<Insert> {
    Some(match c {
        'C' => Insert::C80,
        'D' => Insert::D55,
        'V' => Insert::V35,
        'T' => Insert::T60,
        'W' => Insert::W80,
        'S' => Insert::S90,
        'R' => Insert::R,
        _ => return None,
    })
}

fn iso_len_letter(c: char) -> Option<f64> {
    let t = [('A', 32.0), ('B', 40.0), ('C', 50.0), ('D', 60.0), ('E', 70.0), ('F', 80.0), ('G', 90.0), ('H', 100.0), ('J', 110.0), ('K', 125.0), ('L', 140.0), ('M', 150.0), ('N', 160.0), ('P', 170.0), ('Q', 180.0), ('R', 200.0), ('S', 250.0), ('T', 300.0), ('U', 350.0), ('V', 400.0), ('W', 450.0), ('Y', 500.0)];
    t.iter().find(|x| x.0 == c).map(|x| x.1)
}

fn iso_clearance(c: char) -> Option<f64> {
    Some(match c {
        'A' => 3.0,
        'B' => 5.0,
        'C' => 7.0,
        'D' => 15.0,
        'E' => 20.0,
        'F' => 25.0,
        'G' => 30.0,
        'N' => 0.0,
        'P' => 11.0,
        _ => return None,
    })
}

fn iso_hand(c: char) -> Option<Hand> {
    match c {
        'R' => Some(Hand::R),
        'L' => Some(Hand::L),
        'N' => Some(Hand::N),
        _ => None,
    }
}

/// Schnittwerte eines Werkzeugs für einen Werkstoff
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct CutData {
    pub material: String,
    /// Schnittgeschwindigkeit m/min
    pub vc: f64,
    /// Vorschub mm/U
    pub f: f64,
    /// Schnitttiefe mm
    pub ap: f64,
}

/// Werkstoff, für den die Grundwerte eines Werkzeugs gelten
pub const BASE_MATERIAL: &str = "Baustahl";

impl LTool {
    /// Schnittwerte für einen Werkstoff (Grundwerte = Baustahl)
    pub fn cut_for(&self, mat: &str) -> Option<CutData> {
        if mat.is_empty() || mat == BASE_MATERIAL {
            return Some(CutData { material: BASE_MATERIAL.into(), vc: self.vc, f: self.f_rev(), ap: self.doc });
        }
        self.cut.iter().find(|c| c.material == mat && c.vc > 0.0 && c.f > 0.0).cloned()
    }
    /// Schnittwerte für einen Werkstoff und eine Bearbeitungsart: Schlichten und Plandrehen können eigene Werte haben.
    /// Bei anderen Werkstoffen wird im gleichen Verhältnis umgerechnet wie die Grundwerte.
    pub fn cut_for_op(&self, mat: &str, kind: LOpKind) -> Option<CutData> {
        let mut c = self.cut_for(mat)?;
        let own = match kind {
            LOpKind::SchlichtenAussen | LOpKind::SchlichtenInnen => self.fin,
            LOpKind::Plandrehen => self.face,
            _ => [0.0; 3],
        };
        let ratio = |now: f64, base: f64| if base > 1e-9 && now > 0.0 { now / base } else { 1.0 };
        if own[0] > 0.0 {
            c.vc = own[0] * ratio(c.vc, self.vc);
        }
        if own[1] > 0.0 {
            c.f = own[1] * ratio(c.f, self.f_rev());
        }
        if own[2] > 0.0 {
            c.ap = own[2] * ratio(c.ap, self.doc);
        }
        Some(c)
    }
    /// fehlende Werkstoffe aus den Faktoren vorschlagen
    pub fn fill_cut_from_factors(&mut self, mats: &[Material]) {
        for m in mats {
            if m.name == BASE_MATERIAL || self.cut.iter().any(|c| c.material == m.name) {
                continue;
            }
            let ap = if m.vc > 1.5 { self.doc * 1.2 } else if m.vc < 0.7 { self.doc * 0.7 } else { self.doc };
            self.cut.push(CutData { material: m.name.clone(), vc: (self.vc * m.vc).round(), f: ((self.f_rev() * m.f) * 1000.0).round() / 1000.0, ap: (ap * 100.0).round() / 100.0 });
        }
    }
    /// Bohrstange: Gesamtbreite (Vorgabe aus „kleinste Bohrung“)
    pub fn total_width(&self) -> f64 {
        if self.total_w > 0.0 {
            self.total_w
        } else if self.min_bore > 0.0 {
            self.min_bore - 1.0
        } else {
            0.0
        }
    }
    /// Achsen der Platte vom Eck aus: (Richtung Hauptschneide, Richtung Nebenschneide, Eckenwinkel in °), außen rechts
    fn insert_axes(&self) -> (f64, f64, f64) {
        let e = self.insert.angle();
        if self.hand == Hand::N {
            let h = e.to_radians() / 2.0;
            (-h, h, e)
        } else {
            let a = (self.kappa - 90.0).to_radians();
            (a, a + e.to_radians(), e)
        }
    }
    /// Inkreis-Ø der Wendeplatte (IC)
    pub fn insert_ic(&self) -> f64 {
        if self.insert == Insert::R {
            return 2.0 * self.nose_r.max(0.5);
        }
        let ic = self.edge_len.max(3.0) / self.edge_per_ic();
        // Die Zahl im ISO-Code ist abgerundet („12“ = 12,9 mm Kante): auf den genormten Inkreis dazu gehen
        [3.97, 4.76, 5.56, 6.35, 7.94, 9.525, 12.7, 15.875, 19.05, 25.4].into_iter().find(|n| *n >= ic * 0.995).filter(|n| *n <= ic * 1.12).unwrap_or(ic)
    }
    /// Kantenlänge bei Inkreis 1
    fn edge_per_ic(&self) -> f64 {
        match self.insert {
            Insert::C80 | Insert::D55 | Insert::V35 => 1.0 / self.insert.angle().to_radians().sin(),
            Insert::T60 => 3f64.sqrt(),
            Insert::S90 | Insert::R => 1.0,
            // Trigon: Kante = IC/2 · (cot 40° + cot 80°)
            Insert::W80 => 0.5 * (1.0 / 40f64.to_radians().tan() + 1.0 / 80f64.to_radians().tan()),
        }
    }
    /// wirkliche Kantenlänge der Platte (CNMG 12 = 12,9 mm)
    pub fn edge_true(&self) -> f64 {
        self.insert_ic() * self.edge_per_ic()
    }
    /// Scharfe Ecken der Wendeplatte (erste Ecke = Schneidenecke) und Mitte, außen rechts, vor dem Spiegeln
    fn insert_corners(&self) -> (Vec<(P, bool)>, P) {
        let (a1, a2, e) = self.insert_axes();
        let am = 0.5 * (a1 + a2);
        let dir = |a: f64| P::new(a.sin(), a.cos());
        let ic = self.insert_ic();
        let r1 = ic / 2.0 / (e.to_radians() / 2.0).sin();
        // Eckenradius: Die programmierte Spitze liegt auf den Tangenten, die scharfe Ecke steht etwas davor
        let rn = self.nose_r.max(0.0);
        let nose = if self.hand == Hand::N { P::new(0.0, rn) } else { P::new(rn, rn) };
        let v0 = nose.sub(dir(am).mul(rn / (e.to_radians() / 2.0).sin()));
        let c = v0.add(dir(am).mul(r1));
        let v: Vec<(P, bool)> = match self.insert {
            Insert::T60 => (0..3).map(|k| (c.sub(dir(am + k as f64 * std::f64::consts::TAU / 3.0).mul(r1)), true)).collect(),
            Insert::W80 => {
                let r2 = ic / 2.0 / 80f64.to_radians().sin();
                (0..6).map(|k| {
                    let a = am + k as f64 * std::f64::consts::TAU / 6.0;
                    if k % 2 == 0 { (c.sub(dir(a).mul(r1)), true) } else { (c.sub(dir(a).mul(r2)), false) }
                }).collect()
            }
            _ => {
                let l = self.edge_true();
                vec![(v0, true), (v0.add(dir(a1).mul(l)), true), (v0.add(dir(a1).mul(l)).add(dir(a2).mul(l)), true), (v0.add(dir(a2).mul(l)), true)]
            }
        };
        (v, c)
    }
    /// Spiegeln für Ausführung links und Innenwerkzeuge
    fn mirror(&self, v: Vec<P>) -> Vec<P> {
        let sx = if self.hand == Hand::L && matches!(self.kind, LToolKind::Aussen | LToolKind::Innen) { -1.0 } else { 1.0 };
        let sy = if matches!(self.kind, LToolKind::Innen | LToolKind::GewindeInnen) { -1.0 } else { 1.0 };
        v.into_iter().map(|p| P::new(sx * p.x, sy * p.y)).collect()
    }
    /// Scharfe Ecken der Wendeplatte für Maße: erste = Schneidenecke, zweite = Ende Hauptschneide, letzte = Ende Nebenschneide
    pub fn corners(&self) -> Vec<P> {
        self.mirror(self.insert_corners().0.into_iter().map(|q| q.0).collect())
    }
    /// Maßstäbliche Form der Schneide für die Anzeige (Plattenform mit Eckenradien). Gerechnet wird mit `outline`.
    pub fn shape(&self) -> Vec<P> {
        if !self.custom.is_empty() {
            return self.custom.clone();
        }
        match self.kind {
            LToolKind::Aussen | LToolKind::Innen => {
                if self.insert == Insert::R {
                    let rr = self.nose_r.max(0.5);
                    let x = match self.hand {
                        Hand::N => 0.0,
                        _ => rr,
                    };
                    return self.mirror((0..48).map(|i| P::polar(P::new(x, rr), rr, std::f64::consts::TAU * i as f64 / 48.0)).collect());
                }
                let (v, _) = self.insert_corners();
                let n = v.len();
                let mut out = Vec::new();
                for i in 0..n {
                    let (p, round) = v[i];
                    let (a, b) = (v[(i + n - 1) % n].0, v[(i + 1) % n].0);
                    let (da, db) = (a.sub(p).norm(), b.sub(p).norm());
                    let half = 0.5 * (da.x * db.x + da.y * db.y).clamp(-1.0, 1.0).acos();
                    let t = self.nose_r / half.tan();
                    if !round || self.nose_r < 0.02 || t > 0.45 * a.dist(p).min(b.dist(p)) {
                        out.push(p);
                        continue;
                    }
                    let m = P::new(da.x + db.x, da.y + db.y).norm();
                    let c = p.add(m.mul(self.nose_r / half.sin()));
                    let (p1, p2) = (p.add(da.mul(t)), p.add(db.mul(t)));
                    let (w1, mut w2) = ((p1.y - c.y).atan2(p1.x - c.x), (p2.y - c.y).atan2(p2.x - c.x));
                    while w2 - w1 > std::f64::consts::PI {
                        w2 -= std::f64::consts::TAU;
                    }
                    while w2 - w1 < -std::f64::consts::PI {
                        w2 += std::f64::consts::TAU;
                    }
                    for k in 0..=8 {
                        out.push(P::polar(c, self.nose_r, w1 + (w2 - w1) * k as f64 / 8.0));
                    }
                }
                self.mirror(out)
            }
            LToolKind::Stech => {
                // Stecheinsatz: vorne volle Breite, nach hinten etwas schmaler (Freischliff)
                let (w, d) = (self.width.max(0.2), 9.0f64.min(self.max_depth.max(3.0)));
                let k = 0.07 * w;
                vec![P::new(0.0, 0.0), P::new(w, 0.0), P::new(w - k, d), P::new(k, d)]
            }
            LToolKind::GewindeAussen | LToolKind::GewindeInnen => {
                // Dreiecksplatte (liegend): geschliffene Spitze mit Flankenwinkel, dahinter der 60°-Plattenkörper
                let l = if self.edge_len >= 8.0 { self.edge_len } else { 11.0 };
                let h = (self.pitch_max * 0.9).clamp(1.2, 0.3 * l);
                let t = (self.flank_angle.max(10.0) / 2.0).to_radians().tan() * h;
                let hh = l * 3f64.sqrt() / 2.0;
                let half = (t + (hh - h) * 30f64.to_radians().tan()).min(l * 0.62);
                let c = 0.06 * l;
                self.mirror(vec![P::new(0.0, 0.0), P::new(t, h), P::new(half - c * 0.5, hh - c), P::new(half - c, hh), P::new(-half + c, hh), P::new(-half + c * 0.5, hh - c), P::new(-t, h)])
            }
            LToolKind::Bohrer => self.outline(),
        }
    }
    /// Halter in Werkzeugkoordinaten (Spitze = 0, r weg vom Werkstück; innen: r zur Achse negativ)
    pub fn holder(&self) -> Vec<Vec<P>> {
        let shp = self.shape();
        if shp.len() < 3 {
            return vec![];
        }
        let inner = matches!(self.kind, LToolKind::Innen | LToolKind::GewindeInnen);
        // in „außen rechts“ zurückspiegeln, dort bauen, am Ende wieder spiegeln
        let out = self.mirror(shp);
        let n = out.len() as f64;
        let c = P::new(out.iter().map(|q| q.x).sum::<f64>() / n, out.iter().map(|q| q.y).sum::<f64>() / n);
        let x0 = out.iter().map(|q| q.x).fold(f64::INFINITY, f64::min);
        let x1 = out.iter().map(|q| q.x).fold(f64::NEG_INFINITY, f64::max);
        let y1 = out.iter().map(|q| q.y).fold(0.0, f64::max);
        let sw = if self.shank > 0.0 { self.shank } else { match self.kind { LToolKind::Stech => 12.0, LToolKind::GewindeAussen => 16.0, _ => 20.0 } };
        // Plattensitz: etwas kleiner als die Platte, die Schneiden stehen vor
        let seat: Vec<P> = out.iter().map(|q| P::new(c.x + (q.x - c.x) * 0.86, c.y + (q.y - c.y) * 0.86)).collect();
        let v: Vec<Vec<P>> = match self.kind {
            LToolKind::Bohrer => vec![],
            _ if inner => {
                // Bohrstange parallel zur Achse, Richtung Stirn (+Z)
                let w = self.total_width().max(y1 + 1.0);
                let bar_d = if self.bar_d > 0.0 { self.bar_d.min(w) } else { (w - y1 * 0.35).max(4.0).min(w) };
                let (yb0, yb1) = (w, w - bar_d);
                let z0 = x0.max(0.0) + 0.6;
                let len = if self.holder_len > 0.0 { self.holder_len } else { self.reach.max(20.0) + 25.0 };
                // Kopf: vorne schräg freigestellt, geht in den runden Schaft über
                let mut pts = seat.clone();
                pts.extend([P::new(z0 + 0.5, yb0 - 0.15 * bar_d), P::new(z0 + 0.15 * bar_d, yb0), P::new(x1 + 0.35 * bar_d, yb0), P::new(x1 + 0.35 * bar_d, yb1)]);
                vec![hull(&pts), vec![P::new(x1, yb0), P::new(z0 + len, yb0), P::new(z0 + len, yb1), P::new(x1, yb1)]]
            }
            LToolKind::Stech => {
                // Stechklinge (schmaler als die Schneide) und Schaft
                let d = self.max_depth.max(3.0);
                let w = self.width.max(0.2);
                let k = 0.1 * w;
                vec![
                    vec![P::new(k, 5.0f64.min(d * 0.6)), P::new(w - k, 5.0f64.min(d * 0.6)), P::new(w - k, d + 1.0), P::new(k, d + 1.0)],
                    vec![P::new(k, d), P::new(k + sw, d), P::new(k + sw, d + 2.2 * sw), P::new(k, d + 2.2 * sw)],
                ]
            }
            _ => {
                // Außenhalter: Der Schaft steht hinter der Spitze zurück (Maß f − b nach ISO 5610: 20er Schaft 5 mm)
                let back = 0.25 * sw;
                let (zs0, zs1) = if self.hand == Hand::N && self.kind == LToolKind::Aussen {
                    (-sw / 2.0, sw / 2.0)
                } else if self.kind == LToolKind::GewindeAussen {
                    (x0 + 0.5, x0 + 0.5 + sw)
                } else {
                    (back, back + sw)
                };
                let ys0 = y1 + 0.15 * sw;
                let ys1 = if self.holder_len > ys0 + sw { self.holder_len } else { ys0 + 1.6 * sw };
                // hinter der Platte 1,5 mm Fleisch
                let mut pts = seat.clone();
                for q in &out {
                    let d = q.sub(c);
                    if q.y > c.y + 0.25 * (y1 - c.y) {
                        pts.push(q.add(d.norm().mul(1.2)));
                    }
                }
                // nicht über die Hauptschneide hinausragen
                let lim = |q: &P| P::new(q.x.max(x0 + 0.3), q.y);
                let mut pts: Vec<P> = pts.iter().map(lim).collect();
                pts.extend([P::new(zs0, ys0), P::new(zs1, ys0)]);
                vec![hull(&pts), vec![P::new(zs0, ys0 - 0.5), P::new(zs1, ys0 - 0.5), P::new(zs1, ys1), P::new(zs0, ys1)]]
            }
        };
        v.into_iter().map(|q| self.mirror(q)).collect()
    }
    /// Befestigungsbohrung der Wendeplatte (Mitte, Radius)
    pub fn insert_hole(&self) -> Option<(P, f64)> {
        if !self.custom.is_empty() || !self.ins_hole {
            return None;
        }
        match self.kind {
            LToolKind::Aussen | LToolKind::Innen => {
                if self.insert == Insert::R {
                    let rr = self.nose_r.max(0.5);
                    let x = if self.hand == Hand::N { 0.0 } else { rr };
                    return Some((self.mirror(vec![P::new(x, rr)])[0], rr * 0.4));
                }
                let (_, c) = self.insert_corners();
                Some((self.mirror(vec![c])[0], self.insert_ic() * 0.2))
            }
            LToolKind::GewindeAussen | LToolKind::GewindeInnen => {
                let l = if self.edge_len >= 8.0 { self.edge_len } else { 11.0 };
                let hh = l * 3f64.sqrt() / 2.0;
                Some((self.mirror(vec![P::new(0.0, hh * 2.0 / 3.0)])[0], l * 0.12))
            }
            _ => None,
        }
    }
}

/// konvexe Hülle (monotone chain)
pub fn hull(pts: &[P]) -> Vec<P> {
    let mut p: Vec<P> = pts.to_vec();
    p.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap().then(a.y.partial_cmp(&b.y).unwrap()));
    p.dedup_by(|a, b| a.dist(*b) < 1e-9);
    if p.len() < 3 {
        return p;
    }
    let cross = |o: P, a: P, b: P| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut lower: Vec<P> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<P> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

impl Default for LTool {
    fn default() -> Self {
        LTool {
            id: 1,
            name: "Werkzeug".into(),
            kind: LToolKind::Aussen,
            insert: Insert::C80,
            hand: Hand::R,
            nose_r: 0.4,
            kappa: 95.0,
            edge_len: 12.0,
            width: 2.0,
            max_depth: 15.0,
            diameter: 6.0,
            tip_angle: 118.0,
            flutes: 2,
            fz: 0.0,
            flank_angle: 60.0,
            pitch_min: 0.5,
            pitch_max: 3.0,
            min_bore: 10.0,
            cut: Vec::new(),
            shank: 0.0,
            total_w: 0.0,
            reach: 40.0,
            vc: 120.0,
            rpm: 1000.0,
            feed_rev: 0.1,
            doc: 1.0,
            custom: Vec::new(),
            note: String::new(),
            insert_code: String::new(),
            holder_code: String::new(),
            thick: 0.0,
            clearance: 0.0,
            ins_hole: true,
            shank_h: 0.0,
            holder_len: 0.0,
            bar_d: 0.0,
            max_rpm: 0.0,
            fin: [0.0; 3],
            face: [0.0; 3],
        }
    }
}

impl LTool {
    /// Plattendicke (Vorgabe 4,76 mm)
    pub fn thickness(&self) -> f64 {
        if self.thick > 0.0 {
            self.thick
        } else {
            match self.kind {
                LToolKind::Stech => self.width.max(1.0),
                LToolKind::GewindeAussen | LToolKind::GewindeInnen => 3.5,
                _ => 4.76,
            }
        }
    }
    /// Wendeplatte aus der ISO-Bezeichnung übernehmen (z. B. „CNMG 120408“, „VCMT160404-PF“, „RCMT 10T3M0“, „16ER 1.5 ISO“, „16ER AG60“).
    /// Gibt eine kurze Beschreibung zurück, was übernommen wurde.
    pub fn apply_insert_code(&mut self, code: &str) -> Result<String, String> {
        let c: Vec<char> = code.to_uppercase().chars().filter(|c| !c.is_whitespace()).collect();
        if c.len() < 4 {
            return Err("Bezeichnung zu kurz – z. B. CNMG 120408".into());
        }
        // Gewindeplatte: 16ER 1.5ISO / 16IR AG60 / 22ER N55
        if c[0].is_ascii_digit() {
            let digits: String = c.iter().take_while(|x| x.is_ascii_digit()).collect();
            let rest: String = c[digits.len()..].iter().collect();
            let mut it = rest.chars();
            let ei = it.next().ok_or("E/I fehlt")?;
            let hand = it.next().unwrap_or('R');
            let tail: String = it.collect();
            self.kind = match ei {
                'E' => LToolKind::GewindeAussen,
                'I' => LToolKind::GewindeInnen,
                _ => return Err("Gewindeplatte: nach der Größe muss E (außen) oder I (innen) stehen, z. B. 16ER".into()),
            };
            self.hand = iso_hand(hand).unwrap_or(Hand::R);
            self.edge_len = digits.parse::<f64>().unwrap_or(16.0);
            let num: String = tail.chars().take_while(|x| x.is_ascii_digit() || *x == '.' || *x == ',').collect::<String>().replace(',', ".");
            let after: String = tail[num.len()..].to_string();
            let angle = if after.contains("55") || after.starts_with('W') || after.contains("BSW") { 55.0 } else { 60.0 };
            self.flank_angle = angle;
            if let Ok(pv) = num.parse::<f64>() {
                // Vollprofil: genau eine Steigung
                self.pitch_min = pv;
                self.pitch_max = pv;
            } else {
                let (a, b) = if after.starts_with("AG") {
                    (0.5, 3.0)
                } else if after.starts_with('A') {
                    (0.5, 1.5)
                } else if after.starts_with('G') {
                    (1.75, 3.0)
                } else if after.starts_with('N') {
                    (3.5, 5.0)
                } else if after.starts_with('U') {
                    (0.5, 6.0)
                } else {
                    (self.pitch_min, self.pitch_max)
                };
                self.pitch_min = a;
                self.pitch_max = b;
            }
            self.insert_code = code.trim().to_string();
            self.nose_r = 0.0;
            return Ok(format!(
                "Gewindeplatte {} {}, Flanke {}°, Steigung {}",
                if self.kind == LToolKind::GewindeAussen { "außen" } else { "innen" },
                self.hand.label().split(' ').next().unwrap_or(""),
                fmt_n(self.flank_angle),
                if (self.pitch_min - self.pitch_max).abs() < 1e-9 { format!("{} mm (Vollprofil)", fmt_n(self.pitch_min)) } else { format!("{} – {} mm (Teilprofil)", fmt_n(self.pitch_min), fmt_n(self.pitch_max)) }
            ));
        }
        // Stechplatte MGMN 300-M / MRMN 300 (Breite in 1/100 mm)
        if c.len() >= 7 && (c[..4] == ['M', 'G', 'M', 'N'] || c[..4] == ['M', 'R', 'M', 'N']) {
            let num: String = c[4..].iter().take_while(|x| x.is_ascii_digit()).collect();
            let w = num.parse::<f64>().map_err(|_| "Stechbreite fehlt – z. B. MGMN 300".to_string())? / 100.0;
            self.kind = LToolKind::Stech;
            self.width = w;
            self.nose_r = if c[1] == 'R' { w / 2.0 } else { 0.2 };
            self.insert_code = code.trim().to_string();
            return Ok(format!("Stechplatte {} mm breit{}", fmt_n(w), if c[1] == 'R' { ", Vollradius" } else { "" }));
        }
        let shape = iso_shape(c[0]).ok_or(format!("Plattenform „{}“ wird nicht unterstützt (C, D, V, T, W, S, R)", c[0]))?;
        let clear = iso_clearance(c[1]).unwrap_or(0.0);
        let hole = !matches!(c[3], 'N' | 'R' | 'F' | 'X');
        let nums: Vec<char> = c[4..].iter().copied().take_while(|x| *x != '-').collect();
        if nums.len() < 6 {
            return Err("Nach den vier Buchstaben fehlen Größe, Dicke und Eckenradius – z. B. 120408".into());
        }
        let two = |i: usize| -> String { nums[i..i + 2].iter().collect() };
        let size: f64 = two(0).parse().map_err(|_| "Größe (2 Ziffern) nicht lesbar".to_string())?;
        let th = match two(2).as_str() {
            "01" => 1.59,
            "T1" => 1.98,
            "02" => 2.38,
            "T2" => 2.78,
            "03" => 3.18,
            "T3" => 3.97,
            "04" => 4.76,
            "05" => 5.56,
            "06" => 6.35,
            "07" => 7.94,
            "09" => 9.52,
            _ => 4.76,
        };
        let nose = two(4);
        self.insert = shape;
        self.clearance = clear;
        self.ins_hole = hole;
        self.thick = th;
        if !matches!(self.kind, LToolKind::Aussen | LToolKind::Innen) {
            self.kind = LToolKind::Aussen;
        }
        if shape == Insert::R {
            self.nose_r = size / 2.0;
            self.hand = Hand::N;
        } else {
            // Schneidenlänge (Kennzahl = Länge in mm, abgerundet)
            let exact: f64 = match (shape, size as i32) {
                (Insert::C80, 6) => 6.4,
                (Insert::C80, 9) => 9.7,
                (Insert::C80, 12) => 12.9,
                (Insert::C80, 16) => 16.1,
                (Insert::C80, 19) => 19.3,
                (Insert::D55, 7) => 7.75,
                (Insert::D55, 11) => 11.6,
                (Insert::D55, 15) => 15.5,
                (Insert::V35, 11) => 11.1,
                (Insert::V35, 16) => 16.6,
                (Insert::S90, 9) => 9.525,
                (Insert::S90, 12) => 12.7,
                (Insert::T60, 16) => 16.5,
                (Insert::W80, 6) => 6.5,
                (Insert::W80, 8) => 8.7,
                _ => size,
            };
            self.edge_len = exact;
            self.nose_r = match nose.as_str() {
                "M0" | "00" => 0.0,
                n => n.parse::<f64>().map(|v| v / 10.0).unwrap_or(self.nose_r),
            };
        }
        self.insert_code = code.trim().to_string();
        Ok(format!(
            "{} · Freiwinkel {}° · {} · Dicke {} mm · {}",
            shape.label().split(" (").next().unwrap_or(""),
            fmt_n(clear),
            if shape == Insert::R { format!("Ø{}", fmt_n(size)) } else { format!("Schneide {} mm", fmt_n(self.edge_len)) },
            fmt_n(th),
            if shape == Insert::R { "neutral".to_string() } else { format!("rε {}", fmt_n(self.nose_r)) }
        ))
    }
    /// Halter aus der ISO-Bezeichnung übernehmen: Außen „PCLNR 2020K12“, Bohrstange „S20S-SCLCR09“
    pub fn apply_holder_code(&mut self, code: &str) -> Result<String, String> {
        let up: String = code.to_uppercase().chars().filter(|c| !c.is_whitespace()).collect();
        let c: Vec<char> = up.chars().collect();
        if c.len() < 5 {
            return Err("Bezeichnung zu kurz – z. B. PCLNR 2020K12 oder S20S-SCLCR09".into());
        }
        let parse_core = |k: &[char]| -> Result<(Option<Insert>, f64, f64, Hand), String> {
            // Klemmung, Form, Einstellwinkel, Freiwinkel, Ausführung
            if k.len() < 5 {
                return Err("Kennbuchstaben unvollständig".into());
            }
            let shape = iso_shape(k[1]);
            let kap = iso_kappa(k[2]).ok_or(format!("Einstellwinkel-Buchstabe „{}“ unbekannt", k[2]))?;
            let clr = iso_clearance(k[3]).unwrap_or(0.0);
            let hand = iso_hand(k[4]).ok_or(format!("Ausführung „{}“ – erwartet R, L oder N", k[4]))?;
            Ok((shape, kap, clr, hand))
        };
        let size_after = |k: &[char]| -> Option<f64> {
            let d: String = k.iter().take_while(|x| x.is_ascii_digit()).collect();
            d.parse().ok()
        };
        if matches!(c[0], 'S' | 'A' | 'E' | 'C' | 'H' | 'F') && c[1].is_ascii_digit() {
            // Bohrstange: S20S-SCLCR09
            let d: String = c[1..].iter().take_while(|x| x.is_ascii_digit()).collect();
            let bar: f64 = d.parse().map_err(|_| "Bohrstangen-Ø nicht lesbar".to_string())?;
            let mut i = 1 + d.len();
            let len = c.get(i).and_then(|x| iso_len_letter(*x));
            i += 1;
            if c.get(i) == Some(&'-') {
                i += 1;
            }
            let (shape, kap, clr, hand) = parse_core(&c[i..])?;
            self.kind = LToolKind::Innen;
            self.bar_d = bar;
            if let Some(l) = len {
                self.holder_len = l;
                // übliche Ausspannlänge: Stahl 3×d, Hartmetall 5×d
                self.reach = (bar * if c[0] == 'E' || c[0] == 'C' { 5.0 } else { 3.0 }).min(l);
            }
            self.kappa = kap;
            self.hand = hand;
            self.clearance = clr;
            if let Some(sh) = shape {
                self.insert = sh;
            }
            if let Some(sz) = size_after(&c[(i + 5).min(c.len())..]) {
                self.edge_len = sz;
            }
            // Gesamtbreite: Stangenradius + Maß f (ca. 0,6·d + Platte)
            self.total_w = (bar * 1.2).round();
            self.min_bore = self.total_w + 0.5;
            self.holder_code = code.trim().to_string();
            return Ok(format!(
                "Bohrstange Ø{} · κr {}° · {} · Gesamtbreite ca. {} mm (kleinste Bohrung Ø{}){}",
                fmt_n(bar),
                fmt_n(kap),
                hand.label().split(" (").next().unwrap_or(""),
                fmt_n(self.total_w),
                fmt_n(self.min_bore),
                len.map(|l| format!(" · Länge {} mm", fmt_n(l))).unwrap_or_default()
            ));
        }
        // Außenhalter: PCLNR 2020K12
        let (shape, kap, clr, hand) = parse_core(&c)?;
        let mut i = 5;
        let hh: String = c[i..].iter().take_while(|x| x.is_ascii_digit()).collect();
        if hh.len() >= 4 {
            self.shank_h = hh[0..2].parse().unwrap_or(20.0);
            self.shank = hh[2..4].parse().unwrap_or(20.0);
        }
        i += hh.len();
        let len = c.get(i).and_then(|x| iso_len_letter(*x));
        if let Some(l) = len {
            self.holder_len = l;
            i += 1;
        }
        if let Some(sz) = size_after(&c[i.min(c.len())..]) {
            if self.insert_code.is_empty() {
                self.edge_len = sz;
            }
        }
        if !matches!(self.kind, LToolKind::Aussen) {
            self.kind = LToolKind::Aussen;
        }
        self.kappa = kap;
        self.hand = hand;
        self.clearance = clr;
        if let Some(sh) = shape {
            self.insert = sh;
        }
        self.holder_code = code.trim().to_string();
        Ok(format!(
            "Außenhalter · κr {}° · {} · Schaft {}×{} mm{}",
            fmt_n(kap),
            hand.label().split(" (").next().unwrap_or(""),
            fmt_n(self.shank_h),
            fmt_n(self.shank),
            len.map(|l| format!(" · Länge {} mm", fmt_n(l))).unwrap_or_default()
        ))
    }
    pub fn label(&self) -> String {
        format!("T{} {}", self.id, self.name)
    }
    /// Vorschub je Umdrehung (Bohrer: Schneiden × fz)
    pub fn f_rev(&self) -> f64 {
        if self.kind == LToolKind::Bohrer && self.fz > 0.0 {
            self.fz * self.flutes.max(1) as f64
        } else {
            self.feed_rev
        }
    }
    pub fn feed_mm_min(&self) -> f64 {
        (self.f_rev() * self.rpm).max(1.0)
    }
    /// Drehzahl aus vc bei Durchmesser d
    pub fn rpm_for(&self, d: f64) -> f64 {
        if d <= 0.0 {
            return self.rpm;
        }
        (self.vc * 1000.0 / (std::f64::consts::PI * d)).round()
    }
    /// Wie steil der Meißel beim Fahren Richtung Futter nach innen tauchen kann (Grad)
    pub fn plunge(&self) -> f64 {
        self.plunge_dir(true).max(0.0)
    }
    /// Abtauchwinkel in Fahrtrichtung: vorwärts = Richtung Futter (−Z), rückwärts = Richtung Stirnseite.
    /// Negativ = in diese Richtung kann das Werkzeug nicht drehen.
    pub fn plunge_dir(&self, forward: bool) -> f64 {
        if !self.custom.is_empty() {
            let mut best: f64 = 89.0;
            let mut any = false;
            for p in &self.custom {
                let r = if self.kind == LToolKind::Innen { -p.y } else { p.y };
                // Punkte hinter der Spitze (entgegen der Fahrtrichtung)
                let back = if forward { p.x } else { -p.x };
                if back > 1e-6 {
                    best = best.min(r.atan2(back).to_degrees());
                    any = true;
                }
            }
            let _ = any;
            return (best - 2.0).clamp(0.0, 89.0);
        }
        if !matches!(self.kind, LToolKind::Aussen | LToolKind::Innen) {
            return if forward { 0.0 } else { -1.0 };
        }
        let side = if self.insert == Insert::R {
            45.0
        } else {
            match self.hand {
                Hand::N => (90.0 - self.insert.angle() / 2.0 - 2.0).clamp(0.0, 89.0),
                _ => (180.0 - self.kappa - self.insert.angle() - 2.0).clamp(0.0, 89.0),
            }
        };
        match (self.hand, forward) {
            (Hand::R, true) | (Hand::L, false) | (Hand::N, _) => side,
            _ => -1.0,
        }
    }
    /// Kann in Richtung Futter (vorwärts) bzw. Stirnseite (rückwärts) drehen
    pub fn can(&self, forward: bool) -> bool {
        if !self.custom.is_empty() || self.insert == Insert::R {
            return match self.hand {
                Hand::R => forward,
                Hand::L => !forward,
                Hand::N => true,
            };
        }
        self.plunge_dir(forward) >= 0.0
    }
    /// Lage der Schneidenmitte relativ zur programmierten Spitze (außen; innen r gespiegelt)
    pub fn nose_offset(&self) -> P {
        let rn = self.nose_r.max(0.0);
        let y = if self.kind == LToolKind::Innen { -rn } else { rn };
        match self.hand {
            Hand::R => P::new(rn, y),
            Hand::L => P::new(-rn, y),
            Hand::N => P::new(0.0, y),
        }
    }
    /// Umriss der Schneide relativ zur (gedachten) Spitze, in (z, r) – für Vorschau und Simulation
    pub fn outline(&self) -> Vec<P> {
        let flip = |v: Vec<P>| -> Vec<P> {
            if self.kind == LToolKind::Innen || self.kind == LToolKind::GewindeInnen {
                v.into_iter().map(|p| P::new(p.x, -p.y)).collect()
            } else {
                v
            }
        };
        if !self.custom.is_empty() {
            return self.custom.clone();
        }
        match self.kind {
            LToolKind::Aussen | LToolKind::Innen => {
                let l = self.edge_len.max(3.0);
                if self.insert == Insert::R {
                    let rr = self.nose_r.max(0.5);
                    let off = self.nose_offset();
                    let c = P::new(off.x, rr);
                    return flip((0..24).map(|i| P::polar(c, rr, std::f64::consts::PI * 2.0 * i as f64 / 24.0)).collect());
                }
                let (phi1, phi2) = if self.hand == Hand::N {
                    let h = self.insert.angle().to_radians() / 2.0;
                    (-h, h)
                } else {
                    let a = (self.kappa - 90.0).to_radians();
                    (a, a + self.insert.angle().to_radians())
                };
                let d1 = P::new(phi1.sin(), phi1.cos());
                let d2 = P::new(phi2.sin(), phi2.cos());
                let tip = P::new(0.0, 0.0);
                let mut v = vec![tip, tip.add(d1.mul(l)), tip.add(d1.mul(l)).add(d2.mul(l)), tip.add(d2.mul(l))];
                if self.hand == Hand::L {
                    v = v.into_iter().map(|p| P::new(-p.x, p.y)).collect();
                }
                flip(v)
            }
            LToolKind::Stech => {
                let d = self.max_depth.max(3.0);
                vec![P::new(0.0, 0.0), P::new(self.width, 0.0), P::new(self.width, d), P::new(0.0, d)]
            }
            LToolKind::GewindeAussen | LToolKind::GewindeInnen => {
                let h = 3.0;
                let t = (self.flank_angle.max(10.0) / 2.0).to_radians().tan() * h;
                flip(vec![P::new(0.0, 0.0), P::new(t, h), P::new(t, h + 6.0), P::new(-t, h + 6.0), P::new(-t, h)])
            }
            LToolKind::Bohrer => {
                let r = self.diameter / 2.0;
                let tip = if self.tip_angle > 0.0 { r / (self.tip_angle.to_radians() / 2.0).tan() } else { 0.0 };
                let len = self.max_depth.max(20.0);
                vec![P::new(0.0, 0.0), P::new(tip, r), P::new(len, r), P::new(len, -r), P::new(tip, -r)]
            }
        }
    }
}

pub fn default_tools() -> Vec<LTool> {
    let mut v = default_tools_base();
    let mats = default_materials();
    for t in v.iter_mut() {
        t.fill_cut_from_factors(&mats);
    }
    v
}

fn default_tools_base() -> Vec<LTool> {
    let d = LTool::default();
    vec![
        LTool { id: 1, name: "Schruppen CNMG 120408".into(), kind: LToolKind::Aussen, insert: Insert::C80, nose_r: 0.8, kappa: 95.0, vc: 180.0, rpm: 1200.0, feed_rev: 0.2, doc: 1.0, ..d.clone() },
        LTool { id: 2, name: "Schlichten VCMT 160404".into(), kind: LToolKind::Aussen, insert: Insert::V35, nose_r: 0.4, kappa: 93.0, edge_len: 16.0, vc: 220.0, rpm: 1600.0, feed_rev: 0.08, doc: 0.3, ..d.clone() },
        LTool { id: 3, name: "Abstechmeißel 2 mm".into(), kind: LToolKind::Stech, width: 2.0, max_depth: 20.0, vc: 80.0, rpm: 600.0, feed_rev: 0.04, doc: 2.0, nose_r: 0.0, ..d.clone() },
        LTool { id: 4, name: "Gewinde außen 16ER AG60".into(), kind: LToolKind::GewindeAussen, flank_angle: 60.0, pitch_min: 0.5, pitch_max: 3.0, vc: 60.0, rpm: 300.0, nose_r: 0.0, ..d.clone() },
        LTool { id: 5, name: "HSS-Bohrer Ø10".into(), kind: LToolKind::Bohrer, diameter: 10.0, tip_angle: 118.0, flutes: 2, fz: 0.05, max_depth: 60.0, vc: 25.0, rpm: 700.0, feed_rev: 0.1, doc: 10.0, nose_r: 0.0, ..d.clone() },
        LTool { id: 6, name: "Bohrstange S10 R0.4".into(), kind: LToolKind::Innen, insert: Insert::C80, nose_r: 0.4, kappa: 95.0, edge_len: 6.0, min_bore: 12.0, reach: 40.0, vc: 120.0, rpm: 1000.0, feed_rev: 0.08, doc: 0.5, ..d.clone() },
        LTool { id: 7, name: "Gewinde innen 11IR".into(), kind: LToolKind::GewindeInnen, flank_angle: 60.0, min_bore: 12.0, vc: 50.0, rpm: 250.0, nose_r: 0.0, ..d.clone() },
        LTool { id: 8, name: "Zentrierbohrer A3,15".into(), kind: LToolKind::Bohrer, diameter: 3.15, tip_angle: 60.0, flutes: 2, fz: 0.0, max_depth: 8.0, vc: 25.0, rpm: 1500.0, feed_rev: 0.05, doc: 5.0, nose_r: 0.0, ..d },
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LOpKind {
    Plandrehen,
    SchruppenAussen,
    SchlichtenAussen,
    Einstechen,
    Bohren,
    SchruppenInnen,
    SchlichtenInnen,
    GewindeAussen,
    GewindeInnen,
    Abstechen,
    /// Gewindefreistich (eigene Operation: wird ins Profil eingefügt, geschruppt und geschlichtet)
    Freistich,
    /// Programm anhalten (Messen, Rändeln, Reitstock …)
    Pause,
}

impl LOpKind {
    pub fn label(&self) -> &'static str {
        match self {
            LOpKind::Plandrehen => "Plandrehen",
            LOpKind::SchruppenAussen => "Schruppen außen",
            LOpKind::SchlichtenAussen => "Schlichten außen",
            LOpKind::Einstechen => "Einstechen",
            LOpKind::Bohren => "Bohren (mittig)",
            LOpKind::SchruppenInnen => "Schruppen innen",
            LOpKind::SchlichtenInnen => "Schlichten innen",
            LOpKind::GewindeAussen => "Gewinde außen",
            LOpKind::GewindeInnen => "Gewinde innen",
            LOpKind::Abstechen => "Abstechen",
            LOpKind::Freistich => "Freistich",
            LOpKind::Pause => "Pause",
        }
    }
    pub fn help(&self) -> &'static str {
        match self {
            LOpKind::Plandrehen => "Dreht die Stirnfläche plan: Das Aufmaß des Rohteils wird in Zustellungen bis Z0 abgedreht, von außen bis zur Mitte. Danach ist Z0 = fertige Stirnfläche.",
            LOpKind::SchruppenAussen => "Entfernt den Großteil des Materials mit Längsschnitten von rechts nach links. Ein Aufmaß bleibt für das Schlichten stehen. Zum Schluss fährt ein Konturschnitt die Treppenstufen nach. Bereiche, in die der Meißel nicht abtauchen kann (Einstiche, Hinterschnitte), bleiben stehen – dafür „Einstechen“.",
            LOpKind::SchlichtenAussen => "Fährt die fertige Außenkontur in einem Schnitt ab – inklusive Fasen und Radien. Der Schneidenradius wird automatisch ausgeglichen. Nicht erreichbare Bereiche (zu steil zum Abtauchen) werden ausgelassen und gemeldet.",
            LOpKind::Einstechen => "Einstich mit dem Stechmeißel. Fläche anklicken, dann „Einstechen“: Lage (bemaßt von einer Planfläche), Breite und Ø im Grund festlegen. Ohne gewählte Fläche: sticht automatisch alle Stellen aus, an die der Drehmeißel nicht hinkommt. Ist der Einstich breiter als der Meißel, wird nebeneinander gestochen. Bezugspunkt: linke Schneidenecke.",
            LOpKind::Bohren => "Bohrt mittig (X0) in Z-Richtung – mit Bohrer aus der Werkzeugliste, optional mit Entspanen. Die Tiefe gilt bis zum vollen Durchmesser; die Spitze wird automatisch dazugerechnet.",
            LOpKind::SchruppenInnen => "Wie „Schruppen außen“, nur in der Bohrung: Die Bohrung wird mit Längsschnitten aufgeweitet. Voraussetzung: vorgebohrt (Bearbeitung „Bohren“ oder Rohr als Rohteil).",
            LOpKind::SchlichtenInnen => "Fährt die fertige Innenkontur in einem Schnitt ab, mit Schneidenradius-Ausgleich.",
            LOpKind::GewindeAussen => "Schneidet ein Außengewinde mit G33 (spindelsynchron – grblHAL braucht einen Spindel-Encoder). Fläche anklicken, Start/Ende festlegen. Die Zustellung erfolgt degressiv (gleicher Spanquerschnitt), radial oder über die Flanke. Optional wird ein Gewindefreistich ins Profil eingefügt.",
            LOpKind::GewindeInnen => "Wie „Gewinde außen“, aber in der Bohrung. Die Bohrung muss auf Kern-Ø vorgedreht sein.",
            LOpKind::Pause => "Hält das Programm an: Spindel aus, Werkzeug fährt frei, ein Hinweistext erscheint (z. B. „Ø messen“, „Rändeln“, „Reitstock anstellen“). Mit „Weiter“ geht es mit dem nächsten Schritt weiter.",
            LOpKind::Freistich => "Gewindefreistich (DIN 76 oder eigene Maße) am Ende einer zylindrischen Fläche, neben dem Bund. Er wird ins Profil eingefügt (sichtbar in Ansicht und DXF), geschruppt und geschlichtet – mit einem Drehmeißel, der abtauchen kann (z. B. VCMT 35°), oder mit einem Stechmeißel. Ein Gewinde auf dieser Fläche läuft automatisch in den Freistich aus.",
            LOpKind::Abstechen => "Sticht das Teil ab. Die rechte Schneidenkante liegt an der Teileseite; die Lage ist automatisch (Teilende + Aufmaß) oder von einer Planfläche aus bemaßt. Gestochen wird bis zur Mitte (Bezugspunkt im Programm: linke Schneidenecke). Das Aufmaß für die 2. Aufspannung bleibt stehen. Optional mit Rückzug zum Spänebrechen.",
        }
    }
    pub const ALL: [LOpKind; 12] = [
        LOpKind::Plandrehen,
        LOpKind::SchruppenAussen,
        LOpKind::SchlichtenAussen,
        LOpKind::Einstechen,
        LOpKind::Bohren,
        LOpKind::SchruppenInnen,
        LOpKind::SchlichtenInnen,
        LOpKind::GewindeAussen,
        LOpKind::GewindeInnen,
        LOpKind::Abstechen,
        LOpKind::Freistich,
        LOpKind::Pause,
    ];
    pub fn color(&self) -> [u8; 3] {
        match self {
            // Gleiche Farben wie OpKind::color beim Fräsen: Räumen orange, Schlichten/Kontur grün,
            // Bohren blau, Gewinde pink, Einstechen/Gravur violett
            LOpKind::Plandrehen => [20, 184, 166],
            LOpKind::SchruppenAussen => [255, 128, 32],
            LOpKind::SchlichtenAussen => [40, 190, 95],
            LOpKind::Einstechen => [155, 110, 255],
            LOpKind::Bohren => [59, 140, 255],
            LOpKind::SchruppenInnen => [245, 175, 20],
            LOpKind::SchlichtenInnen => [140, 210, 30],
            LOpKind::GewindeAussen | LOpKind::GewindeInnen => [236, 72, 153],
            LOpKind::Abstechen => [239, 68, 68],
            LOpKind::Freistich => [110, 120, 250],
            LOpKind::Pause => [120, 126, 138],
        }
    }
    pub fn default_tool_kind(&self) -> LToolKind {
        match self {
            LOpKind::Plandrehen | LOpKind::SchruppenAussen | LOpKind::SchlichtenAussen | LOpKind::Freistich | LOpKind::Pause => LToolKind::Aussen,
            LOpKind::Einstechen | LOpKind::Abstechen => LToolKind::Stech,
            LOpKind::Bohren => LToolKind::Bohrer,
            LOpKind::SchruppenInnen | LOpKind::SchlichtenInnen => LToolKind::Innen,
            LOpKind::GewindeAussen => LToolKind::GewindeAussen,
            LOpKind::GewindeInnen => LToolKind::GewindeInnen,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ThreadOp {
    pub name: String,
    pub major: f64,
    pub pitch: f64,
    pub angle: f64,
    pub right_hand: bool,
    /// Gewinde in Teilekoordinaten: Start (Anlaufseite) und Ende
    pub z_a: f64,
    pub z_b: f64,
    /// Radius der gewählten Fläche (Teilekoordinaten)
    pub surf_r: f64,
    /// Grenzen der gewählten zylindrischen Fläche (Teilekoordinaten)
    #[serde(default)]
    pub surf_z1: f64,
    #[serde(default)]
    pub surf_z2: f64,
    pub passes: u32,
    pub spring: u32,
    /// Zustellung über die Flanke (29,5°) statt radial
    pub flank: bool,
    pub relief: bool,
    pub relief_d: f64,
    pub relief_w: f64,
    pub relief_r: f64,
    /// Anlaufweg vor dem Gewinde (Beschleunigung)
    pub run_in: f64,
    /// Freistichform
    #[serde(default)]
    pub relief_kind: ReliefKind,
    /// Winkel der Freistich-Flanke zur Achse (Gewindeseite), 90 = gerade Wand
    #[serde(default = "thirty")]
    pub relief_angle: f64,
    /// Zollgewinde: Gänge pro Zoll (0 = Steigung in mm)
    #[serde(default)]
    pub tpi: f64,
    /// Anzahl Gänge (mehrgängig)
    #[serde(default = "one")]
    pub starts: u32,
    /// Gewindetiefe von Hand (0 = automatisch aus Steigung und Flankenwinkel)
    #[serde(default)]
    pub depth: f64,
    /// Kegel: Durchmesseränderung je mm Länge (NPT/R: 1/16), 0 = zylindrisch
    #[serde(default)]
    pub taper: f64,
    /// Auslaufweg hinter dem Gewindeende (mm); negativ = automatisch (Mitte des Freistichs bzw. Gewindeende)
    #[serde(default = "minus_one")]
    pub run_out: f64,
}

fn minus_one() -> f64 {
    -1.0
}

/// Abtrag vor dem Schlichtschnitt (die Kontur kommt immer zum Schluss)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FinStrategy {
    /// Stufen parallel zur Kontur (gleichmäßige Spandicke)
    #[default]
    Konturparallel,
    /// Stufen parallel zur Drehachse (wie Schruppen, ergibt Absätze, die die Kontur wegnimmt)
    Achsparallel,
    /// nur die Kontur – kein Vorabtrag
    NurKontur,
}

impl FinStrategy {
    pub const ALL: [FinStrategy; 3] = [FinStrategy::Konturparallel, FinStrategy::Achsparallel, FinStrategy::NurKontur];
    pub fn label(&self) -> &'static str {
        match self {
            FinStrategy::Konturparallel => "Stufen parallel zur Kontur",
            FinStrategy::Achsparallel => "Stufen parallel zur Achse",
            FinStrategy::NurKontur => "nur Kontur",
        }
    }
    pub fn hint(&self) -> &'static str {
        match self {
            FinStrategy::Konturparallel => "Liegt mehr Material auf der Kontur als die max. Schnitttiefe, wird es in gleichmäßigen Bahnen entlang der Kontur abgetragen – gleichbleibende Spandicke, gut für Hohlkehlen und Radien. Zum Schluss die Kontur.",
            FinStrategy::Achsparallel => "Überschüssiges Material wird in waagrechten Längsschnitten (wie beim Schruppen) bis knapp über die Kontur abgetragen. Zum Schluss nimmt der Konturschnitt die Absätze weg.",
            FinStrategy::NurKontur => "Nur ein Schnitt entlang der Kontur – für wenig Aufmaß. Liegt mehr Material darauf, schneidet der Meißel es in einem Zug.",
        }
    }
}

fn fin_max_default() -> f64 {
    1.0
}

fn face_fin_default() -> f64 {
    0.2
}

fn thirty() -> f64 {
    30.0
}
fn one() -> u32 {
    1
}

/// Gewindefreistich-Form (DIN 76-1)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ReliefKind {
    /// außen, Regelfall
    #[default]
    A,
    /// außen, kurz
    B,
    /// innen, Regelfall
    C,
    /// innen, kurz
    D,
    /// eigene Maße
    Eigen,
}

impl ReliefKind {
    pub fn label(&self) -> &'static str {
        match self {
            ReliefKind::A => "DIN 76 Form A (Regelfall)",
            ReliefKind::B => "DIN 76 Form B (kurz)",
            ReliefKind::C => "DIN 76 Form C (Regelfall)",
            ReliefKind::D => "DIN 76 Form D (kurz)",
            ReliefKind::Eigen => "Eigene Maße",
        }
    }
    pub fn for_side(internal: bool) -> [ReliefKind; 3] {
        if internal {
            [ReliefKind::C, ReliefKind::D, ReliefKind::Eigen]
        } else {
            [ReliefKind::A, ReliefKind::B, ReliefKind::Eigen]
        }
    }
}

/// Freistich als eigene Operation (Teilekoordinaten)
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ReliefOp {
    /// innen (Bohrung) statt außen
    pub internal: bool,
    /// Radius der zylindrischen Fläche
    pub surf_r: f64,
    pub surf_z1: f64,
    pub surf_z2: f64,
    /// Lage des Bunds (eines der Flächenenden)
    pub z_shoulder: f64,
    /// Richtung vom Bund zur Gewindeseite (+1 / −1)
    pub dir: f64,
    pub kind: ReliefKind,
    /// Steigung, nach der die DIN-Maße gewählt werden
    pub pitch: f64,
    /// Freistich-Ø im Grund
    pub d: f64,
    /// Gesamtbreite g2 am Flächen-Ø
    pub w: f64,
    /// Radius im Grund (Bundseite)
    pub r: f64,
    /// Flankenwinkel zur Achse (Gewindeseite)
    pub angle: f64,
}

impl Default for ReliefOp {
    fn default() -> Self {
        ReliefOp { internal: false, surf_r: 10.0, surf_z1: 0.0, surf_z2: 10.0, z_shoulder: 0.0, dir: 1.0, kind: ReliefKind::A, pitch: 1.5, d: 0.0, w: 0.0, r: 0.0, angle: 30.0 }
    }
}

impl ReliefOp {
    /// Nenn-Ø des Gewindes, auf das sich die DIN-Werte beziehen
    pub fn major(&self) -> f64 {
        if self.internal {
            2.0 * self.surf_r + 1.0825 * self.pitch
        } else {
            2.0 * self.surf_r
        }
    }
    /// DIN-Werte übernehmen (bei „Eigene Maße“ nur, wenn noch leer)
    pub fn apply_defaults(&mut self) {
        self.kind = match (self.kind, self.internal) {
            (ReliefKind::A | ReliefKind::B, true) => ReliefKind::C,
            (ReliefKind::C | ReliefKind::D, false) => ReliefKind::A,
            (k, _) => k,
        };
        if self.kind == ReliefKind::Eigen && self.w > 0.0 {
            return;
        }
        let k = if self.kind == ReliefKind::Eigen { if self.internal { ReliefKind::C } else { ReliefKind::A } } else { self.kind };
        let (dg, g2, _, r) = relief_din(k, self.major(), self.pitch);
        self.d = if self.internal { dg } else { dg.min(2.0 * self.surf_r - 0.1) };
        self.w = g2;
        self.r = r;
        if self.kind != ReliefKind::Eigen {
            self.angle = 30.0;
        }
    }
    /// (Gewindeseite a, Bundseite b) in Teilekoordinaten
    pub fn range(&self) -> (f64, f64) {
        (self.z_shoulder + self.dir * self.w, self.z_shoulder)
    }
    pub fn depth(&self) -> f64 {
        (self.surf_r - self.d / 2.0).abs()
    }
    pub fn slope_len(&self) -> f64 {
        if self.angle > 0.5 && self.angle < 89.5 {
            (self.depth() / self.angle.to_radians().tan()).min(self.w * 0.95)
        } else {
            0.0
        }
    }
    /// Liegt das Gewindeende an diesem Freistich?
    pub fn matches(&self, t: &ThreadOp) -> bool {
        let (a, b) = self.range();
        (self.surf_r - t.surf_r).abs() < 0.05 && ((t.z_b - a).abs() < 0.3 || (t.z_b - a.min(b)) * (t.z_b - a.max(b)) <= 0.0)
    }
    /// Mitte des Freistich-Grunds (dort endet ein Gewinde)
    pub fn bottom_mid(&self) -> f64 {
        let (a, b) = self.range();
        (a + self.dir * -self.slope_len() + b) / 2.0
    }
}

/// Lage, bemaßt von einer Planfläche aus (Teilekoordinaten): Kante = bezug + richtung · abstand
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PosRef {
    /// Z der Bezugsfläche (Teilekoordinaten, Stirnfläche = 0)
    pub z_ref: f64,
    /// Abstand von der Bezugsfläche
    pub dist: f64,
    /// −1 = Richtung Futter (weiter weg von der Stirn), +1 = Richtung Stirn
    pub dir: f64,
}

impl Default for PosRef {
    fn default() -> Self {
        PosRef { z_ref: 0.0, dist: 10.0, dir: -1.0 }
    }
}

impl PosRef {
    pub fn z(&self) -> f64 {
        self.z_ref + self.dir * self.dist
    }
}

/// Einstich von Hand auf einer zylindrischen Fläche
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GrooveSpec {
    pub surf_r: f64,
    pub surf_z1: f64,
    pub surf_z2: f64,
    /// Lage der Einstichkante, die der Bezugsfläche am nächsten ist
    pub pos: PosRef,
    pub width: f64,
    /// Ø im Einstichgrund
    pub d: f64,
}

impl Default for GrooveSpec {
    fn default() -> Self {
        GrooveSpec { surf_r: 10.0, surf_z1: -20.0, surf_z2: 0.0, pos: PosRef::default(), width: 3.0, d: 18.0 }
    }
}

impl GrooveSpec {
    /// (z1, z2) in Teilekoordinaten, z1 < z2
    pub fn range(&self) -> (f64, f64) {
        let e1 = self.pos.z();
        let e2 = e1 + self.pos.dir * self.width;
        (e1.min(e2), e1.max(e2))
    }
}

/// Richtwerte DIN 76-1 für Außengewinde: (P, d − dg, g1 Form A, g2 Form A, g1 Form B, g2 Form B, r)
const DIN76: &[(f64, f64, f64, f64, f64, f64, f64)] = &[
    (0.5, 0.8, 1.1, 1.75, 0.8, 1.25, 0.2),
    (0.7, 1.1, 1.5, 2.45, 1.1, 1.75, 0.4),
    (0.75, 1.2, 1.6, 2.6, 1.2, 1.9, 0.4),
    (0.8, 1.3, 1.7, 2.8, 1.3, 2.0, 0.4),
    (1.0, 1.6, 2.1, 3.5, 1.6, 2.5, 0.6),
    (1.25, 2.0, 2.7, 4.4, 2.0, 3.2, 0.6),
    (1.5, 2.3, 3.2, 5.2, 2.5, 3.8, 0.8),
    (1.75, 2.6, 3.9, 6.1, 3.0, 4.3, 1.0),
    (2.0, 3.0, 4.5, 7.0, 3.4, 5.0, 1.0),
    (2.5, 3.6, 5.6, 8.7, 4.4, 6.3, 1.2),
    (3.0, 4.4, 6.7, 10.5, 5.2, 7.5, 1.6),
    (3.5, 5.0, 7.7, 12.0, 6.2, 9.0, 1.6),
    (4.0, 5.7, 9.0, 14.0, 7.0, 10.0, 2.0),
];

/// Richtwerte eines Freistichs: (Freistich-Ø, Gesamtbreite g2, Breite g1 am Grund, Radius)
pub fn relief_din(kind: ReliefKind, d: f64, p: f64) -> (f64, f64, f64, f64) {
    let p = p.max(0.1);
    let round = |v: f64, s: f64| (v / s).round() * s;
    match kind {
        ReliefKind::A | ReliefKind::B => {
            // Tabelle linear interpolieren, außerhalb proportional
            let row = |i: usize| DIN76[i];
            let (lo, hi) = (row(0), row(DIN76.len() - 1));
            let v = if p <= lo.0 {
                let f = p / lo.0;
                (lo.1 * f, lo.2 * f, lo.3 * f, lo.4 * f, lo.5 * f, lo.6 * f)
            } else if p >= hi.0 {
                let f = p / hi.0;
                (hi.1 * f, hi.2 * f, hi.3 * f, hi.4 * f, hi.5 * f, hi.6 * f)
            } else {
                let i = DIN76.iter().position(|r| r.0 >= p).unwrap_or(1).max(1);
                let (a, b) = (row(i - 1), row(i));
                let t = (p - a.0) / (b.0 - a.0);
                let l = |x: f64, y: f64| x + (y - x) * t;
                (l(a.1, b.1), l(a.2, b.2), l(a.3, b.3), l(a.4, b.4), l(a.5, b.5), l(a.6, b.6))
            };
            let (g1, g2) = if kind == ReliefKind::A { (v.1, v.2) } else { (v.3, v.4) };
            (round(d - v.0, 0.1), round(g2, 0.05), round(g1, 0.05), round(v.5, 0.1))
        }
        ReliefKind::C | ReliefKind::D | ReliefKind::Eigen => {
            // innen: Freistich-Ø etwas über Nenn-Ø, Breite ≈ 4·P (C) bzw. 2,5·P (D)
            let dg = round(d + 0.5 * p, 0.1);
            let depth = (dg - (d - 1.0825 * p)) / 2.0;
            let g1 = if kind == ReliefKind::D { 2.5 * p } else { 4.0 * p };
            let g2 = g1 + depth / 30f64.to_radians().tan();
            (dg, round(g2, 0.05), round(g1, 0.05), round(0.5 * p, 0.1).max(0.2))
        }
    }
}

/// Schruppen außen mit dem Drehmeißel: Richtung der Schnitte
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RoughDir {
    /// parallel zur Achse
    #[default]
    Laengs,
    /// von außen zur Mitte, Scheibe für Scheibe
    Plan,
    /// in gleichmäßigem Abstand die Kontur entlang
    Kontur,
}

impl RoughDir {
    pub const ALL: [RoughDir; 3] = [RoughDir::Laengs, RoughDir::Plan, RoughDir::Kontur];
    pub fn label(&self) -> &'static str {
        match self {
            RoughDir::Laengs => "Längs",
            RoughDir::Plan => "Plan (quer)",
            RoughDir::Kontur => "Konturparallel",
        }
    }
    pub fn hint(&self) -> &'static str {
        match self {
            RoughDir::Laengs => "Schnitte parallel zur Achse. Der Normalfall, für Wellen und Stangenmaterial.",
            RoughDir::Plan => "Schnitte von außen zur Mitte. Für kurze, dicke Teile mit großem Durchmesserunterschied. Räumt von der Stirn bis zur ersten Schulter; was dahinter tiefer liegt, bleibt für einen weiteren Schritt.",
            RoughDir::Kontur => "Mehrere Bahnen in gleichem Abstand zur Kontur. Für Guss- und Schmiedeteile oder schon vorgedrehte Teile, bei denen überall ähnlich viel Aufmaß steht.",
        }
    }
}

/// Schruppen mit dem Stechmeißel
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StechStrategy {
    /// überlappende Einstiche von rechts nach links
    #[default]
    Ueberlappend,
    /// volle Einstiche mit schmalen Stegen dazwischen, die danach wegkommen
    Stege,
    /// einstechen und dann seitlich längs drehen
    Stechdrehen,
}

impl StechStrategy {
    pub const ALL: [StechStrategy; 3] = [StechStrategy::Stege, StechStrategy::Ueberlappend, StechStrategy::Stechdrehen];
    pub fn label(&self) -> &'static str {
        match self {
            StechStrategy::Ueberlappend => "Überlappend",
            StechStrategy::Stege => "Mit Stegen",
            StechStrategy::Stechdrehen => "Stechdrehen",
        }
    }
    pub fn hint(&self) -> &'static str {
        match self {
            StechStrategy::Ueberlappend => "Ein Einstich neben dem anderen, jeder überdeckt den vorigen ein Stück.",
            StechStrategy::Stege => "Volle Einstiche mit schmalen Stegen dazwischen, danach werden die Stege weggestochen. Die Schneide wird gleichmäßig belastet – gut, wenn tiefer als breit.",
            StechStrategy::Stechdrehen => "Einstechen und dann seitlich fahren, Schicht für Schicht. Gut für breite, flache Bereiche. Nur mit Platte und Halter, die für Längsdrehen freigegeben sind!",
        }
    }
}

fn half_mm() -> f64 {
    0.5
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LOp {
    pub name: String,
    pub kind: LOpKind,
    pub enabled: bool,
    pub setup: u8,
    pub tool_id: u32,
    /// Aufmaß (radial und axial) – beim Schruppen
    pub allowance: f64,
    /// 0 = vom Werkzeug
    pub doc: f64,
    /// Bohren: Tiefe; Abstechen: zusätzliche Länge
    pub depth: f64,
    pub peck: f64,
    pub thread: Option<ThreadOp>,
    /// Freistich-Operation
    #[serde(default)]
    pub relief: Option<ReliefOp>,
    /// Drehzahl (0 = vom Werkzeug)
    #[serde(default)]
    pub rpm: f64,
    /// Vorschub mm/U (0 = vom Werkzeug)
    #[serde(default)]
    pub feed: f64,
    /// Spindel Linkslauf (M4)
    #[serde(default)]
    pub ccw: bool,
    /// Kühlmittel (M8)
    #[serde(default)]
    pub coolant: bool,
    /// Bearbeitung nur bis zu dieser Länge ab Stirnfläche (0 = automatisch)
    #[serde(default)]
    pub z_stop: f64,
    /// Schruppen: Konturschnitt am Ende
    #[serde(default = "yes")]
    pub contour_pass: bool,
    /// Schruppen mit dem Stechmeißel: Abstand der Einstiche in mm (0 = 75 % der Plattenbreite)
    #[serde(default)]
    pub stech_step: f64,
    /// Schruppen mit dem Stechmeißel: größte seitliche Spanhöhe beim Abfahren der Stufen (mm)
    #[serde(default = "half_mm")]
    pub stech_side: f64,
    /// Schruppen mit dem Stechmeißel: Vorgehen
    #[serde(default)]
    pub stech_strategy: StechStrategy,
    /// Schruppen mit dem Drehmeißel: Richtung der Schnitte
    #[serde(default)]
    pub rough_dir: RoughDir,
    /// danach anhalten (z. B. zum Messen)
    #[serde(default)]
    pub pause_after: bool,
    /// Schlichten: Planflächen (Absätze) mitschlichten
    #[serde(default = "yes")]
    pub finish_faces: bool,
    /// Einstechen von Hand (sonst automatisch alle nicht erreichbaren Stellen)
    #[serde(default)]
    pub groove: Option<GrooveSpec>,
    /// Abstechen: Lage von Hand (sonst am Teilende + Aufmaß)
    #[serde(default)]
    pub part_pos: Option<PosRef>,
    /// Hinweistext für Pause
    #[serde(default)]
    pub msg: String,
    /// Plandrehen: Schlichtschnitt am Ende
    #[serde(default)]
    pub face_finish: bool,
    /// Plandrehen: Aufmaß für den Schlichtschnitt (Z)
    #[serde(default = "face_fin_default")]
    pub face_fin_allow: f64,
    /// Plandrehen: Vorschub Schlichtschnitt mm/U (0 = halber Vorschub)
    #[serde(default)]
    pub face_fin_feed: f64,
    /// Konstante Schnittgeschwindigkeit (Drehzahl steigt zur Mitte hin)
    #[serde(default)]
    pub css: bool,
    /// Schnittgeschwindigkeit für css, 0 = vom Werkzeug
    #[serde(default)]
    pub vc: f64,
    /// Drehen/Stechen: Drehzahl dem aktuellen Durchmesser nachführen (gleiche Schnittgeschwindigkeit)
    #[serde(default = "yes")]
    pub rpm_follow: bool,
    /// Bohren automatisch: Spitze darf über den Bohrungsgrund (voller Ø bis zum Grund)
    #[serde(default)]
    pub drill_over: bool,
    /// über die Trennlinie hinaus bis zur Länge `z_stop` (bzw. bis zum Futter) bearbeiten
    #[serde(default)]
    pub past_split: bool,
    /// Schlichten: größte Schnitttiefe; liegt mehr Material auf der Kontur (z. B. wo der Schruppmeißel
    /// nicht hinkam), wird in mehreren Durchgängen vorgeschlichtet (0 = aus)
    #[serde(default = "fin_max_default")]
    pub fin_max: f64,
    /// Schlichten: wie zu viel Material vor dem Konturschnitt abgetragen wird
    #[serde(default)]
    pub fin_strategy: FinStrategy,
    /// ausgenommene Bereiche (Teilekoordinaten z1, z2) – dort schlichtet dieser Schritt nicht
    #[serde(default)]
    pub exclude: Vec<(f64, f64)>,
    /// (intern) ausgenommene Bereiche in Maschinen-Z dieser Aufspannung
    #[serde(skip)]
    pub excl_m: Vec<(f64, f64)>,
}

impl LOpKind {
    /// Schritte, bei denen die Drehzahl dem Durchmesser folgen kann
    pub fn follows_diameter(self) -> bool {
        matches!(
            self,
            LOpKind::SchruppenAussen | LOpKind::SchlichtenAussen | LOpKind::SchruppenInnen | LOpKind::SchlichtenInnen | LOpKind::Einstechen | LOpKind::Abstechen | LOpKind::Freistich
        )
    }
}

/// Drehzahl in Stufen dem Durchmesser nachführen: vor jedem Schnitt die passende Drehzahl setzen
/// und den Vorschub (mm/min) mitskalieren, damit der Vorschub je Umdrehung gleich bleibt.
/// `step` = Stufe in %, `pos0` = Position vor dem ersten Satz. Gibt die zuletzt gesetzte Drehzahl zurück.
#[allow(clippy::too_many_arguments)]
fn follow_diameter(mv: &mut Vec<LMv>, start: usize, pos0: P, base_rpm: f64, vc: f64, min_rpm: f64, max_rpm: f64, max_feed: f64, step: f64, r_add: f64) -> f64 {
    let tail: Vec<LMv> = mv.drain(start..).collect();
    let fac = 1.0 + step.clamp(2.0, 100.0) / 100.0;
    let want = |r: f64| -> f64 {
        let n = vc * 1000.0 / (std::f64::consts::PI * 2.0 * r.abs().max(0.05));
        n.clamp(min_rpm.max(1.0), max_rpm.max(1.0)).round()
    };
    let mut cur = base_rpm;
    let mut pos = pos0;
    let mut rapid_run_start: Option<usize> = None;
    for m in tail {
        match m {
            LMv::Feed(q, f) => {
                // größter Radius dieses Satzes bestimmt die Drehzahl (so ist vc nie zu hoch)
                // + r_add: beim Schruppen außen liegt der größte geschnittene Ø eine Zustellung über der Spitze
                let target = want(pos.y.abs().max(q.y.abs()) + r_add);
                let ratio = target / cur.max(1.0);
                if ratio > fac || ratio < 1.0 / fac {
                    // Drehzahl schon vor den Eilgängen umstellen, damit die Spindel Zeit zum Hochlaufen hat
                    let at = rapid_run_start.unwrap_or(mv.len());
                    mv.insert(at, LMv::Speed(target));
                    cur = target;
                }
                let f2 = if max_feed > 0.0 { (f * cur / base_rpm.max(1.0)).min(max_feed) } else { f * cur / base_rpm.max(1.0) };
                mv.push(LMv::Feed(q, f2.max(1.0)));
                pos = q;
                rapid_run_start = None;
            }
            LMv::Rapid(q) => {
                if rapid_run_start.is_none() {
                    rapid_run_start = Some(mv.len());
                }
                mv.push(LMv::Rapid(q));
                pos = q;
            }
            LMv::Thread(q, l) => {
                mv.push(LMv::Thread(q, l));
                pos = q;
                rapid_run_start = None;
            }
            LMv::Comment(c) => mv.push(LMv::Comment(c)),
            other => {
                mv.push(other);
                rapid_run_start = None;
            }
        }
    }
    cur
}

fn yes() -> bool {
    true
}

impl LOp {
    pub fn new(kind: LOpKind, setup: u8, tool_id: u32) -> Self {
        LOp {
            name: kind.label().into(),
            kind,
            enabled: true,
            setup,
            tool_id,
            allowance: if kind == LOpKind::SchruppenAussen || kind == LOpKind::SchruppenInnen { 0.2 } else if kind == LOpKind::Freistich { 0.1 } else { 0.0 },
            doc: 0.0,
            depth: 20.0,
            peck: if kind == LOpKind::Bohren { 5.0 } else if kind == LOpKind::Abstechen { 3.0 } else { 0.0 },
            thread: None,
            relief: None,
            rpm: 0.0,
            feed: 0.0,
            ccw: false,
            coolant: false,
            z_stop: 0.0,
            past_split: false,
            fin_max: 1.0,
            fin_strategy: FinStrategy::Konturparallel,
            exclude: Vec::new(),
            excl_m: Vec::new(),
            contour_pass: true,
            stech_step: 0.0,
            stech_side: 0.5,
            stech_strategy: StechStrategy::Stege,
            rough_dir: RoughDir::Laengs,
            css: kind == LOpKind::Plandrehen,
            pause_after: false,
            finish_faces: true,
            groove: None,
            part_pos: None,
            msg: if kind == LOpKind::Pause { "Maße prüfen".into() } else { String::new() },
            face_finish: kind == LOpKind::Plandrehen,
            face_fin_allow: 0.2,
            face_fin_feed: 0.0,
            vc: 0.0,
            rpm_follow: true,
            drill_over: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stock {
    pub diameter: f64,
    /// Aufmaß Stirnfläche Aufspannung 1 / 2
    pub face1: f64,
    pub face2: f64,
    /// Innen-Ø (Rohr), 0 = Vollmaterial
    pub bore: f64,
    /// gesägte Rohteil-Länge (z. B. lange Stange), 0 = Teil + Aufmaße
    #[serde(default)]
    pub length: f64,
}

impl Default for Stock {
    fn default() -> Self {
        Stock { diameter: 32.0, face1: 1.0, face2: 1.0, bore: 0.0, length: 0.0 }
    }
}

/// Dreibackenfutter (ungefähre Maße für Darstellung und Kollisionsgrenze)
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Chuck {
    pub diameter: f64,
    /// Backenhöhe über dem Spann-Ø
    pub jaw_h: f64,
    /// Backenbreite (axial)
    pub jaw_w: f64,
    /// Futterkörper-Länge
    pub body_len: f64,
    /// Sicherheitsabstand Werkzeug–Backe
    pub clearance: f64,
}

impl Default for Chuck {
    fn default() -> Self {
        Chuck { diameter: 125.0, jaw_h: 20.0, jaw_w: 18.0, body_len: 60.0, clearance: 3.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LSettings {
    pub safe_x: f64,
    pub safe_z: f64,
    pub rapid: f64,
}

impl Default for LSettings {
    fn default() -> Self {
        LSettings { safe_x: 3.0, safe_z: 3.0, rapid: 2000.0 }
    }
}

/// Wo Z0 beim Drehen liegt (X0 ist immer die Drehachse, X = Durchmesser)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LZeroMode {
    /// Stirnfläche des fertigen Teils (rechts vorne)
    #[default]
    Fertigteil,
    /// Stirnfläche des Rohteils (vor dem Plandrehen angekratzt)
    Rohteil,
    /// Stirnseite der Futterbacken
    Futter,
    /// Stirnfläche des Fertigteils + eigene Verschiebung
    Frei,
}

impl LZeroMode {
    pub fn label(&self) -> &'static str {
        match self {
            LZeroMode::Fertigteil => "Stirnfläche Fertigteil",
            LZeroMode::Rohteil => "Stirnfläche Rohteil",
            LZeroMode::Futter => "Futterbacken (Stirnseite)",
            LZeroMode::Frei => "frei verschoben",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LZero {
    pub mode: LZeroMode,
    /// bei „frei“: Lage von Z0 ab der Stirnfläche des Fertigteils (+ = nach rechts, vom Futter weg)
    #[serde(default)]
    pub shift: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct LProject {
    /// Profil in Teilekoordinaten
    pub base: Profile,
    pub ops: Vec<LOp>,
    pub tools: Vec<LTool>,
    pub stock: Stock,
    /// Teil gedreht (andere Seite zuerst)
    pub flipped: bool,
    /// Trennlinie: Abstand von der Stirnfläche der Aufspannung 1
    pub split: f64,
    pub settings: LSettings,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sketch: Option<crate::sketch::Sketch>,
    /// übernommene modellierte Gewinde: gelten, sobald auf der Fläche ein Gewinde-Schritt angelegt wird
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gewinde: Vec<crate::gewinde::Modelliert>,
    #[serde(default)]
    pub chuck: Chuck,
    /// Ausspannlänge (Planfläche bis Backen) je Aufspannung, 0 = nicht begrenzt
    #[serde(default)]
    pub stickout: [f64; 2],
    /// Maschinendaten (werden vom Programm aus den globalen Einstellungen gesetzt, nicht im Projekt gespeichert)
    #[serde(skip)]
    pub machine: Machine,
    /// Werkstoff (Name aus der Werkstoffliste)
    #[serde(default = "default_mat_name")]
    pub material: String,
    /// Faktoren des Werkstoffs (vom Programm gesetzt)
    #[serde(skip)]
    pub mat: Material,
    /// Kanten brechen: Fase an allen scharfen Kanten (0 = aus)
    #[serde(default)]
    pub edge_break: f64,
    /// Hinweise, die der Benutzer ignoriert hat (Text)
    #[serde(default)]
    pub ignored: Vec<String>,
    /// Werkstück-Nullpunkt Z0 (Standard: Stirnfläche des Fertigteils, rechts)
    #[serde(default)]
    pub zero: LZero,
}

/// Werkstoff mit Faktoren auf die Schnittdaten der Werkzeuge (Werkzeugwerte gelten für Baustahl)
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Material {
    pub name: String,
    /// Faktor Schnittgeschwindigkeit / Drehzahl
    pub vc: f64,
    /// Faktor Vorschub
    pub f: f64,
    pub note: String,
    /// spezifische Schnittkraft kc in N/mm² (0 = Richtwert nach Name)
    pub kc: f64,
}

/// spezifische Schnittkraft kc (N/mm², bei ca. 0,2–0,3 mm Spanungsdicke) – Richtwerte
pub fn material_kc(m: &Material) -> f64 {
    if m.kc > 0.0 {
        return m.kc;
    }
    let n = m.name.to_lowercase();
    let table: [(&str, f64); 12] = [
        ("automaten", 1700.0),
        ("vergüt", 2300.0),
        ("edel", 2500.0),
        ("werkzeug", 2600.0),
        ("guss", 1100.0),
        ("alu", 750.0),
        ("messing", 750.0),
        ("bronze", 1000.0),
        ("kupfer", 1100.0),
        ("kunst", 250.0),
        ("s355", 2100.0),
        ("bau", 2000.0),
    ];
    table.iter().find(|(k, _)| n.contains(k)).map(|t| t.1).unwrap_or(2000.0)
}

/// Dichte in g/cm³ nach dem Namen des Werkstoffs (Richtwerte)
pub fn material_dichte(name: &str) -> f64 {
    let n = name.to_lowercase();
    let table: [(&str, f64); 9] = [("edel", 7.9), ("guss", 7.2), ("alu", 2.7), ("messing", 8.45), ("bronze", 8.8), ("kupfer", 8.94), ("titan", 4.5), ("kunst", 1.25), ("pom", 1.41)];
    table.iter().find(|(k, _)| n.contains(k)).map_or(7.85, |t| t.1)
}

/// Volumen (mm³) des Drehteils, das beim Umlauf dieser geschlossenen Schleifen um die Achse entsteht
pub fn umlauf_volumen(loops: &[Vec<P>]) -> f64 {
    loops.iter().map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).map(|(a, b)| (b.x - a.x) * (a.y * a.y + a.y * b.y + b.y * b.y)).sum::<f64>()).sum::<f64>().abs() * std::f64::consts::PI / 3.0
}

/// Schnittleistung Drehen in kW: Pc = vc·ap·f·kc / 60 000
pub fn turn_power_kw(kc: f64, vc: f64, ap: f64, f: f64) -> f64 {
    (vc * ap * f * kc / 60000.0).max(0.0)
}

impl Default for Material {
    fn default() -> Self {
        Material { name: "Baustahl".into(), vc: 1.0, f: 1.0, note: String::new(), kc: 0.0 }
    }
}

/// Richtwerte, bezogen auf Baustahl (S235/S355 = 1,0)
pub fn default_materials() -> Vec<Material> {
    let m = |n: &str, vc: f64, f: f64, note: &str| {
        let mut x = Material { name: n.into(), vc, f, note: note.into(), kc: 0.0 };
        x.kc = material_kc(&x);
        x
    };
    vec![
        m("Baustahl", 1.0, 1.0, "S235, S355, 1.0038 – Bezug für alle Werkzeugwerte"),
        m("Automatenstahl", 1.25, 1.1, "11SMnPb30, 1.0718 – bricht Späne gut"),
        m("Vergütungsstahl", 0.8, 0.9, "C45, 42CrMo4"),
        m("Edelstahl", 0.6, 0.8, "1.4301, 1.4404 – nicht reiben, mit Vorschub schneiden"),
        m("Werkzeugstahl", 0.6, 0.8, "1.2842, 1.2379 (weich)"),
        m("Grauguss", 0.9, 1.0, "EN-GJL-250 (GG25), trocken"),
        m("Aluminium", 2.5, 1.3, "AlMgSi, AlZnMgCu – scharfe, positive Platten"),
        m("Messing", 1.8, 1.1, "CuZn39Pb3 – neutraler Spanwinkel"),
        m("Bronze", 1.2, 1.0, "CuSn, Rotguss"),
        m("Kupfer", 1.2, 0.9, "schmiert, scharfe Schneide"),
        m("Kunststoff", 2.0, 1.2, "POM, PA, PE – scharfe Schneide, wenig Druck"),
    ]
}

/// Daten der Drehmaschine
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Machine {
    pub name: String,
    /// Höchstdrehzahl Spindel
    pub max_rpm: f64,
    /// kleinste sinnvolle Drehzahl
    pub min_rpm: f64,
    /// größter Werkstück-Ø (Umlauf über Bett/Schlitten)
    pub max_d: f64,
    /// größte Drehlänge (Z-Verfahrweg)
    pub max_len: f64,
    /// X-Verfahrweg (Radius) – nur Hinweis
    pub x_travel: f64,
    /// Eilgang mm/min
    pub rapid: f64,
    /// höchster Arbeitsvorschub mm/min
    pub max_feed: f64,
    /// Spindel-Encoder vorhanden (für G33)
    pub encoder: bool,
    /// Kühlmittel vorhanden
    pub coolant: bool,
    /// Drehzahl in Stufen angleichen alle x % (für konstante Schnittgeschwindigkeit)
    pub css_step: f64,
    /// Konstante Schnittgeschwindigkeit als G96 ausgeben (sonst Drehzahlstufen)
    pub css_g96: bool,
    /// Werkzeugwechsel als M0-Pause mit Text ausgeben (für andere Programmsender) statt M6
    pub tc_m0: bool,
    /// Bezugswerkzeug (damit wird Z0/X angekratzt, Korrektur 0)
    pub ref_tool: u32,
    /// eingemessene Werkzeugkorrekturen je Werkzeugplatz (T-Nummer)
    pub offsets: Vec<ToolOffset>,
    /// Motorleistung der Spindel in kW (0 = unbekannt)
    pub spindle_kw: f64,
    /// Wirkungsgrad Antrieb (Riemen, Getriebe) 0..1
    pub eta: f64,
}

/// Korrektur eines Werkzeugplatzes gegenüber dem Bezugswerkzeug
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ToolOffset {
    pub t: u32,
    /// Versatz in X (Durchmesser)
    pub x: f64,
    /// Versatz in Z
    pub z: f64,
    /// Verschleiß-/Maßkorrektur X (Durchmesser)
    pub wear_x: f64,
    /// Verschleiß-/Maßkorrektur Z
    pub wear_z: f64,
    /// X eingemessen
    pub has_x: bool,
    /// Z eingemessen
    pub has_z: bool,
}

impl Machine {
    pub fn offset(&self, t: u32) -> Option<&ToolOffset> {
        self.offsets.iter().find(|o| o.t == t)
    }
    pub fn offset_mut(&mut self, t: u32) -> &mut ToolOffset {
        if let Some(i) = self.offsets.iter().position(|o| o.t == t) {
            return &mut self.offsets[i];
        }
        self.offsets.push(ToolOffset { t, ..Default::default() });
        self.offsets.sort_by_key(|o| o.t);
        let i = self.offsets.iter().position(|o| o.t == t).unwrap();
        &mut self.offsets[i]
    }
    /// gesamte Korrektur (X Durchmesser, Z) für die Ausgabe
    pub fn total_offset(&self, t: u32) -> (f64, f64) {
        match self.offset(t) {
            Some(o) => {
                let base = if t == self.ref_tool { (0.0, 0.0) } else { (if o.has_x { o.x } else { 0.0 }, if o.has_z { o.z } else { 0.0 }) };
                (base.0 + o.wear_x, base.1 + o.wear_z)
            }
            None => (0.0, 0.0),
        }
    }
    /// ist das Werkzeug eingemessen (oder Bezugswerkzeug)?
    pub fn measured(&self, t: u32) -> bool {
        t == self.ref_tool || self.offset(t).map_or(false, |o| o.has_x && o.has_z)
    }
}

impl Default for Machine {
    fn default() -> Self {
        Machine {
            name: "Meine Drehmaschine".into(),
            max_rpm: 2500.0,
            min_rpm: 50.0,
            max_d: 250.0,
            max_len: 500.0,
            x_travel: 130.0,
            rapid: 2000.0,
            max_feed: 1500.0,
            encoder: true,
            coolant: true,
            css_step: 10.0,
            css_g96: false,
            tc_m0: false,
            ref_tool: 1,
            offsets: Vec::new(),
            spindle_kw: 1.5,
            eta: 0.8,
        }
    }
}

impl LProject {
    pub fn tool(&self, id: u32) -> Option<&LTool> {
        self.tools.iter().find(|t| t.id == id)
    }
    pub fn part_range(&self) -> (f64, f64) {
        let b = self.base.bbox();
        if b.is_valid() {
            (b.min.x, b.max.x)
        } else {
            (0.0, 0.0)
        }
    }
    pub fn length(&self) -> f64 {
        let (a, b) = self.part_range();
        if b >= a {
            b - a
        } else {
            0.0
        }
    }
    /// (z0, sign) für die Umrechnung Teil -> Maschine in Aufspannung s
    pub fn setup_xf(&self, setup: u8) -> (f64, f64) {
        let (zmin, zmax) = self.part_range();
        let first_right = !self.flipped; // Aufspannung 1: rechtes Ende = zmax
        let right = (setup == 1) == first_right;
        if right {
            (zmax, 1.0)
        } else {
            (zmin, -1.0)
        }
    }
    pub fn to_machine(&self, setup: u8, z: f64) -> f64 {
        let (z0, s) = self.setup_xf(setup);
        s * (z - z0)
    }
    pub fn to_part(&self, setup: u8, zm: f64) -> f64 {
        let (z0, s) = self.setup_xf(setup);
        zm / s + z0
    }
    /// Profil inkl. Freistiche in Teilekoordinaten
    pub fn effective(&self) -> (Profile, Vec<String>) {
        self.effective_with(true)
    }
    /// Profil mit Freistichen; `relief_ops = false`: Freistich-Operationen noch nicht eingefügt
    /// (Schruppen/Schlichten lassen sie aus – die macht der Schritt „Freistich“)
    pub fn effective_with(&self, relief_ops: bool) -> (Profile, Vec<String>) {
        self.effective_filtered(&|_, _| relief_ops)
    }
    /// Profil mit den Freistichen/Einstichen der Schritte, für die `inc(index, op)` wahr ist
    pub fn effective_filtered(&self, inc: &dyn Fn(usize, &LOp) -> bool) -> (Profile, Vec<String>) {
        let mut p = self.base.clone();
        let mut warn = Vec::new();
        for (oi, op) in self.ops.iter().enumerate().filter(|(_, o)| o.enabled) {
            let relief_ops = inc(oi, op);
            if let Some(g) = op.groove.as_ref().filter(|_| relief_ops && op.kind == LOpKind::Einstechen) {
                let (z1, z2) = g.range();
                let backup = p.clone();
                if g.d <= 0.0 || g.d / 2.0 >= g.surf_r - 1e-3 || g.width <= 0.05 {
                    warn.push(format!("{}: Einstich-Maße passen nicht (Ø{} auf Fläche Ø{})", op.name, g.d, 2.0 * g.surf_r));
                } else if let Err(e) = p.insert_groove(g.surf_r, z1, z2, g.d / 2.0, 0.0, None) {
                    warn.push(format!("{}: {} (Einstich muss ganz auf der gewählten Fläche liegen)", op.name, e));
                    p = backup;
                } else if p.loops.is_empty() {
                    warn.push(format!("{}: Einstich mit diesen Maßen nicht möglich", op.name));
                    p = backup;
                }
            }
            if let Some(rl) = op.relief.as_ref().filter(|_| relief_ops) {
                let (a, b) = rl.range();
                // ungültige Werte (z. B. beim Tippen) dürfen das Profil nicht zerstören
                let backup = p.clone();
                let bad_d = if rl.internal { rl.d / 2.0 <= rl.surf_r + 1e-3 } else { rl.d / 2.0 >= rl.surf_r - 1e-3 || rl.d <= 0.0 };
                if bad_d {
                    warn.push(format!("{}: Freistich-Ø {} passt nicht zur Fläche Ø{}", op.name, rl.d, 2.0 * rl.surf_r));
                } else if rl.w <= 0.05 || rl.w > (rl.surf_z2 - rl.surf_z1).abs() + 1e-6 {
                    warn.push(format!("{}: Freistich-Breite {} passt nicht auf die Fläche (Länge {:.2})", op.name, rl.w, (rl.surf_z2 - rl.surf_z1).abs()));
                } else if let Err(e) = p.insert_groove(rl.surf_r, a, b, rl.d / 2.0, rl.r, Some((a, rl.angle))) {
                    warn.push(format!("{}: {}", op.name, e));
                    p = backup;
                } else if p.loops.is_empty() {
                    warn.push(format!("{}: Freistich mit diesen Maßen nicht möglich", op.name));
                    p = backup;
                }
            }
            if let Some(t) = op.thread.as_ref().filter(|t| t.taper > 0.0) {
                // Kegelgewinde: Fläche als Kegel, großes Ende am Gewindeende
                let internal = op.kind == LOpKind::GewindeInnen;
                let l = (t.z_b - t.z_a).abs();
                let dr = t.taper / 2.0 * l * if internal { -1.0 } else { 1.0 };
                if let Err(e) = p.insert_taper(t.surf_r, t.z_a, t.z_b, dr) {
                    warn.push(format!("{}: {}", op.name, e));
                }
            }
            if let Some(t) = &op.thread {
                // alter, im Gewinde eingebauter Freistich – nur wenn kein eigener Freistich-Schritt passt
                let own = self.ops.iter().any(|o| o.enabled && o.relief.as_ref().map_or(false, |rl| rl.matches(t)));
                if t.relief && !own {
                    let (z1, z2) = relief_range(t);
                    if let Err(e) = p.insert_groove(t.surf_r, z1, z2, t.relief_d / 2.0, t.relief_r, Some((z1, t.relief_angle))) {
                        warn.push(format!("{}: {}", op.name, e));
                    }
                }
            }
        }
        // Kanten brechen zuletzt (auch an Freistich und Gewindeanfang)
        if self.edge_break > 0.0 {
            p.break_edges(self.edge_break);
        }
        (p, warn)
    }
    /// Bohrtiefe (voller Ø) der mittigen Bohrung in dieser Aufspannung; durchgehend: Teil + Aufmaß + 1 mm
    pub fn auto_drill_depth(&self, setup: u8) -> Option<f64> {
        self.auto_drill_depth_for(setup, 0.01, 0.0, true)
    }
    /// Automatische Bohrtiefe (voller Ø) für einen Bohrer mit Radius `r` und Spitzenlänge `tip`:
    /// so tief, wie die Bohrung im Teil mindestens so groß wie der Bohrer ist, und die Spitze
    /// bleibt in der Bohrung (`over` = Spitze darf über den Grund hinaus, z. B. damit die Bohrstange bis zum Grund kommt).
    pub fn auto_drill_depth_for(&self, setup: u8, r: f64, tip: f64, over: bool) -> Option<f64> {
        let prof = self.machine_profile(setup);
        let index = EdgeIndex::new(&prof.loops, 1.0);
        let l = self.length();
        let z_lim = self.z_split(setup);
        let r = r.max(0.01);
        // ist der Kreisring 0..rr bei z frei (keine Wand)?
        let free = |z: f64, rr: f64| -> bool {
            let n = ((rr / 0.25).ceil() as usize).max(1);
            (0..=n).all(|k| !index.inside(P::new(z, (rr * k as f64 / n as f64 - 0.01).max(0.005))))
        };
        if !free(-0.05, 0.01) {
            return None;
        }
        // 1) voller Ø: so weit, wie die Bohrung im Teil mindestens Bohrer-Ø hat
        let dz = 0.05;
        let mut z = 0.0;
        while z > -l - 1e-9 && free(z - dz, r) {
            z -= dz;
        }
        if z <= -l + dz + 1e-9 {
            // durchgehend: bis hinter das Teil (bzw. die Trennlinie mit 1 mm Überlauf)
            let other = if setup == 1 { self.stock.face2 } else { 0.0 };
            let full = l + other + 1.0;
            return Some(((-z_lim + 1.0).min(full) * 100.0).round() / 100.0);
        }
        if z > -0.1 {
            // Bohrer größer als die Bohrung: wenigstens bis zum Grund der Mitte wäre falsch
            return None;
        }
        // Grenze genauer bestimmen
        let (mut a, mut b) = (z, z - dz);
        for _ in 0..20 {
            let m = 0.5 * (a + b);
            if free(m, r) {
                a = m;
            } else {
                b = m;
            }
        }
        let mut d = ((-a) * 100.0 + 1e-6).round() / 100.0;
        if !over && tip > 0.0 {
            // 2) die Spitze (Kegel) muss ebenfalls in der Bohrung bleiben
            let tip_fits = |d: f64| -> bool {
                let n = ((tip / 0.1).ceil() as usize).max(2);
                (1..=n).all(|k| {
                    let t = k as f64 / n as f64;
                    free(-d - tip * t, (r * (1.0 - t)).max(0.01))
                })
            };
            if !tip_fits(d) {
                let (mut lo, mut hi) = (0.0, d);
                for _ in 0..30 {
                    let m = 0.5 * (lo + hi);
                    if tip_fits(m) {
                        lo = m;
                    } else {
                        hi = m;
                    }
                }
                d = (lo * 100.0).floor() / 100.0;
            }
            if d <= 0.0 {
                return None;
            }
        }
        Some(d)
    }
    /// Bezugsflächen (Planflächen) in Teilekoordinaten mit Beschreibung
    pub fn ref_faces(&self) -> Vec<(f64, String)> {
        let (prof, _) = self.effective_with(false);
        let mut v: Vec<(f64, String)> = vec![(0.0, "Stirnfläche (Z0)".into())];
        for sg in prof.segs.iter().filter(|s| matches!(s.kind, crate::profile::SegKind::Line) && (s.a.x - s.b.x).abs() < 1e-6 && !s.axis) {
            let z = (sg.a.x * 1000.0).round() / 1000.0;
            if v.iter().any(|x| (x.0 - z).abs() < 1e-3) {
                continue;
            }
            let (r1, r2) = (sg.a.y.min(sg.b.y), sg.a.y.max(sg.b.y));
            let name = if (z + self.length()).abs() < 1e-3 {
                "Rückseite".to_string()
            } else {
                format!("Absatz Ø{:.1} / Ø{:.1}", 2.0 * r1, 2.0 * r2)
            };
            v.push((z, format!("{} bei {:.2} mm", name, -z)));
        }
        v.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        v
    }
    /// Abstechen: rechte Schneidenkante (Teileseite) in Maschinen-Z
    pub fn part_off_edge(&self, op: &LOp, setup: u8) -> f64 {
        match op.part_pos {
            Some(pr) => self.to_machine(setup, pr.z()),
            None => {
                let other_face = if setup == 1 { self.stock.face2 } else { 0.0 };
                -self.length() - other_face - op.depth.min(0.0).abs()
            }
        }
    }
    /// Profil in Maschinenkoordinaten einer Aufspannung
    pub fn machine_profile(&self, setup: u8) -> Profile {
        let (p, _) = self.effective();
        let (z0, s) = self.setup_xf(setup);
        p.transformed(z0, s)
    }
    /// Trennlinie (Maschinen-Z) der Aufspannung
    pub fn z_split(&self, setup: u8) -> f64 {
        let l = self.length();
        if setup == 1 {
            -self.split.clamp(0.0, l)
        } else {
            -(l - self.split.clamp(0.0, l))
        }
    }
    /// Lage der Backen-Stirnseite (Maschinen-Z), falls Ausspannlänge gesetzt
    /// Rohteil-Länge: eingetragen (mindestens Teil + Aufmaße) oder automatisch inkl. 15 mm Spannlänge
    pub fn stock_len(&self) -> f64 {
        let min = self.length() + self.stock.face1 + self.stock.face2;
        if self.stock.length > 0.0 {
            self.stock.length.max(min)
        } else {
            min.max(self.stickout_need(1) + self.stock.face1 + 15.0)
        }
    }
    /// nötige Ausspannlänge: Platz bis zur Trennlinie bzw. zum Abstechen
    fn stickout_need(&self, setup: u8) -> f64 {
        let l = self.length();
        let split = self.split.clamp(0.0, l);
        // Backen direkt hinter der Trennlinie (nur der Sicherheitsabstand zum Futter dazwischen)
        let gap = self.chuck.clearance;
        // Schritte, die über die Trennlinie hinaus bearbeiten, brauchen mehr Ausspannlänge
        let beyond = self.ops.iter().filter(|o| o.enabled && o.setup == setup && o.past_split && o.z_stop > 0.0).map(|o| o.z_stop.min(l)).fold(0.0, f64::max);
        if beyond > 0.0 {
            let normal = if setup == 1 { split } else { l - split };
            if beyond > normal {
                return beyond + gap;
            }
        }
        if setup == 1 {
            let parts: Vec<&LOp> = self.ops.iter().filter(|o| o.enabled && o.setup == 1 && o.kind == LOpKind::Abstechen).collect();
            let w = parts.iter().filter_map(|o| self.tool(o.tool_id)).map(|t| t.width).fold(0.0, f64::max);
            if parts.is_empty() {
                split + gap
            } else {
                l + self.stock.face2 + w + gap
            }
        } else {
            (l - split) + gap
        }
    }
    /// Ausspannlänge: eingetragen oder automatisch (so kurz wie möglich, so lang wie nötig)
    pub fn stickout_eff(&self, setup: u8) -> f64 {
        let i = (setup.clamp(1, 2) - 1) as usize;
        if self.stickout[i] > 0.0 {
            return self.stickout[i];
        }
        let need = self.stickout_need(setup);
        // mindestens 10 mm in den Backen lassen
        if setup == 1 {
            need.min(self.stock_len() - self.stock.face1 - 10.0).max(5.0)
        } else {
            need.min(self.length() + self.stock.face2 - 10.0).max(5.0)
        }
    }
    pub fn stickout_auto(&self, setup: u8) -> bool {
        self.stickout[(setup.clamp(1, 2) - 1) as usize] <= 0.0
    }
    /// Maschinen-Z (Stirnfläche Fertigteil = 0) des gewählten Nullpunkts in Aufspannung `setup`
    pub fn zero_z(&self, setup: u8) -> f64 {
        match self.zero.mode {
            LZeroMode::Fertigteil => 0.0,
            LZeroMode::Rohteil => {
                if setup == 1 {
                    self.stock.face1
                } else {
                    self.stock.face2
                }
            }
            LZeroMode::Futter => self.jaw_z(setup).unwrap_or(0.0),
            LZeroMode::Frei => self.zero.shift,
        }
    }
    pub fn jaw_z(&self, setup: u8) -> Option<f64> {
        if self.length() <= 0.0 {
            return None;
        }
        Some(-self.stickout_eff(setup))
    }
    /// Bearbeitungsgrenze links (Maschinen-Z): Trennlinie bzw. Futter + Sicherheitsabstand
    pub fn z_limit(&self, setup: u8) -> f64 {
        let mut z = self.z_split(setup);
        if let Some(j) = self.jaw_z(setup) {
            z = z.max(j + self.chuck.clearance);
        }
        z
    }
}

/// Bereich des Freistichs in Teilekoordinaten: am Gewindeende (z_b), Richtung weg vom Start.
/// Ragt er über die Fläche hinaus, wird er an das Flächenende geschoben.
pub fn relief_range(t: &ThreadOp) -> (f64, f64) {
    let dir = (t.z_b - t.z_a).signum();
    let (lo, hi) = (t.surf_z1.min(t.surf_z2), t.surf_z1.max(t.surf_z2));
    let mut a = t.z_b;
    let mut b = t.z_b + dir * t.relief_w;
    if hi - lo > 1e-6 {
        if dir < 0.0 && b < lo {
            b = lo;
            a = lo + t.relief_w;
        }
        if dir > 0.0 && b > hi {
            b = hi;
            a = hi - t.relief_w;
        }
    }
    (a, b)
}

/// Gewindetiefen
/// Spitzenspiel der Trapezgewinde (DIN 103)
fn trapez_play(p: f64) -> f64 {
    if p <= 1.5 {
        0.15
    } else if p <= 5.0 {
        0.25
    } else if p <= 12.0 {
        0.5
    } else {
        1.0
    }
}

/// Kern-Ø: außen am Gewindegrund, innen das Kernloch
pub fn thread_core_d(t: &ThreadOp, internal: bool) -> f64 {
    if !internal {
        t.major - 2.0 * thread_depth(t, false)
    } else if t.angle < 45.0 {
        t.major - t.pitch
    } else if t.angle < 57.5 {
        t.major - 1.2806 * t.pitch
    } else {
        t.major - 1.0825 * t.pitch
    }
}

/// Steigung wurde von `p0` geändert: die Tiefe bleibt, wie sie war (statt mit der Steigung mitzuwachsen)
pub fn keep_depth(t: &mut ThreadOp, internal: bool, p0: f64) {
    if t.depth <= 0.0 && (t.pitch - p0).abs() > 1e-9 {
        let p = std::mem::replace(&mut t.pitch, p0);
        let h = thread_depth(t, internal);
        t.pitch = p;
        t.depth = (h * 1000.0).round() / 1000.0;
    }
}

/// Tiefe nach Norm für Steigung und Flankenwinkel
pub fn norm_depth(t: &ThreadOp, internal: bool) -> f64 {
    thread_depth(&ThreadOp { depth: 0.0, ..t.clone() }, internal)
}

pub fn thread_depth(t: &ThreadOp, internal: bool) -> f64 {
    if t.depth > 0.0 {
        return t.depth;
    }
    let p = t.pitch;
    if t.angle < 45.0 {
        // Trapez / ACME
        0.5 * p + trapez_play(p)
    } else if t.angle < 57.5 {
        0.6403 * p
    } else if internal {
        0.5413 * p
    } else {
        0.6134 * p
    }
}

pub fn relief_defaults(t: &mut ThreadOp, internal: bool) {
    // passende Form zur Seite
    t.relief_kind = match (t.relief_kind, internal) {
        (ReliefKind::A | ReliefKind::B, true) => ReliefKind::C,
        (ReliefKind::C | ReliefKind::D, false) => ReliefKind::A,
        (k, _) => k,
    };
    if t.relief_kind == ReliefKind::Eigen {
        if t.relief_w <= 0.0 {
            let (dg, g2, _, r) = relief_din(if internal { ReliefKind::C } else { ReliefKind::A }, t.major, t.pitch);
            t.relief_d = dg;
            t.relief_w = g2;
            t.relief_r = r;
        }
        return;
    }
    let (dg, g2, _, r) = relief_din(t.relief_kind, t.major, t.pitch);
    t.relief_d = dg;
    t.relief_w = g2;
    t.relief_r = r;
    t.relief_angle = 30.0;
}

/// Länge der schrägen Flanke des Freistichs (in z)
pub fn relief_slope_len(t: &ThreadOp) -> f64 {
    let depth = (t.surf_r - t.relief_d / 2.0).abs();
    if t.relief_angle > 0.5 && t.relief_angle < 89.5 {
        (depth / t.relief_angle.to_radians().tan()).min(t.relief_w * 0.95)
    } else {
        0.0
    }
}

/// Steigung (Weg je Umdrehung = Steigung × Gänge) und Teilung
pub fn thread_lead(t: &ThreadOp) -> f64 {
    t.pitch * t.starts.max(1) as f64
}

// ---------------------------------------------------------------------------
// Werkzeugwege
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum LMv {
    Rapid(P),
    Feed(P, f64),
    /// G33: Ziel, Steigung
    Thread(P, f64),
    Comment(String),
    Tool(LTool),
    /// Drehzahl, Linkslauf, Kühlmittel
    Spindle(f64, bool, bool),
    SpindleOff,
    OpStart(usize),
    /// nur Drehzahl ändern (Spindel läuft schon)
    Speed(f64),
    /// G96 an: vc, max. Drehzahl
    Css(f64, f64),
    /// G97: zurück auf feste Drehzahl
    CssOff(f64),
    /// Programmhalt mit Hinweis (M0)
    Pause(String),
}

pub struct LEm {
    pub mv: Vec<LMv>,
    pub pos: P,
    /// Durchgänge je Schritt: (Schritt, Anzahl, Zustellung je Durchgang, gesamter Abtrag radial bzw. in Z)
    pub passes: Vec<(usize, u32, f64, f64)>,
}

impl LEm {
    fn note_passes(&mut self, n: usize, step: f64, total: f64) {
        if let Some(oi) = self.mv.iter().rev().find_map(|m| if let LMv::OpStart(i) = m { Some(*i) } else { None }) {
            self.passes.push((oi, n as u32, step, total));
        }
    }
    fn rapid(&mut self, p: P) {
        if p.dist(self.pos) > 1e-9 {
            self.mv.push(LMv::Rapid(p));
            self.pos = p;
        }
    }
    fn feed(&mut self, p: P, f: f64) {
        if p.dist(self.pos) > 1e-9 {
            self.mv.push(LMv::Feed(p, f));
            self.pos = p;
        }
    }
    fn comment(&mut self, s: String) {
        self.mv.push(LMv::Comment(s));
    }
}

/// Hüllkurve: für z (nach links abnehmend) die Bahn der Schneidenmitte, die das Werkzeug erreichen kann.
/// outer=true: Außen (max r), sonst innen (min r).
struct Envelope {
    zs: Vec<f64>,
    rs: Vec<f64>,
}

impl Envelope {
    fn build(region: &[Vec<P>], z_hi: f64, z_lo: f64, outer: bool, plunge_deg: f64, step: f64) -> Envelope {
        Self::build_dir(region, z_hi, z_lo, outer, plunge_deg, step, false, None)
    }

    /// `reverse`: Stützstellen von z_lo nach z_hi (Fahrt Richtung Stirnseite).
    /// `wall`: am Startpunkt steht Material bis zu dieser Höhe (Bahn muss von oben kommen).
    #[allow(clippy::too_many_arguments)]
    fn build_dir(region: &[Vec<P>], z_hi: f64, z_lo: f64, outer: bool, plunge_deg: f64, step: f64, reverse: bool, wall: Option<f64>) -> Envelope {
        // Stützstellen: Raster + alle Eckpunkte
        let mut zs: Vec<f64> = Vec::new();
        let n = (((z_hi - z_lo) / step).ceil() as usize).min(200000);
        for i in 0..=n {
            zs.push(z_hi - (z_hi - z_lo) * i as f64 / n.max(1) as f64);
        }
        for l in region {
            for p in l {
                if p.x <= z_hi && p.x >= z_lo {
                    zs.push(p.x);
                    zs.push(p.x + 1e-6);
                    zs.push(p.x - 1e-6);
                }
            }
        }
        zs.retain(|z| *z <= z_hi + 1e-12 && *z >= z_lo - 1e-12);
        zs.sort_by(|a, b| b.partial_cmp(a).unwrap());
        zs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        if reverse {
            zs.reverse();
        }
        let rand = Rand::new(region);
        let mut rs = Vec::with_capacity(zs.len());
        let k = plunge_deg.clamp(0.0, 89.0).to_radians().tan();
        let mut prev: Option<(f64, f64)> = wall.and_then(|w| zs.first().map(|z| (*z, w)));
        for &z in &zs {
            let raw = rand.at(z, outer);
            let mut r = match raw {
                Some(v) => v,
                None => {
                    if outer {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    }
                }
            };
            if let Some((pz, pr)) = prev {
                let dz = (pz - z).abs();
                if outer {
                    if pr.is_finite() {
                        r = r.max(pr - dz * k);
                    }
                } else if pr.is_finite() {
                    r = r.min(pr + dz * k);
                }
            }
            rs.push(r);
            prev = Some((z, r));
        }
        Envelope { zs, rs }
    }
    /// Wert an beliebiger Stelle z (linear zwischen Stützstellen)
    fn at(&self, z: f64) -> f64 {
        let n = self.zs.len();
        if n == 0 {
            return f64::NEG_INFINITY;
        }
        let asc = n > 1 && self.zs[n - 1] > self.zs[0];
        // binäre Suche auf (auf- oder absteigend) sortierten zs
        let (mut lo, mut hi) = (0usize, n - 1);
        let before = |a: f64, b: f64| if asc { a < b } else { a > b };
        if !before(self.zs[0], z) && (self.zs[0] - z).abs() > 1e-12 {
            return self.rs[0];
        }
        if before(self.zs[n - 1], z) {
            return self.rs[n - 1];
        }
        while hi - lo > 1 {
            let m = (lo + hi) / 2;
            if before(self.zs[m], z) {
                lo = m;
            } else {
                hi = m;
            }
        }
        let (z0, z1, r0, r1) = (self.zs[lo], self.zs[hi], self.rs[lo], self.rs[hi]);
        if !r0.is_finite() || !r1.is_finite() || (z1 - z0).abs() < 1e-12 {
            return r1.max(r0);
        }
        r0 + (r1 - r0) * (z - z0) / (z1 - z0)
    }

    /// erste Stelle (von rechts), an der die Bahn die Höhe `c` erreicht (außen: r >= c)
    fn first_block(&self, c: f64, outer: bool) -> Option<f64> {
        for i in 0..self.zs.len() {
            let r = self.rs[i];
            let blocked = if outer { r >= c } else { r <= c };
            if blocked {
                if i == 0 || !self.rs[i - 1].is_finite() {
                    return Some(self.zs[i]);
                }
                // linear interpolieren
                let (z0, r0) = (self.zs[i - 1], self.rs[i - 1]);
                let (z1, r1) = (self.zs[i], r);
                if (r1 - r0).abs() < 1e-12 {
                    return Some(z1);
                }
                let t = ((c - r0) / (r1 - r0)).clamp(0.0, 1.0);
                return Some(z0 + (z1 - z0) * t);
            }
        }
        None
    }
    fn path(&self) -> Vec<P> {
        let v: Vec<P> = self.zs.iter().zip(self.rs.iter()).filter(|(_, r)| r.is_finite()).map(|(z, r)| P::new(*z, *r)).collect();
        simplify(&v, false, 0.0005)
    }
}

/// Bahn (Schneidenmitte) ohne die ausgenommenen Z-Bereiche (Maschinen-Z, um `pad` vergrößert) – in Stücken
fn split_excluded(path: &[P], excl: &[(f64, f64)], pad: f64) -> Vec<Vec<P>> {
    let inside = |z: f64| excl.iter().any(|(a, b)| z > a.min(*b) - pad && z < a.max(*b) + pad);
    let mut out: Vec<Vec<P>> = Vec::new();
    let mut cur: Vec<P> = Vec::new();
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        // fein unterteilen, damit Grenzen sauber getroffen werden
        let n = ((a.dist(b) / 0.05).ceil() as usize).clamp(1, 4000);
        for k in 0..=n {
            if k == 0 && !cur.is_empty() {
                continue;
            }
            let q = a.lerp(b, k as f64 / n as f64);
            if inside(q.x) {
                if cur.len() >= 2 {
                    out.push(simplify(&cur, false, 0.0005));
                }
                cur.clear();
            } else {
                cur.push(q);
            }
        }
    }
    if cur.len() >= 2 {
        out.push(simplify(&cur, false, 0.0005));
    }
    out
}

/// Stelle, an der die Hülle zwischen Stützstelle i-1 und i die Höhe c kreuzt
fn cross_z(env: &Envelope, i: usize, c: f64) -> f64 {
    if i == 0 || i >= env.zs.len() {
        return env.zs[i.min(env.zs.len() - 1)];
    }
    let (z0, r0, z1, r1) = (env.zs[i - 1], env.rs[i - 1], env.zs[i], env.rs[i]);
    if !r0.is_finite() || !r1.is_finite() || (r1 - r0).abs() < 1e-12 {
        return z1;
    }
    let t = ((c - r0) / (r1 - r0)).clamp(0.0, 1.0);
    z0 + (z1 - z0) * t
}

/// Bereiche (Indizes), in denen die Hülle unter der Höhe c liegt
fn cut_intervals(env: &Envelope, c: f64, allow: &dyn Fn(f64) -> bool) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut start: Option<usize> = None;
    for i in 0..env.zs.len() {
        let cut = env.rs[i] < c - 1e-9 && allow(env.zs[i]);
        match (start, cut) {
            (None, true) => start = Some(i),
            (Some(s0), false) => {
                v.push((s0, i - 1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s0) = start {
        v.push((s0, env.zs.len() - 1));
    }
    v
}

/// Außen drehen (Schruppen in Ebenen bzw. Schlichten entlang der Kontur).
/// Vorwärts = Richtung Futter (rechter Meißel), rückwärts = Richtung Stirnseite (linker Meißel),
/// neutrale Meißel machen beides. Taschen werden von oben mit dem Abtauchwinkel angefahren.
#[allow(clippy::too_many_arguments)]
fn outer_turn(
    em: &mut LEm,
    region: &[Vec<P>],
    tool: &LTool,
    op: &LOp,
    rough: bool,
    doc: f64,
    f: f64,
    stock_r: f64,
    face_allow: f64,
    z_lim: f64,
    clear_z: f64,
    warnings: &mut Vec<String>,
    z_top: Option<f64>,
    safe_r: f64,
    rest0: Option<&RestR>,
    p_bore: f64,
) {
    let rn = tool.nose_r.max(0.0);
    let allow = op.allowance.max(0.0);
    let dir = if rough && op.kind == LOpKind::SchruppenAussen { op.rough_dir } else { RoughDir::Laengs };
    let grown = offset_region(region, -(rn + allow), 0.002);
    if grown.is_empty() {
        return;
    }
    let mut z_hi = grown.iter().flatten().map(|q| q.x).fold(f64::NEG_INFINITY, f64::max).max(0.0);
    if let Some(zt) = z_top {
        z_hi = z_hi.min(zt);
    }
    let off = tool.nose_offset();
    let tip = |c: P| P::new(c.x - off.x, c.y - off.y);
    let fwd = tool.can(true);
    let rev = tool.can(false);
    if !fwd && !rev {
        warnings.push(format!("{}: Werkzeug kann nicht längs drehen", op.name));
        return;
    }
    let top = stock_r + rn;
    let safe = top + 1.0;
    let pf = tool.plunge_dir(true).max(0.0);
    let pr = tool.plunge_dir(false).max(0.0);
    // Schneidenmittelpunkt bleibt rn vor der Grenze -> die Schneide endet genau an Trennlinie/Futtergrenze
    let z_lim = z_lim + rn;
    let mut env_f = Envelope::build_dir(&grown, z_hi, z_lim, true, pf, 0.05, false, None);
    let mut env_r = Envelope::build_dir(&grown, z_hi, z_lim, true, pr, 0.05, true, Some(top));
    // Schruppen: ausgenommene Flächen bleiben stehen (Hülle dort auf Rohteilhöhe)
    if rough && !op.excl_m.is_empty() {
        let inside = |z: f64| op.excl_m.iter().any(|(a, b)| z > a.min(*b) - rn - 1e-9 && z < a.max(*b) + rn + 1e-9);
        for env in [&mut env_f, &mut env_r] {
            for k in 0..env.zs.len() {
                if inside(env.zs[k]) && env.rs[k].is_finite() {
                    env.rs[k] = env.rs[k].max(top);
                }
            }
        }
    }
    // Anfahren über alles, was zwischen Stirn und Bearbeitungsbereich liegt
    let approach = (safe_r + rn + 1.0).max(safe) - off.y;
    if z_top.is_some() {
        if em.pos.y < approach {
            em.rapid(P::new(em.pos.x, approach));
        }
        em.rapid(P::new(tip(P::new(z_hi, 0.0)).x, approach));
    }
    // noch vorhandenes Material (Schneidenmitte-Koordinaten): Rückzug nur so weit wie nötig, nicht bis zum Rohteil-Ø
    let zs_start = face_allow + rn + 1.0;
    let mut remain = RestR::new(z_lim - rn - 3.0, zs_start + 3.0, top);
    if let Some(r0) = rest0 {
        for i in 0..remain.r.len() {
            let z = remain.z0 + i as f64 * remain.dz;
            remain.r[i] = (r0.max_in(z - rn, z + rn) + rn).min(top);
        }
    }
    let (ox0, ox1) = {
        let o = tool.outline();
        let a = o.iter().map(|q| q.x).fold(0.0, f64::min);
        let b = o.iter().map(|q| q.x).fold(0.0, f64::max);
        (a - off.x, b - off.x)
    };
    // Schneidenmitte-Höhe, auf der man von z1 nach z2 fahren kann (Platte reicht ox0..ox1 um die Spitze)
    let clear_y = |remain: &RestR, z1: f64, z2: f64| -> f64 { (remain.max_in(z1.min(z2) + ox0 - 0.5, z1.max(z2) + ox1 + 0.5) + 1.0).min(safe) };
    let lift = |em: &mut LEm, y: f64| {
        if em.pos.y < y - off.y - 1e-9 {
            em.rapid(P::new(em.pos.x, y - off.y));
        }
    };
    // Planschruppen: nur bis hierher ist geräumt
    let mut z_plan = f64::NEG_INFINITY;
    if rough && dir == RoughDir::Plan {
        // Scheibe für Scheibe von der Stirn nach links, jeweils von außen bis auf die Kontur.
        // Nach innen nur so weit wie der größte Ø rechts davon (sonst stünde rechts noch Material).
        if !fwd {
            warnings.push(format!("{}: Planschruppen braucht einen rechten Drehmeißel", op.name));
            return;
        }
        let mut lim = vec![f64::NEG_INFINITY; env_f.zs.len()];
        let mut m = f64::NEG_INFINITY;
        for k in 0..env_f.zs.len() {
            if env_f.rs[k].is_finite() {
                m = m.max(env_f.rs[k]);
            }
            lim[k] = m;
        }
        let end = lim.iter().position(|r| *r >= top - 0.02).unwrap_or(lim.len());
        let z_last = if end == 0 { z_hi } else { env_f.zs[end - 1] };
        z_plan = z_last;
        let z_first = (face_allow + rn).max(z_hi);
        let span = z_first - z_last;
        let n = (span / doc - 1e-6).ceil().max(1.0) as usize;
        em.note_passes(n, span / n as f64, span);
        let hold = if p_bore > 0.0 { p_bore - 0.5 + rn } else { rn * 0.0 };
        for k in 1..=n {
            let z = z_first - span * k as f64 / n as f64;
            // größter Ø von der Stirn bis hierher
            let i = env_f.zs.partition_point(|x| *x > z + 1e-9).min(env_f.zs.len() - 1);
            let mut r = lim[i].max(hold);
            if z > z_hi - 1e-6 {
                r = hold;
            }
            let have = remain.max_in(z, z + span / n as f64);
            if have < r + 0.02 {
                continue;
            }
            let zc = em.pos.x + off.x;
            let y = clear_y(&remain, zc, z).max(r + 0.5);
            lift(em, y);
            // erst waagrecht hinüber, dann hinunter
            em.rapid(P::new(tip(P::new(z, y)).x, em.pos.y));
            em.rapid(tip(P::new(z, (have + 0.5).min(y))));
            em.feed(tip(P::new(z, r)), f);
            em.feed(tip(P::new(z + 0.3, r + 0.3)), f);
            for i in remain.idx(z).max(0) as usize..remain.r.len() {
                remain.r[i] = remain.r[i].min(r.max(0.0));
            }
        }
        if end == 0 {
            warnings.push(format!("{}: der größte Ø liegt gleich an der Stirn – Planschruppen bringt hier nichts, „Längs“ nehmen", op.name));
            em.rapid(P::new(clear_z.max(em.pos.x), em.pos.y));
            return;
        }
        if end < lim.len() && env_f.rs[end..].iter().any(|r| r.is_finite() && *r < top - 0.1) {
            warnings.push(format!("{}: hinter der Schulter bei Z{} bleibt Material stehen – dort mit einem weiteren Schritt schruppen", op.name, fmt_n((z_last * 10.0).round() / 10.0)));
        }
    } else if rough && dir == RoughDir::Laengs {
        let mut min_r = f64::INFINITY;
        if fwd {
            min_r = min_r.min(env_f.rs.iter().copied().filter(|r| r.is_finite()).fold(f64::INFINITY, f64::min));
        }
        if rev {
            min_r = min_r.min(env_r.rs.iter().copied().filter(|r| r.is_finite()).fold(f64::INFINITY, f64::min));
        }
        // 1) alle Schnitte je Ebene sammeln
        struct Cut {
            lvl: usize,
            c: f64,
            fwd: bool,
            i0: usize,
            i1: usize,
            zlo: f64,
            zhi: f64,
        }
        let mut cuts: Vec<Cut> = Vec::new();
        // Abtrag gleichmäßig aufteilen: so viele Durchgänge wie nötig, alle gleich tief (höchstens doc).
        // Maßgeblich ist der kleinste Ø auf dem Teil (nicht der Bogen vor der Stirnfläche).
        let mut doc = doc;
        {
            let mut m = f64::INFINITY;
            for (on, env) in [(fwd, &env_f), (rev, &env_r)] {
                if on {
                    for k in 0..env.zs.len() {
                        if env.zs[k] <= z_hi - (rn + allow) - 0.3 && env.rs[k].is_finite() {
                            m = m.min(env.rs[k]);
                        }
                    }
                }
            }
            let total = top - m.max(0.0);
            if op.kind == LOpKind::SchruppenAussen && total.is_finite() && total > 0.02 && doc > 0.0 {
                let n = ((total / doc - 1e-6).ceil() as usize).max(1);
                doc = total / n as f64 - 2e-5 / n as f64;
                em.note_passes(n, total / n as f64, total);
            }
        }
        let mut c = top - doc;
        let mut lvl = 0usize;
        while c > min_r + 1e-6 && c > -rn && lvl < 3000 {
            for (dir_fwd, env) in [(true, &env_f), (false, &env_r)] {
                if (dir_fwd && !fwd) || (!dir_fwd && !rev) {
                    continue;
                }
                let allow_fn = |z: f64| -> bool { dir_fwd || !fwd || env_f.at(z) >= c - 1e-9 };
                for (i0, i1) in cut_intervals(env, c, &allow_fn) {
                    let z_end = if i1 + 1 < env.zs.len() { cross_z(env, i1 + 1, c) } else { env.zs[i1] };
                    let z_beg = if dir_fwd && i0 == 0 { zs_start } else { env.zs[i0] };
                    cuts.push(Cut { lvl, c, fwd: dir_fwd, i0, i1, zlo: z_beg.min(z_end), zhi: z_beg.max(z_end) });
                }
            }
            c -= doc;
            lvl += 1;
        }
        // 2) Baum: jeder Schnitt hängt am überlappenden Schnitt der Ebene darüber
        let n_c = cuts.len();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n_c];
        let mut roots = Vec::new();
        for i in 0..n_c {
            let mut best: Option<(f64, usize)> = None;
            if cuts[i].lvl > 0 {
                for j in 0..i {
                    if cuts[j].lvl + 1 != cuts[i].lvl {
                        continue;
                    }
                    let ov = cuts[i].zhi.min(cuts[j].zhi) - cuts[i].zlo.max(cuts[j].zlo);
                    if ov > -1e-6 && best.map_or(true, |b| ov > b.0) {
                        best = Some((ov, j));
                    }
                }
            }
            match best {
                Some((_, j)) => children[j].push(i),
                None => roots.push(i),
            }
        }
        // 3) Tiefe zuerst: einen Bereich fertig schruppen, dann den nächsten
        let mut order = Vec::with_capacity(n_c);
        let mut stack: Vec<usize> = roots.into_iter().rev().collect();
        while let Some(i) = stack.pop() {
            order.push(i);
            for &ch in children[i].iter().rev() {
                stack.push(ch);
            }
        }
        for i in order {
            let Cut { c, fwd: dir_fwd, i0, i1, .. } = cuts[i];
            let env = if dir_fwd { &env_f } else { &env_r };
            let dsign = if dir_fwd { -1.0 } else { 1.0 };
            let z_end = if i1 + 1 < env.zs.len() { cross_z(env, i1 + 1, c) } else { env.zs[i1] };
            let zc_now = em.pos.x + off.x;
            // wo steht auf dieser Höhe noch etwas? (nach vorherigen Schritten, bei Stufen)
            let (zl, zr) = if dir_fwd && i0 == 0 { (z_end, zs_start) } else { (z_end.min(env.zs[i0]), z_end.max(env.zs[i0])) };
            let (ka, kb) = (remain.idx(zl).max(0), remain.idx(zr).min(remain.r.len() as isize - 1));
            let hot = (ka..=kb).rev().find(|k| remain.r[*k as usize] > c + 0.02).map(|k| remain.z0 + k as f64 * remain.dz);
            let Some(z_hot) = hot else { continue };
            if dir_fwd && i0 == 0 && z_hot + 1.5 < zs_start && z_hot + 1.0 > z_end {
                // davor ist schon frei: erst knapp vor dem Material ansetzen
                let za = z_hot + 1.0;
                let y = clear_y(&remain, zc_now, za).max(c + 0.5);
                lift(em, y);
                em.rapid(tip(P::new(za, y)));
                em.rapid(tip(P::new(za, c + 0.5)));
                em.feed(tip(P::new(za, c)), f);
                em.feed(tip(P::new(z_end, c)), f);
                em.feed(tip(P::new(z_end + 0.5, c + 0.5)), f);
                remain.cut(P::new(za, c), P::new(z_end, c));
                let zc = em.pos.x + off.x;
                lift(em, clear_y(&remain, zc, zc).max(c + 0.5));
                continue;
            }
            if dir_fwd && i0 == 0 {
                // offen zur Stirnseite: waagrecht anfahren
                if em.pos.y < tip(P::new(0.0, c + 0.5)).y - 1e-9 || em.pos.x < tip(P::new(zs_start, 0.0)).x - 1e-9 {
                    let y = clear_y(&remain, zc_now, zs_start).max(c + 0.5);
                    lift(em, y);
                    em.rapid(tip(P::new(zs_start, y)));
                }
                em.rapid(tip(P::new(zs_start, c + 0.5)));
                em.rapid(tip(P::new(zs_start, c)));
                em.feed(tip(P::new(z_end, c)), f);
                em.feed(tip(P::new(z_end + 0.5, c + 0.5)), f);
                remain.cut(P::new(zs_start, c), P::new(z_end, c));
                em.rapid(tip(P::new(zs_start, c + 0.5)));
                continue;
            }
            // Tasche: von oben entlang der Hülle eintauchen
            let mut j = i0;
            while j > 0 && env.rs[j - 1] < c + doc - 1e-9 {
                j -= 1;
            }
            let za = if j > 0 { cross_z(env, j, c + doc) } else { env.zs[0] };
            let ra = (c + doc).min(top);
            let y = clear_y(&remain, zc_now, za).max(ra + 0.3);
            lift(em, y);
            em.rapid(tip(P::new(za, y)));
            em.rapid(tip(P::new(za, ra + 0.3)));
            em.feed(tip(P::new(za, ra)), f);
            let mut prev = P::new(za, ra);
            for k in j..i0 {
                let r = env.rs[k].clamp(c, ra);
                let q = P::new(env.zs[k], r);
                em.feed(tip(q), f);
                remain.cut(prev, q);
                prev = q;
            }
            let z_in = cross_z(env, i0, c);
            em.feed(tip(P::new(z_in, c)), f);
            em.feed(tip(P::new(z_end, c)), f);
            remain.cut(prev, P::new(z_in, c));
            remain.cut(P::new(z_in, c), P::new(z_end, c));
            em.feed(tip(P::new(z_end - dsign * 0.5, c + 0.5)), f);
            // nur knapp über das Material dieses Bereichs, weiter fährt der nächste Schnitt
            let y = clear_y(&remain, em.pos.x + off.x, em.pos.x + off.x).max(c + 0.5);
            lift(em, y);
        }
    }
    // Konturschnitt / Schlichten
    if !rough || op.contour_pass {
        if fwd {
            let mut path: Vec<P> = env_f.path();
            if z_plan.is_finite() {
                path = path.into_iter().take_while(|q| q.x >= z_plan - 1e-6).collect();
            }
            if !rough && !op.finish_faces {
                path = keep_off_faces(&path, -1.0, 0.3, false);
            }
            // Stirnfläche mitschlichten: von der Mitte (bzw. Bohrung) nach außen, dann die Kontur entlang
            let mut from_front = false;
            if !rough && op.finish_faces && z_top.is_none() && path.len() >= 2 && (path[0].x - z_hi).abs() < 0.05 {
                let r_lo = grown.iter().flatten().filter(|q| q.x >= z_hi - 0.01).map(|q| q.y).fold(f64::INFINITY, f64::min).max(0.0);
                if r_lo.is_finite() && r_lo < path[0].y - 0.05 {
                    path.insert(0, P::new(path[0].x, r_lo));
                    from_front = true;
                }
            }
            // Schlichten mit Höchst-Schnitttiefe: liegt mehr Material auf der Kontur, vorher in
            // gleichmäßigen Stufen parallel zur Kontur abtragen (nur dort, wo noch Material ist)
            // ausgenommene Flächen (wie beim Teilen der Schlichtbahn um den Schneidenradius vergrößert)
            let excluded = |z: f64| op.excl_m.iter().any(|(a, b)| z > a.min(*b) - rn && z < a.max(*b) + rn);
            if !rough && op.fin_max > 0.05 && path.len() >= 2 && op.fin_strategy == FinStrategy::Achsparallel {
                // waagrechte Stufen bis knapp über die Schlichtbahn
                let zl = path.iter().map(|q| q.x).fold(f64::INFINITY, f64::min).max(z_lim);
                let zh = z_hi.min(path.iter().map(|q| q.x).fold(f64::NEG_INFINITY, f64::max));
                let path_at = |z: f64| -> f64 {
                    let mut r = f64::INFINITY;
                    for w in path.windows(2) {
                        let (a, b) = (w[0].x.min(w[1].x), w[0].x.max(w[1].x));
                        if z >= a - 1e-9 && z <= b + 1e-9 {
                            let y = if (w[1].x - w[0].x).abs() < 1e-9 { w[0].y.min(w[1].y) } else { w[0].y + (w[1].y - w[0].y) * (z - w[0].x) / (w[1].x - w[0].x) };
                            r = r.min(y);
                        }
                    }
                    r
                };
                if zh > zl + 0.1 {
                    let n = ((zh - zl) / 0.1).ceil() as usize;
                    let zs: Vec<f64> = (0..=n).map(|k| zh - (zh - zl) * k as f64 / n as f64).collect();
                    let pr: Vec<f64> = zs.iter().map(|&z| path_at(z)).collect();
                    let top = zs.iter().map(|&z| remain.max_in(z - 0.05, z + 0.05)).fold(f64::NEG_INFINITY, f64::max);
                    let pmin = pr.iter().copied().filter(|r| r.is_finite()).fold(f64::INFINITY, f64::min);
                    if top.is_finite() && pmin.is_finite() {
                        let mut c = top - op.fin_max;
                        let mut guard = 0;
                        let n_lv = (((top - pmin - 0.02) / op.fin_max).ceil().max(1.0)) as usize;
                        em.note_passes(n_lv, op.fin_max, top - pmin);
                        while c > pmin + 0.02 && guard < 400 {
                            guard += 1;
                            // Stücke auf dieser Höhe: Material darüber, Kontur darunter (mit 0,05 mm Abstand)
                            let mut k = 0;
                            while k < zs.len() {
                                let ok = |k: usize| pr[k] < c - 0.05 && !excluded(zs[k]) && remain.max_in(zs[k] - 0.05, zs[k] + 0.05) > c + 0.02;
                                if !ok(k) {
                                    k += 1;
                                    continue;
                                }
                                let k0 = k;
                                while k < zs.len() && ok(k) {
                                    k += 1;
                                }
                                let (za, zb) = (zs[k0], zs[k - 1]);
                                if za - zb < 0.15 {
                                    continue;
                                }
                                let y = clear_y(&remain, em.pos.x + off.x, za).max(c + op.fin_max + 0.5);
                                lift(em, y);
                                em.rapid(tip(P::new(za, y)));
                                em.rapid(tip(P::new(za, (c + op.fin_max + 0.3).min(y))));
                                em.feed(tip(P::new(za, c)), f);
                                em.feed(tip(P::new(zb, c)), f);
                                em.feed(tip(P::new(zb + 0.3, c + 0.5)), f);
                                remain.cut(P::new(za, c), P::new(zb, c));
                                let zc = em.pos.x + off.x;
                                lift(em, clear_y(&remain, zc, zc).max(c + 1.0));
                            }
                            c -= op.fin_max;
                        }
                    }
                }
            }
            let par = if dir == RoughDir::Kontur { doc } else if !rough && op.fin_strategy == FinStrategy::Konturparallel { op.fin_max } else { 0.0 };
            if par > 0.05 && path.len() >= 2 {
                let thick = path.iter().filter(|q| q.x <= z_hi + 1e-9 && !excluded(q.x)).map(|q| remain.max_in(q.x - 0.02, q.x + 0.02) - q.y).fold(0.0, f64::max);
                if thick <= par + 0.05 {
                    em.note_passes(1, thick, thick);
                }
                if thick > par + 0.05 {
                    let n = (thick / par).ceil() as usize;
                    em.note_passes(n, thick / n as f64, thick);
                    let step = thick / n as f64;
                    for k in (1..n).rev() {
                        let o = step * k as f64;
                        // weit draußen gröber: Der Abstand zum Teil ist viel größer als die Abweichung
                        let g = offset_region(region, -(rn + allow + o), 0.002 + 0.0005 * o);
                        if g.is_empty() {
                            continue;
                        }
                        let env_o = Envelope::build_dir(&g, z_hi, z_lim, true, pf, 0.05, false, None);
                        let po = env_o.path();
                        // nur Stücke mit Material darüber
                        let mut runs: Vec<Vec<P>> = Vec::new();
                        let mut cur: Vec<P> = Vec::new();
                        for w in po.windows(2) {
                            let nn = ((w[0].dist(w[1]) / 0.1).ceil() as usize).clamp(1, 2000);
                            for j in 0..=nn {
                                if j == 0 && !cur.is_empty() {
                                    continue;
                                }
                                let q = w[0].lerp(w[1], j as f64 / nn as f64);
                                if !excluded(q.x) && remain.max_in(q.x - 0.02, q.x + 0.02) > q.y + 0.02 {
                                    cur.push(q);
                                } else {
                                    if cur.len() >= 2 {
                                        runs.push(simplify(&cur, false, 0.0005));
                                    }
                                    cur.clear();
                                }
                            }
                        }
                        if cur.len() >= 2 {
                            runs.push(simplify(&cur, false, 0.0005));
                        }
                        for run in runs {
                            let first = run[0];
                            let y = clear_y(&remain, em.pos.x + off.x, first.x).max(first.y + 1.0);
                            lift(em, y);
                            em.rapid(tip(P::new(first.x + 0.5, y)));
                            em.rapid(tip(P::new(first.x + 0.5, first.y + 0.5)));
                            em.feed(tip(first), f);
                            for q in &run[1..] {
                                em.feed(tip(*q), f);
                            }
                            let last = *run.last().unwrap();
                            em.feed(tip(P::new(last.x + 0.3, last.y + 0.5)), f);
                            for w in run.windows(2) {
                                remain.cut(w[0], w[1]);
                            }
                            let zc = em.pos.x + off.x;
                            lift(em, clear_y(&remain, zc, zc).max(last.y + 1.0));
                        }
                    }
                }
            }
            // ausgenommene Flächen: Bahn in Stücke teilen
            let runs = if !rough && !op.excl_m.is_empty() { split_excluded(&path, &op.excl_m, rn) } else { vec![path.clone()] };
            for (ri, path) in runs.into_iter().enumerate() {
            let from_front = from_front && ri == 0;
            if path.len() >= 2 {
                let first = path[0];
                let zc = clear_z + rn.max(off.x);
                if ri == 0 {
                    let y = clear_y(&remain, em.pos.x + off.x, zc).max(clear_y(&remain, zc, first.x)).max(first.y);
                    lift(em, y);
                    em.rapid(tip(P::new(zc, y)));
                    if from_front {
                        // vor der Stirn auf Höhe der Mitte, dann waagrecht an die Stirnfläche
                        em.rapid(tip(P::new(zc, first.y)));
                    } else {
                        em.rapid(tip(P::new(first.x + 1.0, first.y)));
                    }
                } else {
                    // nach einer ausgenommenen Fläche: von oben anfahren
                    let y = clear_y(&remain, em.pos.x + off.x, first.x).max(first.y + 1.0);
                    lift(em, y);
                    em.rapid(tip(P::new(first.x, y)));
                    em.rapid(tip(P::new(first.x, first.y + 1.0)));
                }
                em.feed(tip(first), f);
                for q in &path[1..] {
                    em.feed(tip(*q), f);
                }
                let last = *path.last().unwrap();
                em.feed(tip(P::new(last.x + 0.3, last.y + 1.0)), f);
                for w in path.windows(2) {
                    remain.cut(w[0], w[1]);
                }
                let zc = em.pos.x + off.x;
                lift(em, clear_y(&remain, zc, zc).max(last.y + 1.0));
            }
            }
        }
        if rev && !z_plan.is_finite() {
            // Bereiche, die vorwärts nicht erreicht wurden (bzw. alles bei linkem Meißel)
            let n = env_r.zs.len();
            let need: Vec<bool> = (0..n)
                .map(|k| {
                    let r = env_r.rs[k];
                    r.is_finite() && r < top - 1e-6 && (!fwd || r < env_f.at(env_r.zs[k]) - 0.01)
                })
                .collect();
            let mut k = 0;
            while k < n {
                if !need[k] {
                    k += 1;
                    continue;
                }
                let k0 = k.saturating_sub(1);
                let mut k1 = k;
                while k1 + 1 < n && need[k1 + 1] {
                    k1 += 1;
                }
                let k1e = (k1 + 1).min(n - 1);
                let pts: Vec<P> = (k0..=k1e).map(|i| P::new(env_r.zs[i], env_r.rs[i].min(top))).collect();
                let mut pts = simplify(&pts, false, 0.0005);
                if !rough && !op.finish_faces {
                    pts = keep_off_faces(&pts, 1.0, 0.3, false);
                }
                if pts.len() >= 2 {
                    let zc = em.pos.x + off.x;
                    let y = clear_y(&remain, zc, pts[0].x).max((pts[0].y + 1.0).min(safe));
                    lift(em, y);
                    em.rapid(tip(P::new(pts[0].x, y)));
                    em.rapid(tip(P::new(pts[0].x, (pts[0].y + 1.0).min(safe))));
                    em.feed(tip(pts[0]), f);
                    for q in &pts[1..] {
                        em.feed(tip(*q), f);
                    }
                    let last = *pts.last().unwrap();
                    em.feed(tip(P::new(last.x - 0.3, last.y + 1.0)), f);
                    for w in pts.windows(2) {
                        remain.cut(w[0], w[1]);
                    }
                    let zc = em.pos.x + off.x;
                    lift(em, clear_y(&remain, zc, zc).max(last.y + 1.0));
                }
                k = k1 + 1;
            }
        }
        // erst über das restliche Material, dann waagrecht vor die Stirn
        let zc = em.pos.x + off.x;
        lift(em, clear_y(&remain, zc, clear_z + off.x));
        if em.pos.x < clear_z {
            em.rapid(P::new(clear_z, em.pos.y));
        }
        if z_top.is_some() && em.pos.y < approach {
            em.rapid(P::new(em.pos.x, approach));
        }
        em.rapid(P::new(clear_z, (stock_r + 1.0).max(if z_top.is_some() { approach } else { 0.0 })));
    }
    // nicht erreichbare Bereiche melden
    if !rough {
        let real = Envelope::build(&grown, z_hi, z_lim, true, 89.0, 0.05);
        let missed = real.zs.iter().zip(real.rs.iter()).any(|(z, r)| {
            let mut best = f64::INFINITY;
            if fwd {
                best = best.min(env_f.at(*z));
            }
            if rev {
                best = best.min(env_r.at(*z));
            }
            r.is_finite() && best.is_finite() && best - r > 0.05
        });
        if missed {
            warnings.push(format!(
                "{}: Teile der Kontur sind mit diesem Meißel nicht erreichbar – „Einstechen“ oder einen linken/neutralen Meißel verwenden",
                op.name
            ));
        }
    }
}

/// max (außen) bzw. min (innen) r der Randkurve bei z
pub(crate) fn env_at(region: &[Vec<P>], z: f64, outer: bool) -> Option<f64> {
    let mut best: Option<f64> = None;
    for l in region {
        for i in 0..l.len() {
            env_edge(l[i], l[(i + 1) % l.len()], z, outer, &mut best);
        }
    }
    best
}

/// Beitrag einer Kante zu `env_at`
#[inline]
fn env_edge(a: P, b: P, z: f64, outer: bool, best: &mut Option<f64>) {
    let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
    if z < lo - 1e-12 || z > hi + 1e-12 {
        return;
    }
    let mut take = |r: f64| {
        *best = Some(match *best {
            None => r,
            Some(v) if outer => v.max(r),
            Some(v) => v.min(r),
        })
    };
    if (b.x - a.x).abs() < 1e-12 {
        take(a.y);
        take(b.y);
    } else {
        take(a.y + (b.y - a.y) * ((z - a.x) / (b.x - a.x)));
    }
}

/// Kanten nach z in Fächer sortiert: `env_at` für viele Stellen, ohne jedes Mal die ganze Kontur zu durchsuchen
pub(crate) struct Rand {
    z0: f64,
    dz: f64,
    fach: Vec<Vec<(P, P)>>,
}

impl Rand {
    pub(crate) fn new(region: &[Vec<P>]) -> Rand {
        let (mut z0, mut z1, mut n) = (f64::INFINITY, f64::NEG_INFINITY, 0usize);
        for q in region.iter().flatten() {
            z0 = z0.min(q.x);
            z1 = z1.max(q.x);
            n += 1;
        }
        if n == 0 {
            return Rand { z0: 0.0, dz: 1.0, fach: Vec::new() };
        }
        let m = n.clamp(1, 20_000);
        let mut r = Rand { z0, dz: ((z1 - z0) / m as f64).max(1e-6), fach: vec![Vec::new(); m + 1] };
        for l in region {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                for k in r.nr(a.x.min(b.x) - 1e-9)..=r.nr(a.x.max(b.x) + 1e-9) {
                    r.fach[k].push((a, b));
                }
            }
        }
        r
    }
    fn nr(&self, z: f64) -> usize {
        (((z - self.z0) / self.dz).max(0.0) as usize).min(self.fach.len().saturating_sub(1))
    }
    pub(crate) fn at(&self, z: f64, outer: bool) -> Option<f64> {
        let mut best = None;
        for (a, b) in self.fach.get(self.nr(z))? {
            env_edge(*a, *b, z, outer, &mut best);
        }
        best
    }
}

pub struct LProgram {
    pub setup: u8,
    /// Maschinen-Z des Werkstück-Nullpunkts (G-Code-Z = Z − z_zero)
    pub z_zero: f64,
    pub moves: Vec<LMv>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
    /// geschätzte Spindelleistung je Schritt (Index, kW an der Spindel inkl. Wirkungsgrad)
    pub op_power: Vec<(usize, f64)>,
    /// Durchgänge je Schritt (Schritt, Anzahl, Zustellung, Abtrag gesamt)
    pub passes: Vec<(usize, u32, f64, f64)>,
    /// verwendete Werte: (Schritt, Drehzahl, Vorschub mm/U, vc am Bezugs-Ø, Zustellung)
    pub vals: Vec<(usize, f64, f64, f64, f64)>,
    /// Material, das nach dem Schlichten noch über der Kontur steht (geschlossene Flächen, Maschinen-Z)
    pub leftover: Vec<Vec<P>>,
}

/// Programm für eine Aufspannung erzeugen
/// Grob verfolgter Außen-Restradius je z: Wo schon gedreht wurde, beginnen spätere Schritte nicht mehr am Rohteil-Ø.
struct RestR {
    z0: f64,
    dz: f64,
    r: Vec<f64>,
}

impl RestR {
    fn new(zmin: f64, zmax: f64, r: f64) -> RestR {
        let dz = 0.1;
        let n = (((zmax - zmin) / dz).ceil() as usize + 1).min(200_000);
        RestR { z0: zmin, dz, r: vec![r; n] }
    }
    /// feinere Kopie (Werte vorsichtig nach oben)
    fn fine(&self, dz: f64) -> RestR {
        let n = (self.r.len() as f64 * self.dz / dz) as usize;
        RestR { z0: self.z0, dz, r: (0..n).map(|i| self.max_in(self.z0 + i as f64 * dz - 0.6 * self.dz, self.z0 + i as f64 * dz + 0.6 * self.dz)).collect() }
    }
    fn idx(&self, z: f64) -> isize {
        ((z - self.z0) / self.dz).round() as isize
    }
    /// größter Restradius im Bereich (z1..z2)
    fn max_in(&self, z1: f64, z2: f64) -> f64 {
        let (a, b) = (self.idx(z1.min(z2)).max(0), self.idx(z1.max(z2)).min(self.r.len() as isize - 1));
        let mut m = f64::NEG_INFINITY;
        for i in a..=b.max(a) {
            if let Some(v) = self.r.get(i as usize) {
                m = m.max(*v);
            }
        }
        if m.is_finite() {
            m
        } else {
            self.r.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        }
    }
    /// Spitze fuhr von a nach b (Außenwerkzeug): darüber ist kein Material mehr
    fn cut(&mut self, a: P, b: P) {
        let n = ((a.x - b.x).abs() / (self.dz * 0.5)).ceil().max(1.0) as usize;
        for k in 0..=n {
            let q = a.lerp(b, k as f64 / n as f64);
            let i = self.idx(q.x);
            if i >= 0 && (i as usize) < self.r.len() {
                let v = &mut self.r[i as usize];
                *v = v.min(q.y.max(0.0));
            }
        }
    }
    /// ab z (Richtung Stirnseite) alles weg (Plandrehen)
    fn face(&mut self, z: f64) {
        let i = self.idx(z).max(0) as usize;
        for v in self.r.iter_mut().skip(i) {
            *v = 0.0;
        }
    }
}

pub fn generate(p: &LProject, setup: u8) -> LProgram {
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let (eff, w) = p.effective();
    warnings.extend(w);
    let (z0, sg) = p.setup_xf(setup);
    let prof = eff.transformed(z0, sg);
    let region_full = prof.loops.clone();
    // ohne Freistich-Operationen (für Schruppen, Schlichten, Einstechen)
    let region_base = p.effective_with(false).0.transformed(z0, sg).loops;
    let stock_r = p.stock.diameter / 2.0;
    let face_allow = if setup == 1 { p.stock.face1 } else { p.stock.face2 };
    let z_lim_setup = p.z_limit(setup);
    let part_max_r = prof.bbox().max.y;
    if stock_r + 1e-9 < part_max_r {
        errors.push(format!("Rohteil Ø{:.2} ist kleiner als das Teil Ø{:.2}", p.stock.diameter, part_max_r * 2.0));
    }
    {
        let m = &p.machine;
        if m.max_d > 0.0 && p.stock.diameter > m.max_d + 1e-9 {
            errors.push(format!("Rohteil Ø{} ist größer als der Umlauf-Ø der Maschine ({} mm)", fmt_n(p.stock.diameter), fmt_n(m.max_d)));
        }
        let total = p.length() + p.stock.face1 + p.stock.face2;
        if m.max_len > 0.0 && total > m.max_len + 1e-9 {
            warnings.push(format!("Teil + Aufmaß ({} mm) ist länger als die Drehlänge der Maschine ({} mm)", fmt_n(total), fmt_n(m.max_len)));
        }
        if m.x_travel > 0.0 && stock_r + p.settings.safe_x > m.x_travel + 1e-9 {
            warnings.push(format!("Rohteil-Radius + Abstand ({} mm) größer als der X-Verfahrweg ({} mm)", fmt_n(stock_r + p.settings.safe_x), fmt_n(m.x_travel)));
        }
    }
    let start = P::new(face_allow + p.settings.safe_z, stock_r + p.settings.safe_x);
    let mut em = LEm { mv: Vec::new(), pos: start, passes: Vec::new() };
    let mut cur_tool: Option<u32> = None;
    let mut cur_spin: Option<(f64, bool, bool)> = None;
    if let Some(j) = p.jaw_z(setup) {
        if j + p.chuck.clearance > p.z_split(setup) + 1e-6 {
            warnings.push(format!(
                "Aufspannung {}: Ausspannlänge {} mm reicht nicht bis zur Trennlinie – bearbeitet wird nur bis {} mm vor die Backen",
                setup,
                -j,
                p.chuck.clearance
            ));
        }
    }
    // Bohrungsradius (für Innenbearbeitung): Rohr oder gebohrt
    let mut hole_r = p.stock.bore / 2.0;
    let mut hole_depth = if p.stock.bore > 0.0 { f64::INFINITY } else { 0.0 };
    // gebohrte Löcher (Radius, Tiefe ab Stirn) – für den Platz der Bohrstange
    let mut holes: Vec<(f64, f64)> = if p.stock.bore > 0.0 { vec![(p.stock.bore / 2.0, f64::INFINITY)] } else { Vec::new() };

    let mut op_power: Vec<(usize, f64)> = Vec::new();
    let mut op_vals: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    let kc = material_kc(&p.mat);
    let mut rest = RestR::new(z_lim_setup.min(-p.length()) - 10.0, face_allow + 10.0, stock_r);
    for (oi, op) in p.ops.iter().enumerate() {
        if !op.enabled || op.setup != setup {
            continue;
        }
        if op.kind == LOpKind::Pause {
            let clear_z = face_allow + p.settings.safe_z;
            em.mv.push(LMv::OpStart(oi));
            em.rapid(P::new(em.pos.x.max(clear_z), em.pos.y.max(stock_r + 2.0)));
            em.rapid(P::new(clear_z, stock_r + 2.0));
            if cur_spin.is_some() {
                em.mv.push(LMv::SpindleOff);
                cur_spin = None;
            }
            em.mv.push(LMv::Pause(if op.msg.trim().is_empty() { op.name.clone() } else { op.msg.clone() }));
            continue;
        }
        let mv_start = em.mv.len();
        let pos_start = em.pos;
        // Freistich/Einstich selbst: mit eingefügter Form. Spätere Schritte (z. B. Schlichten) nehmen
        // die Freistiche mit, die in der Liste davor stehen – Einstiche nicht (zu schmal für den Drehmeißel).
        let region = if op.kind == LOpKind::Freistich || (op.kind == LOpKind::Einstechen && op.groove.is_some()) {
            region_full.clone()
        } else if p.ops.iter().take(oi).any(|o| o.enabled && o.kind == LOpKind::Freistich && o.relief.is_some()) {
            p.effective_filtered(&|j, o| j < oi && o.kind == LOpKind::Freistich).0.transformed(z0, sg).loops
        } else {
            region_base.clone()
        };
        let Some(tool) = p.tool(op.tool_id) else {
            errors.push(format!("{}: Werkzeug T{} fehlt", op.name, op.tool_id));
            continue;
        };
        // Höchstdrehzahl: die kleinere aus Maschine und Werkzeug
        let mut m_tool = p.machine.clone();
        if tool.max_rpm > 0.0 && (m_tool.max_rpm <= 0.0 || tool.max_rpm < m_tool.max_rpm) {
            m_tool.max_rpm = tool.max_rpm;
        }
        let tool_limits = m_tool.max_rpm != p.machine.max_rpm;
        let m = &m_tool;
        // Werkstoff: Schnittwerte des Werkzeugs für diesen Werkstoff, sonst Faktoren (mit Fehlermeldung)
        let mat_name = if p.material.is_empty() { BASE_MATERIAL.to_string() } else { p.material.clone() };
        let cut = tool.cut_for_op(&mat_name, op.kind);
        let (mvc, mf) = (p.mat.vc.max(0.05), p.mat.f.max(0.05));
        if cut.is_none() && ((op.rpm <= 0.0 && op.vc <= 0.0) || op.feed <= 0.0) {
            errors.push(format!("T{} „{}“: keine Schnittwerte für {} – in der Werkzeugbibliothek eintragen (oder „aus Faktoren vorschlagen“)", tool.id, tool.name, mat_name));
        }
        // Bezugsdurchmesser für die Drehzahl aus vc
        let d_ref = match op.kind {
            LOpKind::Bohren => tool.diameter.max(1.0),
            LOpKind::GewindeAussen | LOpKind::GewindeInnen => op.thread.as_ref().map(|t| t.major).unwrap_or(p.stock.diameter),
            LOpKind::SchruppenInnen | LOpKind::SchlichtenInnen => (2.0 * hole_r).max(6.0),
            _ => p.stock.diameter,
        };
        let rpm_vc = |vc: f64| (vc * 1000.0 / (std::f64::consts::PI * d_ref.max(0.5))).round();
        let mut rpm = if op.rpm > 0.0 {
            op.rpm
        } else if op.vc > 0.0 {
            rpm_vc(op.vc)
        } else {
            // Drehzahl immer aus vc am Bezugs-Ø (dicke Rohteile -> kleinere Drehzahl)
            match &cut {
                Some(c) if c.vc > 0.0 => rpm_vc(c.vc),
                Some(_) => tool.rpm,
                None => rpm_vc(tool.vc * mvc),
            }
        };
        // konstante Schnittgeschwindigkeit (nur Plandrehen)
        let css = op.css && op.kind == LOpKind::Plandrehen;
        let vc = if op.vc > 0.0 {
            op.vc
        } else if op.rpm > 0.0 {
            std::f64::consts::PI * p.stock.diameter * op.rpm / 1000.0
        } else {
            cut.as_ref().map(|c| c.vc).unwrap_or(tool.vc * mvc)
        };
        let rpm_at = |r: f64| (vc * 1000.0 / (std::f64::consts::PI * 2.0 * r.max(1e-3))).clamp(m.min_rpm.max(1.0), m.max_rpm.max(1.0));
        if css {
            rpm = rpm_at(stock_r + 1.0);
        }
        if m.max_rpm > 0.0 && rpm > m.max_rpm + 1e-6 {
            if !tool_limits {
                warnings.push(format!("{}: Drehzahl {:.0} über Maschinen-Maximum – auf {:.0} U/min begrenzt", op.name, rpm, m.max_rpm));
            }
            rpm = m.max_rpm;
        }
        if rpm < m.min_rpm - 1e-6 {
            warnings.push(format!("{}: Drehzahl {:.0} unter Maschinen-Minimum {:.0} U/min", op.name, rpm, m.min_rpm));
            rpm = m.min_rpm;
        }
        if let Some(t) = op.thread.as_ref().filter(|_| matches!(op.kind, LOpKind::GewindeAussen | LOpKind::GewindeInnen)) {
            // Z-Geschwindigkeit beim Gewinde = Steigung × Drehzahl – darf den Maschinen-Vorschub nicht übersteigen
            let lead = thread_lead(t).max(0.01);
            if m.max_feed > 0.0 && lead * rpm > m.max_feed {
                let n = (m.max_feed / lead).floor();
                warnings.push(format!("{}: {:.0} U/min × Steigung {} = {:.0} mm/min ist zu schnell für die Z-Achse – Drehzahl auf {:.0} U/min gesenkt", op.name, rpm, fmt_n(lead), lead * rpm, n));
                rpm = n;
            }
        }
        if matches!(op.kind, LOpKind::GewindeAussen | LOpKind::GewindeInnen) && !m.encoder {
            warnings.push(format!("{}: Maschine hat keinen Spindel-Encoder eingetragen – G33 läuft so nicht", op.name));
        }
        let spin = (rpm, op.ccw, op.coolant && m.coolant);
        if cur_tool != Some(tool.id) {
            em.rapid(start);
            em.mv.push(LMv::Tool(tool.clone()));
            cur_tool = Some(tool.id);
            cur_spin = None;
        }
        if cur_spin != Some(spin) {
            em.mv.push(LMv::Spindle(spin.0, spin.1, spin.2));
            cur_spin = Some(spin);
        }
        em.mv.push(LMv::OpStart(oi));
        em.comment(format!("--- {} mit {} ---", op.name, tool.label()));
        let follow = op.rpm_follow && op.kind.follows_diameter() && op.rpm <= 0.0;
        let follow_start = (em.mv.len(), em.pos);
        if follow && m.css_g96 {
            // G96: die Steuerung führt die Drehzahl selbst nach
            em.mv.push(LMv::Css(std::f64::consts::PI * d_ref * rpm / 1000.0, m.max_rpm));
        }
        let f_rev = if op.feed > 0.0 { op.feed } else { cut.as_ref().map(|c| c.f).unwrap_or(tool.f_rev() * mf) };
        let mut f = (f_rev * rpm).max(1.0);
        if m.max_feed > 0.0 && f > m.max_feed {
            warnings.push(format!("{}: Vorschub {:.0} mm/min über Maschinen-Maximum – auf {:.0} begrenzt", op.name, f, m.max_feed));
            f = m.max_feed;
        }
        // über die Trennlinie hinaus: Grenze ist dann nur das Futter
        let z_chuck = p.jaw_z(setup).map(|j| j + p.chuck.clearance).unwrap_or(-p.length()).max(-p.length() - 1.0);
        let z_lim = match (op.past_split, op.z_stop > 0.0) {
            (true, true) => z_chuck.max(-op.z_stop),
            (true, false) => z_chuck,
            (false, true) => z_lim_setup.max(-op.z_stop),
            (false, false) => z_lim_setup,
        };
        if op.past_split && z_chuck > z_lim_setup + 1e-6 && op.z_stop > 0.0 && -op.z_stop < z_chuck - 1e-6 {
            warnings.push(format!("{}: über die Trennlinie hinaus nur bis zum Futter möglich (Ausspannlänge erhöhen)", op.name));
        }
        let doc = if op.doc > 0.0 { op.doc } else { cut.as_ref().map(|c| c.ap).filter(|a| *a > 0.0).unwrap_or(tool.doc).max(0.05) };
        op_vals.push((oi, rpm, f_rev, std::f64::consts::PI * d_ref * rpm / 1000.0, doc));
        let rn = tool.nose_r.max(0.0);
        let clear_z = face_allow + p.settings.safe_z;
        // Leistungsabschätzung (größte Belastung im Schritt)
        {
            let pi = std::f64::consts::PI;
            let vc_at = |d: f64| if css { vc } else { pi * d * rpm / 1000.0 };
            let pc = match op.kind {
                LOpKind::Plandrehen => turn_power_kw(kc, vc_at(p.stock.diameter), doc.min(face_allow.max(0.05)), f_rev),
                LOpKind::SchruppenAussen => turn_power_kw(kc, vc_at(p.stock.diameter), if tool.kind == LToolKind::Stech { tool.width } else { doc }, f_rev),
                LOpKind::SchlichtenAussen => turn_power_kw(kc, vc_at(p.stock.diameter), (op.allowance + 0.2).min(doc).max(0.1), f_rev),
                LOpKind::SchruppenInnen => turn_power_kw(kc, vc_at((2.0 * hole_r + 2.0 * doc).max(d_ref)), doc, f_rev),
                LOpKind::SchlichtenInnen => turn_power_kw(kc, vc_at(d_ref), 0.3f64.min(doc), f_rev),
                LOpKind::Einstechen | LOpKind::Abstechen | LOpKind::Freistich => turn_power_kw(kc, vc_at(p.stock.diameter), if tool.kind == LToolKind::Stech { tool.width } else { doc }, f_rev),
                // Bohren: Pc = f·vc·D·kc / 240 000
                LOpKind::Bohren => (f_rev * vc_at(tool.diameter) * tool.diameter * kc / 240000.0).max(0.0),
                _ => 0.0,
            };
            let eta = if m.eta > 0.05 { m.eta.min(1.0) } else { 0.8 };
            let ps = pc / eta;
            if ps > 0.0 {
                op_power.push((oi, ps));
                if m.spindle_kw > 0.0 && ps > m.spindle_kw * 1.0001 {
                    let ap_hint = if tool.kind != LToolKind::Stech && matches!(op.kind, LOpKind::SchruppenAussen | LOpKind::SchruppenInnen | LOpKind::Plandrehen) {
                        format!(" – Zustellung ap höchstens ca. {} mm", fmt_n(((doc * m.spindle_kw / ps) * 20.0).floor() / 20.0))
                    } else {
                        " – Vorschub oder Drehzahl verringern".to_string()
                    };
                    warnings.push(format!("{}: geschätzt {:.1} kW an der Spindel, die Maschine hat {} kW{}", op.name, ps, fmt_n(m.spindle_kw), ap_hint));
                }
            }
        }
        // Falsche Werkzeugart: nicht rechnen, sonst stimmt die Bahn nicht zur Schneide
        let fits = match op.kind {
            LOpKind::Plandrehen | LOpKind::SchlichtenAussen => tool.kind == LToolKind::Aussen,
            LOpKind::SchruppenAussen => matches!(tool.kind, LToolKind::Aussen | LToolKind::Stech),
            LOpKind::SchruppenInnen | LOpKind::SchlichtenInnen => tool.kind == LToolKind::Innen,
            _ => true,
        };
        if !fits {
            errors.push(format!("{}: T{} ist ein {} und passt nicht zu diesem Schritt", op.name, tool.id, tool.kind.label()));
            continue;
        }
        match op.kind {
            LOpKind::SchruppenAussen if tool.kind == LToolKind::Stech => {
                let ex: Vec<(f64, f64)> = op
                    .exclude
                    .iter()
                    .map(|(a, b)| {
                        let (a, b) = (p.to_machine(setup, *a), p.to_machine(setup, *b));
                        (a.min(b), a.max(b))
                    })
                    .collect();
                stech_rough(&mut em, &region, tool, op, &rest, stock_r, face_allow, z_lim, clear_z, f, &ex, &mut warnings);
            }
            LOpKind::Plandrehen => {
                // Schneidenmitte = Spitze + (rn, rn): Spitze z bei Kontakt
                let mut zs: Vec<(f64, bool)> = Vec::new();
                // optional: Schlichtschnitt mit eigenem Aufmaß und Vorschub
                let fin = if op.face_finish { op.face_fin_allow.clamp(0.0, face_allow.max(0.0)) } else { 0.0 };
                let rough_to = fin;
                let span = face_allow - rough_to;
                if span > 1e-9 {
                    let n = ((span / doc).ceil() as usize).max(1);
                    for i in 1..=n {
                        zs.push((face_allow - span * i as f64 / n as f64, false));
                    }
                    em.note_passes(n, span / n as f64, span);
                }
                if op.face_finish || zs.is_empty() {
                    zs.push((0.0, op.face_finish));
                }
                let f_rev_fin = if op.face_fin_feed > 0.0 { op.face_fin_feed } else { f_rev * 0.5 };
                let r_end = if p.stock.bore > 0.0 { hole_r - 0.5 } else { -0.2 };
                let max_f = if m.max_feed > 0.0 { m.max_feed } else { f64::INFINITY };
                let mut z_prev = face_allow + 0.5;
                for (z, finishing) in zs {
                    let (f, f_rev) = if finishing { ((f_rev_fin * rpm).min(max_f).max(1.0), f_rev_fin) } else { (f, f_rev) };
                    if finishing {
                        em.comment("Schlichtschnitt Planfläche".into());
                    }
                    // nur dort anfangen, wo noch Material ist (vorher abgedrehter Ø wird berücksichtigt)
                    let r0 = (rest.max_in(z - rn, z_prev) + 1.0).min(stock_r + 1.0).max(r_end + 1.0);
                    z_prev = z;
                    em.rapid(P::new(clear_z, stock_r + 1.0));
                    em.rapid(P::new(z + 1.0, r0));
                    em.feed(P::new(z, r0), f);
                    if css && m.css_g96 {
                        em.mv.push(LMv::Css(vc, m.max_rpm));
                        em.feed(P::new(z, r_end), f);
                        em.mv.push(LMv::CssOff(rpm));
                    } else if css {
                        // Drehzahl in Stufen nachführen (je css_step %), Vorschub je Umdrehung bleibt
                        let fac = 1.0 + m.css_step.clamp(2.0, 100.0) / 100.0;
                        let mut cur = rpm;
                        loop {
                            let next = (cur * fac).min(m.max_rpm.max(cur));
                            let r_next = vc * 1000.0 / (std::f64::consts::PI * 2.0 * next);
                            if next <= cur + 0.5 || r_next <= r_end.max(0.0) {
                                em.feed(P::new(z, r_end), (f_rev * cur).min(max_f));
                                break;
                            }
                            em.feed(P::new(z, r_next), (f_rev * cur).min(max_f));
                            em.mv.push(LMv::Speed(next));
                            cur = next;
                        }
                        if cur != rpm {
                            em.feed(P::new(z + 0.5, r_end + 0.5), (f_rev * cur).min(max_f));
                            em.mv.push(LMv::Speed(rpm));
                        }
                    } else {
                        em.feed(P::new(z, r_end), f);
                    }
                    em.feed(P::new(z + 0.5, r_end + 0.5), f);
                    em.rapid(P::new(z + 1.0, r_end + 0.5));
                    em.rapid(P::new(z + 1.0, r0));
                    rest.face(z);
                }
                em.rapid(P::new(clear_z, stock_r + 1.0));
            }
            LOpKind::SchruppenAussen | LOpKind::SchlichtenAussen => {
                let rough = op.kind == LOpKind::SchruppenAussen;
                // Schruppen beginnt beim noch vorhandenen Material, nicht am Rohteil-Ø
                let mat_r = rest.max_in(z_lim, face_allow + 1.0).min(stock_r);
                let mut o2 = op.clone();
                if rough && op.rough_dir == RoughDir::Kontur {
                    // die letzte Bahn liegt auf dem Aufmaß
                    o2.contour_pass = true;
                }
                o2.excl_m = op.exclude.iter().map(|(a, b)| (p.to_machine(setup, *a), p.to_machine(setup, *b))).collect();
                outer_turn(&mut em, &region, tool, &o2, rough, doc, f, mat_r, face_allow, z_lim, clear_z, &mut warnings, None, mat_r, Some(&rest), p.stock.bore / 2.0);
            }
            LOpKind::SchruppenInnen | LOpKind::SchlichtenInnen => {
                if hole_r <= 0.0 {
                    errors.push(format!("{}: keine Bohrung vorhanden – zuerst „Bohren“ oder Rohr als Rohteil", op.name));
                    continue;
                }
                let rough = op.kind == LOpKind::SchruppenInnen;
                let allow = op.allowance.max(0.0);
                let grown = offset_region(&region, -(rn + allow), 0.002);
                let z_lo = (z_lim + rn).max(-hole_depth);
                // Reicht die Bohrung nicht bis zum Grund der Innenkontur? Dann kommt die Bohrstange nicht hin.
                if hole_depth.is_finite() && -hole_depth > z_lim + rn + 0.05 {
                    let mut zz = -hole_depth - 0.05;
                    let mut deepest: Option<f64> = None;
                    while zz > z_lim + rn {
                        // dort ist Bohrung (kein Material knapp über dem gebohrten Ø), außen aber Teil
                        let inr = |r: f64| region.iter().filter(|l| crate::geom::point_in_poly(P::new(zz, r), l)).count() % 2 == 1;
                        let outer = env_at(&region, zz, true).unwrap_or(0.0);
                        if !inr(hole_r + 0.1) && outer > hole_r + 0.2 {
                            deepest = Some(zz);
                        }
                        zz -= 0.1;
                    }
                    if let Some(zd) = deepest {
                        warnings.push(format!(
                            "{}: Bohrung nur {} mm tief, die Innenkontur geht bis {} mm – die Bohrstange kommt nicht ganz hinein. Beim Bohren „Spitze darf über den Grund“ einschalten oder die Bohrtiefe erhöhen.",
                            op.name, fmt_n((hole_depth * 10.0).round() / 10.0), fmt_n((-zd * 10.0).round() / 10.0)
                        ));
                    }
                }
                let env = Envelope::build(&grown, rn.max(0.0) + 0.0, z_lo, false, if rough { 0.0 } else { tool.plunge() }, 0.05);
                // Innen: Spitze = Mitte + (−rn in z, +rn in r)
                let tip = |c: P| P::new(c.x - rn, c.y + rn);
                let zs_start = face_allow + rn + 1.0;
                let tw = tool.total_width();
                // Platz für die Bohrstange: Der Rücken der Stange liegt bei (Spitze − Gesamtbreite), also
                // jenseits der Achse, sobald die Spitze nahe an die Mitte kommt. Er darf die gegenüberliegende
                // Bohrungswand nicht berühren – weder beim Schneiden noch beim Zurückziehen.
                let face_z = face_allow + 0.5;
                let r_mat = |z: f64| -> f64 {
                    let drilled = holes.iter().filter(|(_, d)| *d >= -z - 1e-9).map(|(r, _)| *r).fold(0.0, f64::max);
                    // nach dem Schruppen steht die Wand ungefähr auf der Zeichnung
                    let drawn = if rough { 0.0 } else { env_at(&region, z, false).unwrap_or(0.0) - 0.5 };
                    drilled.max(drawn)
                };
                // kleinster freier Radius zwischen z und der Stirn
                let r_open = |z: f64| -> f64 {
                    let mut m = f64::INFINITY;
                    let mut zz = z;
                    while zz < face_z {
                        m = m.min(r_mat(zz));
                        zz += 0.25;
                    }
                    m.min(r_mat(face_z.min(z.max(zz - 0.25))))
                };
                let bar_ok = |z_tip: f64, y_tip: f64| tw <= 0.0 || tw - y_tip <= r_open(z_tip) - 0.3 + 1e-9;
                // Rückzugshöhe der Spitze: Stange mittig in der Bohrung
                let y_center = |z_tip: f64| -> f64 {
                    if tw <= 0.0 {
                        (hole_r - 0.5).max(0.1)
                    } else {
                        let ro = r_open(z_tip);
                        (tw / 2.0).max(tw - ro + 0.3).min(ro - 0.3)
                    }
                };
                if tw > 0.0 && hole_r * 2.0 < tw + 0.5 - 1e-9 {
                    errors.push(format!("{}: Bohrstange passt nicht – Gesamtbreite {:.1} mm, Bohrung nur Ø{:.1} (mind. Ø{:.1} nötig). Kleinere Bohrstange oder erst größer bohren.", op.name, tw, hole_r * 2.0, tw + 0.5));
                    continue;
                }
                if rough {
                    let mut doc = doc;
                    let m = env.rs.iter().copied().filter(|r| r.is_finite()).fold(0.0, f64::max);
                    let total = m - (hole_r - rn);
                    if total > 0.02 && doc > 0.0 {
                        let n = ((total / doc - 1e-6).ceil() as usize).max(1);
                        doc = total / n as f64 - 2e-5 / n as f64;
                        em.note_passes(n, total / n as f64, total);
                    }
                    let mut c = hole_r - rn + doc;
                    let mut passes = 0;
                    while passes < 2000 {
                        let mut zb = env.first_block(c, false).unwrap_or(z_lo).max(z_lo);
                        // nicht tiefer, als die Stange (Rückzug bei c − 0,5) Platz hat
                        while zb < 0.0 && !bar_ok(zb - rn, c - 0.5 + rn) {
                            zb += 0.25;
                        }
                        if zb >= zs_start - 1e-6 || zb >= env.zs.first().copied().unwrap_or(0.0) - 1e-6 {
                            break;
                        }
                        em.rapid(tip(P::new(zs_start, c - 0.5)));
                        em.rapid(tip(P::new(zs_start, c)));
                        em.feed(tip(P::new(zb, c)), f);
                        em.feed(tip(P::new(zb + 0.5, c - 0.5)), f);
                        em.rapid(tip(P::new(zs_start, c - 0.5)));
                        c += doc;
                        passes += 1;
                    }
                }
                let mut path = env.path();
                // am Grund nur bis zur Drehmitte, nicht um die Achse herum
                if let Some(k) = path.iter().position(|q| q.y < -1e-9) {
                    if k > 0 {
                        let (a, b) = (path[k - 1], path[k]);
                        let t = a.y / (a.y - b.y);
                        path.truncate(k);
                        path.push(P::new(a.x + (b.x - a.x) * t, 0.0));
                    } else {
                        path.clear();
                    }
                }
                let deepest = -path.iter().map(|q| q.x - rn).fold(0.0, f64::min);
                if tool.reach > 0.0 && deepest > tool.reach + 0.05 {
                    warnings.push(format!("{}: Bohrstange „{}“ reicht nur {} mm tief, gebraucht werden {} mm (Ausspannlänge in der Werkzeugbibliothek prüfen)", op.name, tool.name, fmt_n(tool.reach), fmt_n((deepest * 10.0).round() / 10.0)));
                }
                if !rough && !op.finish_faces {
                    path = keep_off_faces(&path, -1.0, 0.3, true);
                }
                // Am Bohrungsgrund nur so weit zur Mitte, wie die Stange Platz hat
                if let Some(k) = path.iter().position(|q| !bar_ok(q.x - rn, q.y + rn)) {
                    let cut_r = path[k].y + rn;
                    if k > 0 {
                        let (a, b) = (path[k - 1], path[k]);
                        // Grenzpunkt auf der Strecke a-b suchen
                        let mut t = 1.0;
                        for i in (0..=20).rev() {
                            let tt = i as f64 / 20.0;
                            let q = a.lerp(b, tt);
                            if bar_ok(q.x - rn, q.y + rn) {
                                t = tt;
                                break;
                            }
                        }
                        let q = a.lerp(b, t);
                        path.truncate(k);
                        if q.dist(*path.last().unwrap()) > 1e-6 {
                            path.push(q);
                        }
                    } else {
                        path.clear();
                    }
                    if (cut_r < 0.5 || path.is_empty()) && !rough {
                        warnings.push(format!(
                            "{}: Bohrstange „{}“ ist {} mm breit – am Grund kommt sie nur bis Ø{} an die Mitte, sonst stößt der Stangenrücken an die Bohrungswand. Für ganz bis zur Mitte eine schmalere Stange nehmen.",
                            op.name, tool.name, fmt_n(tw), fmt_n(((path.last().map(|q| q.y + rn).unwrap_or(0.0)) * 20.0).round() / 10.0)
                        ));
                    }
                }
                let excl: Vec<(f64, f64)> = op.exclude.iter().map(|(a, b)| (p.to_machine(setup, *a), p.to_machine(setup, *b))).collect();
                let runs = if !rough && !excl.is_empty() { split_excluded(&path, &excl, rn) } else { vec![path.clone()] };
                let nruns = runs.len();
                for (ri, path) in runs.into_iter().enumerate() {
                    if path.len() < 2 {
                        continue;
                    }
                    let first = path[0];
                    let y0 = y_center(first.x - rn);
                    if ri == 0 {
                        em.rapid(P::new(clear_z, y0));
                        em.rapid(tip(P::new(first.x + 1.0, first.y)));
                    } else {
                        // nach einer ausgenommenen Fläche: mittig in der Bohrung weiter, dann radial anfahren
                        em.rapid(P::new(tip(first).x, y0.min(em.pos.y)));
                        em.rapid(tip(P::new(first.x, first.y - 0.5)));
                    }
                    em.feed(tip(first), f);
                    for q in &path[1..] {
                        em.feed(tip(*q), f);
                    }
                    let last = *path.last().unwrap();
                    // kurz von der Fläche weg, dann Stange mittig in die Bohrung und gerade heraus
                    let back = tip(P::new(last.x + 0.3, last.y - 0.3));
                    let yr = y_center(back.x);
                    em.feed(P::new(back.x, back.y.max(yr.min(last.y + rn))), f);
                    em.rapid(P::new(em.pos.x, yr));
                    if ri + 1 == nruns {
                        em.rapid(P::new(clear_z, yr));
                        em.rapid(P::new(clear_z, stock_r + 1.0));
                    }
                }
                hole_r = hole_r.max(path.iter().map(|q| q.y + rn).fold(0.0, f64::max));
            }
            LOpKind::Einstechen if op.groove.is_some() => {
                let g = op.groove.as_ref().unwrap();
                if tool.kind != LToolKind::Stech {
                    errors.push(format!("{}: für einen Einstich einen Stechmeißel wählen", op.name));
                    continue;
                }
                let (a, b) = g.range();
                let (ma, mb) = (p.to_machine(setup, a), p.to_machine(setup, b));
                let (g_lo, g_hi) = (ma.min(mb), ma.max(mb));
                if g_lo < z_lim_setup - 1e-6 {
                    warnings.push(format!("{}: Einstich liegt hinter Trennlinie/Futter", op.name));
                }
                let mut sr = g.surf_r;
                let mut zz = g_hi;
                while zz < 0.0 {
                    if let Some(r) = env_at(&region, zz, true) {
                        sr = sr.max(r);
                    }
                    zz += 0.25;
                }
                let w = tool.width.max(0.1);
                stech_range(&mut em, &region, tool, op, g_lo, g_hi, g.surf_r, sr, w * 0.8, f, clear_z, stock_r, &rest, &mut errors);
            }
            LOpKind::Einstechen => {
                let w = tool.width.max(0.1);
                // echte Kontur (ohne Radius) gegen erreichbare Längsdreh-Hülle
                let z_hi = region.iter().flatten().map(|q| q.x).fold(f64::NEG_INFINITY, f64::max);
                let real = Envelope::build(&region, z_hi, z_lim, true, 89.9, 0.02);
                // erreichbar mit dem Schlichtmeißel dieser Aufspannung (Abtauchwinkel)
                let fin_angle = p
                    .ops
                    .iter()
                    .filter(|o| o.enabled && o.setup == setup && o.kind == LOpKind::SchlichtenAussen)
                    .filter_map(|o| p.tool(o.tool_id))
                    .map(|t| t.plunge())
                    .fold(0.0, f64::max);
                let fin = Envelope::build(&region, z_hi, z_lim, true, fin_angle, 0.02);
                let reach = Envelope::build(&region, z_hi, z_lim, true, 0.0, 0.02);
                // Bereiche, die der Längsdrehmeißel nicht erreicht; nur behalten, wenn auch der
                // Schlichtmeißel (mit Abtauchwinkel) dort Material stehen lässt
                let mut zones: Vec<(f64, f64)> = Vec::new();
                let mut cur: Option<(f64, f64, bool)> = None;
                for i in 0..real.zs.len() {
                    let gap = reach.rs[i] - real.rs[i] > 0.02;
                    let fin_gap = fin.rs[i] - real.rs[i] > 0.02;
                    let z = real.zs[i];
                    match (&mut cur, gap) {
                        (None, true) => cur = Some((z, z, fin_gap)),
                        (Some(c), true) => {
                            c.1 = z;
                            c.2 |= fin_gap;
                        }
                        (Some(c), false) => {
                            if c.2 {
                                zones.push((c.0, c.1));
                            }
                            cur = None;
                        }
                        _ => {}
                    }
                }
                if let Some(c) = cur {
                    if c.2 {
                        zones.push((c.0, c.1));
                    }
                }
                if zones.is_empty() {
                    warnings.push(format!("{}: keine Einstiche gefunden", op.name));
                }
                for (zr, zl) in zones {
                    let width = zr - zl;
                    if width + 1e-6 < w {
                        warnings.push(format!("{}: Einstich bei Z{:.2} ist schmaler ({:.2}) als der Stechstahl ({:.2})", op.name, zr, width, w));
                        continue;
                    }
                    // Positionen der linken Schneidenecke
                    let mut pos = Vec::new();
                    let mut z = zr - w;
                    loop {
                        pos.push(z.max(zl));
                        if z <= zl + 1e-9 {
                            break;
                        }
                        z -= 0.8 * w;
                    }
                    let top = reach.rs.iter().zip(reach.zs.iter()).filter(|(_, zz)| **zz <= zr && **zz >= zl).map(|(r, _)| *r).fold(0.0, f64::max);
                    // tatsächlich noch vorhandenes Material darüber
                    let top = top.max(rest.max_in(zl, zr).min(stock_r));
                    for zp in pos {
                        // tiefster erlaubter Punkt unter der Schneide
                        let mut bottom = f64::NEG_INFINITY;
                        for (i, zz) in real.zs.iter().enumerate() {
                            if *zz >= zp - 1e-9 && *zz <= zp + w + 1e-9 {
                                bottom = bottom.max(real.rs[i]);
                            }
                        }
                        let b1 = env_at(&region, zp, true).unwrap_or(bottom);
                        let b2 = env_at(&region, zp + w, true).unwrap_or(bottom);
                        bottom = bottom.max(b1).max(b2);
                        em.rapid(P::new(em.pos.x.max(zp), stock_r + 1.0));
                        em.rapid(P::new(zp, stock_r + 1.0));
                        em.rapid(P::new(zp, top + 0.5));
                        if op.peck > 0.0 {
                            let mut r = top + 0.5;
                            while r > bottom + 1e-9 {
                                let rn2 = (r - op.peck).max(bottom);
                                em.feed(P::new(zp, rn2), f);
                                if rn2 > bottom + 1e-9 {
                                    em.rapid(P::new(zp, rn2 + 0.3));
                                }
                                r = rn2;
                            }
                        } else {
                            em.feed(P::new(zp, bottom), f);
                        }
                        em.rapid(P::new(zp, top + 0.5));
                    }
                    em.rapid(P::new(em.pos.x, stock_r + 1.0));
                }
                em.rapid(P::new(clear_z, stock_r + 1.0));
            }
            LOpKind::Bohren => {
                let r = tool.diameter / 2.0;
                let tip_len = if tool.tip_angle > 0.0 { r / (tool.tip_angle.to_radians() / 2.0).tan() } else { 0.0 };
                // Tiefe: von Hand oder automatisch aus der Bohrung im Teil
                let depth = if op.depth > 0.0 {
                    op.depth
                } else {
                    match p.auto_drill_depth_for(setup, r, tip_len, op.drill_over) {
                        Some(d) => d,
                        None => {
                            errors.push(format!("{}: in dieser Aufspannung keine Bohrung, in die der Bohrer Ø{} passt – Bohrtiefe von Hand eintragen", op.name, fmt_n(tool.diameter)));
                            continue;
                        }
                    }
                };
                let z_end = -depth - tip_len;
                // Bohrer darf nicht größer als die Bohrung im Teil sein
                let mut zz = 0.0;
                let mut too_big = false;
                while zz > -depth {
                    if let Some(rmin) = env_at(&region, zz - 0.01, false) {
                        if rmin < r - 0.01 && prof.inside(P::new(zz - 0.01, (rmin - 0.01).max(0.001))) == false && rmin > 0.0 {
                            too_big = true;
                        }
                        if rmin <= 1e-6 && prof.inside(P::new(zz - 0.01, 0.001)) {
                            too_big = true;
                        }
                    }
                    zz -= 0.25;
                }
                if too_big {
                    warnings.push(format!("{}: Bohrer Ø{} / Tiefe {} passt nicht zur Bohrung in der Zeichnung (bohrt ins Material)", op.name, fmt_n(tool.diameter), fmt_n(depth)));
                }
                em.rapid(P::new(clear_z, stock_r + 1.0));
                em.rapid(P::new(clear_z, 0.0));
                em.rapid(P::new(face_allow + 1.0, 0.0));
                if op.peck > 0.0 {
                    let mut z = face_allow + 0.5;
                    while z > z_end + 1e-9 {
                        let zn = (z - op.peck).max(z_end);
                        em.feed(P::new(zn, 0.0), f);
                        if zn > z_end + 1e-9 {
                            em.rapid(P::new(face_allow + 1.0, 0.0));
                            em.rapid(P::new(zn + 0.5, 0.0));
                        }
                        z = zn;
                    }
                } else {
                    em.feed(P::new(z_end, 0.0), f);
                }
                em.rapid(P::new(clear_z, 0.0));
                em.rapid(P::new(clear_z, stock_r + 1.0));
                holes.push((r, depth));
                // gebohrte Tiefe (voller Ø) – auch bei automatischer Tiefe
                if r > hole_r {
                    hole_r = r;
                    hole_depth = depth;
                } else {
                    hole_depth = hole_depth.max(depth);
                }
            }
            LOpKind::GewindeAussen | LOpKind::GewindeInnen => {
                let internal = op.kind == LOpKind::GewindeInnen;
                let Some(t) = &op.thread else {
                    errors.push(format!("{}: keine Fläche gewählt", op.name));
                    continue;
                };
                let za = p.to_machine(setup, t.z_a);
                // Freistich-Operation am Gewindeende?
                let relief_op = p.ops.iter().filter(|o| o.enabled).filter_map(|o| o.relief.as_ref()).find(|rl| rl.internal == internal && rl.matches(t));
                // ein von Hand gesetzter Einstich am Gewindeende zählt als Auslauf
                let groove_runout = p.ops.iter().filter(|o| o.enabled && o.kind == LOpKind::Einstechen).filter_map(|o| o.groove.as_ref()).any(|g| {
                    let (g1, g2) = g.range();
                    let deep = if internal { g.d / 2.0 >= t.major / 2.0 - 1e-6 } else { g.d / 2.0 <= (t.major - 1.2268 * t.pitch) / 2.0 + 0.3 };
                    deep && t.z_b >= g1 - 1e-6 && t.z_b <= g2 + 1e-6
                });
                let has_relief = t.relief || relief_op.is_some() || groove_runout;
                let zb_part = if let Some(rl) = relief_op {
                    // in der Mitte des Grunds enden, aber mit Abstand zum Bund (halbe Plattenbreite + 0,5 mm)
                    let (_, b) = rl.range();
                    let half_w = (tool.width / 2.0).max(t.pitch * 0.6).max(0.8);
                    let need = half_w + 0.5;
                    let mid = rl.bottom_mid();
                    if (mid - b).abs() < need {
                        if rl.w - rl.slope_len() < need {
                            warnings.push(format!("{}: Freistich ist für diesen Gewindemeißel sehr schmal – Abstand zum Bund prüfen", op.name));
                        }
                        b + rl.dir * need
                    } else {
                        mid
                    }
                } else if t.relief {
                    // Gewinde endet in der Mitte des Freistich-Grunds
                    let (r1, r2) = relief_range(t);
                    let dirp = (r2 - r1).signum();
                    (r1 + dirp * relief_slope_len(t) + r2) / 2.0
                } else {
                    t.z_b
                };
                // Auslaufweg von Hand: so weit hinter das Gewindeende
                let zb_part = if t.run_out >= 0.0 { t.z_b + (t.z_b - t.z_a).signum() * t.run_out } else { zb_part };
                let zb = p.to_machine(setup, zb_part);
                let h = thread_depth(t, internal);
                let n = t.passes.max(1);
                let dir = (zb - za).signum(); // Fahrrichtung
                if t.run_in < t.pitch * 2.0 - 1e-9 {
                    warnings.push(format!("{}: Anlaufweg {} mm ist kürzer als 2 × Steigung – die Achse ist am Gewindeanfang evtl. noch nicht synchron", op.name, fmt_n(t.run_in)));
                }
                let z_start = za - dir * t.run_in.max(t.pitch * 0.5);
                let r_major = t.major / 2.0;
                let r_minor_int = thread_core_d(t, true) / 2.0;
                if tool.flank_angle > 1.0 && (tool.flank_angle - t.angle).abs() > 0.6 {
                    warnings.push(format!("{}: Platte hat {}° Flankenwinkel, das Gewinde {}° – passende Platte wählen", op.name, fmt_n(tool.flank_angle), fmt_n(t.angle)));
                }
                if !has_relief {
                    warnings.push(format!("{}: ohne Freistich muss das Gewinde frei auslaufen können (Freistich als eigenen Schritt hinzufügen)", op.name));
                }
                if internal {
                    let tw = tool.total_width();
                    if tw > 0.0 && 2.0 * r_minor_int < tw + 0.5 - 1e-9 {
                        errors.push(format!("{}: Gewindemeißel passt nicht – Gesamtbreite {:.1} mm, Kernloch nur Ø{:.1}", op.name, tw, 2.0 * r_minor_int));
                        continue;
                    }
                }
                if dir > 0.0 && t.right_hand {
                    warnings.push(format!("{}: Rechtsgewinde wird hier von links nach rechts geschnitten – Spindel M4 nötig, bitte prüfen", op.name));
                }
                let lead = thread_lead(t);
                let half = (t.angle / 2.0 - 0.5).max(1.0);
                // Kegelgewinde: Radius ändert sich entlang Z (großes Ende am Gewindeende z_b)
                let zb_ref = p.to_machine(setup, t.z_b);
                let tap = t.taper.max(0.0) / 2.0;
                let r_tap = |zm: f64| -> f64 {
                    let s_ = (zb_ref - zm) * dir;
                    if internal {
                        tap * s_
                    } else {
                        -tap * s_
                    }
                };
                if tap > 0.0 {
                    warnings.push(format!("{}: Kegelgewinde wird als G33 mit X und Z ausgegeben – vorher in der Luft testen, ob die Steuerung das kann", op.name));
                }
                let mut depths: Vec<f64> = (1..=n).map(|i| h * (i as f64 / n as f64).sqrt()).collect();
                for _ in 0..t.spring {
                    depths.push(h);
                }
                // Rückzug: deutlich über das Gewinde (Sicherheitsabstand X, mindestens 2 mm)
                let back = p.settings.safe_x.max(2.0);
                let clear_r = if internal { (r_minor_int - back.min(r_minor_int * 0.5)).max(0.1) } else { r_major + back };
                em.rapid(P::new(clear_z.max(z_start), stock_r + 1.0));
                if internal {
                    em.rapid(P::new(clear_z.max(z_start), clear_r));
                }
                let starts = t.starts.max(1);
                // zwischen den Durchgängen reicht ein kleiner Abstand über dem, was dort steht
                let hop_r = if internal {
                    (r_minor_int - back.min(r_minor_int * 0.5).min(1.5)).max(clear_r)
                } else {
                    (rest.max_in(z_start.min(zb) - tool.width - 1.0, z_start.max(zb) + tool.width + 1.0).min(stock_r) + 0.8).max(r_major + tap * (zb - z_start).abs() + 1.0).min(clear_r)
                };
                for g in 0..starts {
                    // mehrgängig: Start je Gang um eine Teilung versetzt (Index-Impuls bleibt gleich)
                    let z_g = z_start - dir * t.pitch * g as f64;
                    if starts > 1 {
                        em.comment(format!("Gang {} / {}", g + 1, starts));
                    }
                    for (i, d) in depths.iter().enumerate() {
                        let shift = if t.flank { dir * d * half.to_radians().tan() } else { 0.0 };
                        let zs = z_g + shift;
                        let r = if internal { r_minor_int + d } else { r_major - d };
                        let (r_s, r_e) = (r + r_tap(zs), r + r_tap(zb));
                        em.comment(format!("Gewinde Durchgang {} / {}  Tiefe {:.3}", i + 1, depths.len(), d));
                        em.rapid(P::new(zs, if i == 0 { clear_r } else { hop_r }));
                        em.rapid(P::new(zs, r_s));
                        em.mv.push(LMv::Thread(P::new(zb, r_e), lead));
                        em.pos = P::new(zb, r_e);
                        em.rapid(P::new(zb, if i + 1 == depths.len() { clear_r } else { hop_r }));
                    }
                }
                em.rapid(P::new(z_start, clear_r));
                em.rapid(P::new(clear_z.max(z_start), clear_r));
                em.rapid(P::new(clear_z.max(z_start), stock_r + 1.0));
            }
            LOpKind::Pause => {}
            LOpKind::Freistich => {
                let Some(rl) = &op.relief else {
                    errors.push(format!("{}: keine Fläche gewählt", op.name));
                    continue;
                };
                let (a, b) = rl.range();
                let (ma, mb) = (p.to_machine(setup, a), p.to_machine(setup, b));
                let (g_lo, g_hi) = (ma.min(mb), ma.max(mb));
                if g_hi < z_lim_setup + 1e-6 {
                    warnings.push(format!("{}: liegt hinter Trennlinie/Futter – in der anderen Aufspannung bearbeiten", op.name));
                    continue;
                }
                let r_s = rl.surf_r;
                // höchster Ø zwischen Freistich und Stirn (für die Anfahrt)
                let mut sr = r_s;
                let mut zz = g_hi;
                while zz < 0.0 {
                    if let Some(r) = env_at(&region, zz, true) {
                        sr = sr.max(r);
                    }
                    zz += 0.25;
                }
                match tool.kind {
                    LToolKind::Aussen if !rl.internal => {
                        let lim = (g_lo - rn - 0.3).max(z_lim_setup);
                        let top = Some(g_hi + rn + 0.5);
                        let mut o_r = op.clone();
                        o_r.contour_pass = false;
                        outer_turn(&mut em, &region, tool, &o_r, true, doc, f, r_s, face_allow, lim, clear_z, &mut warnings, top, sr, None, p.stock.bore / 2.0);
                        let mut o_f = op.clone();
                        o_f.allowance = 0.0;
                        outer_turn(&mut em, &region, tool, &o_f, false, doc, f, r_s, face_allow, lim, clear_z, &mut warnings, top, sr, None, p.stock.bore / 2.0);
                    }
                    LToolKind::Stech if !rl.internal => {
                        let w = tool.width.max(0.1);
                        if stech_range(&mut em, &region, tool, op, g_lo, g_hi, r_s, sr, (w * 0.8).min(0.4).max(0.05), f, clear_z, stock_r, &rest, &mut errors) && rl.angle < 89.5 {
                            warnings.push(format!("{}: mit dem Stechmeißel wird die {}°-Flanke gestuft – für eine glatte Flanke einen Drehmeißel nehmen", op.name, fmt_n(rl.angle)));
                        }
                    }
                    LToolKind::Innen if rl.internal => {
                        if hole_r <= 0.0 {
                            errors.push(format!("{}: keine Bohrung vorhanden", op.name));
                            continue;
                        }
                        // Innen-Freistich mit der Bohrstange: Die Stange kann nicht schräg nach außen
                        // „abtauchen“. Deshalb wird radial eingestochen (Stechdrehen) und zum Schluss der
                        // Grund vom Gewindeende her Richtung Bund geschlichtet.
                        let off = tool.nose_offset();
                        let tip = |c: P| P::new(c.x - off.x, c.y - off.y);
                        let z_lo = (g_lo - 0.3).max(z_lim_setup + rn);
                        let z_top = g_hi + rn + 0.5;
                        let bore_c = r_s - rn; // Schneidenmitte auf Bohrungs-Ø
                        let start_c = bore_c - 0.3;
                        let allow = op.allowance.max(0.0).min(0.2);
                        let grown_r = offset_region(&region, -(rn + allow.max(0.1)), 0.002);
                        let grown_f = offset_region(&region, -rn, 0.002);
                        // größter Mittelpunkt-Radius je z (ohne Abtauchgrenze = radial erreichbar)
                        let env_r = Envelope::build(&grown_r, z_top, z_lo, false, 89.9, 0.05);
                        let env_f = Envelope::build(&grown_f, z_top, z_lo, false, 89.9, 0.05);
                        let depth_at = |env: &Envelope, z: f64| -> f64 {
                            let v = env.at(z);
                            if v.is_finite() { v } else { bore_c }
                        };
                        let fp = f * 0.5; // radial mit der Nebenschneide: halber Vorschub
                        em.rapid(P::new(clear_z, tip(P::new(0.0, start_c)).y));
                        // Einstiche von der Bundseite zum Gewinde hin, Abstand ≈ Schneidenradius
                        let step = (rn * 1.2).clamp(0.25, 1.0);
                        let (zl, zr) = (g_lo + rn, g_hi + rn);
                        let mut z = zl;
                        let mut n = 0;
                        while z <= zr + 1e-9 && n < 2000 {
                            let d = depth_at(&env_r, z);
                            if d > start_c + 0.05 {
                                em.rapid(tip(P::new(z, start_c)));
                                em.feed(tip(P::new(z, d)), fp);
                                em.feed(tip(P::new(z, start_c)), f);
                            }
                            z += step;
                            n += 1;
                        }
                        // Schlichten: am gewindeseitigen Ende des Grunds radial hinein, dann Grund, Rundung und Bund
                        let path = env_f.path();
                        let maxr = path.iter().filter(|q| q.x <= zr + 1e-9 && q.x >= zl - rn - 0.5).map(|q| q.y).fold(f64::NEG_INFINITY, f64::max);
                        if maxr.is_finite() && maxr > start_c + 0.05 {
                            // rechtes Ende des Grunds
                            let k0 = path.iter().position(|q| q.x <= zr + 1e-9 && q.y >= maxr - 0.02).unwrap_or(0);
                            let fin: Vec<P> = path[k0..].iter().copied().take_while(|q| q.x >= z_lo - 1e-9).collect();
                            if fin.len() >= 2 {
                                em.rapid(tip(P::new(fin[0].x, start_c)));
                                em.feed(tip(fin[0]), fp);
                                for q in &fin[1..] {
                                    em.feed(tip(*q), f);
                                }
                                let last = *fin.last().unwrap();
                                em.feed(tip(P::new(last.x + 0.2, start_c.min(last.y - 0.2))), f);
                            }
                            if rl.angle < 89.5 {
                                warnings.push(format!("{}: die {}°-Flanke wird mit der Bohrstange in Stufen gestochen (Stufenhöhe ≈ {} mm)", op.name, fmt_n(rl.angle), fmt_n(((step * rl.angle.to_radians().tan()) * 100.0).round() / 100.0)));
                            }
                        }
                        em.rapid(P::new(em.pos.x, tip(P::new(0.0, start_c)).y.min(em.pos.y)));
                        em.rapid(P::new(clear_z, em.pos.y));
                        em.rapid(P::new(clear_z, stock_r + 1.0));
                    }
                    _ => {
                        errors.push(format!(
                            "{}: Werkzeug passt nicht – {} nehmen",
                            op.name,
                            if rl.internal { "eine Bohrstange (Innendrehmeißel)" } else { "einen Außendrehmeißel, der abtauchen kann (z. B. VCMT 35°), oder einen Stechmeißel" }
                        ));
                    }
                }
            }
            LOpKind::Abstechen => {
                let w = tool.width.max(0.1);
                // Bezugspunkt = linke Schneidenecke; die rechte Kante liegt an der Teileseite
                let zp = p.part_off_edge(op, setup) - w;
                let r_end = if p.stock.bore > 0.0 { hole_r - 0.3 } else { -0.2 };
                if let Some(j) = p.jaw_z(setup) {
                    if zp < j + p.chuck.clearance {
                        errors.push(format!("{}: Abstechposition Z{:.1} liegt zu nah am Futter (Backen bei Z{:.1}) – Ausspannlänge erhöhen", op.name, zp, j));
                        continue;
                    }
                }
                em.rapid(P::new(em.pos.x.max(zp), stock_r + 1.0));
                em.rapid(P::new(zp, stock_r + 1.0));
                if op.peck > 0.0 {
                    let mut r = stock_r + 0.5;
                    while r > r_end + 1e-9 {
                        let rn2 = (r - op.peck).max(r_end);
                        em.feed(P::new(zp, rn2), f);
                        if rn2 > r_end + 1e-9 {
                            em.rapid(P::new(zp, rn2 + 0.3));
                        }
                        r = rn2;
                    }
                } else {
                    em.feed(P::new(zp, r_end), f);
                }
                em.rapid(P::new(zp, stock_r + 1.0));
                em.rapid(P::new(clear_z, stock_r + 1.0));
            }
        }
        if tool.kind == LToolKind::Stech && op.kind != LOpKind::Abstechen {
            stech_tighten(&mut em.mv, follow_start.0, follow_start.1, &rest, tool.width.max(0.1));
        }
        if follow {
            if m.css_g96 {
                em.mv.push(LMv::CssOff(rpm));
            } else {
                let vc_eff = std::f64::consts::PI * d_ref * rpm / 1000.0;
                let r_add = match op.kind {
                    LOpKind::SchruppenAussen => doc,
                    LOpKind::SchlichtenAussen => 0.3,
                    _ => 0.0,
                };
                let last = follow_diameter(&mut em.mv, follow_start.0, follow_start.1, rpm, vc_eff, m.min_rpm, m.max_rpm, m.max_feed, 2.0, r_add);
                if (last - rpm).abs() > 0.5 {
                    em.mv.push(LMv::Speed(rpm));
                }
            }
        }
        if op.pause_after {
            em.rapid(P::new(em.pos.x.max(clear_z), em.pos.y.max(stock_r + 2.0)));
            em.rapid(P::new(clear_z, stock_r + 2.0));
            if cur_spin.is_some() {
                em.mv.push(LMv::SpindleOff);
                cur_spin = None;
            }
            em.mv.push(LMv::Pause(format!("nach „{}“: {}", op.name, if op.msg.trim().is_empty() { "Maße prüfen" } else { op.msg.trim() })));
        }
        // Restmaterial nachführen: Stechmeißel räumt über die ganze Breite (Bezug linke Ecke)
        if tool.kind == LToolKind::Stech {
            let w = tool.width.max(0.1);
            let mut pos = pos_start;
            for m in &em.mv[mv_start..] {
                match m {
                    LMv::Feed(q, _) => {
                        // auch seitliche Wege: Schneide in kleinen Schritten mitführen
                        let n = ((q.x - pos.x).abs() / 0.1).ceil().max(1.0) as usize;
                        for k in 1..=n {
                            let c = pos.lerp(*q, k as f64 / n as f64);
                            rest.cut(c, P::new(c.x + w, c.y));
                        }
                        pos = *q;
                    }
                    LMv::Rapid(q) | LMv::Thread(q, _) => pos = *q,
                    _ => {}
                }
            }
        }
        // Restmaterial nachführen (nur Außen-Drehmeißel: über der Spitze ist danach nichts mehr)
        if tool.kind == LToolKind::Aussen && op.kind != LOpKind::Plandrehen {
            let mut pos = pos_start;
            for m in &em.mv[mv_start..] {
                match m {
                    LMv::Feed(q, _) => {
                        rest.cut(pos, *q);
                        pos = *q;
                    }
                    LMv::Rapid(q) | LMv::Thread(q, _) => pos = *q,
                    _ => {}
                }
            }
        }
    }
    let leftover = if p.ops.iter().any(|o| o.enabled && o.setup == setup && o.kind == LOpKind::SchlichtenAussen) {
        leftover_areas(&prof.loops, &rest, z_lim_setup, stock_r)
    } else {
        Vec::new()
    };
    if cur_tool.is_some() {
        em.rapid(start);
        em.mv.push(LMv::SpindleOff);
    }
    LProgram { setup, z_zero: p.zero_z(setup), moves: em.mv, warnings, errors, op_power, passes: em.passes, vals: op_vals, leftover }
}

// ---------------------------------------------------------------------------
// G-Code
// ---------------------------------------------------------------------------

fn f3(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s
    }
}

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
            'Ø' | 'ø' => out.push('D'),
            '°' => out.push_str("deg"),
            '(' | ')' => out.push(' '),
            '–' => out.push('-'),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// G-Code (grblHAL Drehmodus: G18, Durchmesser G7)
/// G-Code ohne Werkzeugkorrekturen (für Vorschau und Simulation)
pub fn write_gcode(prog: &LProgram, title: &str) -> String {
    write_gcode_ex(prog, title, None)
}

/// G-Code für die Maschine: mit `Some(machine)` werden die eingemessenen Werkzeugkorrekturen
/// eingerechnet und der Werkzeugwechsel wie eingestellt (M6 oder M0) ausgegeben.
pub fn write_gcode_ex(prog: &LProgram, title: &str, mach: Option<&Machine>) -> String {
    let mut l: Vec<String> = vec![
        format!("({} - Aufspannung {})", sanitize(title), prog.setup),
        "(erzeugt mit Chiply fuer grblHAL, Drehmodus $32=2)".into(),
        if prog.z_zero.abs() < 1e-9 {
            "(X = Durchmesser, Z0 = Stirnflaeche)".to_string()
        } else {
            format!("(X = Durchmesser, Z0 = {} mm {} der Stirnflaeche des Fertigteils)", f3(prog.z_zero.abs()), if prog.z_zero > 0.0 { "rechts" } else { "links" })
        },
    ];
    if let Some(m) = mach {
        if !m.offsets.is_empty() {
            l.push(format!("(Werkzeugkorrekturen eingerechnet, Bezugswerkzeug T{})", m.ref_tool));
        }
    }
    l.push("G18 G90 G94 G21 G7".into());
    let mut pos: Option<P> = None;
    let mut feed = -1.0;
    let mut first_tool = true;
    let mut off = (0.0f64, 0.0f64);
    let tc_m0 = mach.map_or(false, |m| m.tc_m0);
    let xs = |r: f64, off: (f64, f64)| f3(2.0 * r + off.0);
    let zz = prog.z_zero;
    let zs = |z: f64, off: (f64, f64)| f3(z - zz + off.1);
    for m in &prog.moves {
        match m {
            LMv::Rapid(p) | LMv::Feed(p, _) | LMv::Thread(p, _) => {
                let mut words = String::new();
                let (gx, gz) = match pos {
                    Some(q) => ((p.y - q.y).abs() > 1e-7, (p.x - q.x).abs() > 1e-7),
                    None => (true, true),
                };
                if gx {
                    words += &format!(" X{}", xs(p.y, off));
                }
                if gz {
                    words += &format!(" Z{}", zs(p.x, off));
                }
                match m {
                    LMv::Rapid(_) => {
                        if pos.is_none() {
                            // erste Bewegung: erst X frei, dann Z
                            l.push(format!("G0 X{}", xs(p.y, off)));
                            l.push(format!("G0 Z{}", zs(p.x, off)));
                        } else if !words.is_empty() {
                            l.push(format!("G0{}", words));
                        }
                    }
                    LMv::Feed(_, f) => {
                        if !words.is_empty() {
                            let fw = if (f - feed).abs() > 0.05 {
                                feed = *f;
                                format!(" F{}", f3(f.round()))
                            } else {
                                String::new()
                            };
                            l.push(format!("G1{}{}", words, fw));
                        }
                    }
                    LMv::Thread(_, k) => {
                        l.push(format!("G33{} K{}", words, f3(*k)));
                    }
                    _ => {}
                }
                pos = Some(*p);
            }
            LMv::Comment(c) => l.push(format!("({})", sanitize(c))),
            LMv::Tool(t) => {
                if !first_tool {
                    l.push("M5".into());
                    l.push("M9".into());
                }
                l.push(format!("(Werkzeug: {})", sanitize(&t.label())));
                l.push(format!("(MSG, Werkzeug T{} einsetzen: {})", t.id, sanitize(&t.label())));
                if tc_m0 {
                    l.push("M0".into());
                    l.push(format!("T{}", t.id));
                } else {
                    l.push(format!("T{} M6", t.id));
                }
                if let Some(m) = mach {
                    off = m.total_offset(t.id);
                    if off.0.abs() > 1e-9 || off.1.abs() > 1e-9 {
                        l.push(format!("(Korrektur T{}: X{} Z{})", t.id, f3(off.0), f3(off.1)));
                    }
                }
                // nach dem Wechsel beide Achsen neu ausgeben (erst X frei, dann Z)
                pos = None;
                feed = -1.0;
                first_tool = false;
            }
            LMv::Pause(msg) => {
                l.push(format!("(MSG, Pause: {})", sanitize(msg)));
                l.push("M0".into());
            }
            LMv::Spindle(rpm, ccw, cool) => {
                l.push(format!("S{} {}", f3(rpm.round()), if *ccw { "M4" } else { "M3" }));
                l.push(if *cool { "M8".into() } else { "M9".into() });
                l.push("G4 P2".into());
            }
            LMv::Speed(rpm) => l.push(format!("S{}", f3(rpm.round()))),
            LMv::Css(vc, max) => l.push(format!("G96 S{} D{}", f3(vc.round()), f3(max.round()))),
            LMv::CssOff(rpm) => l.push(format!("G97 S{}", f3(rpm.round()))),
            LMv::SpindleOff => {
                l.push("M9".into());
                l.push("M5".into());
            }
            LMv::OpStart(_) => {}
        }
    }
    if l.last().map(|x| x != "M5").unwrap_or(true) {
        l.push("M5".into());
    }
    l.push("M30".into());
    l.join("\n") + "\n"
}

fn fmt_n(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn default_mat_name() -> String {
    "Baustahl".into()
}

/// Schlichtbahn ohne Planflächen: fast senkrechte Abschnitte werden um `keep` von der Fläche weg
/// verschoben (die Fläche behält ihr Aufmaß), die Durchmesser werden trotzdem bis in die Ecke geschlichtet.
/// `travel`: Fahrrichtung in Z (−1 = zum Futter), `inner`: Innenbearbeitung.
pub fn keep_off_faces(path: &[P], travel: f64, keep: f64, inner: bool) -> Vec<P> {
    if path.len() < 2 {
        return path.to_vec();
    }
    let mut out: Vec<P> = vec![path[0]];
    for w in path.windows(2) {
        let (p, q) = (w[0], w[1]);
        let (dx, dy) = (q.x - p.x, q.y - p.y);
        if dy.abs() > 0.05 && dx.abs() < 0.2 * dy.abs() {
            let s = if inner { travel * keep * dy.signum() } else { -travel * keep * dy.signum() };
            out.push(P::new(p.x + s, p.y));
            out.push(P::new(q.x + s, q.y));
        }
        out.push(q);
    }
    out
}

/// Bereich [g_lo, g_hi] (Maschinen-Z) mit dem Stechmeißel ausstechen; Bezugspunkt linke Schneidenecke.
/// Tiefe je Position aus der Kontur. Gibt false zurück, wenn der Meißel zu breit ist.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn stech_range(em: &mut LEm, region: &[Vec<P>], tool: &LTool, op: &LOp, g_lo: f64, g_hi: f64, r_s: f64, sr: f64, step: f64, f: f64, clear_z: f64, stock_r: f64, rest: &RestR, errors: &mut Vec<String>) -> bool {
    let w = tool.width.max(0.1);
    if w > g_hi - g_lo + 1e-6 {
        errors.push(format!("{}: Stechmeißel ({} mm) ist breiter als der Einstich ({:.2} mm)", op.name, fmt_n(w), g_hi - g_lo));
        return false;
    }
    // tatsächlich noch vorhandenes Material (z. B. wenn beim Schruppen Flächen ausgenommen wurden)
    let mat_g = rest.max_in(g_lo, g_hi).min(stock_r);
    let r_s = r_s.max(mat_g);
    let sr = sr.max(rest.max_in(g_lo.min(em.pos.x), g_hi.max(em.pos.x)).min(stock_r));
    let approach = sr + 1.0;
    em.rapid(P::new(em.pos.x, em.pos.y.max(approach)));
    let mut zl = g_lo;
    let mut first = true;
    loop {
        let zl_c = zl.min(g_hi - w);
        let mut target = f64::NEG_INFINITY;
        // innerhalb der Klinge abtasten (Wände an den Rändern nicht mitzählen)
        let eps = 1e-4;
        for k in 0..=10 {
            if let Some(r) = env_at(region, zl_c + eps + (w - 2.0 * eps) * k as f64 / 10.0, true) {
                target = target.max(r);
            }
        }
        if target.is_finite() && target < r_s - 1e-3 {
            if first {
                em.rapid(P::new(zl_c, approach));
                first = false;
            }
            em.rapid(P::new(zl_c, r_s + 0.5));
            if op.peck > 0.0 {
                let mut r = r_s;
                while r > target + 1e-6 {
                    let rn2 = (r - op.peck).max(target);
                    em.feed(P::new(zl_c, rn2), f);
                    em.rapid(P::new(zl_c, rn2 + 0.2));
                    r = rn2;
                }
            } else {
                em.feed(P::new(zl_c, target), f);
            }
            em.rapid(P::new(zl_c, r_s + 0.5));
        }
        if zl_c >= g_hi - w - 1e-9 {
            break;
        }
        zl += step.max(0.02);
    }
    em.rapid(P::new(em.pos.x, approach));
    em.rapid(P::new(clear_z, approach.max(stock_r + 1.0)));
    true
}

/// Gängige Wendeschneidplatten (ISO 1832) mit passendem Halter – Grundlage der Werkzeugliste
/// (Gruppe, Plattencode, Art, Halter, Hinweis)
pub const ISO_CATALOG: &[(&str, &str, LToolKind, &str, &str)] = &[
    ("C – Rhombus 80° negativ", "CNMG 120404", LToolKind::Aussen, "PCLNR 2020K12", "Schlichten"),
    ("C – Rhombus 80° negativ", "CNMG 120408", LToolKind::Aussen, "PCLNR 2020K12", "Universal / Schruppen"),
    ("C – Rhombus 80° negativ", "CNMG 120412", LToolKind::Aussen, "PCLNR 2020K12", "Schruppen, stabil"),
    ("C – Rhombus 80° negativ", "CNMG 160608", LToolKind::Aussen, "PCLNR 2525M16", "große Zustellung"),
    ("C – Rhombus 80° positiv", "CCMT 060204", LToolKind::Innen, "S10K-SCLCR06", "Bohrstange klein"),
    ("C – Rhombus 80° positiv", "CCMT 09T304", LToolKind::Aussen, "SCLCR 1616H09", "Schlichten, kleine Drehbank"),
    ("C – Rhombus 80° positiv", "CCMT 09T308", LToolKind::Aussen, "SCLCR 1616H09", "Universal, kleine Drehbank"),
    ("C – Rhombus 80° positiv", "CCMT 09T304 innen", LToolKind::Innen, "S16Q-SCLCR09", "Bohrstange"),
    ("D – Rhombus 55° negativ", "DNMG 110404", LToolKind::Aussen, "PDJNR 2020K11", "Kopieren, Schlichten"),
    ("D – Rhombus 55° negativ", "DNMG 150604", LToolKind::Aussen, "PDJNR 2020K15", "Kopieren, Schlichten"),
    ("D – Rhombus 55° negativ", "DNMG 150608", LToolKind::Aussen, "PDJNR 2020K15", "Kopieren, Universal"),
    ("D – Rhombus 55° positiv", "DCMT 070204", LToolKind::Aussen, "SDJCR 1212F07", "Kopieren, kleine Drehbank"),
    ("D – Rhombus 55° positiv", "DCMT 11T304", LToolKind::Aussen, "SDJCR 1616H11", "Kopieren, Schlichten"),
    ("D – Rhombus 55° positiv", "DCMT 11T304 innen", LToolKind::Innen, "S16Q-SDUCR11", "Bohrstange Kopieren"),
    ("V – Rhombus 35° negativ", "VNMG 160404", LToolKind::Aussen, "PVJNR 2020K16", "Feinkopieren, Hinterschnitte"),
    ("V – Rhombus 35° negativ", "VNMG 160408", LToolKind::Aussen, "PVJNR 2020K16", "Kopieren"),
    ("V – Rhombus 35° positiv", "VCMT 110304", LToolKind::Aussen, "SVJCR 1212F11", "Feinkopieren, kleine Drehbank"),
    ("V – Rhombus 35° positiv", "VCMT 160404", LToolKind::Aussen, "SVJCR 2020K16", "Feinkopieren"),
    ("V – Rhombus 35° positiv", "VBMT 110304", LToolKind::Aussen, "SVJBR 1212F11", "Feinkopieren (5° Freiwinkel)"),
    ("V – Rhombus 35° positiv", "VBMT 160404", LToolKind::Aussen, "SVJBR 2020K16", "Feinkopieren"),
    ("T – Dreieck 60°", "TNMG 160404", LToolKind::Aussen, "PTGNR 2020K16", "Schlichten"),
    ("T – Dreieck 60°", "TNMG 160408", LToolKind::Aussen, "PTGNR 2020K16", "Universal"),
    ("T – Dreieck 60°", "TCMT 110204", LToolKind::Aussen, "STGCR 1212F11", "kleine Drehbank"),
    ("T – Dreieck 60°", "TCMT 16T304", LToolKind::Aussen, "STGCR 2020K16", "Universal positiv"),
    ("T – Dreieck 60°", "TCMT 110204 innen", LToolKind::Innen, "S12M-STFCR11", "Bohrstange"),
    ("W – Trigon 80°", "WNMG 060404", LToolKind::Aussen, "PWLNR 2020K06", "Längs + Plan, Schlichten"),
    ("W – Trigon 80°", "WNMG 080404", LToolKind::Aussen, "PWLNR 2020K08", "Längs + Plan, Schlichten"),
    ("W – Trigon 80°", "WNMG 080408", LToolKind::Aussen, "PWLNR 2020K08", "Längs + Plan, Universal"),
    ("S – Quadrat 90°", "SNMG 120408", LToolKind::Aussen, "PSBNR 2020K12", "Schruppen, 75°"),
    ("S – Quadrat 90°", "SCMT 09T304", LToolKind::Aussen, "SSBCR 1616H09", "Fasen, Schruppen klein"),
    ("R – Rund", "RCMT 0602M0", LToolKind::Aussen, "SRDCN 1212F06", "Radien, Ø6"),
    ("R – Rund", "RCMT 0803M0", LToolKind::Aussen, "SRDCN 1616H08", "Radien, Ø8"),
    ("R – Rund", "RCMT 10T3M0", LToolKind::Aussen, "SRDCN 2020K10", "Radien, Ø10"),
    ("Stechen / Abstechen", "MGMN 200-M", LToolKind::Stech, "MGEHR 2020-2", "2 mm"),
    ("Stechen / Abstechen", "MGMN 300-M", LToolKind::Stech, "MGEHR 2020-3", "3 mm"),
    ("Stechen / Abstechen", "MGMN 400-M", LToolKind::Stech, "MGEHR 2525-4", "4 mm"),
    ("Stechen / Abstechen", "MRMN 300", LToolKind::Stech, "MGEHR 2020-3", "3 mm Vollradius"),
    ("Gewinde", "16ER AG60", LToolKind::GewindeAussen, "SER 2020K16", "außen 60°, P 0,5–3"),
    ("Gewinde", "16ER 1.5ISO", LToolKind::GewindeAussen, "SER 2020K16", "außen M, P 1,5 Vollprofil"),
    ("Gewinde", "16ER AG55", LToolKind::GewindeAussen, "SER 2020K16", "außen 55° (Whitworth)"),
    ("Gewinde", "16IR AG60", LToolKind::GewindeInnen, "SNR0016Q16", "innen 60°, ab Bohrung Ø16"),
    ("Gewinde", "11IR A60", LToolKind::GewindeInnen, "SNR0012M11", "innen 60°, ab Bohrung Ø12"),
];


/// Linie, die die runde Schneide wirklich stehen lässt (Berührpunkte), aus der programmierten Bahn eines Drehmeißels.
/// Die programmierte Spitze ist nur gedacht: in Hohlkehlen läuft sie scheinbar durch das Teil, die runde Schneide nicht.
pub fn cut_line(t: &LTool, path: &[P]) -> Vec<P> {
    let (o, rn) = (t.nose_offset(), t.nose_r);
    let s = if t.kind == LToolKind::Innen { -1.0 } else { 1.0 };
    let zside = if t.hand == Hand::L { 1.0 } else { -1.0 };
    let mut out: Vec<P> = Vec::new();
    let mut last: Option<f64> = None;
    for w in path.windows(2) {
        let d = w[1].sub(w[0]);
        if d.x.hypot(d.y) < 1e-9 {
            continue;
        }
        let d = d.norm();
        // Normale zum Werkstück: radial zum Material hin, an Planflächen in Schneidrichtung
        let n = if d.x.abs() < 1e-6 { P::new(zside, 0.0) } else if d.x * s < 0.0 { P::new(-d.y, d.x) } else { P::new(d.y, -d.x) };
        let a = n.y.atan2(n.x);
        let c = w[0].add(o);
        // Übergang: die Schneide rollt um ihre Mitte
        if let Some(l) = last {
            let mut da = a - l;
            while da > std::f64::consts::PI {
                da -= std::f64::consts::TAU;
            }
            while da < -std::f64::consts::PI {
                da += std::f64::consts::TAU;
            }
            let k = (da.abs() / 0.15).ceil() as usize;
            for i in 1..k {
                out.push(P::polar(c, rn, l + da * i as f64 / k as f64));
            }
        }
        out.push(c.add(n.mul(rn)));
        out.push(w[1].add(o).add(n.mul(rn)));
        last = Some(a);
    }
    out
}


/// Eilgänge ohne Schnitt dazwischen: auf die größte Höhe, hinüber und zum letzten Punkt
fn ueber(run: &mut Vec<P>, pos: P) -> Vec<P> {
    let Some(&z) = run.last() else { return Vec::new() };
    let h = run.drain(..).map(|q| q.y).fold(pos.y, f64::max);
    vec![P::new(pos.x, h), P::new(z.x, h), z]
}

/// Wege des Stechmeißels straffen: beim Versetzen nur knapp über das Material, das dort noch steht,
/// bis kurz davor im Eilgang, und Einstiche weglassen, wo nichts mehr zu holen ist.
fn stech_tighten(mv: &mut Vec<LMv>, start: usize, pos0: P, rest: &RestR, w: f64) {
    let mut mat = rest.fine(0.02);
    let tail: Vec<LMv> = mv.drain(start..).collect();
    let mut pos = pos0;
    let mut run: Vec<P> = Vec::new();
    let mut notes: Vec<LMv> = Vec::new();
    let put = |mv: &mut Vec<LMv>, pos: &mut P, q: P| {
        if q.dist(*pos) > 1e-9 {
            mv.push(LMv::Rapid(q));
            *pos = q;
        }
    };
    // weggelassener Einstich: Grund und Vorschub (falls danach doch von dort weitergefahren wird)
    let mut low: Option<(P, f64)> = None;
    let mut todo: std::collections::VecDeque<LMv> = tail.into();
    while let Some(m) = todo.pop_front() {
        match m {
            LMv::Rapid(q) => {
                // Geht es vom weggelassenen Einstich gerade wieder hinauf, entfällt er ganz: im Eilgang hinunter
                // könnte am Rand noch ein dünner Rest stehen
                if let Some((l, _)) = low.take().filter(|(l, _)| (l.x - q.x).abs() > 1e-9 || q.y < l.y) {
                    run.push(l);
                }
                run.push(q)
            }
            LMv::Comment(_) if !run.is_empty() => notes.push(m),
            LMv::Feed(q, f) => {
                let forced = low.is_some();
                let (q, f) = if let Some((l, lf)) = low.take() {
                    todo.push_front(LMv::Feed(q, f));
                    (l, lf)
                } else {
                    (q, f)
                };
                if let Some(&b) = run.last() {
                    let down = (q.x - b.x).abs() < 1e-9 && q.y < b.y;
                    let local = mat.max_in(b.x - 0.15, b.x + w + 0.15);
                    let under = mat.max_in(b.x + 0.03, b.x + w - 0.03);
                    if down && !forced && under - q.y < 0.02 {
                        // hier steht nichts mehr
                        low = Some((q, f));
                        continue;
                    }
                    let yb = if down { b.y.min((local + 0.3).max(q.y)) } else { b.y };
                    let orig = run.iter().map(|q| q.y).fold(pos.y, f64::max);
                    if (b.x - pos.x).abs() > 1e-9 {
                        let (z1, z2) = (b.x.min(pos.x), b.x.max(pos.x));
                        let h = (mat.max_in(z1 - 0.3, z2 + w + 0.3) + 0.5).min(orig).max(pos.y).max(yb);
                        let x = pos.x;
                        put(mv, &mut pos, P::new(x, h));
                        put(mv, &mut pos, P::new(b.x, h));
                    }
                    put(mv, &mut pos, P::new(b.x, yb));
                    run.clear();
                    mv.append(&mut notes);
                }
                let n = ((q.x - pos.x).abs() / 0.02).ceil().max(1.0) as usize;
                for k in 0..=n {
                    let c = pos.lerp(q, k as f64 / n as f64);
                    mat.cut(P::new(c.x + 0.02, c.y), P::new(c.x + w - 0.02, c.y));
                }
                mv.push(LMv::Feed(q, f));
                pos = q;
            }
            other => {
                low = None;
                for q in ueber(&mut run, pos) {
                    put(mv, &mut pos, q);
                }
                mv.append(&mut notes);
                if let LMv::Thread(q, _) = &other {
                    pos = *q;
                }
                mv.push(other);
            }
        }
    }
    for q in ueber(&mut run, pos) {
        put(mv, &mut pos, q);
    }
    mv.append(&mut notes);
}

/// Größter Wert in jedem Fenster [i, i+w] (Raster)
fn slide_max(v: &[f64], w: usize) -> Vec<f64> {
    let mut q: std::collections::VecDeque<usize> = Default::default();
    let mut out = vec![0.0; v.len()];
    for i in (0..v.len()).rev() {
        while q.back().map_or(false, |k| v[*k] <= v[i]) {
            q.pop_back();
        }
        q.push_back(i);
        while q.front().map_or(false, |k| *k > i + w) {
            q.pop_front();
        }
        out[i] = v[*q.front().unwrap()];
    }
    out
}

/// Schruppen mit dem Stechmeißel: überlappend radial einstechen bis aufs Aufmaß, danach die Stufen abfahren.
/// Zusätzliche Einstiche sorgen dafür, dass beim Abfahren seitlich nie mehr als `stech_side` ansteht.
#[allow(clippy::too_many_arguments)]
fn stech_rough(em: &mut LEm, region: &[Vec<P>], tool: &LTool, op: &LOp, rest: &RestR, stock_r: f64, face_allow: f64, z_lim: f64, clear_z: f64, f: f64, ex: &[(f64, f64)], warnings: &mut Vec<String>) {
    let w = tool.width.max(0.1);
    let grown = offset_region(region, -op.allowance.max(0.0), 0.002);
    let dz = 0.02;
    let z_hi = face_allow + w;
    if z_lim >= face_allow - 0.05 {
        return;
    }
    let n = ((z_hi - z_lim) / dz).ceil() as usize + 1;
    let zat = |i: usize| z_lim + i as f64 * dz;
    // Kontur + Aufmaß je Rasterzelle [i, i+1] als oberer Grenzwert (Eckpunkte eingerechnet)
    let mut env = vec![0.0f64; n];
    let rand = Rand::new(&grown);
    let at: Vec<f64> = (0..n).map(|i| rand.at(zat(i), true).unwrap_or(0.0).max(0.0)).collect();
    for i in 0..n {
        env[i] = at[i].max(*at.get(i + 1).unwrap_or(&0.0));
    }
    for q in grown.iter().flatten() {
        let k = ((q.x - z_lim) / dz).floor();
        for i in [k - 1.0, k] {
            if i >= 0.0 && (i as usize) < n && (q.x - (z_lim + i * dz)) >= -1e-9 && (q.x - (z_lim + (i + 1.0) * dz)) <= 1e-9 {
                env[i as usize] = env[i as usize].max(q.y);
            }
        }
    }
    for (a, b) in ex {
        for (i, e) in env.iter_mut().enumerate() {
            if zat(i) < *b && zat(i) + dz > *a {
                *e = stock_r + 0.5;
            }
        }
    }
    // vorhandenes Material
    let mut mat: Vec<f64> = (0..n).map(|i| if zat(i) > face_allow { 0.0 } else { rest.max_in(zat(i) - 0.05, zat(i) + 0.07).min(stock_r) }).collect();
    // Tiefe der Schneide je Lage der linken Ecke
    let cells = (w / dz).ceil() as usize;
    let floor = slide_max(&env, cells);
    let last = n.saturating_sub(cells + 1);
    let safe = rest.max_in(z_lim, z_hi).min(stock_r) + 1.0;
    em.rapid(P::new(clear_z.max(em.pos.x), stock_r + 1.0));
    let (mut count, mut deepest) = (0usize, 0.0f64);
    let mut plunge = |em: &mut LEm, mat: &mut Vec<f64>, i: usize| -> bool {
        let hi = (i + cells).min(n - 1);
        // nur was wirklich unter der Schneide steht
        let top = mat[i..hi.max(i + 1)].iter().copied().fold(0.0, f64::max);
        let b = floor[i];
        if top - b < 0.03 {
            return false;
        }
        let z = zat(i);
        em.rapid(P::new(z, safe));
        em.rapid(P::new(z, (top + 0.5).min(safe)));
        let mut r = top;
        if op.peck > 0.0 {
            while r - op.peck > b + 0.05 {
                r -= op.peck;
                em.feed(P::new(z, r), f);
                em.rapid(P::new(z, r + 0.3));
            }
        }
        em.feed(P::new(z, b), f);
        em.rapid(P::new(z, safe));
        for m in mat[i..hi].iter_mut() {
            *m = m.min(b);
        }
        count += 1;
        deepest = deepest.max(top - b);
        true
    };
    let side = op.stech_side.clamp(0.1, 5.0);
    let auto = if op.stech_strategy == StechStrategy::Stege { w * 1.7 } else { w * 0.75 };
    let step = match op.stech_strategy {
        // Steg höchstens 80 % der Plattenbreite, sonst bleibt neben ihm etwas stehen
        StechStrategy::Stege if op.stech_step > 0.0 => op.stech_step.clamp(w * 1.1, w * 1.8),
        _ if op.stech_step > 0.0 => op.stech_step.min(w * 0.95),
        _ => auto,
    };
    let k_step = ((step / dz).floor() as usize).max(1);
    // im Bereich [a, b] so lange dazustechen, bis seitlich höchstens `side` steht (Schultern, steile Flanken, Stege)
    let fill = |em: &mut LEm, mat: &mut Vec<f64>, plunge: &mut dyn FnMut(&mut LEm, &mut Vec<f64>, usize) -> bool, a: usize, b: usize| {
        for _ in 0..400 {
            let hi = (b + cells).min(n - 1);
            let top = slide_max(&mat[a..hi.max(a + 1)], cells);
            // dort stechen, wo die Schneide am meisten Material wegnimmt
            let mut worst = (0.0f64, usize::MAX);
            for i in a..=b.min(a + top.len() - 1) {
                if top[i - a] - floor[i] > side + 1e-6 {
                    let v: f64 = mat[i..(i + cells).min(n - 1)].iter().step_by(3).map(|m| (m - floor[i]).max(0.0)).sum();
                    if v > worst.0 {
                        worst = (v, i);
                    }
                }
            }
            if worst.1 == usize::MAX || !plunge(em, mat, worst.1) {
                break;
            }
        }
    };
    if op.stech_strategy == StechStrategy::Stechdrehen {
        // Schicht für Schicht: einstechen, dann seitlich bis zur Flanke, nächste Schicht zurück
        let ap = if op.stech_step > 0.0 { op.stech_step } else { tool.doc.max(0.1) }.min(w * 0.5).max(0.1);
        // Bereiche einer Schicht: (linke Ecke von, bis)
        let spans = |c: f64, a: usize, b: usize, mat: &Vec<f64>| -> Vec<(usize, usize)> {
            let mut v = Vec::new();
            let mut i = a;
            while i <= b {
                if floor[i] > c + 1e-9 {
                    i += 1;
                    continue;
                }
                let i0 = i;
                while i <= b && floor[i] <= c + 1e-9 {
                    i += 1;
                }
                let hi = (i - 1 + cells).min(n - 1);
                if mat[i0..hi].iter().any(|m| *m > c + 0.02) {
                    v.push((i0, i - 1));
                }
            }
            v
        };
        let top0 = mat.iter().copied().fold(0.0, f64::max);
        let low = floor[..=last].iter().copied().fold(f64::INFINITY, f64::min);
        let layers = (((top0 - low) / ap) - 1e-6).ceil().max(1.0) as usize;
        let ap = (top0 - low) / layers as f64;
        // Tiefe zuerst: einen Bereich ganz fertig, dann den nächsten (Reihenfolge von rechts nach links)
        let mut stack: Vec<(usize, usize, usize)> = spans(top0 - ap, 0, last, &mat).into_iter().map(|(a, b)| (1, a, b)).collect();
        let mut left = true;
        while let Some((k, a, b)) = stack.pop() {
            let c = top0 - ap * k as f64;
            let (from, to) = if left { (b, a) } else { (a, b) };
            em.rapid(P::new(em.pos.x, safe));
            em.rapid(P::new(zat(from), safe));
            em.feed(P::new(zat(from), c), f * 0.7);
            em.feed(P::new(zat(to), c), f);
            // kurz von der Flanke weg, damit die Schneide nicht reibt
            let off = if to > from { -0.1 } else { 0.1 };
            if a != b {
                em.feed(P::new(zat(to) + off, c + 0.1), f);
            }
            em.rapid(P::new(em.pos.x, safe));
            for m in mat[a..(b + cells).min(n - 1)].iter_mut() {
                *m = m.min(c);
            }
            count += 1;
            deepest = deepest.max(ap);
            left = !left;
            if k < layers {
                stack.extend(spans(c - ap, a, b, &mat).into_iter().map(|(a, b)| (k + 1, a, b)));
            }
        }
    } else {
        // Einstich für Einstich nach links; was dazwischen stehen bleibt, gleich mitnehmen
        let mut i = last;
        let mut prev = last;
        loop {
            plunge(em, &mut mat, i);
            fill(em, &mut mat, &mut plunge, i, prev);
            if i == 0 {
                break;
            }
            prev = i;
            i = i.saturating_sub(k_step);
        }
        fill(em, &mut mat, &mut plunge, 0, last);
    }
    if count == 0 {
        warnings.push(format!("{}: kein Material mehr zum Einstechen vorhanden", op.name));
        em.rapid(P::new(clear_z, stock_r + 1.0));
        return;
    }
    if tool.max_depth > 0.0 && deepest > tool.max_depth + 1e-6 {
        warnings.push(format!("{}: sticht bis {} mm tief, der Stechmeißel kann nur {} mm – vorher mit einem Drehmeißel vorschruppen", op.name, fmt_n((deepest * 10.0).ceil() / 10.0), fmt_n(tool.max_depth)));
    }
    em.note_passes(count, step, deepest);
    if op.contour_pass {
        // Stufen abfahren: Sprünge senkrecht, sonst geradlinig
        let mut path = vec![P::new(zat(last), floor[last])];
        for i in (0..last).rev() {
            let (a, b) = (floor[i + 1], floor[i]);
            if (a - b).abs() > 0.04 {
                let m = a.max(b);
                path.push(P::new(zat(i + 1), m));
                path.push(P::new(zat(i), m));
            }
            path.push(P::new(zat(i), b));
        }
        let path = simplify_above(&path);
        // Abschnitte ohne Material (ausgenommene Flächen, Rohteil-Ø) im Eilgang überspringen
        let cut_r = stock_r - 0.01;
        let mut down = false;
        for q in path {
            if q.y >= cut_r {
                if down {
                    em.feed(P::new(em.pos.x, cut_r.max(em.pos.y)), f);
                    em.rapid(P::new(em.pos.x, safe));
                    down = false;
                }
                continue;
            }
            if !down {
                em.rapid(P::new(em.pos.x, safe));
                em.rapid(P::new(q.x, safe));
                em.feed(q, f);
                down = true;
            } else {
                em.feed(q, f);
            }
        }
    }
    em.rapid(P::new(em.pos.x, safe.max(em.pos.y)));
    em.rapid(P::new(em.pos.x, stock_r + 1.0));
    em.rapid(P::new(clear_z, stock_r + 1.0));
}

/// Punkte weglassen, die höchstens 0,004 mm von der Geraden abweichen
fn simplify_above(p: &[P]) -> Vec<P> {
    let mut out = vec![p[0]];
    let mut a = 0;
    while a + 1 < p.len() {
        let mut b = a + 1;
        while b + 1 < p.len() && b - a < 600 {
            let (u, v) = (p[a], p[b + 1]);
            let d = v.sub(u);
            let l = d.x.hypot(d.y);
            if l < 1e-9 || p[a + 1..=b].iter().any(|q| {
                let e = q.sub(u);
                let t = (e.x * d.x + e.y * d.y) / (l * l);
                ((e.x * d.y - e.y * d.x) / l).abs() > 0.004 || !(-1e-9..=1.0 + 1e-9).contains(&t)
            }) {
                break;
            }
            b += 1;
        }
        out.push(p[b]);
        a = b;
    }
    out
}

/// Flächen zwischen Kontur und stehengebliebenem Material (nach allen Schritten)
fn leftover_areas(region: &[Vec<P>], rest: &RestR, z_lim: f64, stock_r: f64) -> Vec<Vec<P>> {
    let dz = 0.1;
    let n = ((-z_lim) / dz).floor().max(0.0) as usize;
    let rand = Rand::new(region);
    let real: Vec<f64> = (0..=n).map(|i| rand.at(-(i as f64) * dz, true).unwrap_or(0.0)).collect();
    let mut out = Vec::new();
    let mut cur: Vec<(f64, f64, f64)> = Vec::new();
    for i in 0..=n + 1 {
        let hit = (i <= n)
            .then(|| {
                let z = -(i as f64) * dz;
                let m = rest.max_in(z, z).min(stock_r);
                // an steilen Flanken ist das Raster ungenau: Nachbarn mit ansehen
                let near = real[i.saturating_sub(3)..=(i + 3).min(n)].iter().copied().fold(0.0, f64::max);
                (z, real[i], m, m > near + 0.12)
            })
            .filter(|h| h.3);
        match hit {
            Some(h) => cur.push((h.0, h.1, h.2)),
            None => {
                if cur.len() >= 3 {
                    let mut poly: Vec<P> = cur.iter().map(|c| P::new(c.0, c.1)).collect();
                    poly.extend(cur.iter().rev().map(|c| P::new(c.0, c.2)));
                    out.push(poly);
                }
                cur.clear();
            }
        }
    }
    out
}
