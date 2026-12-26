//! Grundlegende 2D-Geometrie: Punkte, Polylinien, Offsets (Werkzeugradius-Korrektur).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct P {
    pub x: f64,
    pub y: f64,
}

impl P {
    pub const fn new(x: f64, y: f64) -> Self {
        P { x, y }
    }
    pub fn add(self, o: P) -> P {
        P::new(self.x + o.x, self.y + o.y)
    }
    pub fn sub(self, o: P) -> P {
        P::new(self.x - o.x, self.y - o.y)
    }
    pub fn mul(self, s: f64) -> P {
        P::new(self.x * s, self.y * s)
    }
    pub fn dot(self, o: P) -> f64 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: P) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: P) -> f64 {
        (self.x - o.x).hypot(self.y - o.y)
    }
    pub fn norm(self) -> P {
        let l = self.len();
        if l < 1e-15 {
            P::new(0.0, 0.0)
        } else {
            self.mul(1.0 / l)
        }
    }
    /// Linke Normale (90° gegen den Uhrzeigersinn gedreht)
    pub fn left(self) -> P {
        P::new(-self.y, self.x)
    }
    pub fn lerp(self, o: P, t: f64) -> P {
        P::new(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
    pub fn polar(c: P, r: f64, a: f64) -> P {
        P::new(c.x + r * a.cos(), c.y + r * a.sin())
    }
}

/// Bounding box
#[derive(Clone, Copy, Debug)]
pub struct BBox {
    pub min: P,
    pub max: P,
}

impl BBox {
    pub fn empty() -> Self {
        BBox { min: P::new(f64::INFINITY, f64::INFINITY), max: P::new(f64::NEG_INFINITY, f64::NEG_INFINITY) }
    }
    pub fn add(&mut self, p: P) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
    }
    pub fn is_valid(&self) -> bool {
        self.min.x <= self.max.x && self.min.y <= self.max.y
    }
    pub fn of(pts: &[P]) -> BBox {
        let mut b = BBox::empty();
        for p in pts {
            b.add(*p);
        }
        b
    }
    pub fn center(&self) -> P {
        self.min.lerp(self.max, 0.5)
    }
}

/// Signierte Fläche (positiv = gegen den Uhrzeigersinn)
pub fn area(pts: &[P]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut a = 0.0;
    for i in 0..n {
        let p = pts[i];
        let q = pts[(i + 1) % n];
        a += p.cross(q);
    }
    a * 0.5
}

pub fn perimeter(pts: &[P], closed: bool) -> f64 {
    let mut l = 0.0;
    for i in 1..pts.len() {
        l += pts[i - 1].dist(pts[i]);
    }
    if closed && pts.len() > 1 {
        l += pts[pts.len() - 1].dist(pts[0]);
    }
    l
}

