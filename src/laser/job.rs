//! Laser-Programm: Folge von Sätzen, G-Code daraus, Prüfung der Grenzen.

use super::geraet::Geraet;
use crate::fraes::geom::{BBox, P};
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub enum Satz {
    /// ohne Laser hinfahren
    Fahr(P),
    /// Linie mit Leistung (%) und Geschwindigkeit (mm/s); Leistung 0 = Laser aus
    Linie { nach: P, s: f32, v: f32 },
    /// Laser bereit; `konstant` = M3, sonst M4 (Leistung geht mit der Geschwindigkeit mit)
    An { konstant: bool },
    Aus,
    /// Tischhöhe
    Tisch(f64),
    /// anhalten, bis man auf „Weiter“ drückt
    Halt(String),
    Luft(bool),
    Text(String),
}

/// Fertiges Programm in Feld-Koordinaten
#[derive(Clone, Debug, Default)]
pub struct Job {
    pub saetze: Vec<Satz>,
    pub hinweise: Vec<String>,
    /// damit darf nicht gestartet werden
    pub fehler: Vec<String>,
    /// so schräg liegt das Werkstück: der Rahmen wird ebenso abgefahren
    pub winkel: f64,
}

fn zahl(out: &mut String, v: f64, stellen: usize) {
    let mut s = format!("{:.*}", stellen, v);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    out.push_str(&s);
}

fn rund(v: f64) -> i64 {
    (v * 1000.0).round() as i64
}

/// Was außerhalb des Bauraums liegt, als Text
pub fn passt(b: Option<BBox>, g: &Geraet) -> Result<(), String> {
    let Some(b) = b else { return Err("Es gibt nichts zu lasern.".into()) };
    let zu = [("links", -b.min.x), ("vorne", -b.min.y), ("rechts", b.max.x - g.feld[0]), ("hinten", b.max.y - g.feld[1])];
    let l: Vec<String> = zu.iter().filter(|z| z.1 > 1e-3).map(|z| format!("{} um {} mm", z.0, format!("{:.1}", z.1.max(0.1)).replace('.', ","))).collect();
    if l.is_empty() { Ok(()) } else { Err(format!("Ragt über den Bauraum hinaus: {}.", l.join(", "))) }
}

impl Job {
    /// Rechteck um alles, was gelasert wird
    pub fn rahmen(&self) -> Option<BBox> {
        let mut b = BBox::empty();
        let mut pos = P::new(0.0, 0.0);
        for s in &self.saetze {
            match s {
                Satz::Fahr(q) => pos = *q,
                Satz::Linie { nach, s, .. } => {
                    if *s > 0.0 {
                        b.add(pos);
                        b.add(*nach);
                    }
                    pos = *nach;
                }
                _ => {}
            }
        }
        b.is_valid().then_some(b)
    }

    /// Rechteck um alle Wege, auch die ohne Laser
    pub fn wege(&self) -> Option<BBox> {
        let mut b = BBox::empty();
        for s in &self.saetze {
            match s {
                Satz::Fahr(q) => b.add(*q),
                Satz::Linie { nach, .. } => b.add(*nach),
                _ => {}
            }
        }
        b.is_valid().then_some(b)
    }

    pub fn verschoben(mut self, d: P) -> Job {
        for s in &mut self.saetze {
            match s {
                Satz::Fahr(q) => *q = q.add(d),
                Satz::Linie { nach, .. } => *nach = nach.add(d),
                _ => {}
            }
        }
        self
    }

    /// Was außerhalb des Bauraums liegt, als Text
    pub fn passt(&self, g: &Geraet) -> Result<(), String> {
        passt(self.wege(), g)
    }

    /// G-Code für GRBL im Lasermodus ($32=1)
    pub fn gcode(&self, g: &Geraet, name: &str) -> String {
        self.gcode_zeilen(g, name).0
    }

