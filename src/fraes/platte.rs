//! Teile auf dem Rohteil verteilen: auffüllen (so viele wie möglich) oder ausrichten (so wenig Verschnitt wie möglich).
//!
//! Gerechnet wird auf einem feinen Raster. Jede Form wird samt halbem Abstand etwas zu groß gerastert, deshalb
//! können sich Teile nie zu nahe kommen. Gelegt wird immer so weit links und dann so weit vorne wie möglich,
//! mit vielen Drehwinkeln und Reihenfolgen; das beste Ergebnis gewinnt. Der Rest der Platte bleibt am Stück.

use crate::fraes::anordnen::Abb;
use crate::fraes::geom::*;
use crate::fraes::model::*;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dreh {
    Nein,
    Viertel,
    Frei,
}

#[derive(Clone, Debug)]
pub struct Auftrag {
    pub rohteil: Rohteil,
    /// Umrisse je Teil (Außenkonturen)
    pub teile: Vec<Vec<Vec<P>>>,
    /// Umrisse, die liegen bleiben und Platz brauchen
    pub fest: Vec<Vec<P>>,
    pub abstand: f64,
    pub rand: f64,
    pub dreh: Dreh,
    pub fuellen: bool,
    /// höchstens so viele Durchgänge durch alle Teile beim Auffüllen (0 = so viele wie Platz haben)
    pub hoechstens: usize,
    pub zeit: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// (Teil, Lage)
    pub lagen: Vec<(usize, Abb)>,
    /// belegte Fläche der Teile in % des Rohteils
    pub nutzung: f64,
    /// Teile, für die kein Platz war (nur beim Ausrichten)
    pub fehlt: usize,
    /// so breit ist der belegte Streifen
    pub breite: f64,
    /// der Streifen liegt unten (belegt ist Y) statt links (belegt ist X)
    pub quer: bool,
    /// Bewertung der groben Stufe in mm (nur zum Vergleich der Richtungen)
    grob: f64,
}

/// In welcher Kontur jede liegt. Liegen mehrere Teile übereinander (gerade eingefügte Kopien), steckt ein Loch in mehreren
/// Umrissen – dann zählt der, mit dem es zusammen in die Zeichnung gekommen ist.
fn eltern(p: &Project) -> Vec<Option<usize>> {
    let n = p.contours.len();
    let mut e: Vec<Option<usize>> = p.contours.iter().map(|c| c.parent).collect();
    let oben: Vec<usize> = (0..n).filter(|&i| p.contours[i].parent.is_none() && p.contours[i].closed).collect();
    let bb: Vec<BBox> = p.contours.iter().map(|c| c.bbox()).collect();
    let in_box = |q: P, b: &BBox| q.x >= b.min.x && q.x <= b.max.x && q.y >= b.min.y && q.y <= b.max.y;
    for i in 0..n {
        // nur was direkt in einem Umriss liegt; tiefer Verschachteltes folgt seinem Elternteil
        if e[i].map_or(true, |j| p.contours[j].parent.is_some()) {
            continue;
        }
        let q = p.contours[i].pts[0];
        let k: Vec<usize> = oben.iter().copied().filter(|&j| j != i && in_box(q, &bb[j]) && point_in_poly(q, &p.contours[j].pts)).collect();
        if k.len() < 2 {
            continue;
        }
        // Umriss zuerst in der Datei? Dann folgt ihm sein Inhalt, sonst steht er davor.
        let letzter = k[k.len() - 1];
        let zuerst = (letzter + 1..n).take_while(|&x| e[x].is_some()).any(|x| in_box(p.contours[x].pts[0], &bb[letzter]) && point_in_poly(p.contours[x].pts[0], &p.contours[letzter].pts));
        e[i] = if zuerst { k.iter().rev().find(|&&j| j < i).or(k.first()) } else { k.iter().find(|&&j| j > i).or(k.last()) }.copied();
    }
    e
}

/// Auswahl in einzelne Teile zerlegen: Gruppen und alles, was in einer Kontur liegt, gehören zusammen
pub fn teile(p: &Project, ids: &BTreeSet<usize>) -> Vec<BTreeSet<usize>> {
    let n = p.contours.len();
    let eltern = eltern(p);
    // Gehören zwei Konturen, die sich kreuzen, zu einem Teil? Nur wenn eine davon eine Tasche oder Ähnliches ist (ein Absatz,
    // der über die Kante hinausgeht). Zwei Umrisse übereinander sind zwei Teile, die noch auseinander müssen.
    let mut rolle = vec![(false, false); n];
    for o in &p.ops {
        for &c in o.contours.iter().filter(|c| **c < n) {
            if o.kind == OpKind::KonturAussen { rolle[c].0 = true } else { rolle[c].1 = true }
        }
    }
    let nebensache = |i: usize| rolle[i].1 && !rolle[i].0;
    let kongruent = |i: usize, j: usize| {
        let (a, b) = (&p.contours[i], &p.contours[j]);
        (area(&a.pts).abs() - area(&b.pts).abs()).abs() < 1e-3 * area(&a.pts).abs().max(1.0) && (perimeter(&a.pts, true) - perimeter(&b.pts, true)).abs() < 1e-3 * perimeter(&a.pts, true).max(1.0)
    };
    // mit allem, was in einer gewählten Kontur liegt
    let mut alle: BTreeSet<usize> = ids.iter().copied().filter(|&i| i < n).collect();
    for i in 0..n {
        let mut q = eltern[i];
        let mut k = 0;
        while let Some(j) = q.filter(|j| *j < n && k < n) {
            if ids.contains(&j) {
                alle.insert(i);
                break;
            }
            q = eltern[j];
            k += 1;
        }
    }
    // Konturen, die den Rand eines gewählten Teils kreuzen (z. B. ein Absatz, der über die Kante hinausgeht), gehören dazu
    let bb: Vec<BBox> = p.contours.iter().map(|c| c.bbox()).collect();
    let kreuzt = |i: usize, j: usize| -> bool {
        let (a, b) = (&bb[i], &bb[j]);
        if a.min.x > b.max.x || b.min.x > a.max.x || a.min.y > b.max.y || b.min.y > a.max.y {
            return false;
        }
        let (a, b) = (&p.contours[i], &p.contours[j]);
        a.closed && b.closed && (a.pts.iter().any(|q| point_in_poly(*q, &b.pts)) && !a.pts.iter().all(|q| point_in_poly(*q, &b.pts)) || b.pts.iter().any(|q| point_in_poly(*q, &a.pts)) && !b.pts.iter().all(|q| point_in_poly(*q, &a.pts)))
    };
    let frei: Vec<usize> = (0..n).filter(|&i| eltern[i].is_none()).collect();
    let mut paare = Vec::new();
    for (k, &i) in frei.iter().enumerate() {
        for &j in &frei[k + 1..] {
            if (alle.contains(&i) || alle.contains(&j)) && (nebensache(i) || nebensache(j)) && !kongruent(i, j) && kreuzt(i, j) {
                paare.push((i, j));
                for q in [i, j] {
                    if alle.insert(q) {
                        alle.extend((0..n).filter(|&c| eltern[c] == Some(q)));
                    }
                }
            }
        }
    }
    let mut wurzel: Vec<usize> = (0..n).collect();
    fn find(w: &mut [usize], mut i: usize) -> usize {
        while w[i] != i {
            w[i] = w[w[i]];
            i = w[i];
        }
        i
    }
    for (i, j) in paare {
        let (a, b) = (find(&mut wurzel, i), find(&mut wurzel, j));
        wurzel[a] = b;
    }
    let mut gruppe: std::collections::HashMap<u32, usize> = Default::default();
    for &i in &alle {
        if let Some(j) = eltern[i].filter(|j| alle.contains(j)) {
            let (a, b) = (find(&mut wurzel, i), find(&mut wurzel, j));
            wurzel[a] = b;
        }
        let g = p.contours[i].group;
        if g != 0 {
            let j = *gruppe.entry(g).or_insert(i);
            let (a, b) = (find(&mut wurzel, i), find(&mut wurzel, j));
            wurzel[a] = b;
        }
    }
    let mut out: Vec<(usize, BTreeSet<usize>)> = Vec::new();
    for &i in &alle {
        let w = find(&mut wurzel, i);
        match out.iter_mut().find(|o| o.0 == w) {
            Some(o) => {
                o.1.insert(i);
            }
            None => out.push((w, [i].into())),
        }
    }
    out.into_iter().map(|o| o.1).collect()
}

