//! Testprogramme: Testlaserung für Leistung und Geschwindigkeit, Schnittfuge, Brennpunkt, Kreuze für die Kamera.

use super::geraet::Geraet;
use super::job::{Job, Satz};
use super::material::{wert, Material, Wert};
use super::projekt::bahnen_fahren;
use super::raster;
use super::strich;
use crate::fraes::geom::P;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TestArt {
    Schneiden,
    Linie,
    Flaeche,
}

/// Raster aus Feldern: nach rechts schneller, nach oben stärker
#[derive(Clone, PartialEq, Debug)]
pub struct Raster {
    pub art: TestArt,
    pub leistung: [f64; 2],
    pub tempo: [f64; 2],
    pub n: [usize; 2],
    /// Kantenlänge und Abstand der Felder in mm
    pub feld: f64,
    pub abstand: f64,
    pub zeile: f64,
    /// linke untere Ecke
    pub ort: P,
    /// Beschriftung
    pub schrift: Wert,
}

fn stufe(b: [f64; 2], i: usize, n: usize) -> f64 {
    let v = if n < 2 { b[0] } else { b[0] + (b[1] - b[0]) * i as f64 / (n - 1) as f64 };
    if v >= 20.0 { v.round() } else { (v * 10.0).round() / 10.0 }
}

fn komma(v: f64) -> String {
    format!("{v}").replace('.', ",")
}

const SCHRIFT: f64 = 2.6;

impl Raster {
    pub fn neu(art: TestArt, m: &Material, staerke: f64, g: &Geraet) -> Raster {
        let w = match art {
            TestArt::Schneiden => m.schnitt(staerke).0,
            TestArt::Linie => m.linie,
            TestArt::Flaeche => m.flaeche,
        };
        let hoch = (w.leistung * 1.5).min(g.grenze);
        Raster {
            art,
            leistung: [(w.leistung * 0.5).max(g.zuend).min(hoch).round(), hoch.round()],
            tempo: [(w.tempo * 0.5).max(1.0).round(), (w.tempo * 1.75).min(g.v_max[0]).round().max(2.0)],
            n: [6, 5],
            feld: if art == TestArt::Schneiden { 10.0 } else { 8.0 },
            abstand: if art == TestArt::Schneiden { 4.0 } else { 3.0 },
            zeile: m.zeile,
            ort: P::new(5.0, 5.0),
            schrift: wert(m.linie.leistung.max(g.zuend + 2.0).min(g.grenze), m.linie.tempo.min(60.0), 1),
        }
    }

    pub fn wert(&self, i: usize, j: usize) -> Wert {
        wert(stufe(self.leistung, j, self.n[1]), stufe(self.tempo, i, self.n[0]), 1)
    }

    /// linke untere Ecke von Feld (i, j)
    pub fn ecke(&self, i: usize, j: usize) -> P {
        let r = self.feld + self.abstand;
        self.ort.add(P::new(2.0 * SCHRIFT + 9.0 + i as f64 * r, 2.0 * SCHRIFT + 7.0 + j as f64 * r))
    }