    /// G-Code und zu jeder Zeile der Satz, aus dem sie stammt
    pub fn gcode_zeilen(&self, g: &Geraet, name: &str) -> (String, Vec<u32>) {
        let mut satz: Vec<u32> = Vec::with_capacity(self.saetze.len() + 12);
        let mut o = String::with_capacity(self.saetze.len() * 14 + 200);
        let rein: String = name.chars().filter(|c| !"();".contains(*c) && !c.is_control()).collect();
        let _ = writeln!(o, "; Chiply Laser: {rein}");
        o.push_str("; Null = vorne links im Bauraum, S 100 % = ");
        zahl(&mut o, g.s_max, 0);
        o.push_str("\nG21 G90 G94\nM5 S0\n");
        // zuletzt ausgegebene Werte in 1/1000 mm
        let mut pos: Option<(i64, i64)> = None;
        let mut s_alt: i64 = 0;
        let mut f_alt: i64 = -1;
        let mut modus = 0u8;
        let mut an = false;
        let xy = |o: &mut String, pos: &mut Option<(i64, i64)>, q: P| -> bool {
            let n = (rund(q.x), rund(q.y));
            let alt = *pos;
            if alt.map_or(true, |a| a.0 != n.0) {
                o.push('X');
                zahl(o, n.0 as f64 / 1000.0, 3);
            }
            if alt.map_or(true, |a| a.1 != n.1) {
                o.push('Y');
                zahl(o, n.1 as f64 / 1000.0, 3);
            }
            *pos = Some(n);
            alt != Some(n)
        };
        let mut bis = 0;
        for (i, s) in self.saetze.iter().enumerate() {
            // Zeilen des Satzes davor
            let n = o.as_bytes()[bis..].iter().filter(|b| **b == b'\n').count();
            satz.resize(satz.len() + n, i.saturating_sub(1) as u32);
            bis = o.len();
            match s {
                Satz::Fahr(q) => {
                    if pos == Some((rund(q.x), rund(q.y))) {
                        continue;
                    }
                    o.push_str("G0");
                    xy(&mut o, &mut pos, *q);
                    if s_alt != 0 {
                        o.push_str("S0");
                    }
                    s_alt = 0;
                    modus = 0;
                    o.push('\n');
                }
                Satz::Linie { nach, s, v } => {
                    if pos == Some((rund(nach.x), rund(nach.y))) {
                        continue;
                    }
                    if modus != 1 {
                        o.push_str("G1");
                        modus = 1;
                    }
                    xy(&mut o, &mut pos, *nach);
                    let sw = if an { g.s(*s as f64) as i64 } else { 0 };
                    if sw != s_alt {
                        let _ = write!(o, "S{sw}");
                        s_alt = sw;
                    }
                    let fw = (*v as f64 * 60.0).round().max(1.0) as i64;
                    if fw != f_alt {
                        let _ = write!(o, "F{fw}");
                        f_alt = fw;
                    }
                    o.push('\n');
                }
                Satz::An { konstant } => {
                    o.push_str(if *konstant { "M3S0\n" } else { "M4S0\n" });
                    an = true;
                    s_alt = 0;
                }
                Satz::Aus => {
                    o.push_str("M5S0\n");
                    an = false;
                    s_alt = 0;
                }
                Satz::Tisch(z) => {
                    o.push_str("G0Z");
                    zahl(&mut o, *z, 3);
                    o.push('\n');
                    modus = 0;
                }
                Satz::Halt(t) => {
                    let _ = writeln!(o, "M0 ; {}", t.replace('\n', " "));
                }
                Satz::Luft(an) => o.push_str(if *an { "M8\n" } else { "M9\n" }),
                Satz::Text(t) => {
                    let _ = writeln!(o, "; {}", t.replace('\n', " "));
                }
            }
        }
        if an {
            o.push_str("M5S0\n");
        }
        if g.luft {
            o.push_str("M9\n");
        }
        if g.parken {
            o.push_str("G0X");
            zahl(&mut o, g.park[0], 3);
            o.push('Y');
            zahl(&mut o, g.park[1], 3);
            o.push('\n');
        }
        o.push_str("M2\n");
        let n = o.as_bytes()[bis..].iter().filter(|b| **b == b'\n').count();
        satz.resize(satz.len() + n, self.saetze.len().saturating_sub(1) as u32);
        (o, satz)
    }

    /// Ecken des Rahmens, schräg wie das Werkstück. Ragt er so aus dem Bauraum, gerade.
    pub fn rahmen_ecken(&self, feld: [f64; 2]) -> Option<[P; 4]> {
        let b = self.rahmen()?;
        let gerade = [b.min, P::new(b.max.x, b.min.y), b.max, P::new(b.min.x, b.max.y)];
        if self.winkel.abs() < 0.01 {
            return Some(gerade);
        }
        let (s, c) = self.winkel.to_radians().sin_cos();
        let mut r = BBox::empty();
        let mut pos = P::new(0.0, 0.0);
        let hin = |q: P| P::new(q.x * c + q.y * s, -q.x * s + q.y * c);
        for z in &self.saetze {
            match z {
                Satz::Fahr(q) => pos = *q,
                Satz::Linie { nach, s, .. } => {
                    if *s > 0.0 {
                        r.add(hin(pos));
                        r.add(hin(*nach));
                    }
                    pos = *nach;
                }
                _ => {}
            }
        }
        let e = [r.min, P::new(r.max.x, r.min.y), r.max, P::new(r.min.x, r.max.y)].map(|q| P::new(q.x * c - q.y * s, q.x * s + q.y * c));
        Some(if e.iter().all(|q| q.x >= 0.0 && q.y >= 0.0 && q.x <= feld[0] && q.y <= feld[1]) { e } else { gerade })
    }

    /// Rahmen ohne Laser abfahren
    pub fn rahmen_fahren(&self, v: f64, feld: [f64; 2]) -> Option<Job> {
        let q = self.rahmen_ecken(feld)?;
        let e = [q[0], q[1], q[2], q[3], q[0]];
        let mut s = vec![Satz::Aus, Satz::Fahr(e[0])];
        s.extend(e[1..].iter().map(|q| Satz::Linie { nach: *q, s: 0.0, v: v as f32 }));
        Some(Job { saetze: s, ..Default::default() })
    }
}

/// Laser-Programm zum Prüfen wieder einlesen: (Weg von, nach, S, F, Laser bereit) je Bewegung
pub fn lesen(code: &str) -> Vec<(P, P, f64, f64, bool)> {
    let (mut pos, mut s, mut f, mut g, mut an) = (P::new(0.0, 0.0), 0.0, 0.0, 0, false);
    let mut out = Vec::new();
    for l in code.lines() {
        let l = crate::sender::clean_line(l);
        let mut q = pos;
        let mut weg = false;
        let mut rest = l.as_str();
        while !rest.is_empty() {
            let c = rest.as_bytes()[0] as char;
            let e = rest[1..].find(|c: char| c.is_ascii_alphabetic()).map_or(rest.len(), |i| i + 1);
            let v: f64 = rest[1..e].parse().unwrap_or(0.0);
            match c {
                'G' if v == 0.0 || v == 1.0 => g = v as i32,
                'M' => an = match v as i32 { 3 | 4 => true, 5 | 2 => false, _ => an },
                'X' => { q.x = v; weg = true }
                'Y' => { q.y = v; weg = true }
                'S' => s = v,
                'F' => f = v,
                _ => {}
            }
            rest = &rest[e..];
        }
        if weg {
            out.push((pos, q, if g == 1 && an { s } else { 0.0 }, if g == 1 { f } else { 0.0 }, an));
            pos = q;
        }
    }
    out
}
