//! 3D-Flächen fräsen.
//!
//! Das Netz des 3D-Teils wird mit dem Fräser abgetastet: Für jede Stelle steht genau fest, wie tief die Spitze darf, ohne
//! irgendwo ins Teil zu schneiden. Schruppen räumt daraus Ebene für Ebene (mit den Strategien der Tasche), Schlichten fährt
//! die Fläche in Zeilen und Höhenlinien nach.

use super::anordnen::Abb;
use super::cam::{self, Em, P3};
use super::geom::*;
use super::model::*;
use super::stand::abschnitt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type A3 = [f64; 3];

// ------------------------------------------------------------------ Netze

/// 3D-Fläche an einer Kontur: Nummer des Netzes und seine Lage in der Zeichnung
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relief {
    pub netz: u64,
    pub lage: Abb,
    /// Höhe der Teil-Oberkante in der Zeichnung
    pub z0: f64,
    /// Die Kontur ist die Grenze für die Fräsermitte (sonst der Umriss des Teils, der Fräser darf darüber hinaus)
    #[serde(default)]
    pub grenze: bool,
}

/// Dreiecke des Teils in Maschinenlage, Oberkante bei Z 0
pub struct Netz3 {
    pub tris: Vec<[[f32; 3]; 3]>,
}

/// So stehen Netze in der Projektdatei: Punkte und Dreiecke als Base64
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NetzDatei {
    pub id: u64,
    pub punkte: String,
    pub dreiecke: String,
}

/// Alle Netze dieser Sitzung. In den Projekten steht nur die Nummer, darum bleiben Rückgängig und Kopien klein.
static NETZE: Mutex<Option<HashMap<u64, Arc<Netz3>>>> = Mutex::new(None);

pub fn holen(id: u64) -> Option<Arc<Netz3>> {
    NETZE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&id).cloned()
}

pub fn merken(tris: &[[A3; 3]]) -> u64 {
    use std::hash::{Hash, Hasher};
    // Dreiecke ohne Fläche tragen nichts bei
    let t: Vec<[[f32; 3]; 3]> = tris.iter().map(|t| t.map(|p| p.map(|v| v as f32))).filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).collect();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in t.iter().flatten().flatten() {
        v.to_bits().hash(&mut h);
    }
    // 53 Bit: überlebt auch Programme, die Zahlen als Gleitkomma lesen
    let id = h.finish() >> 11;
    NETZE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).entry(id).or_insert_with(|| Arc::new(Netz3 { tris: t }));
    id
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(d: &[u8]) -> String {
    let mut o = String::with_capacity(d.len() * 4 / 3 + 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            o.push(if k <= c.len() { B64[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

fn von_b64(s: &str) -> Vec<u8> {
    let mut tab = [255u8; 256];
    for (i, c) in B64.iter().enumerate() {
        tab[*c as usize] = i as u8;
    }
    let mut o = Vec::with_capacity(s.len() * 3 / 4);
    let (mut n, mut k) = (0u32, 0);
    for v in s.bytes().map(|c| tab[c as usize]).filter(|v| *v != 255) {
        n = n << 6 | v as u32;
        k += 6;
        if k >= 8 {
            k -= 8;
            o.push((n >> k) as u8);
        }
    }
    o
}

impl NetzDatei {
    fn aus(id: u64, n: &Netz3) -> NetzDatei {
        let mut nr: HashMap<[u32; 3], u32> = HashMap::new();
        let (mut p, mut d) = (Vec::new(), Vec::with_capacity(n.tris.len() * 12));
        for q in n.tris.iter().flatten() {
            let m = nr.len() as u32;
            let i = *nr.entry(q.map(f32::to_bits)).or_insert_with(|| {
                p.extend(q.iter().flat_map(|v| v.to_le_bytes()));
                m
            });
            d.extend(i.to_le_bytes());
        }
        NetzDatei { id, punkte: b64(&p), dreiecke: b64(&d) }
    }
    fn lesen(&self) -> Option<Netz3> {
        let vier = |b: Vec<u8>| -> Vec<[u8; 4]> { b.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect() };
        let v: Vec<f32> = vier(von_b64(&self.punkte)).into_iter().map(f32::from_le_bytes).collect();
        if v.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let p: Vec<[f32; 3]> = v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let i: Vec<u32> = vier(von_b64(&self.dreiecke)).into_iter().map(u32::from_le_bytes).collect();
        let tris = i.chunks_exact(3).map(|c| Some([*p.get(c[0] as usize)?, *p.get(c[1] as usize)?, *p.get(c[2] as usize)?])).collect::<Option<Vec<_>>>()?;
        Some(Netz3 { tris })
    }
}

/// Projekt als Text zum Speichern: die benutzten Netze kommen mit hinein
pub fn projekt_text(p: &Project) -> Result<String, String> {
    let mut ids: Vec<u64> = p.contours.iter().filter_map(|c| c.relief.as_ref()).map(|r| r.netz).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return serde_json::to_string(p).map_err(|e| e.to_string());
    }
    let mut q = p.clone();
    q.netze = ids.into_iter().filter_map(|id| holen(id).map(|n| NetzDatei::aus(id, &n))).collect();
    serde_json::to_string(&q).map_err(|e| e.to_string())
}

/// Netze aus einem geladenen Projekt übernehmen. Liefert, wie viele Flächen fehlen.
pub fn netze_laden(p: &mut Project) -> usize {
    for n in std::mem::take(&mut p.netze) {
        if let Some(m) = n.lesen() {
            NETZE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(n.id, Arc::new(m));
        }
    }
    let mut fehlt = 0;
    for c in &mut p.contours {
        if c.relief.as_ref().map_or(false, |r| holen(r.netz).is_none()) {
            c.relief = None;
            fehlt += 1;
        }
    }
    fehlt
}

// ------------------------------------------------------------------ Abtasten

struct Dreieck {
    p: [A3; 3],
    /// Normale nach oben (Länge 1); nz = 0 bei senkrechten Flächen
    n: A3,
    zmax: f64,
    /// Rahmen in X und Y
    lo: [f64; 2],
    hi: [f64; 2],
}

/// Netz in der Lage der Zeichnung, in Zellen sortiert
pub struct Flaeche3 {
    tris: Vec<Dreieck>,
    o: [f64; 2],
    zelle: f64,
    n: [usize; 2],
    /// je Zelle die Dreiecke, höchste zuerst
    zellen: Vec<Vec<u32>>,
    pub zmin: f64,
    pub zmax: f64,
}

/// Was der Fräser an einer Stelle berührt
#[derive(Clone, Copy, Debug)]
pub struct Tast {
    /// Höhe der Fräserspitze
    pub z: f64,
    /// Neigung an der Berührstelle: 1 = waagrecht, 0 = senkrechte Wand
    pub nz: f64,
    /// liegt auf einer ebenen waagrechten Fläche
    pub eben: bool,
    /// Berührpunkt
    p: A3,
}

/// Form der Schneide: Radius, ebener Teil unten, Eckenradius
#[derive(Clone, Copy, Debug)]
pub struct Schneide {
    pub r: f64,
    rf: f64,
    cr: f64,
}

impl Schneide {
    pub fn von(t: &Tool) -> Schneide {
        let r = t.diameter / 2.0;
        let cr = t.corner_r_eff().min(r);
        Schneide { r, rf: r - cr, cr }
    }
    /// rundum um `a` größer (Aufmaß): die Spitze liegt dann `a` tiefer
    fn mit_aufmass(&self, a: f64) -> Schneide {
        Schneide { r: self.r + a, rf: self.rf, cr: self.cr + a }
    }
    fn hebung(&self, d: f64) -> f64 {
        if d <= self.rf || self.cr <= 0.0 {
            return 0.0;
        }
        let x = (d - self.rf).min(self.cr);
        self.cr - (self.cr * self.cr - x * x).max(0.0).sqrt()
    }
    fn neigung(&self, d: f64) -> f64 {
        if self.cr <= 0.0 {
            return if d < self.r - 1e-6 { 1.0 } else { 0.0 };
        }
        let x = ((d - self.rf) / self.cr).clamp(0.0, 1.0);
        (1.0 - x * x).sqrt()
    }
}

impl Flaeche3 {
    pub fn neu(rel: &Relief) -> Option<Flaeche3> {
        let netz = holen(rel.netz)?;
        let mut f = Flaeche3 { tris: Vec::with_capacity(netz.tris.len()), o: [0.0; 2], zelle: 1.0, n: [1, 1], zellen: Vec::new(), zmin: f64::INFINITY, zmax: f64::NEG_INFINITY };
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for t in &netz.tris {
            let p = t.map(|q| {
                let w = rel.lage.p(P::new(q[0] as f64, q[1] as f64));
                [w.x, w.y, q[2] as f64 + rel.z0]
            });
            let (a, b) = ([0, 1, 2].map(|k| p[1][k] - p[0][k]), [0, 1, 2].map(|k| p[2][k] - p[0][k]));
            let mut n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l < 1e-14 {
                continue;
            }
            // von oben abgetastet zählt jede Fläche, egal wie herum sie im Netz steht
            let s = if n[2] < 0.0 { -1.0 / l } else { 1.0 / l };
            n = n.map(|v| v * s);
            if n[2] < 1e-5 {
                n[2] = 0.0;
            }
            for q in &p {
                for k in 0..2 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
                f.zmin = f.zmin.min(q[2]);
                f.zmax = f.zmax.max(q[2]);
            }
            f.tris.push(Dreieck { p, n, zmax: p[0][2].max(p[1][2]).max(p[2][2]), lo: [0, 1].map(|k| p[0][k].min(p[1][k]).min(p[2][k])), hi: [0, 1].map(|k| p[0][k].max(p[1][k]).max(p[2][k])) });
        }
        if f.tris.is_empty() {
            return None;
        }
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        f.zelle = (w * h / (f.tris.len() as f64).clamp(400.0, 400_000.0)).sqrt().max(w.max(h) / 1500.0).max(0.05);
        f.n = [(w / f.zelle) as usize + 1, (h / f.zelle) as usize + 1];
        f.o = lo;
        f.zellen = vec![Vec::new(); f.n[0] * f.n[1]];
        for (i, t) in f.tris.iter().enumerate() {
            let r = |k: usize| {
                let (a, b) = (t.p[0][k].min(t.p[1][k]).min(t.p[2][k]), t.p[0][k].max(t.p[1][k]).max(t.p[2][k]));
                (((a - lo[k]) / f.zelle - 1e-6).max(0.0) as usize, (((b - lo[k]) / f.zelle + 1e-6) as usize).min(f.n[k] - 1))
            };
            let ((x0, x1), (y0, y1)) = (r(0), r(1));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    f.zellen[y * f.n[0] + x].push(i as u32);
                }
            }
        }
        for z in &mut f.zellen {
            z.sort_by(|a, b| f.tris[*b as usize].zmax.total_cmp(&f.tris[*a as usize].zmax));
        }
        Some(f)
    }
    pub fn fuehler(&self, s: Schneide) -> Fuehler<'_> {
        Fuehler { f: self, s, gesehen: vec![0; self.tris.len()], nr: 0, letztes: 0 }
    }
    /// Höhen der größeren waagrechten Flächen in diesem Bereich
    fn ebenen(&self, drin: &dyn Fn(P) -> bool) -> Vec<f64> {
        let mut v: Vec<(f64, f64)> = Vec::new();
        for t in self.tris.iter().filter(|t| t.n[2] > 0.999999) {
            let m = P::new((t.p[0][0] + t.p[1][0] + t.p[2][0]) / 3.0, (t.p[0][1] + t.p[1][1] + t.p[2][1]) / 3.0);
            if !drin(m) {
                continue;
            }
            let a = ((t.p[1][0] - t.p[0][0]) * (t.p[2][1] - t.p[0][1]) - (t.p[2][0] - t.p[0][0]) * (t.p[1][1] - t.p[0][1])).abs() / 2.0;
            match v.iter_mut().find(|e| (e.0 - t.p[0][2]).abs() < 0.01) {
                Some(e) => e.1 += a,
                None => v.push((t.p[0][2], a)),
            }
        }
        v.into_iter().filter(|e| e.1 > 4.0).map(|e| e.0).collect()
    }
}

/// Fühler mit der Form des Fräsers (je Rechenkern einer)
pub struct Fuehler<'a> {
    f: &'a Flaeche3,
    s: Schneide,
    gesehen: Vec<u32>,
    nr: u32,
    /// zuletzt berührtes Dreieck: ist meist auch das nächste, damit fällt fast alles andere sofort weg
    letztes: usize,
}