    pub fn job(&self, g: &Geraet, tisch: Option<f64>) -> Job {
        let mut j = Job::default();
        let s = &mut j.saetze;
        if let Some(z) = tisch {
            s.push(Satz::Tisch(z));
        }
        // Beschriftung zuerst, sie bleibt lesbar, auch wenn Felder herausfallen
        let mut l: Vec<(Vec<P>, bool)> = Vec::new();
        let mut dazu = |t: Vec<Vec<P>>| l.extend(t.into_iter().map(|p| (p, false)));
        for i in 0..self.n[0] {
            let t = komma(stufe(self.tempo, i, self.n[0]));
            let e = self.ecke(i, 0);
            dazu(strich::text(&t, P::new(e.x + (self.feld - strich::breite(&t, SCHRIFT)) / 2.0, e.y - SCHRIFT - 2.0), SCHRIFT, false));
        }
        for k in 0..self.n[1] {
            let t = komma(stufe(self.leistung, k, self.n[1]));
            let e = self.ecke(0, k);
            dazu(strich::text(&t, P::new(e.x - 2.0 - strich::breite(&t, SCHRIFT), e.y + (self.feld - SCHRIFT) / 2.0), SCHRIFT, false));
        }
        let (e0, e1) = (self.ecke(0, 0), self.ecke(self.n[0] - 1, self.n[1] - 1));
        let mitte = P::new((e0.x + e1.x + self.feld) / 2.0, (e0.y + e1.y + self.feld) / 2.0);
        dazu(strich::text("mm/s", P::new(mitte.x - strich::breite("mm/s", SCHRIFT) / 2.0, self.ort.y + 0.6), SCHRIFT, false));
        dazu(strich::text("%", P::new(self.ort.x + SCHRIFT, mitte.y - 1.0), SCHRIFT, true));
        s.push(Satz::Text("Beschriftung".into()));
        s.push(Satz::An { konstant: false });
        let mut kopf = bahnen_fahren(&l, &self.schrift, self.ort, s);
        s.push(Satz::Aus);
        if g.luft && self.art == TestArt::Schneiden {
            s.push(Satz::Luft(true));
        }
        // schnell und schwach zuerst: kleinste Brandgefahr am Anfang
        for k in 0..self.n[1] {
            for i in (0..self.n[0]).rev() {
                let (e, w) = (self.ecke(i, k), self.wert(i, k));
                let q = [e, e.add(P::new(self.feld, 0.0)), e.add(P::new(self.feld, self.feld)), e.add(P::new(0.0, self.feld))];
                s.push(Satz::Text(format!("{} % {} mm/s", w.leistung, w.tempo)));
                s.push(Satz::An { konstant: false });
                match self.art {
                    TestArt::Schneiden => kopf = bahnen_fahren(&[(q.to_vec(), true)], &w, kopf, s),
                    TestArt::Linie => {
                        let z: Vec<(Vec<P>, bool)> = (0..4).map(|n| { let y = e.y + self.feld * (n as f64 + 0.5) / 4.0; (vec![P::new(e.x, y), P::new(e.x + self.feld, y)], false) }).collect();
                        kopf = bahnen_fahren(&z, &w, kopf, s);
                    }
                    TestArt::Flaeche => {
                        raster::fahren(&raster::fuellen(&[q.to_vec()], self.zeile, w.leistung as f32), w.tempo, g, s);
                    }
                }
                s.push(Satz::Aus);
            }
        }
        if g.luft && self.art == TestArt::Schneiden {
            s.push(Satz::Luft(false));
        }
        abschluss(j, g)
    }
}

fn abschluss(mut j: Job, g: &Geraet) -> Job {
    if let Err(e) = j.passt(g) {
        j.fehler.push(e);
    }
    j
}

/// Quadrat ohne Fugenausgleich: nachmessen ergibt die Schnittfuge
pub fn fuge(ort: P, kante: f64, w: &Wert, g: &Geraet, tisch: Option<f64>) -> Job {
    let mut s: Vec<Satz> = tisch.map(Satz::Tisch).into_iter().collect();
    if g.luft {
        s.push(Satz::Luft(true));
    }
    s.push(Satz::An { konstant: false });
    let q = vec![ort, ort.add(P::new(kante, 0.0)), ort.add(P::new(kante, kante)), ort.add(P::new(0.0, kante))];
    bahnen_fahren(&[(q, true)], w, ort, &mut s);
    s.push(Satz::Aus);
    if g.luft {
        s.push(Satz::Luft(false));
    }
    abschluss(Job { saetze: s, ..Default::default() }, g)
}

/// Brennpunkt-Test: nummerierte Linien, jede bei anderer Tischhöhe
#[derive(Clone, PartialEq, Debug)]
pub struct Fokus {
    pub n: usize,
    /// Höhe der ersten Linie und Schritt (mit Motor: Z-Wert)
    pub von: f64,
    pub schritt: f64,
    pub ort: P,
    pub laenge: f64,
    pub w: Wert,
}

