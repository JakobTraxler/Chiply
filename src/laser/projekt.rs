//! Laser-Projekt: Teile auf dem Bauraum, Material und Stärke, und das Programm daraus.

use super::geraet::Geraet;
use super::job::{Job, Satz};
use super::material::{Material, Quelle, Wert};
use super::raster::{self, BildEin};
use crate::fraes::dxf::RawPath;
use crate::fraes::geom::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Art {
    Schneiden,
    Linie,
    Flaeche,
    Aus,
}

impl Art {
    pub const ALLE: [Art; 4] = [Art::Schneiden, Art::Linie, Art::Flaeche, Art::Aus];
    pub fn name(self) -> &'static str {
        match self {
            Art::Schneiden => "Schneiden",
            Art::Linie => "Linie gravieren",
            Art::Flaeche => "Fläche gravieren",
            Art::Aus => "Nicht lasern",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Bahn {
    pub pts: Vec<P>,
    pub zu: bool,
    pub art: Art,
}

/// Graubild, im Projekt als PNG gespeichert
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Pixel {
    pub w: usize,
    pub h: usize,
    pub v: Vec<u8>,
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64(d: &[u8]) -> String {
    let mut o = String::with_capacity(d.len() * 4 / 3 + 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            o.push(if k <= c.len() { B64[(n >> (18 - 6 * k)) as usize & 63] as char } else { '=' });
        }
    }
    o
}

pub fn b64_lesen(s: &str) -> Option<Vec<u8>> {
    let (mut o, mut n, mut bits) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s.bytes().filter(|c| *c != b'=') {
        let v = B64.iter().position(|b| *b == c)? as u32;
        n = n << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            o.push((n >> bits) as u8);
            n &= (1 << bits) - 1;
        }
    }
    Some(o)
}

mod pixel_png {
    use super::*;
    pub fn serialize<S: serde::Serializer>(p: &Arc<Pixel>, s: S) -> Result<S::Ok, S::Error> {
        let mut b = Vec::new();
        let im = image::GrayImage::from_raw(p.w as u32, p.h as u32, p.v.clone()).ok_or_else(|| serde::ser::Error::custom("Bild"))?;
        im.write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).map_err(serde::ser::Error::custom)?;
        s.serialize_str(&b64(&b))
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Arc<Pixel>, D::Error> {
        let s = String::deserialize(d)?;
        let b = b64_lesen(&s).ok_or_else(|| serde::de::Error::custom("Bild beschädigt"))?;
        let im = image::load_from_memory(&b).map_err(serde::de::Error::custom)?.to_luma8();
        Ok(Arc::new(Pixel { w: im.width() as usize, h: im.height() as usize, v: im.into_raw() }))
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Inhalt {
    /// Punkte um die Mitte (0/0), in mm
    Vektor(Vec<Bahn>),
    Bild {
        #[serde(with = "pixel_png")]
        px: Arc<Pixel>,
        ein: BildEin,
    },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Teil {
    pub name: String,
    pub inhalt: Inhalt,
    /// Größe bei Maßstab 1
    pub gr: [f64; 2],
    pub mitte: P,
    /// Maßstab, negativ = gespiegelt
    pub mass: [f64; 2],
    /// Grad gegen den Uhrzeigersinn
    pub dreh: f64,
    /// im Baum ausgeblendet: wird nicht gelasert
    #[serde(default)]
    pub aus: bool,
}

impl Teil {
    pub fn vektor(name: &str, raw: Vec<RawPath>, art: Art) -> Option<Teil> {
        let mut b = BBox::empty();
        raw.iter().flat_map(|r| &r.pts).for_each(|q| b.add(*q));
        if !b.is_valid() {
            return None;
        }
        let c = b.center();
        let bahnen: Vec<Bahn> = raw.into_iter().filter(|r| r.pts.len() >= 2).map(|r| Bahn {
            pts: r.pts.iter().map(|q| q.sub(c)).collect(),
            zu: r.closed && r.pts.len() >= 3,
            art,
        }).collect();
        if bahnen.is_empty() {
            return None;
        }
        Some(Teil { name: name.into(), inhalt: Inhalt::Vektor(bahnen), gr: [b.max.x - b.min.x, b.max.y - b.min.y], mitte: c, mass: [1.0, 1.0], dreh: 0.0, aus: false })
    }

    pub fn bild(name: &str, px: Pixel, breite: f64) -> Teil {
        let h = breite * px.h as f64 / px.w.max(1) as f64;
        Teil { name: name.into(), inhalt: Inhalt::Bild { px: Arc::new(px), ein: BildEin::default() }, gr: [breite, h], mitte: P::new(breite / 2.0, h / 2.0), mass: [1.0, 1.0], dreh: 0.0, aus: false }
    }

    pub fn welt(&self, q: P) -> P {
        let (s, c) = self.dreh.to_radians().sin_cos();
        let (x, y) = (q.x * self.mass[0], q.y * self.mass[1]);
        P::new(self.mitte.x + x * c - y * s, self.mitte.y + x * s + y * c)
    }

    pub fn lokal(&self, q: P) -> P {
        let (s, c) = self.dreh.to_radians().sin_cos();
        let d = q.sub(self.mitte);
        let f = |v: f64| if v.abs() < 1e-9 { 1e-9 } else { v };
        P::new((d.x * c + d.y * s) / f(self.mass[0]), (-d.x * s + d.y * c) / f(self.mass[1]))
    }

    pub fn ecken(&self) -> [P; 4] {
        let (a, b) = (self.gr[0] / 2.0, self.gr[1] / 2.0);
        [P::new(-a, -b), P::new(a, -b), P::new(a, b), P::new(-a, b)].map(|q| self.welt(q))
    }

    pub fn rahmen(&self) -> BBox {
        match &self.inhalt {
            Inhalt::Vektor(b) => {
                let mut r = BBox::empty();
                b.iter().flat_map(|b| &b.pts).for_each(|q| r.add(self.welt(*q)));
                r
            }
            _ => BBox::of(&self.ecken()),
        }
    }

    /// Breite und Höhe in mm (ungedreht)
    pub fn masse(&self) -> [f64; 2] {
        [self.gr[0] * self.mass[0].abs(), self.gr[1] * self.mass[1].abs()]
    }

    /// Bahnen einer Art in Feld-Koordinaten
    fn bahnen(&self, art: Art) -> Vec<(Vec<P>, bool)> {
        match &self.inhalt {
            Inhalt::Vektor(b) => b.iter().filter(|b| b.art == art).map(|b| (b.pts.iter().map(|q| self.welt(*q)).collect(), b.zu)).collect(),
            _ => Vec::new(),
        }
    }
}

/// Lage des Werkstücks im Bauraum: Ecke, Winkel der Kante und Abstand der Zeichnung von beiden Kanten
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lage {
    pub p: P,
    /// Grad gegen den Uhrzeigersinn
    pub w: f64,
    pub abstand: f64,
}

impl Lage {
    /// Nullpunkt der Zeichnung
    fn null(&self) -> P {
        let (s, c) = self.w.to_radians().sin_cos();
        self.p.add(P::new(self.abstand * (c - s), self.abstand * (s + c)))
    }

    /// aus zwei Punkten entlang einer Kante. Die Zeichnung dreht sich dabei höchstens 45°,
    /// egal, ob die Kante waagrecht oder senkrecht liegt und in welche Richtung man klickt.
    pub fn aus_kante(p: P, q: P) -> Option<Lage> {
        let d = q.sub(p);
        if d.len() < 2.0 {
            return None;
        }
        let w = d.angle().to_degrees();
        Some(Lage { p, w: w - (w / 90.0).round() * 90.0, abstand: 0.0 })
    }
}

/// Ecke oder Mitte des Rahmens, die beim Start unter dem Kopf liegt
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Start {
    /// wie auf dem Bauraum gezeichnet
    Feld,
    KopfVorneLinks,
    KopfMitte,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Projekt {
    /// Lage des Werkstücks, wenn sie eingemessen ist
    pub lage: Option<Lage>,
    pub teile: Vec<Teil>,
    pub material: String,
    pub staerke: f64,
    pub start: Start,
    pub fuge_an: bool,
    /// nur für dieses Projekt geänderte Werte: Schneiden, Linie, Fläche, Bild
    pub eigen: [Option<Wert>; 4],
}

impl Default for Projekt {
    fn default() -> Self {
        Projekt { lage: None, teile: Vec::new(), material: "Pappelsperrholz".into(), staerke: 3.0, start: Start::Feld, fuge_an: true, eigen: [None; 4] }
    }
}

impl Projekt {
    /// Alles zusammen an die neue Lage schieben und drehen. Ohne bisherige Lage zählt die Ecke vorne links aller Teile.
    pub fn umlegen(&mut self, neu: Lage) {
        let alt = self.lage.unwrap_or_else(|| {
            let mut b = BBox::empty();
            for t in &self.teile {
                let r = t.rahmen();
                b.add(r.min);
                b.add(r.max);
            }
            Lage { p: if b.is_valid() { b.min } else { neu.p }, w: 0.0, abstand: 0.0 }
        });
        let (von, nach, dw) = (alt.null(), neu.null(), neu.w - alt.w);
        let (s, c) = dw.to_radians().sin_cos();
        for t in &mut self.teile {
            let d = t.mitte.sub(von);
            t.mitte = nach.add(P::new(d.x * c - d.y * s, d.x * s + d.y * c));
            t.dreh = (t.dreh + dw).rem_euclid(360.0);
        }
        self.lage = Some(neu);
    }

    /// Werte für Schneiden, Linie, Fläche, Bild und woher der Schnittwert kommt
    pub fn werte(&self, m: &Material) -> ([Wert; 4], Quelle) {
        let (s, q) = m.schnitt(self.staerke);
        let d = [s, m.linie, m.flaeche, m.bild];
        let mut w = d;
        for i in 0..4 {
            if let Some(e) = self.eigen[i] {
                w[i] = e;
            }
        }
        (w, if self.eigen[0].is_some() { Quelle::Liste } else { q })
    }

    pub fn rahmen(&self) -> Option<BBox> {
        let mut b = BBox::empty();
        for t in &self.teile {
            let r = t.rahmen();
            b.add(r.min);
            b.add(r.max);
        }
        b.is_valid().then_some(b)
    }

    /// Programm rechnen. `weiter` liefert false, wenn abgebrochen werden soll.
    pub fn job(&self, m: &Material, g: &Geraet, weiter: &dyn Fn() -> bool) -> Option<Job> {
        if self.teile.iter().any(|t| t.aus) {
            return Projekt { teile: self.teile.iter().filter(|t| !t.aus).cloned().collect(), ..self.clone() }.job(m, g, weiter);
        }
        let (w, quelle) = self.werte(m);
        let mut j = Job { winkel: self.lage.map_or(0.0, |l| l.w), ..Default::default() };
        let mut hin: Vec<String> = Vec::new();
        for (i, v) in w.iter().enumerate() {
            if v.leistung > g.grenze + 1e-9 && self.braucht(i) {
                hin.push(format!("{}: {} % ist mehr als die Leistungsgrenze, es werden {} % gelasert.", ["Schneiden", "Linie", "Fläche", "Bild"][i], v.leistung, g.grenze));
            }
            if v.tempo > g.v_max[0] + 1e-9 && self.braucht(i) {
                hin.push(format!("{}: {} mm/s schafft die Maschine nicht, eingestellt sind höchstens {} mm/s.", ["Schneiden", "Linie", "Fläche", "Bild"][i], v.tempo, g.v_max[0]));
            }
        }
        let s = &mut j.saetze;
        let mut z: Option<f64> = None;
        let tisch = |s: &mut Vec<Satz>, z: &mut Option<f64>, schneiden: bool| {
            let n = g.tisch_fuer(self.staerke, schneiden);
            if n.is_some() && n != *z {
                s.push(Satz::Tisch(n.unwrap()));
                *z = n;
            }
        };
        let mut kurz = false;
        let mut bremse: Option<f64> = None;
        // 1. Bilder und Flächen
        for t in &self.teile {
            if !weiter() {
                return None;
            }
            if let Inhalt::Bild { px, ein } = &t.inhalt {
                let zeilen = bild_zeilen(t, px, ein, m.zeile, &w[3], g, weiter)?;
                if zeilen.iter().any(|z| !z.stuecke.is_empty()) {
                    tisch(s, &mut z, false);
                    s.push(Satz::Text(format!("Bild {}", t.name)));
                    s.push(Satz::An { konstant: false });
                    for _ in 0..w[3].n.max(1) {
                        let von = s.len();
                        kurz |= raster::fahren(&zeilen, w[3].tempo, g, s);
                        if let Some(v) = grenze_daten(&s[von..], w[3].tempo, g) {
                            bremse = Some(bremse.map_or(v, |b: f64| b.min(v)));
                        }
                    }
                    s.push(Satz::Aus);
                } else {
                    hin.push(format!("{}: Mit diesen Bildeinstellungen bleibt alles weiß.", t.name));
                }
            }
            let l: Vec<Vec<P>> = t.bahnen(Art::Flaeche).into_iter().filter(|b| b.1).map(|b| b.0).collect();
            if !l.is_empty() {
                tisch(s, &mut z, false);
                s.push(Satz::Text(format!("Fläche {}", t.name)));
                s.push(Satz::An { konstant: false });
                let zeilen = raster::fuellen(&l, m.zeile, w[2].leistung as f32);
                for _ in 0..w[2].n.max(1) {
                    kurz |= raster::fahren(&zeilen, w[2].tempo, g, s);
                }
                s.push(Satz::Aus);
            }
            if t.bahnen(Art::Flaeche).iter().any(|b| !b.1) {
                hin.push(format!("{}: Offene Linien lassen sich nicht füllen und werden ausgelassen.", t.name));
            }
        }
        let mut kopf = letzter(s).unwrap_or(P::new(g.ref_punkt()[0], g.ref_punkt()[1]));
        // 2. Linien gravieren
        let linien: Vec<(Vec<P>, bool)> = self.teile.iter().flat_map(|t| t.bahnen(Art::Linie)).collect();
        if !linien.is_empty() {
            tisch(s, &mut z, false);
            s.push(Satz::Text("Linien".into()));
            s.push(Satz::An { konstant: m.konstant });
            kopf = bahnen_fahren(&linien, &w[1], kopf, s);
            s.push(Satz::Aus);
        }
        if !weiter() {
            return None;
        }
        // 3. Schneiden: innen vor außen, damit nichts verrutscht
        let mut stufen: Vec<Vec<(Vec<P>, bool)>> = Vec::new();
        for t in &self.teile {
            let b = t.bahnen(Art::Schneiden);
            let zu: Vec<Vec<P>> = b.iter().filter(|b| b.1).map(|b| b.0.clone()).collect();
            let fertig = if self.fuge_an && m.fuge > 1e-6 && !zu.is_empty() {
                let (l, verloren) = mit_fuge(&zu, m.fuge / 2.0);
                if verloren > 0 {
                    hin.push(format!("{}: {} {} für die Schnittfuge zu eng und {} ohne Ausgleich geschnitten.", t.name, verloren, if verloren == 1 { "Kontur ist" } else { "Konturen sind" }, if verloren == 1 { "wird" } else { "werden" }));
                }
                l
            } else {
                zu
            };
            for l in fertig {
                let d = tiefe(&l, &b);
                while stufen.len() <= d {
                    stufen.push(Vec::new());
                }
                stufen[d].push((l, true));
            }
            for (l, _) in b.into_iter().filter(|b| !b.1) {
                // offene Schnitte zuerst
                while stufen.len() <= 63 {
                    stufen.push(Vec::new());
                }
                stufen[63].push((l, false));
            }
        }
        if stufen.iter().any(|s| !s.is_empty()) {
            tisch(s, &mut z, true);
            s.push(Satz::Text("Schneiden".into()));
            if g.luft {
                s.push(Satz::Luft(true));
            }
            s.push(Satz::An { konstant: m.konstant });
            for st in stufen.iter().rev().filter(|s| !s.is_empty()) {
                kopf = bahnen_fahren(st, &w[0], kopf, s);
            }
            s.push(Satz::Aus);
            if g.luft {
                s.push(Satz::Luft(false));
            }
            match quelle {
                Quelle::Liste if !m.start => {}
                Quelle::Liste => hin.push("Die Schnittwerte sind Startwerte. Mach zuerst eine Testlaserung.".into()),
                Quelle::Zwischen => hin.push("Für diese Stärke steht nichts in der Materialliste. Die Werte sind aus den Nachbarn gerechnet.".into()),
                _ => hin.push("Für diese Stärke gibt es keinen Eintrag. Die Schnittwerte sind geschätzt, mach zuerst eine Testlaserung.".into()),
            }
        }
        if kurz {
            hin.push("Am Rand des Bauraums ist zu wenig Platz zum Überfahren. Dort kann die Gravur dunkler werden.".into());
        }
        if let Some(v) = bremse {
            hin.push(format!("Das Bild hat so viele Punkte, dass das Board nur etwa {:.0} mm/s schafft. Langsamer stellen oder den Zeilenabstand vergrößern, sonst ruckelt der Kopf.", v.max(1.0)));
        }
        if let Some(x) = m.gefahr() {
            hin.insert(0, x.into());
        }
        if self.start == Start::Feld {
            if let Err(e) = j.passt(g) {
                if j.wege().is_some() {
                    j.fehler.push(e);
                }
            }
        }
        j.hinweise = hin;
        Some(j)
    }

    fn braucht(&self, i: usize) -> bool {
        self.teile.iter().any(|t| match &t.inhalt {
            Inhalt::Bild { .. } => i == 3,
            Inhalt::Vektor(b) => i < 3 && b.iter().any(|b| b.art == Art::ALLE[i]),
        })
    }

    /// Punkt des Rahmens, der beim Start unter dem Kopf liegt
    pub fn anker(&self, r: &BBox) -> P {
        if self.start == Start::KopfMitte { r.center() } else { r.min }
    }
}

fn letzter(s: &[Satz]) -> Option<P> {
    s.iter().rev().find_map(|s| match s {
        Satz::Fahr(q) => Some(*q),
        Satz::Linie { nach, .. } => Some(*nach),
        _ => None,
    })
}

/// Verschachtelung einer (vielleicht um die Fuge versetzten) Kontur unter allen geschlossenen des Teils
fn tiefe(l: &[P], alle: &[(Vec<P>, bool)]) -> usize {
    let q = l[0].lerp(l[1 % l.len()], 0.5);
    let ab = |o: &[P]| (0..o.len()).map(|i| dist_point_seg(q, o[i], o[(i + 1) % o.len()])).fold(f64::INFINITY, f64::min);
    // die gezeichnete Kontur dazu
    let Some(eigen) = alle.iter().filter(|b| b.1).map(|b| (ab(&b.0), &b.0)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1) else { return 0 };
    let ar = area(eigen).abs();
    let m = eigen[0].lerp(eigen[1], 0.5);
    alle.iter().filter(|b| b.1 && area(&b.0).abs() > ar * 1.0001 + 1e-9 && point_in_poly(m, &b.0)).count().min(62)
}

/// Bahnen um die halbe Schnittfuge versetzen: außen nach außen, Löcher nach innen.
/// Was dafür zu klein ist, bleibt wie gezeichnet.
pub fn mit_fuge(zu: &[Vec<P>], r: f64) -> (Vec<Vec<P>>, usize) {
    // doppelte Konturen würden sich gegenseitig aufheben
    let mut einzeln: Vec<Vec<P>> = Vec::new();
    for l in zu {
        let b = BBox::of(l);
        if !einzeln.iter().any(|e| { let c = BBox::of(e); b.min.dist(c.min) < 1e-4 && b.max.dist(c.max) < 1e-4 && (area(e).abs() - area(l).abs()).abs() < 1e-4 }) {
            einzeln.push(l.clone());
        }
    }
    let mut out = offset_region(&einzeln, -r, 0.005);
    let mut fehlt = 0;
    for l in &einzeln {
        // jede Kontur braucht eine Nachbarin im Abstand der halben Fuge
        let q = l[0].lerp(l[1], 0.5);
        let d = out.iter().map(|o| (0..o.len()).map(|i| dist_point_seg(q, o[i], o[(i + 1) % o.len()])).fold(f64::INFINITY, f64::min)).fold(f64::INFINITY, f64::min);
        if d > r * 3.0 + 0.05 {
            fehlt += 1;
            out.push(l.clone());
        }
    }
    (out, fehlt)
}

/// Linienzüge in kurzer Reihenfolge fahren, gibt das Ende zurück
pub fn bahnen_fahren(bahnen: &[(Vec<P>, bool)], w: &Wert, start: P, out: &mut Vec<Satz>) -> P {
    // geschlossene dort beginnen, wo es zum Anfang am nächsten ist
    let mut cur = start;
    let enden: Vec<(P, P)> = bahnen.iter().map(|b| if b.1 { let c = BBox::of(&b.0).center(); (c, c) } else { (b.0[0], b.0[b.0.len() - 1]) }).collect();
    for (i, rueck) in crate::fraes::laufweg::order_items(&enden, true, start) {
        let (l, zu) = &bahnen[i];
        let mut p: Vec<P> = l.clone();
        if *zu {
            p = rotate_to_nearest(&p, cur);
            let a = p[0];
            if p[p.len() - 1].dist(a) > 1e-6 {
                p.push(a);
            }
        } else if rueck {
            p.reverse();
        }
        out.push(Satz::Fahr(p[0]));
        for k in 0..w.n.max(1) {
            if k > 0 && !*zu {
                // offene Linien hin und zurück
                p.reverse();
            }
            out.extend(p[1..].iter().map(|q| Satz::Linie { nach: *q, s: w.leistung as f32, v: w.tempo as f32 }));
        }
        cur = p[p.len() - 1];
    }
    cur
}

/// Bild in Gravurzeilen umrechnen
#[allow(clippy::too_many_arguments)]
fn bild_zeilen(t: &Teil, px: &Pixel, ein: &BildEin, d: f64, w: &Wert, g: &Geraet, weiter: &dyn Fn() -> bool) -> Option<Vec<raster::Zeile>> {
    let b = t.rahmen();
    let (bw, bh) = (b.max.x - b.min.x, b.max.y - b.min.y);
    let (nx, ny) = ((bw / d).round().max(1.0) as usize, (bh / d).round().max(1.0) as usize);
    if nx.saturating_mul(ny) > 60_000_000 || px.w == 0 || px.h == 0 {
        return Some(Vec::new());
    }
    let (dx, dy) = (bw / nx as f64, bh / ny as f64);
    let tab = raster::tabelle(ein);
    // so viele Bildpunkte liegen unter einem Laserpunkt
    let m = t.masse();
    let pro = (d * px.w as f64 / m[0].max(1e-9)).max(d * px.h as f64 / m[1].max(1e-9));
    let n = (pro.ceil() as usize).clamp(1, 6);
    let mut v = vec![0.0f32; nx * ny];
    for j in 0..ny {
        if j % 64 == 0 && !weiter() {
            return None;
        }
        for i in 0..nx {
            let mut su = 0.0;
            for sj in 0..n {
                for si in 0..n {
                    let q = t.lokal(P::new(b.min.x + (i as f64 + (si as f64 + 0.5) / n as f64) * dx, b.max.y - (j as f64 + (sj as f64 + 0.5) / n as f64) * dy));
                    let (u, o) = ((q.x / t.gr[0] + 0.5) * px.w as f64, (0.5 - q.y / t.gr[1]) * px.h as f64);
                    if u >= 0.0 && o >= 0.0 && u < px.w as f64 && o < px.h as f64 {
                        su += tab[px.v[o as usize * px.w + u as usize] as usize];
                    }
                }
            }
            v[j * nx + i] = su / (n * n) as f32;
        }
    }
    raster::punkte(nx, ny, &mut v, ein);
    if !weiter() {
        return None;
    }
    let hi = w.leistung.min(g.grenze) as f32;
    let lo = (g.zuend as f32).min(hi);
    let grau = ein.art == raster::BildArt::Grau;
    let leistung = move |a: f32| if a <= 0.0 { 0.0 } else if grau { ((lo + (hi - lo) * a) * 2.0).round() / 2.0 } else { hi };
    Some((0..ny).map(|j| raster::Zeile { y: b.max.y - (j as f64 + 0.5) * dy, stuecke: raster::stuecke(&v[j * nx..(j + 1) * nx], b.min.x, dx, leistung) }).collect())
}

/// Schafft die Leitung und der Planer des Boards so viele kurze Stücke? Sonst die mögliche Geschwindigkeit.
fn grenze_daten(s: &[Satz], v: f64, g: &Geraet) -> Option<f64> {
    // dichteste Zeile zählt: Stücke je mm
    let (mut n, mut l, mut dicht, mut pos) = (0usize, 0.0f64, 0.0f64, P::new(0.0, 0.0));
    for k in s {
        match k {
            Satz::Fahr(q) => {
                if l > 5.0 {
                    dicht = dicht.max(n as f64 / l);
                }
                n = 0;
                l = 0.0;
                pos = *q;
            }
            Satz::Linie { nach, .. } => {
                n += 1;
                l += nach.dist(pos);
                pos = *nach;
            }
            _ => {}
        }
    }
    if l > 5.0 {
        dicht = dicht.max(n as f64 / l);
    }
    if dicht <= 0.0 {
        return None;
    }
    // rund 13 Zeichen je Satz; der Planer hält 15 Sätze und muss darin stehen bleiben können
    let leitung = g.baud as f64 / 10.0 / 13.0 / dicht;
    let planer = (2.0 * g.a_max[0] * 15.0 / dicht).sqrt();
    let m = leitung.min(planer) * 0.9;
    (m < v).then_some(m)
}