/// Punkt-in-Polygon (gerade/ungerade Regel) für ein einzelnes Polygon
pub fn point_in_poly(p: P, poly: &[P]) -> bool {
    let n = poly.len();
    let mut inside = false;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let a = poly[i];
        let b = poly[j];
        if (a.y > p.y) != (b.y > p.y) {
            let x = (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x;
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

pub fn dist_point_seg(p: P, a: P, b: P) -> f64 {
    let ab = b.sub(a);
    let l2 = ab.dot(ab);
    if l2 < 1e-30 {
        return p.dist(a);
    }
    let t = (p.sub(a).dot(ab) / l2).clamp(0.0, 1.0);
    p.dist(a.add(ab.mul(t)))
}

/// Anzahl Segmente für einen Bogen mit Radius r und Öffnungswinkel sweep bei Sehnenfehler tol
pub fn arc_steps(r: f64, sweep: f64, tol: f64) -> usize {
    let r = r.abs().max(1e-9);
    let ratio = (1.0 - tol / r).clamp(-1.0, 1.0);
    let max_step = (2.0 * ratio.acos()).max(1e-3).min(PI / 8.0);
    ((sweep.abs() / max_step).ceil() as usize).max(1)
}

/// Bogenpunkte (inklusive Start und Ende). a0 -> a1, ccw bestimmt die Richtung.
pub fn arc_points(c: P, r: f64, a0: f64, a1: f64, ccw: bool, tol: f64) -> Vec<P> {
    let mut sweep = a1 - a0;
    if ccw {
        while sweep <= 0.0 {
            sweep += 2.0 * PI;
        }
    } else {
        while sweep >= 0.0 {
            sweep -= 2.0 * PI;
        }
    }
    let n = arc_steps(r, sweep, tol);
    (0..=n).map(|i| P::polar(c, r, a0 + sweep * i as f64 / n as f64)).collect()
}

pub fn circle_points(c: P, r: f64, tol: f64) -> Vec<P> {
    let n = arc_steps(r, 2.0 * PI, tol).max(16);
    (0..n).map(|i| P::polar(c, r, 2.0 * PI * i as f64 / n as f64)).collect()
}

/// Entfernt doppelte Punkte und (fast) kollineare Zwischenpunkte
pub fn simplify(pts: &[P], closed: bool, tol: f64) -> Vec<P> {
    let mut out: Vec<P> = Vec::with_capacity(pts.len());
    for &p in pts {
        if let Some(&l) = out.last() {
            if l.dist(p) < 1e-7 {
                continue;
            }
        }
        out.push(p);
    }
    if closed && out.len() > 1 && out[0].dist(*out.last().unwrap()) < 1e-7 {
        out.pop();
    }
    if out.len() < 3 {
        return out;
    }
    // kollineare Punkte entfernen (Abstand zur Verbindung < tol)
    let mut res: Vec<P> = Vec::with_capacity(out.len());
    let n = out.len();
    if closed {
        // Startpunkt behalten, damit das Ergebnis stabil bleibt
        res.push(out[0]);
        let mut anchor = out[0];
        for i in 1..n {
            let next = if i + 1 < n { out[i + 1] } else { out[0] };
            if dist_point_seg(out[i], anchor, next) > tol {
                res.push(out[i]);
                anchor = out[i];
            }
        }
    } else {
        res.push(out[0]);
        let mut anchor = out[0];
        for i in 1..n - 1 {
            if dist_point_seg(out[i], anchor, out[i + 1]) > tol {
                res.push(out[i]);
                anchor = out[i];
            }
        }
        res.push(out[n - 1]);
    }
    res
}

/// Kreis durch drei Punkte
pub fn circumcircle(a: P, b: P, c: P) -> Option<(P, f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < 1e-12 {
        return None;
    }
    let a2 = a.dot(a);
    let b2 = b.dot(b);
    let c2 = c.dot(c);
    let ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d;
    let uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
    let center = P::new(ux, uy);
    Some((center, center.dist(a)))
}

/// Prüft, ob ein geschlossener Polygonzug ein Kreis ist (für Bohren/Gewinde)
pub fn fit_circle(pts: &[P], tol: f64) -> Option<(P, f64)> {
    if pts.len() < 8 {
        return None;
    }
    let n = pts.len();
    let (c, r) = circumcircle(pts[0], pts[n / 3], pts[2 * n / 3])?;
    for p in pts {
        if (p.dist(c) - r).abs() > tol.max(r * 1e-3) {
            return None;
        }
    }
    Some((c, r))
}

// ---------------------------------------------------------------------------
// Kantenindex für schnelle Abstands- und Innen-Abfragen
// ---------------------------------------------------------------------------

pub struct EdgeIndex {
    edges: Vec<(P, P)>,
    cell: f64,
    origin: P,
    grid: HashMap<(i64, i64), Vec<u32>>,
    rows: HashMap<i64, Vec<u32>>,
    row_h: f64,
}

impl EdgeIndex {
    pub fn new(loops: &[Vec<P>], cell: f64) -> Self {
        let mut edges = Vec::new();
        let mut bb = BBox::empty();
        for l in loops {
            let n = l.len();
            for i in 0..n {
                let a = l[i];
                let b = l[(i + 1) % n];
                if a.dist(b) > 1e-12 {
                    edges.push((a, b));
                }
                bb.add(a);
            }
        }
        let origin = if bb.is_valid() { bb.min } else { P::new(0.0, 0.0) };
        // Zellgröße begrenzen, damit das Raster nicht explodiert
        let w = (bb.max.x - bb.min.x).max(bb.max.y - bb.min.y).max(1e-6);
        let cell = cell.max(w / 400.0).max(1e-3);
        let avg = if edges.is_empty() {
            1.0
        } else {
            edges.iter().map(|(a, b)| a.dist(*b)).sum::<f64>() / edges.len() as f64
        };
        let row_h = (w / 400.0).max(avg).max(1e-3);
        let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        let mut rows: HashMap<i64, Vec<u32>> = HashMap::new();
        for (i, (a, b)) in edges.iter().enumerate() {
            let x0 = ((a.x.min(b.x) - origin.x) / cell).floor() as i64;
            let x1 = ((a.x.max(b.x) - origin.x) / cell).floor() as i64;
            let y0 = ((a.y.min(b.y) - origin.y) / cell).floor() as i64;
            let y1 = ((a.y.max(b.y) - origin.y) / cell).floor() as i64;
            for gx in x0..=x1 {
                for gy in y0..=y1 {
                    grid.entry((gx, gy)).or_default().push(i as u32);
                }
            }
            let r0 = ((a.y.min(b.y) - origin.y) / row_h).floor() as i64;
            let r1 = ((a.y.max(b.y) - origin.y) / row_h).floor() as i64;
            for r in r0..=r1 {
                rows.entry(r).or_default().push(i as u32);
            }
        }
        EdgeIndex { edges, cell, origin, grid, rows, row_h }
    }

    /// true, wenn kein Rand näher als `d` ist
    pub fn clear_of(&self, p: P, d: f64) -> bool {
        let x0 = ((p.x - d - self.origin.x) / self.cell).floor() as i64;
        let x1 = ((p.x + d - self.origin.x) / self.cell).floor() as i64;
        let y0 = ((p.y - d - self.origin.y) / self.cell).floor() as i64;
        let y1 = ((p.y + d - self.origin.y) / self.cell).floor() as i64;
        if (x1 - x0 + 1) * (y1 - y0 + 1) > 40000 {
            // sehr großer Radius: alle Kanten prüfen
            return self.edges.iter().all(|(a, b)| dist_point_seg(p, *a, *b) >= d);
        }
        for gx in x0..=x1 {
            for gy in y0..=y1 {
                if let Some(v) = self.grid.get(&(gx, gy)) {
                    for &i in v {
                        let (a, b) = self.edges[i as usize];
                        if dist_point_seg(p, a, b) < d {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    #[allow(dead_code)]
    pub fn min_dist(&self, p: P) -> f64 {
        self.edges.iter().map(|(a, b)| dist_point_seg(p, *a, *b)).fold(f64::INFINITY, f64::min)
    }

    /// Wie `clear_of`, prüft aber zuerst die Kante, die beim letzten Punkt im Weg war –
    /// Nachbarpunkte scheitern fast immer an derselben Kante (viel schneller bei vielen Kanten).
    fn clear_hint(&self, p: P, d: f64, hint: &mut usize) -> bool {
        let hits = |i: usize| {
            let (a, b) = self.edges[i];
            let (ab, ap) = (b.sub(a), p.sub(a));
            let l2 = ab.dot(ab);
            let t = if l2 > 0.0 { (ap.dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let e = ap.sub(ab.mul(t));
            e.dot(e) < d * d
        };
        if self.edges.get(*hint).is_some() && hits(*hint) {
            return false;
        }
        let cell = |v: f64, o: f64| ((v - o) / self.cell).floor() as i64;
        let (x0, x1) = (cell(p.x - d, self.origin.x), cell(p.x + d, self.origin.x));
        let (y0, y1) = (cell(p.y - d, self.origin.y), cell(p.y + d, self.origin.y));
        if (x1 - x0 + 1) * (y1 - y0 + 1) > 40000 {
            return match (0..self.edges.len()).find(|&i| hits(i)) {
                Some(i) => {
                    *hint = i;
                    false
                }
                None => true,
            };
        }
        for gx in x0..=x1 {
            for gy in y0..=y1 {
                for &i in self.grid.get(&(gx, gy)).into_iter().flatten() {
                    if hits(i as usize) {
                        *hint = i as usize;
                        return false;
                    }
                }
            }
        }
        true
    }

    /// gerade/ungerade über alle Schleifen -> Punkt liegt im Bereich
    pub fn inside(&self, p: P) -> bool {
        let r = ((p.y - self.origin.y) / self.row_h).floor() as i64;
        let mut inside = false;
        if let Some(v) = self.rows.get(&r) {
            for &i in v {
                let (a, b) = self.edges[i as usize];
                if (a.y > p.y) != (b.y > p.y) {
                    let x = (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x;
                    if p.x < x {
                        inside = !inside;
                    }
                }
            }
        }
        inside
    }
}

// ---------------------------------------------------------------------------
// Offset von Bereichen
// ---------------------------------------------------------------------------

/// Richtet die Schleifen eines Bereichs so aus, dass das Innere links liegt
/// (Außenkonturen gegen den Uhrzeigersinn, Inseln im Uhrzeigersinn).
pub fn orient_region(loops: &[Vec<P>]) -> Vec<Vec<P>> {
    let mut out = Vec::new();
    for (i, l) in loops.iter().enumerate() {
        if l.len() < 3 {
            continue;
        }
        let probe = interior_probe(l);
        let mut depth = 0;
        for (j, o) in loops.iter().enumerate() {
            if i != j && o.len() >= 3 && point_in_poly(probe, o) {
                depth += 1;
            }
        }
        let want_ccw = depth % 2 == 0;
        let a = area(l);
        let mut v = l.clone();
        if (a > 0.0) != want_ccw {
            v.reverse();
        }
        out.push(v);
    }
    out
}

/// Ein Punkt, der sicher auf der Kontur liegt (für Verschachtelungstests)
fn interior_probe(l: &[P]) -> P {
    // Mitte der ersten Kante: liegt auf der Kontur, nicht auf einer Ecke
    if l.len() >= 2 {
        l[0].lerp(l[1], 0.5)
    } else {
        l[0]
    }
}

#[derive(Clone, Copy)]
struct RawSeg {
    a: P,
    b: P,
    /// Mittelpunkt, falls das Segment eine Sehne eines Eckbogens ist
    arc_c: Option<P>,
}

fn seg_intersect(p: P, p2: P, q: P, q2: P) -> Option<(f64, f64)> {
    let r = p2.sub(p);
    let s = q2.sub(q);
    let den = r.cross(s);
    if den.abs() < 1e-14 {
        return None;
    }
    let qp = q.sub(p);
    let t = qp.cross(s) / den;
    let u = qp.cross(r) / den;
    let e = 1e-10;
    if t < -e || t > 1.0 + e || u < -e || u > 1.0 + e {
        return None;
    }
    Some((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
}

/// Offset eines Bereichs (Schleifen mit gerade/ungerade-Regel).
/// d > 0: Bereich schrumpft (Werkzeug innen), d < 0: Bereich wächst (Werkzeug außen).
/// Ergebnis: Schleifen, Inneres des neuen Bereichs links.
pub fn offset_region(loops: &[Vec<P>], d: f64, tol: f64) -> Vec<Vec<P>> {
    let (mut best, mut lost) = offset_try(loops, d, tol);
    // Sonderfälle (Wände genau 2·d auseinander, Berührungen): mit winzig anderem Abstand noch einmal.
    // Der Unterschied liegt unter der Bahntoleranz.
    let limit = (20.0 * tol).max(0.05);
    for k in [0.05, -0.05, 0.3, -0.3] {
        if lost <= limit {
            break;
        }
        let (l, v) = offset_try(loops, d + k * tol, tol);
        if v < lost - 1e-9 {
            best = l;
            lost = v;
        }
    }
    if d.abs() < 1e-9 || versatz_stimmt(loops, &best, d, tol) {
        return best;
    }
    // Umrisse aus 3D-Netzen haben winzige Zacken, daran kann der schnelle Weg scheitern: mit geglätteter Kante, …
    for k in [0.1, 0.5] {
        let glatt: Vec<Vec<P>> = loops.iter().map(|l| simplify(l, true, k * tol)).filter(|l| l.len() > 2).collect();
        let l = offset_try(&glatt, d, tol).0;
        if versatz_stimmt(loops, &l, d, tol) {
            return l;
        }
    }
    // … sonst langsam und sicher: Streifen um alle Kanten dazu bzw. weg
    offset_sicher(loops, d, tol)
}

/// Grobe Probe: Beim Schrumpfen darf kein Punkt des alten Randes mehr im neuen Bereich liegen, beim Wachsen müssen es alle.
/// Fehlt im Ergebnis eine Wand oder eine Insel, fällt das hier auf.
fn versatz_stimmt(alt: &[Vec<P>], neu: &[Vec<P>], d: f64, tol: f64) -> bool {
    let bb: Vec<BBox> = neu.iter().map(|l| BBox::of(l)).collect();
    let drin = |q: P| neu.iter().zip(&bb).filter(|(l, b)| q.x >= b.min.x && q.x <= b.max.x && q.y >= b.min.y && q.y <= b.max.y && point_in_poly(q, l)).count() % 2 == 1;
    let rand = alt.iter().filter(|l| l.len() > 2).all(|l| {
        let st = (l.len() / 24).max(1);
        l.iter().step_by(st).all(|q| drin(*q) == (d < 0.0))
    });
    if !rand || d < 0.0 {
        return rand;
    }
    // Umgekehrt darf beim Schrumpfen kein Stück fehlen: Wo knapp hinter dem Abstand zu allen Wänden Platz ist, muss der
    // neue Bereich sein. Fehlte hier etwas, bliebe beim Räumen Material stehen und die nächste Ebene ginge zu tief hinein.
    let alt = orient_region(alt);
    let idx = EdgeIndex::new(&alt, d.max(1.0));
    let ges: f64 = alt.iter().map(|l| perimeter(l, true)).sum();
    let schritt = (ges / 600.0).max(d * 0.3).max(0.05);
    let luft = (3.0 * tol).max(0.01);
    alt.iter().all(|l| {
        let mut bis = 0.0;
        let mut weg = 0.0;
        (0..l.len()).all(|i| {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            let len = a.dist(b);
            let n = b.sub(a).norm().left();
            let mut gut = true;
            while gut && len > 1e-9 && bis < weg + len {
                let q = a.lerp(b, (bis - weg) / len).add(n.mul(d + luft));
                if idx.clear_of(q, d + luft * 0.7) && idx.inside(q) {
                    gut = drin(q);
                }
                bis += schritt;
            }
            weg += len;
            gut
        })
    })
}

pub(super) fn offset_sicher(loops: &[Vec<P>], d: f64, tol: f64) -> Vec<Vec<P>> {
    use i_overlay::core::{fill_rule::FillRule, overlay_rule::OverlayRule};
    use i_overlay::float::single::SingleFloatOverlay;
    let r = d.abs();
    let n = ((std::f64::consts::PI / (1.0 - (tol / r).min(0.5)).acos()).ceil() as usize).clamp(12, 96);
    // außen am Kreis, damit nirgends zu wenig Abstand bleibt
    let ra = r / (std::f64::consts::PI / n as f64).cos();
    let region: Vec<Vec<[f64; 2]>> = orient_region(loops).iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect()).collect();
    let mut streifen: Vec<Vec<[f64; 2]>> = Vec::new();
    for l in loops {
        let l = simplify(l, true, 0.1 * tol);
        for k in 0..l.len() {
            let (a, b) = (l[k], l[(k + 1) % l.len()]);
            streifen.push((0..n).map(|i| P::polar(a, ra, std::f64::consts::TAU * i as f64 / n as f64)).map(|p| [p.x, p.y]).collect());
            if a.dist(b) > 1e-6 {
                let v = b.sub(a).norm().left().mul(r);
                streifen.push([a.sub(v), b.sub(v), b.add(v), a.add(v)].map(|p| [p.x, p.y]).to_vec());
            }
        }
    }
    let leer: Vec<Vec<[f64; 2]>> = Vec::new();
    let rand = streifen.overlay(&leer, OverlayRule::Subject, FillRule::NonZero);
    let region = region.overlay(&leer, OverlayRule::Subject, FillRule::EvenOdd);
    let f = region.overlay(&rand, if d > 0.0 { OverlayRule::Difference } else { OverlayRule::Union }, FillRule::NonZero);
    let l: Vec<Vec<P>> = f.into_iter().flatten().map(|l| simplify(&l.iter().map(|p| P::new(p[0], p[1])).collect::<Vec<_>>(), true, 0.2 * tol)).filter(|l| l.len() > 2 && area(l).abs() > tol * tol).collect();
    orient_region(&l)
}

/// Ein Versuch; dazu die Länge der Bahnstücke, die keine Schleife ergeben haben
fn offset_try(loops: &[Vec<P>], d: f64, tol: f64) -> (Vec<Vec<P>>, f64) {
    let loops: Vec<Vec<P>> = loops.iter().map(|l| simplify(l, true, 1e-6)).filter(|l| l.len() >= 3).collect();
    let loops = orient_region(&loops);
    if loops.is_empty() || d.abs() < 1e-9 {
        return (loops, 0.0);
    }
    let ad = d.abs();
    let sgn = d.signum();

    // 1) Rohe Offsetkurven
    let mut raw: Vec<RawSeg> = Vec::new();
    for l in &loops {
        let n = l.len();
        // Punkte mit Info, ob das folgende Segment eine Bogensehne ist
        let mut pts: Vec<(P, Option<P>)> = Vec::new();
        for i in 0..n {
            let prev = l[(i + n - 1) % n];
            let cur = l[i];
            let next = l[(i + 1) % n];
            let e0 = cur.sub(prev);
            let e1 = next.sub(cur);
            let d0 = e0.norm();
            let d1 = e1.norm();
            let n0 = d0.left().mul(d);
            let n1 = d1.left().mul(d);
            let turn = d0.cross(d1); // >0 Linksknick
            let dotv = d0.dot(d1).clamp(-1.0, 1.0);
            let gap = (turn * sgn) < 0.0 || (turn.abs() < 1e-12 && dotv < 0.0);
            if gap {
                // Bogen um die Ecke
                let a0 = n0.angle();
                let a1 = n1.angle();
                let ccw = d < 0.0; // Offset nach rechts -> Bogen gegen Uhrzeigersinn
                let mut arc = arc_points(cur, ad, a0, a1, ccw, tol);
                let m = arc.len();
                // Zwischenpunkte leicht nach außen, damit die Sehnen den Bogen nicht anschneiden
                if m > 2 {
                    let step = arc[0].sub(cur).angle() - arc[1].sub(cur).angle();
                    let step = (step + PI).rem_euclid(2.0 * PI) - PI;
                    let k = 1.0 / (step.abs() / 2.0).cos();
                    for q in arc[1..m - 1].iter_mut() {
                        *q = cur.add(q.sub(cur).mul(k));
                    }
                }
                for (k, q) in arc.into_iter().enumerate() {
                    pts.push((q, if k + 1 < m { Some(cur) } else { None }));
                }
            } else if turn.abs() < 1e-12 {
                pts.push((cur.add(n1), None));
            } else {
                // Gehrung, wenn sich die Offsetgeraden innerhalb beider Segmente schneiden
                let half = dotv.acos() / 2.0;
                let t = ad * half.tan();
                if t < e0.len() * 0.49 && t < e1.len() * 0.49 {
                    pts.push((cur.add(n0).sub(d0.mul(t)), None));
                } else {
                    pts.push((cur.add(n0), None));
                    pts.push((cur, None));
                    pts.push((cur.add(n1), None));
                }
            }
        }
        let m = pts.len();
        for i in 0..m {
            let (a, ac) = pts[i];
            let b = pts[(i + 1) % m].0;
            if a.dist(b) > 1e-9 {
                raw.push(RawSeg { a, b, arc_c: ac });
            }
        }
    }

    // 2) Alle Schnittpunkte bestimmen (Sweep über x)
    let nraw = raw.len();
    let mut order: Vec<usize> = (0..nraw).collect();
    let xmin = |s: &RawSeg| s.a.x.min(s.b.x);
    let xmax = |s: &RawSeg| s.a.x.max(s.b.x);
    order.sort_by(|&i, &j| xmin(&raw[i]).partial_cmp(&xmin(&raw[j])).unwrap());
    let mut splits: Vec<Vec<f64>> = vec![Vec::new(); nraw];
    for oi in 0..nraw {
        let i = order[oi];
        let si = raw[i];
        let ximax = xmax(&si);
        let (yimin, yimax) = (si.a.y.min(si.b.y), si.a.y.max(si.b.y));
        for &j in &order[oi + 1..] {
            let sj = raw[j];
            if xmin(&sj) > ximax + 1e-9 {
                break;
            }
            if sj.a.y.max(sj.b.y) < yimin - 1e-9 || sj.a.y.min(sj.b.y) > yimax + 1e-9 {
                continue;
            }
            // benachbarte Segmente (gemeinsamer Endpunkt) überspringen
            let share = si.b.dist(sj.a) < 1e-9 || si.a.dist(sj.b) < 1e-9;
            if let Some((t, u)) = seg_intersect(si.a, si.b, sj.a, sj.b) {
                if share && ((t > 1.0 - 1e-7 && u < 1e-7) || (t < 1e-7 && u > 1.0 - 1e-7)) {
                    continue;
                }
                splits[i].push(t);
                splits[j].push(u);
            }
        }
    }

    // 3) Teilstücke bilden und prüfen
    let index = EdgeIndex::new(&loops, ad.max(0.5));
    let eps = 1e-7 * ad.max(1.0);
    let mut kept: Vec<(P, P)> = Vec::new();
    let mut hint = usize::MAX;
    for i in 0..nraw {
        let s = raw[i];
        let mut ts = splits[i].clone();
        ts.push(0.0);
        ts.push(1.0);
        ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
        ts.dedup_by(|a, b| (*a - *b).abs() < 1e-10);
        for k in 1..ts.len() {
            let pa = s.a.lerp(s.b, ts[k - 1]);
            let pb = s.a.lerp(s.b, ts[k]);
            if pa.dist(pb) < 1e-9 {
                continue;
            }
            let mut m = pa.lerp(pb, 0.5);
            if let Some(c) = s.arc_c {
                // auf den echten Bogen projizieren
                m = c.add(m.sub(c).norm().mul(ad));
            }
            if !index.clear_hint(m, ad - eps, &mut hint) {
                continue;
            }
            let ins = index.inside(m);
            if ins != (d > 0.0) {
                continue;
            }
            kept.push((pa, pb));
        }
    }

    // 4) Zu Schleifen verketten
    let ok = |a: P, b: P| {
        let n = (a.dist(b) / tol.max(0.001)).ceil().clamp(1.0, 40.0) as usize;
        (0..=n).all(|i| {
            let m = a.lerp(b, i as f64 / n as f64);
            index.clear_of(m, ad - 2.0 * tol) && index.inside(m) == (d > 0.0)
        })
    };
    let (loops, lost) = chain_segments(&kept, tol, &ok);
    let loops = loops
        .into_iter()
        .map(|l| simplify(&l, true, tol * 0.2))
        .filter(|l| l.len() >= 3 && area(l).abs() > tol * tol)
        .collect();
    (loops, lost)
}

/// Verkettet gerichtete Segmente zu geschlossenen Schleifen.
/// Fehlt durch Rundung ein winziges Stück (Bogensehne trifft fast tangential), bleibt ein Ende ohne
/// Anfang übrig. Solche Paare werden überbrückt, wenn `ok` die Verbindung erlaubt – sonst ginge die
/// ganze Bahn verloren.
fn chain_segments(segs: &[(P, P)], tol: f64, ok: &dyn Fn(P, P) -> bool) -> (Vec<Vec<P>>, f64) {
    let q = (tol * 0.05).max(1e-6);
    let bridge = (tol * 200.0).clamp(0.1, 1.0);
    let key = |p: P| ((p.x / q).round() as i64, (p.y / q).round() as i64);
    type Map = HashMap<(i64, i64), Vec<usize>>;
    let near = |p: P, map: &Map, at: &dyn Fn(usize) -> Option<P>| -> Option<usize> {
        let (kx, ky) = key(p);
        let mut best: Option<(usize, f64)> = None;
        for dx in -2..=2 {
            for dy in -2..=2 {
                for &j in map.get(&(kx + dx, ky + dy)).into_iter().flatten() {
                    let Some(o) = at(j) else { continue };
                    let dd = o.dist(p);
                    if dd < q * 2.0 && best.map_or(true, |b| dd < b.1) {
                        best = Some((j, dd));
                    }
                }
            }
        }
        best.map(|b| b.0)
    };
    let mut segs: Vec<(P, P)> = segs.to_vec();
    let mut starts: Map = HashMap::new();
    let mut ends: Map = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        starts.entry(key(s.0)).or_default().push(i);
        ends.entry(key(s.1)).or_default().push(i);
    }
    // lose Enden und Anfänge paaren, kürzeste Lücke zuerst
    let loose_e: Vec<P> = segs.iter().map(|s| s.1).filter(|p| near(*p, &starts, &|j| Some(segs[j].0)).is_none()).collect();
    let mut loose_s: Vec<P> = segs.iter().map(|s| s.0).filter(|p| near(*p, &ends, &|j| Some(segs[j].1)).is_none()).collect();
    loose_s.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, e) in loose_e.iter().enumerate() {
        let from = loose_s.partition_point(|s| s.x < e.x - bridge);
        for (j, s) in loose_s.iter().enumerate().skip(from).take_while(|(_, s)| s.x <= e.x + bridge) {
            let dd = s.dist(*e);
            if dd < bridge {
                pairs.push((dd, i, j));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut ue, mut us) = (vec![false; loose_e.len()], vec![false; loose_s.len()]);
    for (_, i, j) in pairs {
        if !ue[i] && !us[j] && ok(loose_e[i], loose_s[j]) {
            ue[i] = true;
            us[j] = true;
            starts.entry(key(loose_e[i])).or_default().push(segs.len());
            segs.push((loose_e[i], loose_s[j]));
        }
    }
    let mut used = vec![false; segs.len()];
    let mut loops = Vec::new();
    for i in 0..segs.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut pts = vec![segs[i].0];
        // Punkte des laufenden Zugs, um auch mitten im Zug zu schließen (Anfang war nur ein Stummel)
        let mut seen: Map = HashMap::new();
        seen.entry(key(pts[0])).or_default().push(0);
        let mut cur = segs[i].1;
        loop {
            if let Some(k) = near(cur, &seen, &|j| pts.get(j).copied()) {
                let l = pts.split_off(k);
                cur = l[0];
                for p in &l {
                    if let Some(v) = seen.get_mut(&key(*p)) {
                        v.retain(|&j| j < k);
                    }
                }
                if l.len() >= 3 {
                    loops.push(l);
                }
                if k == 0 {
                    break;
                }
            }
            let free = |p: P| near(p, &starts, &|j| (!used[j]).then(|| segs[j].0));
            let mut next = free(cur);
            // Sackgasse (überstehendes Stückchen): zurück bis zur letzten Abzweigung
            while next.is_none() {
                let Some(p) = pts.pop() else { break };
                if let Some(v) = seen.get_mut(&key(p)) {
                    v.retain(|&j| j < pts.len());
                }
                next = free(p);
            }
            let Some(j) = next else { break };
            used[j] = true;
            seen.entry(key(segs[j].0)).or_default().push(pts.len());
            pts.push(segs[j].0);
            cur = segs[j].1;
        }
    }
    // was in keiner Schleife gelandet ist
    let len = |l: &Vec<P>| (0..l.len()).map(|k| l[k].dist(l[(k + 1) % l.len()])).sum::<f64>();
    let lost = segs.iter().map(|s| s.0.dist(s.1)).sum::<f64>() - loops.iter().map(len).sum::<f64>();
    (loops, lost)
}

/// Dreht eine geschlossene Schleife so, dass sie beim Punkt startet, der `p` am nächsten liegt
pub fn rotate_to_nearest(l: &[P], p: P) -> Vec<P> {
    if l.is_empty() {
        return Vec::new();
    }
    let mut best = 0;
    let mut bd = f64::INFINITY;
    for (i, q) in l.iter().enumerate() {
        let d = q.dist(p);
        if d < bd {
            bd = d;
            best = i;
        }
    }
    let mut v = l[best..].to_vec();
    v.extend_from_slice(&l[..best]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64) -> Vec<P> {
        vec![P::new(0.0, 0.0), P::new(s, 0.0), P::new(s, s), P::new(0.0, s)]
    }

    #[test]
    fn offset_square_inside() {
        let r = offset_region(&[square(10.0)], 1.0, 0.01);
        assert_eq!(r.len(), 1);
        assert!((area(&r[0]) - 64.0).abs() < 0.01, "area {}", area(&r[0]));
    }

    #[test]
    fn offset_square_outside() {
        let r = offset_region(&[square(10.0)], -1.0, 0.001);
        assert_eq!(r.len(), 1);
        let expect = 100.0 + 4.0 * 10.0 + PI;
        assert!((area(&r[0]) - expect).abs() < 0.05, "area {} vs {}", area(&r[0]), expect);
    }

    #[test]
    fn offset_vanishes() {
        let r = offset_region(&[square(10.0)], 5.1, 0.01);
        assert!(r.is_empty());
    }

    #[test]
    fn offset_with_island() {
        let outer = square(30.0);
        let island: Vec<P> = square(10.0).iter().map(|p| p.add(P::new(10.0, 10.0))).collect();
        let r = offset_region(&[outer, island], 2.0, 0.01);
        assert_eq!(r.len(), 2, "loops: {}", r.len());
        let tot: f64 = r.iter().map(|l| area(l)).sum();
        // außen 26x26=676, Insel wächst auf 14x14 minus Ecken
        let island_area = 100.0 + 4.0 * 20.0 + PI * 4.0;
        assert!((tot - (676.0 - island_area)).abs() < 0.2, "tot {}", tot);
    }

    #[test]
    fn offset_concave_l_shape() {
        let l = vec![
            P::new(0.0, 0.0),
            P::new(20.0, 0.0),
            P::new(20.0, 5.0),
            P::new(5.0, 5.0),
            P::new(5.0, 20.0),
            P::new(0.0, 20.0),
        ];
        // 2.6 > halbe Breite 2.5 -> nichts übrig
        assert!(offset_region(&[l.clone()], 3.0, 0.01).is_empty());
        assert_eq!(offset_region(&[l.clone()], 2.6, 0.01).len(), 1);
        let r = offset_region(&[l], 1.0, 0.01);
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn offset_dumbbell_splits() {
        // zwei Quadrate verbunden durch schmalen Steg -> zwei Schleifen
        let l = vec![
            P::new(0.0, 0.0),
            P::new(10.0, 0.0),
            P::new(10.0, 4.0),
            P::new(20.0, 4.0),
            P::new(20.0, 0.0),
            P::new(30.0, 0.0),
            P::new(30.0, 10.0),
            P::new(20.0, 10.0),
            P::new(20.0, 6.0),
            P::new(10.0, 6.0),
            P::new(10.0, 10.0),
            P::new(0.0, 10.0),
        ];
        let r = offset_region(&[l], 1.5, 0.01);
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn offset_circle() {
        let c = circle_points(P::new(5.0, 5.0), 10.0, 0.001);
        let r = offset_region(&[c], 3.0, 0.001);
        assert_eq!(r.len(), 1);
        for p in &r[0] {
            assert!((p.dist(P::new(5.0, 5.0)) - 7.0).abs() < 0.01);
        }
        let r = offset_region(&[circle_points(P::new(0.0, 0.0), 10.0, 0.001)], -3.0, 0.001);
        assert_eq!(r.len(), 1);
        for p in &r[0] {
            assert!((p.len() - 13.0).abs() < 0.01, "{}", p.len());
        }
    }
}