impl Fuehler<'_> {
    /// tiefste erlaubte Lage der Spitze über (x, y); None = dort ist kein Material
    pub fn bei(&mut self, x: f64, y: f64) -> Option<Tast> {
        let f = self.f;
        let s = self.s;
        let r = s.r;
        let i0 = ((x - r - f.o[0]) / f.zelle).floor();
        let i1 = ((x + r - f.o[0]) / f.zelle).floor();
        let j0 = ((y - r - f.o[1]) / f.zelle).floor();
        let j1 = ((y + r - f.o[1]) / f.zelle).floor();
        if i1 < 0.0 || j1 < 0.0 || i0 >= f.n[0] as f64 || j0 >= f.n[1] as f64 {
            return None;
        }
        let (i0, i1) = (i0.max(0.0) as usize, (i1 as usize).min(f.n[0] - 1));
        let (j0, j1) = (j0.max(0.0) as usize, (j1 as usize).min(f.n[1] - 1));
        self.nr = self.nr.wrapping_add(1);
        if self.nr == 0 {
            self.gesehen.fill(0);
            self.nr = 1;
        }
        let mut b = Tast { z: f64::NEG_INFINITY, nz: 1.0, eben: false, p: [x, y, 0.0] };
        // Mitte zuerst: dann fallen am Rand die meisten Dreiecke gleich weg, weil die Schneide dort schon höher liegt
        let (mi, mj) = ((((x - f.o[0]) / f.zelle).max(0.0) as usize).clamp(i0, i1), (((y - f.o[1]) / f.zelle).max(0.0) as usize).clamp(j0, j1));
        dreieck(&f.tris[self.letztes], s, x, y, &mut b);
        self.gesehen[self.letztes] = self.nr;
        let mut letztes = self.letztes;
        let weg = |lo: f64, hi: f64, v: f64| (lo - v).max(v - hi).max(0.0);
        let mut zelle = |i: usize, j: usize, b: &mut Tast| {
            let (zx, zy) = (f.o[0] + i as f64 * f.zelle, f.o[1] + j as f64 * f.zelle);
            let d = weg(zx, zx + f.zelle, x).hypot(weg(zy, zy + f.zelle, y));
            if d > r {
                return;
            }
            let h0 = s.hebung(d);
            for &k in &f.zellen[j * f.n[0] + i] {
                let t = &f.tris[k as usize];
                if t.zmax - h0 <= b.z {
                    break;
                }
                let d = weg(t.lo[0], t.hi[0], x).hypot(weg(t.lo[1], t.hi[1], y));
                if d > r || t.zmax - s.hebung(d) <= b.z {
                    continue;
                }
                if std::mem::replace(&mut self.gesehen[k as usize], self.nr) != self.nr {
                    let z = b.z;
                    dreieck(t, s, x, y, b);
                    if b.z > z {
                        letztes = k as usize;
                    }
                }
            }
        };
        // Ring um Ring nach außen
        zelle(mi, mj, &mut b);
        for n in 1..=(mi - i0).max(i1 - mi).max(mj - j0).max(j1 - mj) {
            let (a0, a1) = (mi.saturating_sub(n).max(i0), (mi + n).min(i1));
            for j in mj.saturating_sub(n).max(j0)..=(mj + n).min(j1) {
                if j + n == mj || j == mj + n {
                    for i in a0..=a1 {
                        zelle(i, j, &mut b);
                    }
                } else {
                    if mi >= n && mi - n >= i0 {
                        zelle(mi - n, j, &mut b);
                    }
                    if mi + n <= i1 {
                        zelle(mi + n, j, &mut b);
                    }
                }
            }
        }
        self.letztes = letztes;
        (b.z > f64::NEG_INFINITY).then_some(b)
    }
}