/// Außenumrisse eines Teils (offene Linien als schmales Band)
pub fn umriss(p: &Project, teil: &BTreeSet<usize>) -> Vec<Vec<P>> {
    let mut v = Vec::new();
    for &i in teil {
        let c = &p.contours[i];
        if c.closed {
            if c.parent.map_or(true, |j| !teil.contains(&j)) {
                v.push(c.pts.clone());
            }
        } else if !teil.iter().any(|&j| j != i && p.contours[j].closed && c.pts.iter().all(|q| point_in_poly(*q, &p.contours[j].pts))) {
            let mut l = c.pts.clone();
            l.extend(c.pts.iter().rev().skip(1));
            v.push(l);
        }
    }
    v
}

/// Eine Form in einer Drehlage: je Spalte (X) die belegten Stücke in Y
struct Form {
    /// Spalten: Liste (von, bis) in Rasterzellen
    spalten: Vec<Vec<(usize, usize)>>,
    hoehe: usize,
    /// linke untere Ecke der gerasterten Form (Teil gedreht um den Ursprung)
    o: P,
    /// Bits je Spalte
    bits: Vec<Vec<u64>>,
    /// Spalten in der Folge, in der ein Platz am schnellsten ausscheidet: erst weit verteilt, dann dichter
    folge: Vec<u32>,
    /// daraus besteht die Form: Drehlage, Versatz (bei Paaren zwei Stück)
    stuecke: Vec<(usize, usize, usize)>,
}

/// 0..n so geordnet, dass schon die ersten Werte über die ganze Breite verteilt sind
fn verteilt(n: usize) -> Vec<u32> {
    let bits = usize::BITS - n.next_power_of_two().leading_zeros() - 1;
    (0..n.next_power_of_two()).map(|k| if bits == 0 { 0 } else { (k as u32).reverse_bits() >> (32 - bits) }).filter(|k| (*k as usize) < n).collect()
}