impl Fokus {
    /// Z für Linie `i` (ab 1)
    pub fn hoehe(&self, i: usize) -> f64 {
        self.von + (i.max(1) - 1) as f64 * self.schritt
    }

    /// Feiner Test rund um die beste Linie des groben
    pub fn fein(&self, beste: usize) -> Fokus {
        let s = self.schritt / 10.0;
        Fokus { von: self.hoehe(beste) - s * (self.n / 2) as f64, schritt: s, ..self.clone() }
    }

    pub fn job(&self, g: &Geraet) -> Job {
        let mut j = Job::default();
        let zeile = 4.0;
        for i in 1..=self.n.max(1) {
            let y = self.ort.y + (i - 1) as f64 * zeile;
            let s = &mut j.saetze;
            if g.tisch {
                s.push(Satz::Tisch(self.hoehe(i)));
            } else if i > 1 {
                s.push(Satz::Halt(format!("Tisch um {} mm verstellen, dann weiter mit Linie {}", komma((self.schritt.abs() * 100.0).round() / 100.0), i)));
            }
            s.push(Satz::Text(format!("Linie {i}")));
            s.push(Satz::An { konstant: false });
            let t = i.to_string();
            let mut l: Vec<(Vec<P>, bool)> = strich::text(&t, P::new(self.ort.x, y - 1.2), 2.4, false).into_iter().map(|p| (p, false)).collect();
            // jede fünfte Linie länger, das hilft beim Zählen
            let lang = self.laenge + if i % 5 == 0 { 6.0 } else { 0.0 };
            l.push((vec![P::new(self.ort.x + 7.0, y), P::new(self.ort.x + 7.0 + lang, y)], false));
            bahnen_fahren(&l, &self.w, P::new(self.ort.x, y), s);
            s.push(Satz::Aus);
        }
        if g.tisch {
            let (a, b) = (self.hoehe(1), self.hoehe(self.n));
            if (a - b).abs() > g.hub + 1e-9 {
                j.fehler.push(format!("Der Test braucht {:.1} mm Tischweg, eingestellt sind {:.1} mm Hub.", (a - b).abs(), g.hub));
            }
        }
        abschluss(j, g)
    }
}

/// Kreuze zum Kalibrieren der Kamera: 3 × 3 über den Bauraum verteilt
pub fn kreuze(g: &Geraet) -> [P; 9] {
    let mut o = [P::new(0.0, 0.0); 9];
    for (k, q) in o.iter_mut().enumerate() {
        *q = P::new(g.feld[0] * [0.1, 0.5, 0.9][k % 3], g.feld[1] * [0.1, 0.5, 0.9][k / 3]);
    }
    o
}

pub fn kreuze_job(g: &Geraet, w: &Wert, tisch: Option<f64>) -> Job {
    let mut l = Vec::new();
    for (k, q) in kreuze(g).iter().enumerate() {
        l.push((vec![q.add(P::new(-4.0, 0.0)), q.add(P::new(4.0, 0.0))], false));
        l.push((vec![q.add(P::new(0.0, -4.0)), q.add(P::new(0.0, 4.0))], false));
        l.extend(strich::text(&(k + 1).to_string(), q.add(P::new(1.5, 1.5)), 3.0, false).into_iter().map(|p| (p, false)));
    }
    let mut s: Vec<Satz> = tisch.map(Satz::Tisch).into_iter().collect();
    s.push(Satz::An { konstant: false });
    bahnen_fahren(&l, w, P::new(0.0, 0.0), &mut s);
    s.push(Satz::Aus);
    abschluss(Job { saetze: s, ..Default::default() }, g)
}

/// Testpuls: Laser für `ms` an. Das Board schaltet selbst wieder aus, auch wenn die Verbindung abreißt.
pub fn puls(g: &Geraet, leistung: f64, ms: f64) -> Vec<String> {
    vec!["G1F600".into(), format!("M3S{}", g.s(leistung)), format!("G4P{:.3}", ms.clamp(1.0, 5000.0) / 1000.0), "M5S0".into(), "G0".into()]
}