fn dreieck(t: &Dreieck, s: Schneide, x: f64, y: f64, b: &mut Tast) {
    let [p, q, r] = &t.p;
    // Fläche: Berührpunkt dort, wo die Schneide dieselbe Neigung hat
    if t.n[2] > 0.0 {
        let h = t.n[0].hypot(t.n[1]);
        let (cx, cy) = if h < 1e-9 { (x, y) } else { (x - t.n[0] / h * s.rf - t.n[0] * s.cr, y - t.n[1] / h * s.rf - t.n[1] * s.cr) };
        let kr = |a: &A3, c: &A3| (c[0] - a[0]) * (cy - a[1]) - (c[1] - a[1]) * (cx - a[0]);
        let (u, v, w) = (kr(q, r), kr(r, p), kr(p, q));
        if (u >= -1e-12 && v >= -1e-12 && w >= -1e-12) || (u <= 1e-12 && v <= 1e-12 && w <= 1e-12) {
            let m = u + v + w;
            if m.abs() > 1e-14 {
                let z = (u * p[2] + v * q[2] + w * r[2]) / m + s.cr * t.n[2] - s.cr;
                if z > b.z {
                    *b = Tast { z, nz: t.n[2], eben: h < 1e-6, p: [cx, cy, z - s.cr * t.n[2] + s.cr] };
                }
            }
        }
    }
    for (a, c) in [(p, q), (q, r), (r, p)] {
        if a[2].max(c[2]) <= b.z {
            continue;
        }
        let (dx, dy, dz) = (c[0] - a[0], c[1] - a[1], c[2] - a[2]);
        let l2 = dx * dx + dy * dy;
        let (ax, ay) = (x - a[0], y - a[1]);
        if l2 < 1e-16 {
            // senkrechte Kante
            let d = ax.hypot(ay);
            if d <= s.r {
                let z = a[2].max(c[2]) - s.hebung(d);
                if z > b.z {
                    *b = Tast { z, nz: s.neigung(d), eben: false, p: [a[0], a[1], a[2].max(c[2])] };
                }
            }
            continue;
        }
        let t0 = (ax * dx + ay * dy) / l2;
        let e2 = ((ax * dy - ay * dx).powi(2) / l2).max(0.0);
        if e2 > s.r * s.r {
            continue;
        }
        let half = ((s.r * s.r - e2) / l2).sqrt();
        let (mut lo, mut hi) = ((t0 - half).max(0.0), (t0 + half).min(1.0));
        if lo > hi {
            continue;
        }
        let ab = |t: f64| (e2 + (t - t0) * (t - t0) * l2).sqrt();
        let hoehe = |t: f64| a[2] + dz * t - s.hebung(ab(t));
        let t = if dz == 0.0 {
            t0.clamp(lo, hi)
        } else if s.cr <= 0.0 {
            if dz > 0.0 { hi } else { lo }
        } else {
            // die Höhe über der Kante ist nach oben gewölbt: Gipfel einschachteln
            if a[2] + dz * if dz > 0.0 { hi } else { lo } <= b.z {
                continue;
            }
            for _ in 0..40 {
                if (hi - lo) * (hi - lo) * l2 < 1e-10 {
                    break;
                }
                let (u, v) = (lo + (hi - lo) * 0.45, lo + (hi - lo) * 0.55);
                if hoehe(u) < hoehe(v) {
                    lo = u;
                } else {
                    hi = v;
                }
            }
            (lo + hi) / 2.0
        };
        let z = hoehe(t);
        if z > b.z {
            *b = Tast { z, nz: s.neigung(ab(t)), eben: false, p: [a[0] + dx * t, a[1] + dy * t, a[2] + dz * t] };
        }
    }
}

// ------------------------------------------------------------------ Bereich

/// Wo die Fräsermitte hin darf, und die Fläche dazu
struct Bereich {
    f: Flaeche3,
    /// Umriss (außen gegen, Inseln im Uhrzeigersinn)
    loops: Vec<Vec<P>>,
    idx: EdgeIndex,
    bb: BBox,
    boden: f64,
}

impl Bereich {
    fn drin(&self, q: P) -> bool {
        q.x >= self.bb.min.x && q.x <= self.bb.max.x && q.y >= self.bb.min.y && q.y <= self.bb.max.y && self.idx.inside(q)
    }
}

/// 3D-Fläche, die zu einer Kontur gehört: ihre eigene oder die des Teils, in dem sie liegt
pub fn relief_von(p: &Project, ci: usize) -> Option<(&Relief, bool)> {
    let c = p.contours.get(ci)?;
    if let Some(r) = &c.relief {
        return Some((r, r.grenze));
    }
    let q = c.pts.first().copied()?;
    let da = p.contours.iter().filter(|k| k.closed && k.relief.as_ref().map_or(false, |r| !r.grenze) && point_in_poly(q, &k.pts));
    da.min_by(|a, b| area(&a.pts).abs().total_cmp(&area(&b.pts).abs())).and_then(|k| k.relief.as_ref()).map(|r| (r, true))
}

/// tiefste Stelle der 3D-Fläche einer Kontur unter der Oberkante der Zeichnung (für die vorgeschlagene Tiefe)
pub fn tiefe(p: &Project, ci: usize) -> Option<f64> {
    let (r, _) = relief_von(p, ci)?;
    let n = holen(r.netz)?;
    // nur was nach oben schaut: Unterseite und senkrechte Wände zählen nicht
    let hebt = |t: &[[f32; 3]; 3]| {
        let d = |a: usize, k: usize| (t[a][k] - t[0][k]) as f64;
        d(1, 0) * d(2, 1) - d(2, 0) * d(1, 1) > 1e-7
    };
    let tief = |alle: bool| n.tris.iter().filter(|t| alle || hebt(t)).flatten().map(|q| q[2] as f64).fold(f64::INFINITY, f64::min);
    let z = if tief(false).is_finite() { tief(false) } else { tief(true) };
    Some(-(z + r.z0))
}

/// Konturen in der Tasche `ci`, auf denen laut 3D-Teil Material höher als der Taschenboden stehen bleibt. Ohne 3D-Teil alle
/// Konturen, die direkt in der Tasche liegen, außer Kreisen (Bohrungen).
pub fn inseln(p: &Project, ci: usize, boden: f64) -> Vec<usize> {
    let innen = |i: usize, a: usize| {
        let (k, g) = (&p.contours[i], &p.contours[a]);
        i != a && k.closed && area(&k.pts).abs() < area(&g.pts).abs() * 0.999 && k.pts.iter().step_by((k.pts.len() / 16).max(1)).all(|q| point_in_poly(*q, &g.pts))
    };
    if p.contours.get(ci).map_or(true, |c| !c.closed) {
        return Vec::new();
    }
    let mut kand: Vec<usize> = (0..p.contours.len()).filter(|&i| innen(i, ci)).collect();
    if let Some(f) = relief_von(p, ci).and_then(|r| Flaeche3::neu(r.0)) {
        // feine Nadel als Taster: Höhe knapp innerhalb der Kontur
        let mut n = f.fuehler(Schneide { r: 0.02, rf: 0.02, cr: 0.0 });
        kand.retain(|&i| {
            let c = &p.contours[i].pts;
            let c = if area(c) > 0.0 { c.clone() } else { c.iter().rev().copied().collect() };
            let (mut hoch, mut alle) = (0, 0);
            for k in (0..c.len()).step_by((c.len() / 24).max(1)) {
                let (a, b) = (c[k], c[(k + 1) % c.len()]);
                if a.dist(b) < 1e-9 {
                    continue;
                }
                let q = a.lerp(b, 0.5).add(b.sub(a).norm().left().mul(0.15));
                if !point_in_poly(q, &c) {
                    continue;
                }
                alle += 1;
                hoch += n.bei(q.x, q.y).map_or(false, |t| t.z > boden + 0.05) as usize;
            }
            alle > 0 && hoch * 10 >= alle * 9
        });
    } else {
        // in einer Zeichnung sind Kreise meist Bohrungen; was darin liegt, gehört dann auch nicht dazu
        let direkt: Vec<usize> = kand.iter().copied().filter(|&i| !kand.iter().any(|&a| innen(i, a))).collect();
        kand = direkt.into_iter().filter(|&i| p.contours[i].circle.is_none()).collect();
    }
    // nur die äußersten, und gleiche Umrisse nur einmal
    let aussen: Vec<usize> = kand.iter().copied().filter(|&i| !kand.iter().any(|&a| innen(i, a))).collect();
    let mut out: Vec<usize> = Vec::new();
    for i in aussen {
        let (b, a) = (p.contours[i].bbox(), area(&p.contours[i].pts).abs());
        if !out.iter().any(|&o| { let x = p.contours[o].bbox(); x.min.dist(b.min) < 0.02 && x.max.dist(b.max) < 0.02 && (area(&p.contours[o].pts).abs() - a).abs() < a * 0.002 }) {
            out.push(i);
        }
    }
    out
}