/// Zellen, die das Vieleck (samt `d` rundherum) berührt
fn rastern(loops: &[Vec<P>], d: f64, w: f64, nr: usize, z: f64) -> Form {
    let dreh = Abb::drehen(w, P::new(0.0, 0.0));
    let mut rand: Vec<Vec<P>> = Vec::new();
    for l in loops {
        rand.push(l.iter().map(|q| dreh.p(*q)).collect());
    }
    let mut bb = BBox::empty();
    rand.iter().flatten().for_each(|q| bb.add(*q));
    let o = P::new(bb.min.x - d, bb.min.y - d);
    let nx = (((bb.max.x - bb.min.x + 2.0 * d) / z - 1e-6).ceil() as usize).max(1);
    let ny = (((bb.max.y - bb.min.y + 2.0 * d) / z - 1e-6).ceil() as usize).max(1);
    let mut an = vec![vec![false; ny]; nx];
    // Rand mit Abstand d: jede Zelle, deren Rechteck näher als d an einer Kante liegt
    let halb = z / 2.0;
    for l in &rand {
        for k in 0..l.len() {
            let (a, b) = (l[k], l[(k + 1) % l.len()]);
            let (x0, x1) = (a.x.min(b.x) - d - o.x, a.x.max(b.x) + d - o.x);
            for i in ((x0 / z).floor().max(0.0) as usize)..=((x1 / z).floor().max(0.0) as usize).min(nx - 1) {
                // Stück der Kante, das für diese Spalte zählt
                let (u, v) = (o.x + i as f64 * z - d, o.x + (i + 1) as f64 * z + d);
                let dx = b.x - a.x;
                let (mut t0, mut t1) = (0.0, 1.0);
                if dx.abs() > 1e-12 {
                    let (p, q) = ((u - a.x) / dx, (v - a.x) / dx);
                    t0 = p.min(q).clamp(0.0, 1.0);
                    t1 = p.max(q).clamp(0.0, 1.0);
                }
                let (ya, yb) = (a.y + (b.y - a.y) * t0, a.y + (b.y - a.y) * t1);
                let (y0, y1) = (ya.min(yb) - d - o.y, ya.max(yb) + d - o.y);
                for j in (((y0 + 1e-6) / z).floor().max(0.0) as usize)..=(((y1 - 1e-6) / z).floor().max(0.0) as usize).min(ny - 1) {
                    if an[i][j] {
                        continue;
                    }
                    // Abstand Zellenrechteck – Kante: aus dem Abstand der Mitte sicher abgeschätzt
                    let m = P::new(o.x + (i as f64 + 0.5) * z, o.y + (j as f64 + 0.5) * z);
                    let nah = {
                        let ab = b.sub(a);
                        let l2 = ab.dot(ab);
                        let t = if l2 > 1e-18 { (m.sub(a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
                        let q = a.lerp(b, t).sub(m);
                        let (ex, ey) = ((q.x.abs() - halb).max(0.0), (q.y.abs() - halb).max(0.0));
                        ex.hypot(ey)
                    };
                    if nah < d - 1e-6 || d < 1e-9 && nah < 1e-9 {
                        an[i][j] = true;
                    }
                }
            }
        }
    }
    // Inneres
    for (i, s) in an.iter_mut().enumerate() {
        let x = o.x + (i as f64 + 0.5) * z;
        for l in &rand {
            let mut c: Vec<f64> = Vec::new();
            for k in 0..l.len() {
                let (a, b) = (l[k], l[(k + 1) % l.len()]);
                if (a.x <= x) != (b.x <= x) {
                    c.push(a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x));
                }
            }
            c.sort_by(f64::total_cmp);
            for q in c.chunks_exact(2) {
                let (j0, j1) = (((q[0] - o.y) / z + 1e-6).floor().max(0.0) as usize, ((q[1] - o.y) / z - 1e-6).floor().max(0.0) as usize);
                s[j0.min(ny - 1)..=j1.min(ny - 1)].fill(true);
            }
        }
    }
    let spalten = an
        .iter()
        .map(|s| {
            let mut v = Vec::new();
            let mut j = 0;
            while j < ny {
                if s[j] {
                    let a = j;
                    while j < ny && s[j] {
                        j += 1;
                    }
                    v.push((a, j));
                } else {
                    j += 1;
                }
            }
            v
        })
        .collect();
    let bits = an
        .iter()
        .map(|s| {
            let mut b = vec![0u64; ny.div_ceil(64)];
            s.iter().enumerate().filter(|x| *x.1).for_each(|(j, _)| b[j / 64] |= 1 << (j % 64));
            b
        })
        .collect();
    Form { folge: verteilt(nx), spalten, hoehe: ny, o, bits, stuecke: vec![(nr, 0, 0)] }
}

/// Zwei gleiche Teile möglichst eng ineinander: die besten Paare als eigene Formen
fn paare(formen: &[Form], ende: Instant) -> Vec<Form> {
    let mut alle: Vec<(f64, usize, usize, i64, i64)> = Vec::new();
    for (a, fa) in formen.iter().enumerate().filter(|(a, _)| *a < 2 || *a + 4 >= formen.len()) {
        let (wa, ha) = (fa.spalten.len(), fa.hoehe);
        for (b, fb) in formen.iter().enumerate() {
            if Instant::now() > ende {
                break;
            }
            let (wb, hb) = (fb.spalten.len(), fb.hoehe);
            let mut f = Feld { nx: wa + 2 * wb, ny: ha + 2 * hb, w: 0, b: Vec::new() };
            f.w = f.ny.div_ceil(64);
            f.b = vec![0; f.nx * f.w];
            f.setzen(fa, wb, hb);
            let st = (wa.max(ha) / 70).max(1);
            let mut best = (f64::INFINITY, 0, 0);
            let mass = |x: usize, y: usize| ((wb + wa).max(x + wb) - x.min(wb)) as f64 * ((hb + ha).max(y + hb) - y.min(hb)) as f64;
            let mut pruef = |x: usize, y: usize| {
                let m = mass(x, y);
                if m < best.0 && f.frei(fb, x, y) {
                    best = (m, x, y);
                }
            };
            for x in (0..=wa + wb).step_by(st) {
                for y in (0..=ha + hb).step_by(st) {
                    pruef(x, y);
                }
            }
            if best.0.is_finite() {
                // fein nachsuchen
                let (cx, cy) = (best.1, best.2);
                for x in cx.saturating_sub(st)..=(cx + st).min(wa + wb) {
                    for y in cy.saturating_sub(st)..=(cy + st).min(ha + hb) {
                        let m = mass(x, y);
                        if m < best.0 && f.frei(fb, x, y) {
                            best = (m, x, y);
                        }
                    }
                }
                let voll: usize = [fa, fb].iter().flat_map(|f| f.spalten.iter().flatten()).map(|s| s.1 - s.0).sum();
                alle.push((best.0 / voll as f64, a, b, best.1 as i64 - wb as i64, best.2 as i64 - hb as i64));
            }
        }
    }
    alle.sort_by(|p, q| p.0.total_cmp(&q.0));
    alle.truncate(8);
    alle.into_iter()
        .map(|(_, a, b, dx, dy)| {
            let (x0, y0) = (dx.min(0), dy.min(0));
            let teile = [(a, (-x0) as usize, (-y0) as usize), (b, (dx - x0) as usize, (dy - y0) as usize)];
            let nx = teile.iter().map(|t| t.1 + formen[t.0].spalten.len()).max().unwrap();
            let ny = teile.iter().map(|t| t.2 + formen[t.0].hoehe).max().unwrap();
            let mut f = Feld { nx, ny, w: ny.div_ceil(64), b: vec![0; nx * ny.div_ceil(64)] };
            teile.iter().for_each(|t| f.setzen(&formen[t.0], t.1, t.2));
            let an = |i: usize, j: usize| f.b[i * f.w + j / 64] >> (j % 64) & 1 == 1;
            let spalten = (0..nx)
                .map(|i| {
                    let mut v: Vec<(usize, usize)> = Vec::new();
                    for j in (0..ny).filter(|&j| an(i, j)) {
                        match v.last_mut() {
                            Some(l) if l.1 == j => l.1 = j + 1,
                            _ => v.push((j, j + 1)),
                        }
                    }
                    v
                })
                .collect();
            Form { folge: verteilt(nx), spalten, hoehe: ny, o: P::new(0.0, 0.0), bits: (0..nx).map(|i| f.spalte(i).to_vec()).collect(), stuecke: teile.to_vec() }
        })
        .collect()
}

struct Feld {
    nx: usize,
    ny: usize,
    w: usize,
    /// belegte Zellen, spaltenweise
    b: Vec<u64>,
}

impl Feld {
    fn spalte(&self, i: usize) -> &[u64] {
        &self.b[i * self.w..(i + 1) * self.w]
    }
    fn setzen(&mut self, f: &Form, x: usize, y: usize) {
        for (i, s) in f.spalten.iter().enumerate() {
            for &(a, b) in s {
                for j in a + y..b + y {
                    self.b[(x + i) * self.w + j / 64] |= 1 << (j % 64);
                }
            }
        }
    }
    fn frei(&self, f: &Form, x: usize, y: usize) -> bool {
        if x + f.spalten.len() > self.nx || y + f.hoehe > self.ny {
            return false;
        }
        let (q, r) = (y / 64, y % 64);
        f.bits.iter().enumerate().all(|(i, s)| {
            let c = self.spalte(x + i);
            s.iter().enumerate().all(|(k, v)| {
                (r == 0 || q + k + 1 >= c.len() || c[q + k + 1] & (v >> (64 - r)) == 0) && (q + k >= c.len() || c[q + k] & (v << r) == 0)
            })
        })
    }
    /// erste freie Stelle ab Spalte `ab`: kleinstes X, dann kleinstes Y
    fn suche(&self, f: &Form, ab: usize, tmp: &mut [Vec<u64>; 2]) -> Option<(usize, usize)> {
        self.suche_bis(f, ab, self.nx, false, tmp)
    }
    /// wie `suche`, aber nicht weiter rechts als `bis`; `oben` nimmt bei gleichem X das größte Y
    fn suche_bis(&self, f: &Form, ab: usize, bis: usize, oben: bool, tmp: &mut [Vec<u64>; 2]) -> Option<(usize, usize)> {
        let (fw, fh) = (f.spalten.len(), f.hoehe);
        if fw > self.nx.min(bis) || fh > self.ny {
            return None;
        }
        let w = self.w;
        for x in ab..=self.nx.min(bis) - fw {
            // gesperrte Y-Lagen: alle, bei denen irgendein Stück auf Belegtes fällt
            tmp[0].fill(0);
            let mut voll = false;
            for (nr, &i) in f.folge.iter().enumerate() {
                let i = i as usize;
                let s = &f.spalten[i];
                let c = self.spalte(x + i);
                if c.iter().all(|v| *v == 0) {
                    continue;
                }
                for &(a, b) in s {
                    // c um a..b nach unten verschoben und verodert (Länge b-a durch Verdoppeln)
                    let (d, rest) = tmp.split_at_mut(1);
                    let t = &mut rest[0];
                    t.copy_from_slice(c);
                    let len = b - a;
                    let mut hab = 1;
                    while hab < len {
                        let k = hab.min(len - hab);
                        oder_runter(t, k);
                        hab += k;
                    }
                    let (q, r) = (a / 64, a % 64);
                    for k in 0..w {
                        let lo = if k + q < w { t[k + q] >> r } else { 0 };
                        let hi = if r > 0 && k + q + 1 < w { t[k + q + 1] << (64 - r) } else { 0 };
                        d[0][k] |= lo | hi;
                    }
                }
                let max = self.ny - fh;
                if (nr < 16 || nr % 8 == 7) && (0..w).all(|k| tmp[0][k] | !maske(k, max) == u64::MAX) {
                    voll = true;
                    break;
                }
            }
            if voll {
                continue;
            }
            let max = self.ny - fh;
            if oben {
                for k in (0..w).rev() {
                    let v = !tmp[0][k] & maske(k, max);
                    if v != 0 {
                        return Some((x, k * 64 + 63 - v.leading_zeros() as usize));
                    }
                }
            }
            for k in 0..w {
                let v = !tmp[0][k] & maske(k, max);
                if v != 0 {
                    return Some((x, k * 64 + v.trailing_zeros() as usize));
                }
            }
        }
        None
    }
}

/// Bits 0..=max im Wort k
fn maske(k: usize, max: usize) -> u64 {
    if k * 64 > max {
        0
    } else if max - k * 64 >= 63 {
        u64::MAX
    } else {
        (1u64 << (max - k * 64 + 1)) - 1
    }
}

/// v |= v >> k (über die Wortgrenzen)
fn oder_runter(v: &mut [u64], k: usize) {
    let (q, r) = (k / 64, k % 64);
    for i in 0..v.len() {
        let lo = if i + q < v.len() { v[i + q] >> r } else { 0 };
        let hi = if r > 0 && i + q + 1 < v.len() { v[i + q + 1] << (64 - r) } else { 0 };
        v[i] |= lo | hi;
    }
}

struct Lauf {
    lagen: Vec<(usize, usize, usize, usize)>,
    rechts: usize,
}

/// Teile der Reihe nach legen; `winkel` = erlaubte Drehlagen (Index)
fn legen(leer: &Feld, formen: &[Vec<Form>], winkel: &[Vec<usize>], folge: &[usize], fuellen: bool, hoechstens: usize, ende: Instant) -> Lauf {
    // Beim Ausrichten sollen alle Teile auf die Platte: eine angefangene Lage auf langsamen Rechnern noch fertig machen
    let ende = if fuellen { ende } else { ende + Duration::from_secs(8) };
    let mut f = Feld { nx: leer.nx, ny: leer.ny, w: leer.w, b: leer.b.clone() };
    let mut tmp = [vec![0u64; f.w], vec![0u64; f.w]];
    // je Teil und Drehlage die zuletzt gefundene Stelle (weiter links wird nie mehr frei)
    let mut platz: Vec<Vec<Option<Option<(usize, usize)>>>> = formen.iter().map(|v| vec![None; v.len()]).collect();
    let mut lagen = Vec::new();
    let mut rechts = 0;
    let mut runde = 0;
    loop {
        let mut gelegt = false;
        for &t in folge {
            if Instant::now() > ende && !lagen.is_empty() {
                return Lauf { lagen, rechts };
            }
            let mut best: Option<((usize, usize), usize, usize, usize)> = None;
            // erst die bevorzugten Lagen (Paare), sonst die übrigen
            for &w in winkel.iter().enumerate().flat_map(|(g, v)| v.iter().map(move |w| (g, w))).filter_map({
                let mut ab: Option<usize> = None;
                let fest = winkel.iter().position(|v| v.iter().any(|&w| {
                    let Some(form) = formen[t].get(w) else { return false };
                    let p = match platz[t][w] {
                        Some(None) => None,
                        Some(Some((x, y))) if f.frei(form, x, y) => Some((x, y)),
                        Some(Some((x, _))) => f.suche(form, x, &mut tmp),
                        None => f.suche(form, 0, &mut tmp),
                    };
                    platz[t][w] = Some(p);
                    p.is_some()
                }));
                move |(g, w)| {
                    let z = *ab.get_or_insert(fest.unwrap_or(usize::MAX));
                    (g == z).then_some(w)
                }
            }).collect::<Vec<_>>() {
                let Some(form) = formen[t].get(w) else { continue };
                let ab = match platz[t][w] {
                    Some(None) => continue,
                    Some(Some((x, y))) if f.frei(form, x, y) => Some((x, y)),
                    Some(Some((x, _))) => f.suche(form, x, &mut tmp),
                    None => f.suche(form, 0, &mut tmp),
                };
                platz[t][w] = Some(ab);
                if let Some((x, y)) = ab {
                    let k = (x + form.spalten.len(), y + form.hoehe);
                    if best.map_or(true, |b| k < b.0) {
                        best = Some((k, w, x, y));
                    }
                }
            }
            if let Some((k, w, x, y)) = best {
                f.setzen(&formen[t][w], x, y);
                for s in &formen[t][w].stuecke {
                    lagen.push((t, s.0, x + s.1, y + s.2));
                }
                rechts = rechts.max(k.0);
                gelegt = true;
            }
        }
        runde += 1;
        if !fuellen || !gelegt || hoechstens > 0 && runde >= hoechstens {
            return Lauf { lagen, rechts };
        }
    }
}

/// Rasterweite der ersten Stufe gegenüber der letzten; erlaubte Verschlechterung am Anfang jeder Stufe (Anteil)
const GROB: f64 = 2.5;
const WARM: f64 = 0.06;
const WARM_FEIN: f64 = 0.01;

/// Ein Teil im Ablauf: Teil, Drehlage, am oberen statt am unteren Rand der Lücke
type Zug = (usize, usize, bool);

/// Was `verbessern` über die Teile wissen muss
struct Umfeld<'a> {
    leer: &'a Feld,
    teile: &'a [Vec<Vec<P>>],
    formen: &'a [Vec<std::sync::Arc<Form>>],
    winkel: &'a [Vec<f64>],
    /// Anteil an der Gesamtfläche
    gewicht: &'a [f64],
    /// Richtungen der langen Kanten je Teil in Grad (ungedreht)
    kanten: &'a [Vec<f64>],
    dreh: Dreh,
    /// halber Abstand, Rasterweite
    halb: f64,
    z: f64,
}

/// Ergebnis: Teil, Winkel, Ecke der Form in Rasterzellen, Ursprung der Form
struct Besser {
    lagen: Vec<(usize, f64, usize, usize, P)>,
    /// Reihenfolge, Winkel und Seite, mit denen es weitergehen kann
    folge: Vec<(usize, f64, bool)>,
    rechts: usize,
    kosten: f64,
}

/// Anordnung verbessern: Teile tauschen, umreihen, drehen und behalten, was enger wird (anfangs auch leicht Schlechteres).
/// Beim freien Drehen wird ein Teil auch so gedreht, dass eine lange Kante genau an die eines anderen passt.
fn verbessern(u: &Umfeld, start: &[(usize, f64, bool)], warm: f64, saat: u64, ende: Instant) -> Option<Besser> {
    let leer = u.leer;
    let feld = || Feld { nx: leer.nx, ny: leer.ny, w: leer.w, b: leer.b.clone() };
    let mut formen: Vec<Vec<std::sync::Arc<Form>>> = u.formen.to_vec();
    let mut winkel: Vec<Vec<f64>> = u.winkel.to_vec();
    let mut tmp = [vec![0u64; leer.w], vec![0u64; leer.w]];
    let anfang = Instant::now();
    let dauer = ende.saturating_duration_since(anfang).as_secs_f64().max(1e-3);
    let mut z = saat.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    let mut r = move |m: usize| {
        z ^= z << 13;
        z ^= z >> 7;
        z ^= z << 17;
        ((z >> 11) % m as u64) as usize
    };
    let mut folge: Vec<Zug> = Vec::new();
    for &(t, w, oben) in start {
        let nr = winkel[t].iter().position(|x| (x - w).abs() < 1e-9).unwrap_or_else(|| {
            let nr = winkel[t].len();
            winkel[t].push(w);
            formen[t].push(std::sync::Arc::new(rastern(&u.teile[t], u.halb, w, nr, u.z)));
            nr
        });
        folge.push((t, nr, oben));
    }
    let n = folge.len();
    // Feld nach jedem Teil: ein neuer Versuch rechnet erst ab der ersten Änderung
    let mut stand: Vec<Feld> = (0..=n).map(|_| feld()).collect();
    let mut probe: Vec<Feld> = (0..=n).map(|_| feld()).collect();
    let mut lagen: Vec<(usize, usize)> = vec![(0, 0); n];
    let mut plaetze = lagen.clone();
    let mut werte: Vec<(usize, f64)> = vec![(0, 0.0); n + 1];
    let mut neue_werte = werte.clone();
    let runden = if n <= 8 { 4.0 } else { 1.0 };
    let mindestens = (60000.0 / n as f64).max(1.0);
    let mut versuche = 0usize;
    let mut jetzt = f64::INFINITY;
    let mut best: Option<Besser> = None;
    let mut neu = folge.clone();
    loop {
        // auf langsamen oder ausgelasteten Rechnern wenigstens so viele Versuche, dafür bis zur vierfachen Zeit
        let zeit = anfang.elapsed().as_secs_f64() / dauer;
        let t = zeit.min(versuche as f64 / mindestens).max(zeit / 4.0);
        if t >= 1.0 && best.is_some() {
            return best;
        }
        // erlaubte Verschlechterung nimmt bis null ab
        let darf = match &best {
            None => f64::INFINITY,
            // bei wenigen Teilen mehrmals aufwärmen, das führt aus Sackgassen heraus
            Some(b) => jetzt + warm * b.kosten * (1.0 - (t * runden).fract()).powi(2) * (r(1000) as f64 / 1000.0).powi(2),
        };
        versuche += 1;
        let mut ab = 0;
        if best.is_some() {
            neu.clone_from(&folge);
            for _ in 0..1 + (r(4) == 0) as usize {
                let (i, j) = (r(n), r(n));
                match r(8) {
                    0 | 1 => neu.swap(i, j),
                    2 | 3 => {
                        let x = neu.remove(i);
                        neu.insert(j, x);
                    }
                    4 => neu[i].2 = !neu[i].2,
                    5 if u.dreh == Dreh::Frei && i != j && !u.kanten[neu[i].0].is_empty() && !u.kanten[neu[j].0].is_empty() => {
                        // Kante an Kante mit einem anderen Teil: Richtungen genau entgegengesetzt
                        let (a, b) = (neu[i].0, neu[j].0);
                        let (ka, kb) = (u.kanten[a][r(u.kanten[a].len())], u.kanten[b][r(u.kanten[b].len())]);
                        let w = (kb + winkel[b][neu[j].1] + 180.0 - ka).rem_euclid(360.0);
                        let da = winkel[a].iter().position(|x| { let d = (x - w).rem_euclid(360.0); d.min(360.0 - d) < 0.05 });
                        neu[i].1 = match da {
                            Some(k) => k,
                            None if winkel[a].len() < 160 => {
                                let nr = winkel[a].len();
                                winkel[a].push(w);
                                formen[a].push(std::sync::Arc::new(rastern(&u.teile[a], u.halb, w, nr, u.z)));
                                nr
                            }
                            None => r(winkel[a].len()),
                        };
                    }
                    _ => neu[i].1 = r(formen[neu[i].0].len()),
                }
            }
            match (0..n).find(|&i| neu[i] != folge[i]) {
                Some(i) => ab = i,
                None => continue,
            }
        }
        // legen
        let (mut rechts, mut mittel) = werte[ab];
        let mut geht = true;
        for i in ab..n {
            let (vor, rest) = probe.split_at_mut(i + 1);
            let ziel = &mut rest[0];
            ziel.b.copy_from_slice(&if i == ab { &stand[i] } else { &vor[i] }.b);
            let (t, w, oben) = neu[i];
            let form = &formen[t][w];
            let bis = if darf.is_finite() { darf as usize + 1 } else { leer.nx };
            let Some((x, y)) = ziel.suche_bis(form, 0, bis, oben, &mut tmp) else {
                geht = false;
                break;
            };
            ziel.setzen(form, x, y);
            plaetze[i] = (x, y);
            rechts = rechts.max(x + form.spalten.len());
            mittel += u.gewicht[t] * (x as f64 + form.spalten.len() as f64);
            neue_werte[i + 1] = (rechts, mittel);
            if rechts as f64 + 0.15 * mittel > darf {
                geht = false;
                break;
            }
        }
        if !geht {
            if best.is_none() {
                return None;
            }
            continue;
        }
        jetzt = rechts as f64 + 0.15 * mittel;
        for i in ab..n {
            std::mem::swap(&mut stand[i + 1], &mut probe[i + 1]);
            lagen[i] = plaetze[i];
            werte[i + 1] = neue_werte[i + 1];
        }
        folge.clone_from(&neu);
        if best.as_ref().map_or(true, |b| jetzt < b.kosten - 1e-9) {
            best = Some(Besser { folge: folge.iter().map(|f| (f.0, winkel[f.0][f.1], f.2)).collect(), lagen: folge.iter().zip(&lagen).map(|(f, l)| (f.0, winkel[f.0][f.1], l.0, l.1, formen[f.0][f.1].o)).collect(), rechts, kosten: jetzt });
        }
    }
}

/// Von links und von unten her belegen; es gewinnt, was mehr unterbringt bzw. das größere Reststück lässt
pub fn planen(a: &Auftrag) -> Plan {
    let feilen = a.teile.len() > 1 && !a.fuellen;
    // Ausrichten: beide Richtungen grob, die bessere danach fein
    let zeit = a.zeit * if feilen { if a.rohteil.rund { 0.6 } else { 0.3 } } else { 0.6 };
    let (mut eins, f1) = planen_x(&Auftrag { zeit, ..a.clone() }, &[]);
    let fein = |a: &Auftrag, grob: Plan, f: &[Folge], zeit: f64| {
        if f.is_empty() {
            return grob;
        }
        let neu = planen_x(&Auftrag { zeit, ..a.clone() }, f).0;
        if (neu.fehlt, neu.breite) <= (grob.fehlt, grob.breite) { neu } else { grob }
    };
    if a.rohteil.rund {
        return fein(a, eins, &f1, a.zeit * 0.6);
    }
    // alles um 90° gedreht rechnen und das Ergebnis zurückdrehen
    let hin = Abb::drehen(90.0, P::new(0.0, 0.0));
    let her = Abb::drehen(-90.0, P::new(0.0, 0.0));
    let dreh = |l: &Vec<P>| l.iter().map(|q| hin.p(*q)).collect::<Vec<P>>();
    let r = &a.rohteil;
    let b = Auftrag { rohteil: Rohteil { c: hin.p(r.c), w: r.h, h: r.w, ..r.clone() }, teile: a.teile.iter().map(|t| t.iter().map(dreh).collect()).collect(), fest: a.fest.iter().map(dreh).collect(), zeit, ..a.clone() };
    let (mut zwei, f2) = planen_x(&Auftrag { zeit, ..b.clone() }, &[]);
    if feilen {
        // geschätztes Reststück nach der groben Stufe
        let (g1, g2) = (eins.grob * r.h, zwei.grob * r.w);
        let (x, y) = match (f1.is_empty(), f2.is_empty()) {
            (false, false) if g1 < g2 * 0.93 => (1.0, 0.0),
            (false, false) if g2 < g1 * 0.93 => (0.0, 1.0),
            (false, false) => (0.5, 0.5),
            (e, z) => (!e as u8 as f64, !z as u8 as f64),
        };
        let zeit = a.zeit * 0.6;
        if x > 0.0 {
            eins = fein(a, eins, &f1, zeit * x);
        }
        if y > 0.0 {
            zwei = fein(&b, zwei, &f2, zeit * y);
        }
    }
    for l in &mut zwei.lagen {
        l.1 = hin.dann(&l.1).dann(&her);
    }
    zwei.quer = true;
    // Reststück: die ganze Platte ohne den belegten Streifen
    let rest = |p: &Plan| if p.quer { (r.h - p.breite) * r.w } else { (r.w - p.breite) * r.h };
    let besser = if a.fuellen { zwei.lagen.len() != eins.lagen.len() && zwei.lagen.len() > eins.lagen.len() || zwei.lagen.len() == eins.lagen.len() && rest(&zwei) > rest(&eins) + 1.0 } else { zwei.fehlt < eins.fehlt || zwei.fehlt == eins.fehlt && rest(&zwei) > rest(&eins) + 1.0 };
    if besser { zwei } else { eins }
}

/// Raster des freien Platzes: gesperrt sind bei runden Platten die Ecken und alles, was schon liegt
fn leeres_feld(a: &Auftrag, min: P, w: f64, h: f64, z: f64) -> Option<Feld> {
    let ab = a.abstand.max(0.0);
    let (nx, ny) = (((w / z) + 1e-6).floor() as usize, ((h / z) + 1e-6).floor() as usize);
    if nx == 0 || ny == 0 {
        return None;
    }
    let mut leer = Feld { nx, ny, w: ny.div_ceil(64), b: vec![0; nx * ny.div_ceil(64)] };
    if a.rohteil.rund {
        let r = a.rohteil.w / 2.0 - a.rand + ab / 2.0;
        for i in 0..nx {
            for j in 0..ny {
                // Zelle ganz im Kreis?
                let (x0, y0) = (min.x + i as f64 * z - a.rohteil.c.x, min.y + j as f64 * z - a.rohteil.c.y);
                let e = x0.abs().max((x0 + z).abs()).hypot(y0.abs().max((y0 + z).abs()));
                if e > r + 1e-6 {
                    leer.b[i * leer.w + j / 64] |= 1 << (j % 64);
                }
            }
        }
    }
    for l in &a.fest {
        let f = rastern(std::slice::from_ref(l), ab / 2.0, 0.0, 0, z);
        let (ox, oy) = ((f.o.x - min.x) / z, (f.o.y - min.y) / z);
        for (i, s) in f.spalten.iter().enumerate() {
            // liegt nicht auf dem Raster: beide berührten Spalten und Zeilen sperren
            for x in [(ox + i as f64 + 1e-6).floor(), (ox + i as f64 + 1.0 - 1e-6).floor()] {
                if x < 0.0 || x >= nx as f64 {
                    continue;
                }
                for &(p, q) in s {
                    let (j0, j1) = ((oy + p as f64 + 1e-6).floor().max(0.0), (oy + q as f64 - 1e-6).floor().min(ny as f64 - 1.0));
                    let mut j = j0;
                    while j <= j1 {
                        leer.b[x as usize * leer.w + j as usize / 64] |= 1 << (j as usize % 64);
                        j += 1.0;
                    }
                }
            }
        }
    }
    Some(leer)
}

/// Reihenfolge der Teile mit Winkel und Seite (siehe `Zug`)
type Folge = Vec<(usize, f64, bool)>;

/// Von links her belegen. Beim Ausrichten sucht der erste Durchgang (`weiter` leer) auf grobem Raster und liefert die Folgen,
/// mit denen ein zweiter fein weitermacht.
fn planen_x(a: &Auftrag, weiter: &[Folge]) -> (Plan, Vec<Folge>) {
    let bb = a.rohteil.bbox();
    let (bw, bh) = (bb.max.x - bb.min.x - 2.0 * a.rand, bb.max.y - bb.min.y - 2.0 * a.rand);
    let ab = a.abstand.max(0.0);
    if bw <= 0.0 || bh <= 0.0 || a.teile.is_empty() {
        return (Plan { fehlt: a.teile.len(), ..Default::default() }, Vec::new());
    }
    // Teile dürfen mit ihrem halben Abstand über den Rand stehen
    let (w, h) = (bw + ab, bh + ab);
    let min = P::new(bb.min.x + a.rand - ab / 2.0, bb.min.y + a.rand - ab / 2.0);
    let grob = w.max(h) / 1100.0;
    let z = [0.05, 0.1, 0.2, 0.25, 0.5, 1.0, 2.0, 5.0].into_iter().find(|z| *z >= grob).unwrap_or(grob);
    let Some(leer) = leeres_feld(a, min, w, h, z) else { return (Plan { fehlt: a.teile.len(), ..Default::default() }, Vec::new()) };
    // Drehlagen: 0/90/180/270 zuerst; frei dazu 15°-Schritte und jede längste Kante waagrecht und senkrecht
    let mut winkel: Vec<Vec<f64>> = Vec::new();
    for t in &a.teile {
        let mut v = vec![0.0];
        if a.dreh != Dreh::Nein {
            v.extend([90.0, 180.0, 270.0]);
        }
        if a.dreh == Dreh::Frei {
            v.extend((1..24).filter(|k| k % 6 != 0).map(|k| k as f64 * 15.0));
            let lang = t.iter().flat_map(|l| (0..l.len()).map(move |k| l[(k + 1) % l.len()].sub(l[k]))).max_by(|p, q| p.len().total_cmp(&q.len()));
            let schief = lang.map_or(0.0, |d| -d.angle().to_degrees().rem_euclid(90.0));
            let fremd = (schief / 15.0 - (schief / 15.0).round()).abs() > 0.01;
            v.extend((0..4).map(|k| if fremd { schief + 90.0 * k as f64 } else { 90.0 * k as f64 }));
        }
        winkel.push(v);
    }
    let mut formen: Vec<Vec<Form>> = a.teile.iter().zip(&winkel).map(|(t, w)| w.iter().enumerate().map(|(k, w)| rastern(t, ab / 2.0, *w, k, z)).collect()).collect();
    let nw0 = winkel[0].len();
    // beim Ausrichten außerdem jede andere lange Kante gerade stellen (nur fürs Verbessern)
    if a.teile.len() > 1 && !a.fuellen && a.dreh == Dreh::Frei {
        for (t, loops) in a.teile.iter().enumerate() {
            let mut k: Vec<P> = loops.iter().flat_map(|l| (0..l.len()).map(move |k| l[(k + 1) % l.len()].sub(l[k]))).collect();
            k.sort_by(|p, q| q.len().total_cmp(&p.len()));
            let lang = k.first().map_or(0.0, |d| d.len());
            for d in k.iter().take(8).filter(|d| d.len() > 0.25 * lang) {
                let schief = -d.angle().to_degrees().rem_euclid(90.0);
                for v in 0..4 {
                    let g = schief + 90.0 * v as f64;
                    if winkel[t].iter().all(|w| { let x = (w - g).rem_euclid(360.0); x.min(360.0 - x) > 0.2 }) {
                        let nr = winkel[t].len();
                        winkel[t].push(g);
                        formen[t].push(rastern(loops, ab / 2.0, g, nr, z));
                    }
                }
            }
        }
    }
    let flaeche: Vec<f64> = a.teile.iter().map(|t| t.iter().map(|l| area(l).abs()).sum()).collect();
    let nw = nw0;
    let n = a.teile.len();
    // welche Drehlagen gemeinsam probiert werden
    let mut saetze: Vec<Vec<usize>> = vec![(0..nw).collect()];
    let schluss = Instant::now() + Duration::from_secs_f64(a.zeit.max(0.2));
    // beim Ausrichten geht der größte Teil der Zeit ins Verbessern
    let feilen = n > 1 && !a.fuellen;
    let ende = if feilen && weiter.is_empty() { Instant::now() + Duration::from_secs_f64(a.zeit.max(0.2) * 0.2) } else { schluss };
    let mut np = 0;
    if a.fuellen && a.teile.len() == 1 && a.hoechstens == 0 {
        let p = paare(&formen[0], ende);
        np = p.len();
        formen[0].extend(p);
    }
    if nw >= 4 {
        saetze.push(vec![0, 1, 2, 3]);
        saetze.push(vec![0, 2]);
        saetze.push(vec![1, 3]);
    }
    if nw > 4 {
        // je Winkel mit seinem Gegenwinkel
        for k in 1..12 {
            let g = k as f64 * 15.0;
            if k != 6 {
                let s: Vec<usize> = (0..nw - 4).filter(|&i| (winkel[0][i] - g).abs() < 1e-6 || (winkel[0][i] - g - 180.0).abs() < 1e-6).collect();
                saetze.push(s);
            }
        }
        saetze.push((nw - 4..nw).collect());
        saetze.push(vec![nw - 4, nw - 2]);
        saetze.push(vec![nw - 3, nw - 1]);
    }
    if a.fuellen {
        saetze.extend((0..nw.min(2)).map(|k| vec![k]));
    }
    // Reihenfolgen: große zuerst, lange zuerst, danach zufällige Tausche
    let mass = |t: usize| (formen[t][0].spalten.len().max(formen[t][0].hoehe)) as f64;
    let mut gross: Vec<usize> = (0..n).collect();
    gross.sort_by(|p, q| flaeche[*q].total_cmp(&flaeche[*p]));
    let mut lang: Vec<usize> = (0..n).collect();
    lang.sort_by(|p, q| mass(*q).total_cmp(&mass(*p)));
    let besser = |l: &Lauf, b: &Option<Lauf>| b.as_ref().map_or(true, |b| if a.fuellen { (l.lagen.len(), b.rechts) > (b.lagen.len(), l.rechts) } else { (l.lagen.len(), std::cmp::Reverse(l.rechts)) > (b.lagen.len(), std::cmp::Reverse(b.rechts)) });
    let mut best: Option<Lauf> = None;
    let mut aufgaben: Vec<(Vec<Vec<usize>>, Vec<usize>)> = Vec::new();
    for k in 0..np {
        aufgaben.push((vec![vec![nw + k], (0..nw).collect()], gross.clone()));
    }
    if np > 1 {
        aufgaben.push((vec![(nw..nw + np).collect(), (0..nw).collect()], gross.clone()));
        for k in 1..np {
            aufgaben.push((vec![vec![nw, nw + k], (0..nw).collect()], gross.clone()));
        }
    }
    for s in &saetze {
        aufgaben.push((vec![s.clone()], gross.clone()));
        if n > 1 && lang != gross {
            aufgaben.push((vec![s.clone()], lang.clone()));
        }
    }
    let kerne = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 12);
    let naechste = std::sync::atomic::AtomicUsize::new(0);
    let erg = std::sync::Mutex::new(Vec::<(usize, Lauf)>::new());
    std::thread::scope(|sc| {
        for _ in 0..kerne {
            sc.spawn(|| loop {
                let k = naechste.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if k > 0 && (Instant::now() > ende || !weiter.is_empty()) {
                    break;
                }
                let (s, f) = match aufgaben.get(k) {
                    Some(x) => x.clone(),
                    None if n > 2 && !a.fuellen => {
                        // zufällige Tausche in der bisher üblichen Reihenfolge
                        let mut f = gross.clone();
                        let mut z = (k as u64).wrapping_mul(0x9E3779B97F4A7C15) | 1;
                        let mut r = |m: usize| {
                            z ^= z << 13;
                            z ^= z >> 7;
                            z ^= z << 17;
                            (z % m as u64) as usize
                        };
                        for _ in 0..1 + r(n) {
                            let (i, j) = (r(n), r(n));
                            f.swap(i, j);
                        }
                        (vec![saetze[r(saetze.len())].clone()], f)
                    }
                    None => break,
                };
                let l = legen(&leer, &formen, &s, &f, a.fuellen, a.hoechstens, ende);
                erg.lock().unwrap().push((k, l));
            });
        }
    });
    let mut alle = erg.into_inner().unwrap();
    alle.sort_by_key(|x| x.0);
    for (_, l) in alle {
        if besser(&l, &best) {
            best = Some(l);
        }
    }
    let formen: Vec<Vec<std::sync::Arc<Form>>> = formen.into_iter().map(|v| v.into_iter().map(std::sync::Arc::new).collect()).collect();
    let fertig = |rechts: usize, lagen: Vec<(usize, f64, usize, usize, P)>| -> Plan {
        let lagen: Vec<(usize, Abb)> = lagen
            .into_iter()
            .map(|(t, w, x, y, o)| {
                let mut m = Abb::drehen(w, P::new(0.0, 0.0));
                m.t = P::new(min.x + x as f64 * z - o.x, min.y + y as f64 * z - o.y);
                (t, m)
            })
            .collect();
        let gesamt = if a.rohteil.rund { std::f64::consts::PI * (a.rohteil.w / 2.0).powi(2) } else { a.rohteil.w * a.rohteil.h };
        Plan { quer: false, grob: 0.0, nutzung: 100.0 * lagen.iter().map(|l| flaeche[l.0]).sum::<f64>() / gesamt.max(1e-9), fehlt: if a.fuellen { 0 } else { n - lagen.len().min(n) }, breite: (rechts as f64 * z - ab).max(0.0), lagen }
    };
    if let Some(b) = best.as_ref().filter(|b| feilen && b.lagen.len() == n) {
        let summe: f64 = flaeche.iter().sum::<f64>().max(1e-9);
        let gewicht: Vec<f64> = flaeche.iter().map(|f| f / summe).collect();
        // lange Kanten, alle Umrisse gegen den Uhrzeigersinn
        let kanten: Vec<Vec<f64>> = a.teile.iter().map(|t| {
            let mut k: Vec<P> = t.iter().flat_map(|l| {
                let s = if area(l) < 0.0 { -1.0 } else { 1.0 };
                (0..l.len()).map(move |k| l[(k + 1) % l.len()].sub(l[k]).mul(s))
            }).collect();
            k.sort_by(|p, q| q.len().total_cmp(&p.len()));
            let lang = k.first().map_or(0.0, |d| d.len());
            k.iter().take(10).filter(|d| d.len() > 0.25 * lang).map(|d| d.angle().to_degrees()).collect()
        }).collect();
        let u = Umfeld { leer: &leer, teile: &a.teile, formen: &formen, winkel: &winkel, gewicht: &gewicht, kanten: &kanten, dreh: a.dreh, halb: ab / 2.0, z };
        let formen_o: Vec<Vec<P>> = formen.iter().map(|v| v.iter().map(|f| f.o).collect()).collect();
        // jeder Strang merkt sich das Feld nach jedem Teil: bei sehr vielen Teilen weniger Stränge, höchstens rund 400 MB
        let kerne = kerne.min(400_000_000 / (16 * leer.b.len() * (n + 1))).max(1);
        let start: Folge = b.lagen.iter().map(|l| (l.0, winkel[l.0][l.1], false)).collect();
        if !weiter.is_empty() {
            let neu: Vec<Option<Besser>> = std::thread::scope(|sc| {
                let h: Vec<_> = (0..kerne).map(|k| sc.spawn({
                    let (u, start) = (&u, &start);
                    move || verbessern(u, &weiter[k % weiter.len()], WARM_FEIN, k as u64 + 101, schluss).or_else(|| verbessern(u, start, WARM, k as u64 + 1, schluss))
                })).collect();
                h.into_iter().map(|h| h.join().ok().flatten()).collect()
            });
            if let Some(b) = neu.into_iter().flatten().min_by(|p, q| p.kosten.total_cmp(&q.kosten)) {
                return (fertig(b.rechts, b.lagen), vec![b.folge]);
            }
        } else if let Some(leer) = leeres_feld(a, min, w, h, z * GROB) {
            let z = z * GROB;
            let formen: Vec<Vec<_>> = a.teile.iter().zip(&winkel).map(|(t, w)| w.iter().enumerate().map(|(k, w)| std::sync::Arc::new(rastern(t, ab / 2.0, *w, k, z))).collect()).collect();
            let u = Umfeld { leer: &leer, formen: &formen, z, ..u };
            let mut neu: Vec<Besser> = std::thread::scope(|sc| {
                let h: Vec<_> = (0..kerne).map(|k| sc.spawn({
                    let (u, start) = (&u, &start);
                    move || verbessern(u, start, WARM, k as u64 + 1, schluss)
                })).collect();
                h.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
            });
            neu.sort_by(|p, q| p.kosten.total_cmp(&q.kosten));
            neu.truncate(4);
            if !neu.is_empty() {
                let alt = b.lagen.iter().map(|&(t, w, x, y)| (t, winkel[t][w], x, y, formen_o[t][w])).collect();
                let mut plan = fertig(b.rechts, alt);
                plan.grob = neu[0].kosten * z;
                return (plan, neu.into_iter().map(|b| b.folge).collect());
            }
        }
    }
    let Some(b) = best else { return (Plan { fehlt: n, ..Default::default() }, Vec::new()) };
    let lagen = b.lagen.iter().map(|&(t, w, x, y)| (t, winkel[t][w], x, y, formen[t][w].o)).collect();
    (fertig(b.rechts, lagen), Vec::new())
}