/// Bahnabstand, bei dem die Rillen höchstens `h` hoch werden (None = Schaftfräser, da gibt es keine)
pub fn abstand_fuer(t: &Tool, h: f64) -> Option<f64> {
    rille(t, t.diameter * 0.1)?;
    let (mut a, mut b) = (0.0, t.diameter * 0.5);
    for _ in 0..40 {
        let m = (a + b) / 2.0;
        if rille(t, m).map_or(true, |r| r > h) { b = m } else { a = m }
    }
    Some(a.max(0.02))
}

fn bereich(p: &Project, op: &Operation, ci: usize, weit: f64, warn: &mut Vec<String>) -> Option<Bereich> {
    let c = &p.contours[ci];
    let Some((rel, grenze)) = relief_von(p, ci) else {
        warn.push(format!("{}: Zu dieser Kontur gehört keine 3D-Fläche. Ein STEP- oder STL-Teil laden und seinen Umriss anklicken.", op.name));
        return None;
    };
    let Some(f) = Flaeche3::neu(rel) else {
        warn.push(format!("{}: Die 3D-Fläche fehlt – das Teil bitte neu laden.", op.name));
        return None;
    };
    let mut region = vec![c.pts.clone()];
    region.extend(op.islands.iter().filter_map(|&i| p.contours.get(i)).filter(|k| k.closed && point_in_poly(k.pts[0], &c.pts)).map(|k| k.pts.clone()));
    let loops = if grenze { orient_region(&region) } else { orient_region(&offset_region(&region, -weit, 0.01)) };
    if loops.is_empty() {
        return None;
    }
    let mut bb = BBox::empty();
    for q in loops.iter().flatten() {
        bb.add(*q);
    }
    let boden = (op.z_top - op.depth).max(f.zmin);
    Some(Bereich { idx: EdgeIndex::new(&loops, 2.0), loops, bb, boden, f })
}

/// Aufgaben auf alle Kerne verteilen, Ergebnisse in der alten Reihenfolge
pub(crate) fn verteilt<T: Send, S>(n: usize, neu: impl Fn() -> S + Sync, f: impl Fn(&mut S, usize) -> T + Sync) -> Vec<T> {
    let kerne = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16).min(n.max(1));
    let naechste = std::sync::atomic::AtomicUsize::new(0);
    let stand = super::stand::jetzt();
    let mut alle: Vec<(usize, T)> = std::thread::scope(|sc| {
        let h: Vec<_> = (0..kerne)
            .map(|_| {
                sc.spawn(|| {
                    let mut s = neu();
                    let mut v = Vec::new();
                    loop {
                        let i = naechste.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= n {
                            return v;
                        }
                        if let Some(t) = &stand {
                            t.schritt(i, n);
                        }
                        v.push((i, f(&mut s, i)));
                    }
                })
            })
            .collect();
        h.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    alle.sort_by_key(|a| a.0);
    alle.into_iter().map(|a| a.1).collect()
}

/// Raster der erlaubten Spitzenhöhe; −∞ = kein Material, +∞ = außerhalb des Bereichs
struct Raster {
    x0: f64,
    y0: f64,
    h: f64,
    nx: usize,
    ny: usize,
    z: Vec<f64>,
}

impl Raster {
    fn neu(b: &Bereich, s: Schneide, h: f64) -> Raster {
        let (w, d) = (b.bb.max.x - b.bb.min.x, b.bb.max.y - b.bb.min.y);
        let h = h.max((w * d / 6.0e6).sqrt());
        let (x0, y0) = (b.bb.min.x - 1.37 * h, b.bb.min.y - 1.41 * h);
        let (nx, ny) = ((w / h).ceil() as usize + 4, (d / h).ceil() as usize + 4);
        let zeilen = verteilt(ny, || b.f.fuehler(s), |f, j| {
            (0..nx).map(|i| P::new(x0 + i as f64 * h, y0 + j as f64 * h)).map(|q| if b.drin(q) { f.bei(q.x, q.y).map_or(f64::NEG_INFINITY, |t| t.z) } else { f64::INFINITY }).collect::<Vec<f64>>()
        });
        Raster { x0, y0, h, nx, ny, z: zeilen.concat() }
    }
    fn p(&self, i: usize, j: usize) -> P {
        P::new(self.x0 + i as f64 * self.h, self.y0 + j as f64 * self.h)
    }
}

/// Punkt auf einem Rand des freien Bereichs. `wand` = was der Fräser dort berührt, None = Grenze des Bereichs
#[derive(Clone, Copy)]
struct Rand {
    p: P,
    wand: Option<Tast>,
}

/// Ränder des Bereichs, in dem die Spitze auf Höhe `z` frei ist: geschlossen, freie Seite links.
/// Die Punkte liegen immer auf der freien Seite, auf wenige Tausendstel genau.
fn raender(b: &Bereich, g: &Raster, f: &mut Fuehler, z: f64) -> Vec<Vec<Rand>> {
    let frei = |i: usize, j: usize| g.z[j * g.nx + i] <= z;
    // Übergang zwischen einer freien und einer belegten Ecke
    let mut genau = |a: P, za: f64, c: P, zc: f64| -> Rand {
        let (mut p, mut zp, mut q, mut zq) = (a, za, c, zc);
        let mut nz = None;
        for n in 0..14 {
            if p.dist(q) < 0.002 || (z - zp).abs() < 0.0015 && zp <= z {
                break;
            }
            let t = if n < 5 && zp.is_finite() && zq.is_finite() { ((z - zp) / (zq - zp)).clamp(0.06, 0.94) } else { 0.5 };
            let m = p.lerp(q, t);
            if !b.drin(m) {
                (q, zq, nz) = (m, f64::INFINITY, None);
                continue;
            }
            match f.bei(m.x, m.y) {
                Some(k) if k.z > z => (q, zq, nz) = (m, k.z, Some(k)),
                k => (p, zp) = (m, k.map_or(f64::NEG_INFINITY, |k| k.z)),
            }
        }
        if nz.is_none() && zq.is_finite() {
            nz = f.bei(q.x, q.y);
        }
        Rand { p, wand: nz }
    };
    // Kante der Rasterlinien → Punkt und nächste Kante
    let nr = |i: usize, j: usize, senkrecht: bool| (j * g.nx + i) * 2 + senkrecht as usize;
    let mut punkt: HashMap<usize, Rand> = HashMap::new();
    let mut weiter: HashMap<usize, usize> = HashMap::new();
    for j in 0..g.ny - 1 {
        for i in 0..g.nx - 1 {
            // Ecken gegen den Uhrzeigersinn
            let e = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            let v = e.map(|(i, j)| frei(i, j));
            let k = v.iter().filter(|v| **v).count();
            if k == 0 || k == 4 {
                continue;
            }
            let kante = [nr(i, j, false), nr(i + 1, j, true), nr(i, j + 1, false), nr(i, j, true)];
            for s in 0..4 {
                let (a, c) = (s, (s + 1) % 4);
                if v[a] != v[c] && !punkt.contains_key(&kante[s]) {
                    let (fr, bl) = if v[a] { (e[a], e[c]) } else { (e[c], e[a]) };
                    punkt.insert(kante[s], genau(g.p(fr.0, fr.1), g.z[fr.1 * g.nx + fr.0], g.p(bl.0, bl.1), g.z[bl.1 * g.nx + bl.0]));
                }
            }
            // freie Seite links. Liegen zwei freie Ecken schräg gegenüber, gilt die Mitte als belegt.
            for s in 0..4 {
                if v[s] && !v[(s + 1) % 4] {
                    let mut t = s;
                    while v[(t + 3) % 4] {
                        t = (t + 3) % 4;
                    }
                    weiter.insert(kante[s], kante[(t + 3) % 4]);
                }
            }
        }
    }
    let mut start: Vec<usize> = weiter.keys().copied().collect();
    start.sort_unstable();
    let mut out = Vec::new();
    for s in start {
        let Some(mut k) = weiter.remove(&s) else { continue };
        let mut l = vec![punkt[&s]];
        while k != s {
            l.push(punkt[&k]);
            match weiter.remove(&k) {
                Some(n) => k = n,
                None => break,
            }
        }
        if l.len() > 2 {
            out.push(l);
        }
    }
    out
}

// ------------------------------------------------------------------ Schruppen

/// Höhen der Ebenen: gleichmäßig, dazu knapp über jeder waagrechten Fläche
fn stufen(oben: f64, unten: f64, zustellung: f64, eben: &[f64]) -> Vec<f64> {
    let mut fest: Vec<f64> = eben.iter().copied().filter(|z| *z < oben - 0.05 && *z > unten + 0.05).collect();
    fest.push(unten);
    fest.sort_by(|a, b| b.total_cmp(a));
    fest.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    let mut v = Vec::new();
    let mut z = oben;
    for f in fest {
        let n = ((z - f) / zustellung - 1e-6).ceil().max(1.0) as usize;
        v.extend((1..=n).map(|i| z + (f - z) * i as f64 / n as f64));
        z = f;
    }
    v
}

pub(super) fn schruppen(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    let s = Schneide::von(tool);
    let auf = op.allowance.max(0.0);
    let zustellung = if op.stepdown > 0.0 { op.stepdown } else { tool.stepdown }.max(0.02);
    for &ci in op.contours.iter().filter(|&&i| p.contours.get(i).map_or(false, |c| c.closed)) {
        // außen so weit, dass der Fräser neben dem Teil ganz im Freien läuft
        let Some(b) = bereich(p, op, ci, s.r + auf + 0.2, warn) else { continue };
        let sa = s.mit_aufmass(auf);
        let g = {
            let mut g = abschnitt(0.0, 0.4, || Raster::neu(&b, sa, (tool.diameter / 14.0).clamp(0.08, 0.6)));
            // die größere Schneide liegt um das Aufmaß tiefer als der Fräser
            g.z.iter_mut().for_each(|z| *z += auf);
            g
        };
        let eben: Vec<f64> = b.f.ebenen(&|q| b.drin(q)).into_iter().map(|z| z + auf).collect();
        // am Boden des Bereichs bleibt kein Aufmaß, wenn dort gar kein Teil mehr ist
        let zs = stufen(op.z_top, b.boden, zustellung, &eben);
        let gebiete = abschnitt(0.4, 0.5, || verteilt(zs.len(), || b.f.fuehler(sa), |f, k| raender(&b, &g, f, zs[k]).into_iter().map(|l| simplify(&l.iter().map(|r| r.p).collect::<Vec<_>>(), true, 0.004)).filter(|l| l.len() > 2 && area(l).abs() > 0.02).collect::<Vec<_>>()));
        let mut oben = op.z_top;
        let mut etwas = false;
        for (nr, (z, loops)) in zs.iter().zip(gebiete).enumerate() {
            super::stand::schritt(zs.len() + nr, 2 * zs.len());
            let mut q = Project { settings: p.settings.clone(), tools: p.tools.clone(), ..Default::default() };
            q.contours = loops.into_iter().map(|pts| Contour { pts, closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None }).collect();
            let aussen: Vec<bool> = q.contours.iter().map(|c| area(&c.pts) > 0.0).collect();
            analyze_nesting(&mut q.contours);
            let mut o = Operation::new(OpKind::Tasche, op.tool_id, Vec::new());
            // die Konturen sind schon die Bahn der Fräsermitte
            o.allowance = 0.01 - s.r;
            (o.strategy, o.stepover_pct, o.adapt_pct, o.line_angle, o.climb) = (op.strategy, op.stepover_pct, op.adapt_pct, op.line_angle, op.climb);
            (o.entry, o.ramp_angle, o.helix_pct, o.troch_step, o.troch_width) = (if op.entry == Entry::Vorgebohrt { Entry::Helix } else { op.entry }, op.ramp_angle, op.helix_pct, op.troch_step, op.troch_width);
            o.z_top = oben;
            o.depth = oben - z;
            o.stepdown = o.depth + 1.0;
            o.insel = Some(true);
            o.nur_inseln = true;
            for i in (0..q.contours.len()).filter(|&i| aussen[i]) {
                o.contours = vec![i];
                o.islands = (0..q.contours.len()).filter(|&j| !aussen[j] && q.contours[j].parent == Some(i)).collect();
                if o.islands.is_empty() {
                    o.insel = Some(false);
                } else {
                    o.insel = Some(true);
                }
                // Meldungen je Ebene (z. B. „zu schmal“) sind hier normal
                cam::op_pocket(em, &q, &o, tool, &mut Vec::new());
                etwas = true;
            }
            oben = *z;
        }
        if !etwas {
            warn.push(format!("{}: {} kommt nirgends in die Fläche – kleineren Fräser wählen", op.name, tool.label()));
        }
    }
}

// ------------------------------------------------------------------ Schlichten

/// Grenzen zwischen Zeilen und Höhenlinien (Neigung an der Berührstelle), mit Überlappung
const FLACH: f64 = 0.62;
const STEIL: f64 = 0.74;

struct Weg {
    pts: Vec<P3>,
    zu: bool,
}

/// Bahn über die Fläche von `a` nach `c`, so fein geteilt, dass sie der Fläche folgt
struct Folge<'a, 'b> {
    b: &'a Bereich,
    f: &'a mut Fuehler<'b>,
}

impl Folge<'_, '_> {
    fn z(&mut self, q: P) -> (f64, Option<Tast>) {
        let t = self.f.bei(q.x, q.y).filter(|t| t.z > self.b.boden - 0.002);
        (t.map_or(self.b.boden, |t| t.z), t)
    }
    /// Zwischenpunkte, wo die Gerade nicht passt (Kanten, Stufen)
    fn teilen(&mut self, a: P3, c: P3, out: &mut Vec<P3>, n: u32) {
        let d = a.xy().dist(c.xy());
        if n == 0 || d < 0.004 {
            // Stufe: erst hoch, dann hinüber bzw. erst hinüber, dann hinunter
            if (a.z - c.z).abs() > 0.01 {
                let q = if c.z > a.z { a } else { c };
                out.push(P3::new(q.x, q.y, a.z.max(c.z)));
            }
            out.push(c);
            return;
        }
        let m = a.xy().lerp(c.xy(), 0.5);
        let z = self.z(m).0;
        if (z - (a.z + c.z) / 2.0).abs() < 0.002 && d < 0.6 {
            out.push(c);
            return;
        }
        let m = P3::new(m.x, m.y, z);
        self.teilen(a, m, out, n - 1);
        self.teilen(m, c, out, n - 1);
    }
    /// höchste Stelle der Fläche und des Materials, das der Schruppfräser `grob` stehen lassen musste, auf dem geraden Weg; None, wenn er den Bereich verlässt (dort können Spannmittel sitzen)
    fn hopser(&mut self, a: P3, c: P3, grob: &mut Fuehler) -> Option<f64> {
        let d = a.xy().dist(c.xy());
        let n = (d / (self.f.s.r / 3.0).clamp(0.1, 1.0)).ceil().max(1.0) as usize;
        let mut z = a.z.max(c.z);
        for i in 0..=n {
            let q = a.xy().lerp(c.xy(), i as f64 / n as f64);
            if i > 0 && i < n && !self.b.drin(q) {
                return None;
            }
            z = z.max(self.z(q).0).max(grob.bei(q.x, q.y).map_or(f64::NEG_INFINITY, |t| t.z));
        }
        Some(z)
    }
    /// am Material entlang verbinden; None, wenn der Weg den Bereich verlässt
    fn verbinden(&mut self, a: P3, c: P3) -> Option<Vec<P3>> {
        let d = a.xy().dist(c.xy());
        let n = (d / 0.25).ceil().max(1.0) as usize;
        let mut out = Vec::new();
        let mut vor = a;
        for i in 1..=n {
            let q = a.xy().lerp(c.xy(), i as f64 / n as f64);
            if !self.b.drin(q) && i < n {
                return None;
            }
            let k = if i == n { c } else { P3::new(q.x, q.y, self.z(q).0) };
            self.teilen(vor, k, &mut out, 9);
            vor = k;
        }
        Some(out)
    }
}

/// überflüssige Punkte weglassen (Abweichung in 3D höchstens `tol`)
fn ausduennen(p: &[P3], tol: f64) -> Vec<P3> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut da = vec![false; p.len()];
    (da[0], da[p.len() - 1]) = (true, true);
    let mut st = vec![(0, p.len() - 1)];
    while let Some((i, j)) = st.pop() {
        if j <= i + 1 {
            continue;
        }
        let (a, b) = (p[i], p[j]);
        let d = [b.x - a.x, b.y - a.y, b.z - a.z];
        let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let mut best = (0.0, i);
        for k in i + 1..j {
            let e = [p[k].x - a.x, p[k].y - a.y, p[k].z - a.z];
            let t = if l2 > 1e-18 { ((e[0] * d[0] + e[1] * d[1] + e[2] * d[2]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let q = (0..3).map(|m| (e[m] - d[m] * t).powi(2)).sum::<f64>();
            if q > best.0 {
                best = (q, k);
            }
        }
        if best.0 > tol * tol {
            da[best.1] = true;
            st.push((i, best.1));
            st.push((best.1, j));
        }
    }
    p.iter().zip(da).filter(|x| x.1).map(|x| *x.0).collect()
}

/// Hat der größere Fräser `g` an dieser Berührstelle etwas stehen lassen?
fn bleibt(t: &Tast, mitte: P, g: Schneide, gross: Option<&mut Fuehler>) -> bool {
    let Some(f) = gross else { return true };
    // Normale: vom Berührpunkt zur Mitte der Rundung
    let (dx, dy) = (mitte.x - t.p[0], mitte.y - t.p[1]);
    let l = dx.hypot(dy);
    let h = (1.0 - t.nz * t.nz).max(0.0).sqrt();
    let (ux, uy) = if l > 1e-9 { (dx / l, dy / l) } else { (0.0, 0.0) };
    let weit = if h > 1e-6 { g.rf } else { 0.0 } + g.cr * h;
    let z = t.p[2] + g.cr * t.nz - g.cr;
    f.bei(t.p[0] + ux * weit, t.p[1] + uy * weit).map_or(false, |k| k.z > z + 0.03)
}

fn zeilen(b: &Bereich, s: Schneide, op: &Operation, abstand: f64, nur_flach: bool, rest: Option<Schneide>) -> Vec<Weg> {
    let (sn, cs) = op.line_angle.to_radians().sin_cos();
    let hin = |q: P| P::new(q.x * cs + q.y * sn, -q.x * sn + q.y * cs);
    let zur = |u: f64, v: f64| P::new(u * cs - v * sn, u * sn + v * cs);
    let mut bb = BBox::empty();
    for q in b.loops.iter().flatten() {
        bb.add(hin(*q));
    }
    let n = ((bb.max.y - bb.min.y) / abstand).ceil().max(1.0) as usize;
    let dv = (bb.max.y - bb.min.y) / n as f64;
    let ds = (s.r / 10.0).clamp(0.05, 0.3).min(abstand.max(0.05));
    let m = ((bb.max.x - bb.min.x) / ds).ceil() as usize + 1;
    let alle = verteilt(n + 1, || (b.f.fuehler(s), rest.map(|g| b.f.fuehler(g))), |(f, gf), k| {
        // die Randzeilen liegen knapp innerhalb
        let v = (bb.min.y + dv * k as f64).clamp(bb.min.y + 0.002, bb.max.y - 0.002);
        let mut w = Folge { b, f };
        let pkt: Vec<(P3, bool, bool)> = (0..=m)
            .map(|i| {
                let q = zur(bb.min.x + ds * i as f64, v);
                if !b.drin(q) {
                    return (P3::new(q.x, q.y, 0.0), false, false);
                }
                let (z, t) = w.z(q);
                let gut = t.map_or(false, |t| !(op.ohne_eben && t.eben) && !(nur_flach && t.nz < FLACH) && rest.map_or(true, |g| bleibt(&t, q, g, gf.as_mut())));
                (P3::new(q.x, q.y, z), true, gut)
            })
            .collect();
        // zusammenhängende Stücke, kurze Lücken im Bereich überbrücken
        let mut st: Vec<(usize, usize)> = Vec::new();
        for i in 0..pkt.len() {
            if !pkt[i].2 {
                continue;
            }
            match st.last_mut() {
                Some(l) if i == l.1 + 1 || (i - l.1) as f64 * ds < 3.0 * s.r && pkt[l.1..i].iter().all(|q| q.1) => l.1 = i,
                _ => st.push((i, i)),
            }
        }
        let mut out = Vec::new();
        for (i, j) in st {
            // eine Stützstelle Zugabe je Seite, damit die Übergänge sauber werden
            let i = if i > 0 && pkt[i - 1].1 { i - 1 } else { i };
            let j = if j + 1 < pkt.len() && pkt[j + 1].1 { j + 1 } else { j };
            if j <= i {
                continue;
            }
            let mut l = vec![pkt[i].0];
            for k in i + 1..=j {
                w.teilen(pkt[k - 1].0, pkt[k].0, &mut l, 7);
            }
            out.push(Weg { pts: ausduennen(&l, 0.003), zu: false });
        }
        out
    });
    alle.into_iter().flatten().collect()
}

fn hoehenlinien(b: &Bereich, s: Schneide, op: &Operation, abstand: f64, nur_steil: bool, rest: Option<Schneide>) -> Vec<Weg> {
    let g = abschnitt(0.0, 0.6, || Raster::neu(b, s, (s.r / 10.0).clamp(0.08, 0.4)));
    let oben = g.z.iter().copied().filter(|z| z.is_finite()).fold(f64::NEG_INFINITY, f64::max).min(op.z_top);
    if oben <= b.boden {
        return Vec::new();
    }
    let n = ((oben - b.boden) / abstand).ceil().max(1.0) as usize;
    let alle = abschnitt(0.6, 1.0, || verteilt(n, || (b.f.fuehler(s), rest.map(|g| b.f.fuehler(g))), |(f, gf), k| {
        let z = oben + (b.boden - oben) * (k + 1) as f64 / n as f64;
        let mut out = Vec::new();
        for l in raender(b, &g, f, z) {
            let l: Vec<Rand> = if op.climb { l } else { l.into_iter().rev().collect() };
            let gut: Vec<bool> = l.iter().map(|r| r.wand.map_or(false, |t| (!nur_steil || t.nz <= STEIL) && rest.map_or(true, |g| bleibt(&t, r.p, g, gf.as_mut())))).collect();
            let p = |i: usize| P3::new(l[i % l.len()].p.x, l[i % l.len()].p.y, z);
            let duenn = |v: Vec<P3>| ausduennen(&v, 0.002);
            let Some(s0) = gut.iter().position(|g| !g) else {
                let mut v: Vec<P3> = (0..l.len()).map(p).collect();
                v.push(p(0));
                let mut v = duenn(v);
                v.pop();
                if v.len() > 2 {
                    out.push(Weg { pts: v, zu: true });
                }
                continue;
            };
            let mut i = 0;
            while i < l.len() {
                if !gut[(s0 + i) % l.len()] {
                    i += 1;
                    continue;
                }
                let a = i;
                while i < l.len() && gut[(s0 + i) % l.len()] {
                    i += 1;
                }
                let v: Vec<P3> = (s0 + a..s0 + i).map(p).collect();
                if v.len() > 1 && v.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>() > 0.3 {
                    out.push(Weg { pts: duenn(v), zu: false });
                }
            }
        }
        out
    }));
    alle.into_iter().flatten().collect()
}

/// Vorschub: steil nach unten langsamer, weil die Spitze eines Kugelfräsers schlecht schneidet
fn vorschub(tool: &Tool, a: P3, c: P3) -> f64 {
    let l = a.dist(c);
    let s = if l > 1e-9 { (a.z - c.z) / l } else { 0.0 };
    if s > 0.5 { tool.feed.min(tool.plunge.max(0.35 * tool.feed) / s) } else { tool.feed }
}

fn wege_fahren(em: &mut Em, b: &Bereich, s: Schneide, tool: &Tool, mut wege: Vec<Weg>, abstand: f64, luft: f64, umdrehen: bool, grob: Option<Schneide>) {
    let mut gf = grob.map(|g| b.f.fuehler(g));
    let mut f = b.f.fuehler(s);
    let mut folge = Folge { b, f: &mut f };
    let mut am_werk = false;
    // immer der nächste Weg; bei sehr vielen nur unter den nächsten in der Liste suchen
    wege.reverse();
    while !wege.is_empty() {
        let pos = em.pos;
        let n = wege.len();
        let mut best = (f64::INFINITY, n - 1, 0usize);
        for i in (n.saturating_sub(1500)..n).rev() {
            let w = &wege[i];
            let ab = |q: P3| q.xy().dist(pos.xy()) + if am_werk { 0.3 * (q.z - pos.z).abs() } else { 0.0 };
            if w.zu {
                let st = (w.pts.len() / 24).max(1);
                for k in (0..w.pts.len()).step_by(st) {
                    let d = ab(w.pts[k]);
                    if d < best.0 - 1e-9 {
                        best = (d, i, k);
                    }
                }
            } else {
                for (k, q) in [(0, w.pts[0]), (1, *w.pts.last().unwrap())] {
                    if k == 0 || umdrehen {
                        let d = ab(q);
                        if d < best.0 - 1e-9 {
                            best = (d, i, k);
                        }
                    }
                }
            }
        }
        let mut w = wege.remove(best.1);
        if w.zu {
            w.pts.rotate_left(best.2);
            let q = w.pts[0];
            w.pts.push(q);
        } else if best.2 == 1 {
            w.pts.reverse();
        }
        let a = w.pts[0];
        let verb = if am_werk && pos.xy().dist(a.xy()) <= (3.0 * abstand).max(s.r) { folge.verbinden(pos, a) } else { None };
        match verb {
            Some(v) => {
                for q in ausduennen(&[vec![pos], v].concat(), 0.003).into_iter().skip(1) {
                    em.feed(q, vorschub(tool, em.pos, q));
                }
            }
            None => {
                // im Bereich nur so hoch wie nötig über die Fläche hinweg, sonst ganz heraus
                let hoch = gf.as_mut().filter(|_| am_werk).and_then(|g| folge.hopser(pos, a, g));
                // auch unten kann noch Material stehen, wo der Schruppfräser nicht hineinkam
                let az = gf.as_mut().and_then(|g| g.bei(a.x, a.y)).map_or(a.z, |t| t.z.max(a.z)) + luft;
                match hoch.map(|z| z + luft).filter(|z| *z < em.safe_z - 0.5) {
                    Some(z) => {
                        em.rapid(P3::new(pos.x, pos.y, z));
                        em.rapid(P3::new(a.x, a.y, z));
                        if az < z - 1e-6 {
                            em.rapid(P3::new(a.x, a.y, az));
                        }
                    }
                    None => {
                        em.retract_safe();
                        em.go_above_z(a.xy(), az);
                    }
                }
                em.feed(a, tool.plunge);
            }
        }
        for q in w.pts.into_iter().skip(1) {
            em.feed(q, vorschub(tool, em.pos, q));
        }
        am_werk = true;
    }
    em.retract_safe();
}

pub(super) fn schlichten(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    let s = Schneide::von(tool).mit_aufmass(op.allowance.max(0.0));
    let auf = op.allowance.max(0.0);
    let abstand = (tool.diameter * op.stepover_pct.clamp(0.2, 95.0) / 100.0).max(0.02);
    // was nach dem Schruppen höchstens noch über der Fläche steht
    let vorher = p.ops.iter().take(em.oi).filter(|o| o.enabled && o.kind == OpKind::Schruppen3d && op.contours.iter().all(|c| o.contours.contains(c)));
    let rest = vorher.filter_map(|o| p.tool(o.tool_id).map(|t| o.allowance.max(0.0) + if o.stepdown > 0.0 { o.stepdown } else { t.stepdown })).min_by(f64::total_cmp);
    let grob = p.ops.iter().take(em.oi).filter(|o| o.enabled && o.kind == OpKind::Schruppen3d && op.contours.iter().all(|c| o.contours.contains(c))).filter_map(|o| p.tool(o.tool_id)).min_by(|a, b| a.diameter.total_cmp(&b.diameter)).map(Schneide::von);
    // nur das, was ein größerer Fräser nicht erreicht hat
    let gross = match op.rest_tool {
        0 => None,
        id => match p.tool(id).filter(|t| t.diameter > tool.diameter + 1e-6) {
            Some(t) => Some(Schneide::von(t).mit_aufmass(auf)),
            None => {
                warn.push(format!("{}: Restmaterial – T{} fehlt oder ist nicht größer als das eigene Werkzeug", op.name, id));
                None
            }
        },
    };
    if rest.is_none() {
        warn.push(format!("{}: Davor fehlt „3D Schruppen“. Ohne Schruppen nimmt der Fräser alles auf einmal weg – nur sinnvoll, wenn das Material schon weg ist.", op.name));
    }
    cam::fin_speed(em, tool, true);
    let ft = cam::fin_tool(tool);
    for &ci in op.contours.iter().filter(|&&i| p.contours.get(i).map_or(false, |c| c.closed)) {
        let Some(b) = bereich(p, op, ci, s.r + 0.05, warn) else { continue };
        let art = if s.cr <= auf + 1e-9 && op.bahn3d == Bahn3d::Beides { Bahn3d::Zeilen } else { op.bahn3d };
        let mut wege = Vec::new();
        let mut etwas = false;
        let fahren = |em: &mut Em, mut w: Vec<Weg>, um: bool| {
            // mit Aufmaß liegt die Spitze um das Aufmaß höher als die der größeren Schneide
            if auf > 0.0 {
                w.iter_mut().flat_map(|w| w.pts.iter_mut()).for_each(|q| q.z += auf);
            }
            let luft = match rest {
                Some(r) => r + em.clearance,
                None => (op.z_top - b.boden).max(0.0) + em.clearance,
            };
            wege_fahren(em, &b, s, &ft, w, abstand, luft + auf, um, grob);
        };
        if art != Bahn3d::Zeilen {
            let w = abschnitt(0.0, 0.5, || hoehenlinien(&b, s, op, abstand * 0.8, art == Bahn3d::Beides, gross));
            etwas |= !w.is_empty();
            fahren(em, w, false);
        }
        if art != Bahn3d::Hoehenlinien {
            wege.extend(abschnitt(0.55, 0.9, || zeilen(&b, s, op, abstand, art == Bahn3d::Beides, gross)));
            etwas |= !wege.is_empty();
            fahren(em, wege, true);
        }
        if !etwas {
            warn.push(format!("{}: Hier gibt es nichts zu schlichten – Tiefe und Kontur prüfen", op.name));
        }
    }
    cam::fin_speed(em, tool, false);
}

/// Stichproben auf der schrägen und gewölbten Fläche: Punkt und Normale, gleichmäßig nach Fläche verteilt
fn proben(tris: &[[A3; 3]], n: usize) -> Vec<(A3, A3)> {
    let mut v = Vec::new();
    let mut ges = 0.0;
    for t in tris {
        let (a, b) = ([0, 1, 2].map(|k| t[1][k] - t[0][k]), [0, 1, 2].map(|k| t[2][k] - t[0][k]));
        let m = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let l = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
        if l > 1e-9 && m[2] > 0.02 * l {
            ges += l;
            v.push((*t, m.map(|x| x / l), l));
        }
    }
    let schritt = (ges / n as f64).max(1e-9);
    let (mut s, mut k, mut out) = (0.0, 0.5, Vec::new());
    for (t, m, l) in v {
        s += l;
        while s > k * schritt {
            // wechselnde Stelle im Dreieck
            let (mut u, mut w) = ((k * 0.618034).fract(), (k * 0.754877).fract());
            if u + w > 1.0 {
                (u, w) = (1.0 - u, 1.0 - w);
            }
            out.push(([0, 1, 2].map(|i| t[0][i] + (t[1][i] - t[0][i]) * u + (t[2][i] - t[0][i]) * w), m));
            k += 1.0;
        }
    }
    out
}

/// Automatik: Fräser zum Schruppen und Schlichten für diese Flächen (Dreiecke in Teil-Lage).
/// Der dritte Wert ist ein kleinerer Fräser für enge Stellen, die der zum Schlichten nicht erreicht.
pub fn werkzeuge<'a>(netz: u64, flaeche: &[[A3; 3]], schruppen: &[&'a Tool], schlichten: &[&'a Tool]) -> (Option<&'a Tool>, Option<&'a Tool>, Option<&'a Tool>) {
    let rel = Relief { netz, lage: Abb::schieben(P::new(0.0, 0.0)), z0: 0.0, grenze: true };
    let Some(f) = Flaeche3::neu(&rel) else { return (None, None, None) };
    let pr = proben(flaeche, 2500);
    let n = pr.len().max(1) as f64;
    // Anteil der Fläche, den ein Fräser mit dieser Rundung nicht berühren kann
    let anteil = |s: Schneide| -> f64 {
        let mut k = f.fuehler(s);
        pr.iter()
            .filter(|(p, m)| {
                let h = m[0].hypot(m[1]).max(1e-9);
                let (x, y) = (p[0] + m[0] * s.cr + m[0] / h * s.rf, p[1] + m[1] * s.cr + m[1] / h * s.rf);
                let z = p[2] + m[2] * s.cr - s.cr;
                k.bei(x, y).map_or(false, |t| t.z > z + 0.06)
            })
            .count() as f64
            / n
    };
    let waehle = |l: &[&'a Tool], spiel: f64, wert: &dyn Fn(&Tool) -> f64| -> (Option<&'a Tool>, Option<&'a Tool>) {
        let w: Vec<(&Tool, f64)> = l.iter().map(|t| (*t, wert(t))).collect();
        let min = w.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
        let groesster = |s: f64| w.iter().filter(|x| x.1 <= min + s).max_by(|a, b| a.0.diameter.total_cmp(&b.0.diameter)).copied();
        let a = groesster(spiel);
        // bleibt mit dem großen spürbar mehr stehen, holt ein kleinerer den Rest
        let b = a.filter(|a| a.1 > min + 0.004).and_then(|_| groesster(0.004));
        (a.map(|x| x.0), b.map(|x| x.0))
    };
    // zum Schruppen zählt, wo der Fräser überhaupt hineinkommt: wie eine Kugel mit seinem Durchmesser
    let grob = waehle(schruppen, 0.12, &|t| anteil(Schneide { r: t.diameter / 2.0, rf: 0.0, cr: t.diameter / 2.0 })).0;
    let (fein, klein) = waehle(schlichten, 0.15, &|t| anteil(Schneide::von(t)));
    (grob, fein, klein)
}

/// Rillenhöhe zwischen zwei Bahnen auf ebener Fläche
pub fn rille(tool: &Tool, abstand: f64) -> Option<f64> {
    let r = tool.corner_r_eff();
    (r > 0.0 && abstand < 2.0 * r).then(|| r - (r * r - abstand * abstand / 4.0).sqrt())
}

// ------------------------------------------------------------------ Zwischenspeicher

/// Fertig gerechnete 3D-Bearbeitungen: Bei anderen Änderungen am Projekt müssen sie nicht neu gerechnet werden
static FERTIG: Mutex<Vec<(u64, Arc<(Vec<cam::Mv>, Vec<String>)>)>> = Mutex::new(Vec::new());

pub(super) fn fahren(em: &mut Em, p: &Project, op: &Operation, tool: &Tool, warn: &mut Vec<String>) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let vorher: Vec<_> = p.ops.iter().take(em.oi).filter(|o| o.enabled && o.kind == OpKind::Schruppen3d).map(|o| (&o.contours, o.allowance, o.stepdown, p.tool(o.tool_id).map(|t| t.stepdown))).collect();
    let gross = p.tool(op.rest_tool).map(|t| (t.diameter, t.corner_r_eff()));
    let alle: Vec<&Contour> = op.contours.iter().chain(&op.islands).filter_map(|&i| p.contours.get(i)).collect();
    let rel: Vec<_> = op.contours.iter().map(|&i| relief_von(p, i)).collect();
    serde_json::to_string(&(op, tool, &p.settings, alle, rel, vorher, gross)).unwrap_or_default().hash(&mut h);
    let key = h.finish();
    em.retract_safe();
    let da = FERTIG.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == key).map(|x| x.1.clone());
    let r = da.unwrap_or_else(|| {
        let mut e = Em::new(p.settings.safe_z, p.settings.clearance);
        e.oi = em.oi;
        let mut w = Vec::new();
        match op.kind {
            OpKind::Schruppen3d => schruppen(&mut e, p, op, tool, &mut w),
            _ => schlichten(&mut e, p, op, tool, &mut w),
        }
        let r = Arc::new((e.mv, w));
        let mut f = FERTIG.lock().unwrap_or_else(|e| e.into_inner());
        f.push((key, r.clone()));
        if f.len() > 12 {
            f.remove(0);
        }
        r
    });
    em.mv.extend(r.0.iter().cloned());
    if let Some(q) = r.0.iter().rev().find_map(|m| match m {
        cam::Mv::Rapid(q) | cam::Mv::Feed { to: q, .. } | cam::Mv::Arc { to: q, .. } => Some(*q),
        _ => None,
    }) {
        em.pos = q;
    }
    warn.extend(r.1.iter().cloned());
}

// ------------------------------------------------------------------ Anzeige

/// Das Teil selbst als Bild für die 3D-Ansicht: runde Flächen weich, Kanten als Linien
pub fn bild(r: &Relief, farbe: [f32; 4]) -> crate::gl3d::MeshData {
    let mut m = crate::gl3d::MeshData::default();
    let Some(n) = holen(r.netz) else { return m };
    let ort = |p: &[f32; 3]| {
        let q = r.lage.p(P::new(p[0] as f64, p[1] as f64));
        [q.x, q.y, p[2] as f64 + r.z0]
    };
    let gespiegelt = r.lage.m[0] * r.lage.m[3] - r.lage.m[1] * r.lage.m[2] < 0.0;
    let mut nr: HashMap<[u32; 3], u32> = HashMap::with_capacity(n.tris.len() / 2);
    let (mut ecken, mut tri) = (Vec::new(), Vec::with_capacity(n.tris.len()));
    for t in &n.tris {
        let mut e = [0u32; 3];
        for k in 0..3 {
            e[k] = *nr.entry(t[k].map(|v| (v + 0.0).to_bits())).or_insert_with(|| {
                ecken.push(ort(&t[k]));
                ecken.len() as u32 - 1
            });
        }
        if gespiegelt {
            e.swap(1, 2);
        }
        let p = e.map(|i| ecken[i as usize]);
        let (a, b) = ([0, 1, 2].map(|k| p[1][k] - p[0][k]), [0, 1, 2].map(|k| p[2][k] - p[0][k]));
        let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        if l > 1e-12 {
            tri.push((e, c.map(|v| v / l), l));
        }
    }
    // Dreiecke an jeder Ecke
    let mut ab = vec![0u32; ecken.len() + 1];
    tri.iter().flat_map(|t| t.0).for_each(|i| ab[i as usize + 1] += 1);
    for i in 1..ab.len() {
        ab[i] += ab[i - 1];
    }
    let mut frei = ab.clone();
    let mut an = vec![0u32; tri.len() * 3];
    for (k, t) in tri.iter().enumerate() {
        for i in t.0 {
            an[frei[i as usize] as usize] = k as u32;
            frei[i as usize] += 1;
        }
    }
    let um = |i: u32| &an[ab[i as usize] as usize..ab[i as usize + 1] as usize];
    let dot = |a: &A3, b: &A3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    m.v.reserve(tri.len() * 30);
    for (k, t) in tri.iter().enumerate() {
        let v = t.0.map(|i| {
            // Mittel über die Nachbarn, die fast gleich liegen
            let mut s = [0.0; 3];
            for q in um(i).iter().map(|q| &tri[*q as usize]).filter(|q| dot(&q.1, &t.1) > 0.9) {
                (0..3).for_each(|x| s[x] += q.1[x] * q.2);
            }
            let l = dot(&s, &s).sqrt().max(1e-12);
            m.vertex(ecken[i as usize], s.map(|x| x / l), farbe)
        });
        m.tri(v[0], v[1], v[2]);
        for e in 0..3 {
            let (a, b) = (t.0[e], t.0[(e + 1) % 3]);
            let (mut nachbar, mut knick) = (false, false);
            for q in um(a).iter().map(|q| *q as usize).filter(|q| *q != k && tri[*q].0.contains(&b)) {
                nachbar = true;
                knick |= dot(&tri[q].1, &t.1) < 0.9;
            }
            // Kante ohne passenden Nachbarn (Flächen verschieden fein geteilt): zählt, wenn an ihren Enden ein Knick ist
            let lose = !nachbar && [a, b].iter().all(|i| um(*i).iter().any(|q| dot(&tri[*q as usize].1, &t.1) < 0.9));
            if a < b && knick || lose {
                m.edge(ecken[a as usize], ecken[b as usize], farbe);
            }
        }
    }
    m
}
