//! G-Code automatisch (Fräsen): aus einem 3D-Teil und dem Rohteil entstehen Konturen und Bearbeitungen.
//!
//! Das Teil wird Ebene für Ebene von oben betrachtet: Auf jeder waagrechten Fläche darf alles weg, worüber kein
//! Material mehr liegt. Daraus werden Taschen und Absätze, dazu Löcher, Durchbrüche, Fasen und die Außenkontur.
//! Zum Schluss wird das fertige Programm simuliert und mit dem 3D-Teil verglichen – was nicht stimmt, wird gemeldet.

use crate::fraes::cam::{self, P3};
use crate::fraes::geom::*;
use crate::fraes::laufweg;
use crate::fraes::model::*;
use crate::fraes::thread;
use crate::step::koerper::{Ablage, Hoehen, Koerper, Liegend};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;

type Formen = Vec<Vec<Vec<[f64; 2]>>>;

#[derive(Clone, Debug)]
pub struct Wunsch {
    pub rohteil: Rohteil,
    /// so viel tiefer als die Unterkante bei Durchbrüchen und Außenkontur
    pub durch: f64,
    /// Rohteil dicker als das Teil: oben planen (sonst bleibt unten etwas stehen)
    pub planen: bool,
    pub stege: bool,
    pub fasen: bool,
    /// Durchmesser der Löcher, die ein Gewinde bekommen
    pub gewinde: Vec<f64>,
    /// Zeichnung: Teile bleiben liegen, wo sie sind
    pub lage_fest: bool,
    /// nur Löcher und Taschen in der Platte, kein Umriss
    pub ohne_aussen: bool,
    /// schräge und gewölbte Flächen mit 3D-Bahnen fräsen
    pub flaechen: bool,
}

/// Was mit der Fläche innerhalb einer Kontur geschieht (Automatik aus einer Zeichnung)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Boden {
    /// ausgeschnitten
    Durch,
    /// Tiefe ab Oberkante
    Tief(f64),
    /// bleibt stehen (Teil oder Insel)
    Steht,
    /// Kontur nicht beachten
    Egal,
}

/// Aus einer flachen Zeichnung mit Tiefen einen Körper machen, wie ihn `planen_liegend` braucht.
/// `platte`: Umriss, wenn die Zeichnung selbst keinen hat. Zweiter Wert: Konturen ohne Umriss, die wegfallen.
pub fn aus_zeichnung(cs: &[Contour], boden: &[Boden], dicke: f64, platte: Option<Vec<P>>) -> (Liegend, usize) {
    let mut k: Vec<(Vec<P>, Boden)> = cs.iter().zip(boden).filter(|(c, b)| c.closed && c.pts.len() > 2 && **b != Boden::Egal).map(|(c, b)| (match c.circle {
        Some((m, r)) => circle_points(m, r, 0.002),
        None => c.pts.clone(),
    }, *b)).collect();
    if let Some(p) = platte {
        k.push((p, Boden::Steht));
    }
    let fl: Vec<f64> = k.iter().map(|c| area(&c.0).abs()).collect();
    let bb: Vec<BBox> = k.iter().map(|c| BBox::of(&c.0)).collect();
    // kleinste Kontur, die diese umschließt
    let eltern: Vec<Option<usize>> = (0..k.len()).map(|i| {
        let p = k[i].0[0];
        (0..k.len()).filter(|&j| j != i && fl[j] > fl[i] && bb[j].min.x <= p.x && p.x <= bb[j].max.x && bb[j].min.y <= p.y && p.y <= bb[j].max.y && point_in_poly(p, &k[j].0)).min_by(|&a, &b| fl[a].total_cmp(&fl[b]))
    }).collect();
    let mut kinder: Vec<Vec<usize>> = vec![Vec::new(); k.len()];
    for (i, e) in eltern.iter().enumerate() {
        if let Some(e) = e {
            kinder[*e].push(i);
        }
    }
    let mut l = Liegend { dicke, ..Default::default() };
    let mut lose = 0;
    // was in einer losen Kontur steckt, fällt mit weg
    let wurzel = |mut i: usize| {
        while let Some(e) = eltern[i] {
            i = e;
        }
        i
    };
    for i in 0..k.len() {
        if k[wurzel(i)].1 != Boden::Steht {
            lose += 1;
            continue;
        }
        let z = match k[i].1 {
            Boden::Steht => 0.0,
            Boden::Tief(t) if t < dicke - 1e-6 => -t.max(0.0),
            _ => continue,
        };
        let loops: Vec<Vec<P>> = std::iter::once(i).chain(kinder[i].iter().copied()).map(|j| k[j].0.clone()).collect();
        let Some(tris) = netz(&loops) else { continue };
        let gross = tris.iter().max_by(|p, q| area(&p[..]).abs().total_cmp(&area(&q[..]).abs()));
        let Some(innen) = gross.map(|t| P::new((t[0].x + t[1].x + t[2].x) / 3.0, (t[0].y + t[1].y + t[2].y) / 3.0)) else { continue };
        l.tris.extend(tris.iter().map(|t| t.map(|p| [p.x, p.y, z])));
        l.eben.push(crate::step::koerper::EbeneFlaeche { z, oben: true, loops: loops.clone(), innen });
        l.eben.push(crate::step::koerper::EbeneFlaeche { z: -dicke, oben: false, loops, innen });
    }
    (l, lose)
}

/// Fläche mit Löchern in Dreiecke (gegen den Uhrzeigersinn)
fn netz(loops: &[Vec<P>]) -> Option<Vec<[P; 3]>> {
    use lyon_tessellation::{geometry_builder::BuffersBuilder, math::point, path::Path, FillOptions, FillTessellator, FillVertex, VertexBuffers};
    let mut b = Path::builder();
    // nahe am Ursprung rechnen: f32 bleibt genau
    let o = loops[0][0];
    for r in loops {
        for (i, p) in r.iter().enumerate() {
            let q = point((p.x - o.x) as f32, (p.y - o.y) as f32);
            if i == 0 {
                b.begin(q);
            } else {
                b.line_to(q);
            }
        }
        b.end(true);
    }
    let mut buf: VertexBuffers<lyon_tessellation::math::Point, u32> = VertexBuffers::new();
    FillTessellator::new().tessellate_path(&b.build(), &FillOptions::even_odd().with_tolerance(0.001), &mut BuffersBuilder::new(&mut buf, |v: FillVertex| v.position())).ok()?;
    Some(buf.indices.chunks_exact(3).map(|t| {
        let mut q = [t[0], t[1], t[2]].map(|i| buf.vertices[i as usize]).map(|q| P::new(q.x as f64 + o.x, q.y as f64 + o.y));
        if area(&q[..]) < 0.0 {
            q.swap(1, 2);
        }
        q
    }).collect())
}

/// Abstand zum nächsten anderen Umriss (unendlich, wenn weiter als 60 mm)
fn abstand(l: &[P], alle: &[(Vec<P>, BBox)]) -> f64 {
    let bb = BBox::of(l);
    let l = simplify(l, true, 0.02);
    let mut m = f64::INFINITY;
    for (o, b) in alle {
        // er selbst
        if b.min.dist(bb.min) < 1e-6 && b.max.dist(bb.max) < 1e-6 || b.min.x > bb.max.x + 60.0 || b.max.x < bb.min.x - 60.0 || b.min.y > bb.max.y + 60.0 || b.max.y < bb.min.y - 60.0 {
            continue;
        }
        for (x, y) in [(&l, o), (o, &l)] {
            for q in x.iter() {
                for k in 0..y.len() {
                    m = m.min(dist_point_seg(*q, y[k], y[(k + 1) % y.len()]));
                }
            }
        }
    }
    m
}

/// gleiche Bearbeitungen (Werkzeug, Tiefe, Werte) an mehreren Stellen zu einer machen
fn zusammenfassen(ops: Vec<Operation>) -> Vec<Operation> {
    let schluessel = |o: &Operation| {
        let mut o = o.clone();
        o.contours.clear();
        o.islands.clear();
        o.insel = None;
        serde_json::to_string(&o).unwrap_or_default()
    };
    let mut out: Vec<(String, Operation)> = Vec::new();
    for o in ops {
        let k = schluessel(&o);
        // Taschen mit und ohne Inseln vertragen sich, Startpunkte nicht
        match out.iter_mut().find(|x| x.0 == k && o.start_pt.is_none()) {
            Some((_, z)) => {
                z.contours.extend(&o.contours);
                z.islands.extend(&o.islands);
                if o.insel.is_some() {
                    z.insel = Some(z.insel.unwrap_or(false) || o.insel.unwrap_or(false));
                }
            }
            None => out.push((k, o)),
        }
    }
    out.into_iter().map(|x| x.1).collect()
}

#[derive(Clone, Debug, Default)]
pub struct Loch {
    pub mitte: P,
    pub d: f64,
    /// Oberkante, Ende des Zylinders, tiefste Stelle in der Mitte (Bohrerspitze)
    pub oben: f64,
    pub tief: f64,
    pub spitze: f64,
    pub durch: bool,
}

#[derive(Default)]
pub struct Ergebnis {
    pub contours: Vec<Contour>,
    pub ops: Vec<Operation>,
    pub hinweise: Vec<String>,
    /// Laufzeit in Minuten, Zahl der Werkzeuge
    pub minuten: f64,
    pub werkzeuge: usize,
}

fn zu(l: &[P]) -> Vec<[f64; 2]> {
    l.iter().map(|p| [p.x, p.y]).collect()
}
fn von(l: &[[f64; 2]]) -> Vec<P> {
    l.iter().map(|p| P::new(p[0], p[1])).collect()
}
/// Punkte, die nur Rechenrauschen sind (Mikrometer), und umkehrende Zacken weg
fn glatt(l: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut v: Vec<P> = Vec::with_capacity(l.len());
    for q in von(l) {
        if v.last().map_or(true, |p| p.dist(q) > 0.0025) {
            v.push(q);
        }
    }
    while v.len() > 3 && v[0].dist(v[v.len() - 1]) <= 0.0025 {
        v.pop();
    }
    loop {
        let n = v.len();
        if n < 4 {
            break;
        }
        // Zacke: hin und fast denselben Weg zurück
        let Some(k) = (0..n).find(|&k| {
            let (a, b) = (v[k].sub(v[(k + n - 1) % n]), v[(k + 1) % n].sub(v[k]));
            a.dot(b) < 0.0 && a.cross(b).abs() < 0.003 * a.len().max(b.len())
        }) else { break };
        v.remove(k);
    }
    zu(&simplify(&v, true, 0.0006))
}
/// winzige Reste und haarfeine Streifen weg
fn putzen(f: Formen) -> Formen {
    let ok = |l: &Vec<[f64; 2]>| {
        let q = von(l);
        let a = area(&q).abs();
        a > 0.25 && a / perimeter(&q, true).max(1e-9) > 0.02
    };
    f.into_iter().map(|s| s.iter().map(|l| glatt(l)).collect::<Vec<_>>()).filter(|s| s.first().map_or(false, ok)).map(|s| s.into_iter().enumerate().filter(|(i, l)| *i == 0 || ok(l)).map(|x| x.1).collect()).collect()
}
fn vereint(alle: Vec<Vec<Vec<[f64; 2]>>>) -> Formen {
    // jede Fläche für sich nach „gerade/ungerade“ ordnen, dann alle vereinen
    let leer: Formen = Vec::new();
    let mut f: Formen = alle.into_iter().flat_map(|l| l.overlay(&leer, OverlayRule::Subject, FillRule::EvenOdd)).collect();
    if f.is_empty() {
        return f;
    }
    f = f.overlay(&leer, OverlayRule::Subject, FillRule::NonZero);
    f
}
fn minus(a: &Formen, b: &Formen) -> Formen {
    a.overlay(b, OverlayRule::Difference, FillRule::NonZero)
}
fn flaeche(f: &Formen) -> f64 {
    f.iter().map(|s| s.iter().enumerate().map(|(i, l)| area(&von(l)).abs() * if i == 0 { 1.0 } else { -1.0 }).sum::<f64>()).sum()
}
fn drin(f: &[Vec<[f64; 2]>], p: P) -> bool {
    f.iter().filter(|l| point_in_poly(p, &von(l))).count() % 2 == 1
}
fn loops(f: &[Vec<Vec<[f64; 2]>>]) -> Vec<Vec<P>> {
    f.iter().flatten().map(|l| von(l)).collect()
}
fn formen(l: Vec<Vec<P>>) -> Formen {
    let l: Vec<Vec<[f64; 2]>> = l.iter().map(|l| zu(l)).collect();
    if l.is_empty() {
        return Vec::new();
    }
    let leer: Formen = Vec::new();
    l.overlay(&leer, OverlayRule::Subject, FillRule::EvenOdd)
}
fn groesser(f: &Formen, d: f64) -> Formen {
    formen(offset_region(&loops(f), -d, 0.01))
}
/// haardünne Anhängsel abtrennen (ungenaue Netze), alles andere bleibt genau, wie es ist
fn ohne_haare(f: Formen) -> Formen {
    let innen = offset_region(&loops(&f), 0.05, 0.005);
    if innen.is_empty() {
        return Vec::new();
    }
    let kern = groesser(&formen(innen), 0.07);
    putzen(f.overlay(&kern, OverlayRule::Intersect, FillRule::NonZero))
}
/// Fläche, die ein Fräser mit Radius r in der Form erreicht
fn erreicht(f: &Formen, r: f64) -> f64 {
    let innen = offset_region(&loops(f), r, 0.01);
    if innen.is_empty() {
        return 0.0;
    }
    flaeche(&formen(offset_region(&innen, -r, 0.01)))
}
/// was ein Fräser mit Radius r in `f` räumt, bleibt von `s` so viel stehen
fn bleibt_von(s: &Formen, f: &Formen, r: f64) -> f64 {
    let innen = offset_region(&loops(f), r, 0.01);
    if innen.is_empty() {
        return flaeche(s);
    }
    flaeche(&putzen(minus(s, &formen(offset_region(&innen, -(r + 0.01), 0.01)))))
}
/// Fräser mit genug Schneidenlänge bevorzugen, wenn sie die Arbeit auch schaffen
fn nur_gute(kand: &mut Vec<(&Tool, f64, bool)>, spiel: f64) {
    let min = kand.iter().map(|k| k.1).fold(f64::INFINITY, f64::min);
    if kand.iter().any(|k| k.2 && k.1 <= min + spiel) {
        kand.retain(|k| k.2);
    }
}
/// größter Kreis, der hineinpasst (Radius)
fn innenradius(f: &Formen) -> f64 {
    let l = loops(f);
    let (mut lo, mut hi) = (0.0, 0.5);
    while hi < 2000.0 && !offset_region(&l, hi, 0.02).is_empty() {
        lo = hi;
        hi *= 2.0;
    }
    for _ in 0..12 {
        let m = (lo + hi) / 2.0;
        if offset_region(&l, m, 0.02).is_empty() {
            hi = m
        } else {
            lo = m
        }
    }
    lo
}

/// Alle senkrechten runden Löcher des Teils
pub fn loecher(l: &Liegend, h: &Hoehen) -> Vec<Loch> {
    let mut out: Vec<Loch> = Vec::new();
    for lp in l.eben.iter().flat_map(|e| e.loops.iter()) {
        let Some((c, r)) = fit_circle(lp, 0.01).filter(|c| c.1 > 0.2) else { continue };
        if out.iter().any(|o| o.mitte.dist(c) < 0.01 && (o.d - 2.0 * r).abs() < 0.02) {
            continue;
        }
        let ring = |d: f64| -> Vec<Option<f64>> { (0..16).map(|k| P::polar(c, r + d, k as f64 * std::f64::consts::PI / 8.0 + 0.1)).map(|q| h.bei(q.x, q.y)).collect() };
        let e = (0.02f64).min(r * 0.05);
        let (innen, aussen) = (ring(-e), ring(e));
        // ringsum eine Wand, die nach innen abfällt
        let grund = -l.dicke;
        let tief = |v: &Option<f64>| v.unwrap_or(grund - 1.0);
        if !innen.iter().zip(&aussen).all(|(i, a)| a.is_some() && tief(i) < a.unwrap() - 0.15) {
            continue;
        }
        let oben = aussen.iter().flatten().fold(f64::NEG_INFINITY, |m, v| m.max(*v));
        let boden = innen.iter().map(tief).fold(f64::NEG_INFINITY, f64::max);
        // steht darin noch etwas (Zapfen, Steg), ist es kein Loch, sondern eine Tasche mit Insel
        let ri = r - 0.05;
        if l.tris.iter().flatten().any(|v| v[2] > boden + 0.05 && (v[0] - c.x).abs() < ri && (v[1] - c.y).abs() < ri && (v[0] - c.x).hypot(v[1] - c.y) < ri) {
            continue;
        }
        let durch = boden < grund + 0.01;
        let spitze = if durch { grund } else { h.bei(c.x, c.y).unwrap_or(boden).min(boden) };
        out.push(Loch { mitte: c, d: 2.0 * r, oben, tief: if durch { grund } else { boden }, spitze, durch });
    }
    out.sort_by(|p, q| (q.d.total_cmp(&p.d)).then(p.mitte.x.total_cmp(&q.mitte.x)).then(p.mitte.y.total_cmp(&q.mitte.y)));
    out
}

/// Lochgrößen mit Vorschlag für ein Gewinde: (Durchmesser, Anzahl, Gewinde)
pub fn gewinde_vorschlaege(l: &[Loch]) -> Vec<(f64, usize, Option<&'static str>)> {
    let mut out: Vec<(f64, usize, Option<&'static str>)> = Vec::new();
    for h in l {
        match out.iter_mut().find(|o| (o.0 - h.d).abs() < 0.03) {
            Some(o) => o.1 += 1,
            None => {
                let g = thread::guess(h.d, true).filter(|t| (thread::core_drill(t.major, t.pitch, t.angle) - h.d).abs() < 0.16 && t.name.starts_with('M'));
                out.push((h.d, 1, g.map(|t| t.name)));
            }
        }
    }
    out
}

/// Ein Merkmal, das mit einem von mehreren Werkzeugen gefräst werden kann
struct Merkmal {
    op: Operation,
    /// Werkzeug und geschätzte Sekunden
    kann: Vec<(u32, f64)>,
    /// Tasche: Rest mit kleinerem Fräser nötig, wenn das gewählte Werkzeug größer ist
    region: Option<(Formen, Formen, f64)>,
    z_ende: f64,
}

struct Bau<'a> {
    tools: &'a [Tool],
    contours: Vec<Contour>,
    hinweise: Vec<String>,
    /// schon freigeräumt: Fläche und Höhe danach
    frei: Vec<(Formen, f64)>,
}

impl<'a> Bau<'a> {
    fn kontur(&mut self, pts: Vec<P>) -> usize {
        // gleicher Umriss wie schon einer: denselben nehmen
        if let Some(i) = self.contours.iter().position(|c| c.pts.len() == pts.len() && c.pts.iter().zip(&pts).all(|(a, b)| a.dist(*b) < 1e-6)) {
            return i;
        }
        // Punkte auf Geraden weglassen, Kreise erkennen
        let pts = simplify(&pts, true, 0.0005);
        let circle = fit_circle(&pts, 0.01);
        self.contours.push(Contour { pts, closed: true, circle, depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
        self.contours.len() - 1
    }
    fn kreis(&mut self, c: P, r: f64) -> usize {
        self.contours.push(Contour { pts: circle_points(c, r, 0.002), closed: true, circle: Some((c, r)), depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
        self.contours.len() - 1
    }
    /// so weit ist über dieser Form schon alles weg
    fn oberkante(&self, f: &Formen, ziel: f64, roh: f64) -> f64 {
        let bf = BBox::of(&f.iter().flatten().flat_map(|l| von(l)).collect::<Vec<_>>());
        let nah = |g: &Formen| {
            // nur Flächen, die diese hier umschließen können (schnell bei vielen Teilen)
            let mut b = BBox::empty();
            g.iter().filter_map(|s| s.first()).flatten().for_each(|p| b.add(P::new(p[0], p[1])));
            b.min.x <= bf.min.x + 0.6 && b.min.y <= bf.min.y + 0.6 && b.max.x >= bf.max.x - 0.6 && b.max.y >= bf.max.y - 0.6
        };
        self.frei.iter().filter(|g| g.1 > ziel + 1e-6 && nah(&g.0) && flaeche(&putzen(minus(f, &g.0))) < 0.3).map(|g| g.1).fold(roh, f64::min)
    }
    /// Kommt das Werkzeug so tief? (0 = ja, 1 = tiefer als die Schneide)
    fn reicht(t: &Tool, tiefe: f64) -> Option<bool> {
        let l = t.flute_len_eff();
        if tiefe <= l + 0.05 {
            return Some(true);
        }
        // ohne eingetragene Schneidenlänge großzügig, aber mit Hinweis
        (t.flute_len <= 0.0 && tiefe <= 6.0 * t.diameter || t.shank_d > 0.0 && t.shank_d <= t.diameter + 0.01 && t.stickout > tiefe).then_some(false)
    }
    fn fraeser(&self) -> impl Iterator<Item = &'a Tool> {
        let t: &'a [Tool] = self.tools;
        t.iter().filter(|t| t.kind == ToolKind::Schaftfraeser && t.diameter > 0.0)
    }
}

fn abtrag(t: &Tool) -> f64 {
    // mm³ je Sekunde bei 45 % Überlappung
    (t.diameter * 0.45 * t.stepdown.max(0.05) * t.feed / 60.0).max(1e-3)
}

pub fn planen(k: &Koerper, ab: &Ablage, tools: &[Tool], settings: &Settings, w: &Wunsch) -> Result<Ergebnis, String> {
    let l = k.liegend(ab);
    planen_liegend(&l, tools, settings, w)
}

/// Schräge und gewölbte Flächen eines Teils, die mit 3D-Bahnen gefräst werden
struct Flaechen {
    /// Bereich von oben gesehen
    form: Vec<Vec<[f64; 2]>>,
    tris: Vec<[[f64; 3]; 3]>,
}

pub fn planen_liegend(l: &Liegend, tools: &[Tool], settings: &Settings, w: &Wunsch) -> Result<Ergebnis, String> {
    let (e, rest) = super::stand::abschnitt(0.0, 0.3, || planen_mit(l, tools, settings, w, &[]))?;
    if !w.flaechen || rest.is_empty() {
        return Ok(e);
    }
    // zusammenhängende krumme Bereiche, in denen etwas stehen geblieben ist
    let hebt = |t: &[[f64; 3]; 3]| (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]);
    let krumm: Vec<[[f64; 3]; 3]> = l.tris.iter().filter(|t| hebt(t) > 1e-7 && (t[0][2] - t[1][2]).abs().max((t[0][2] - t[2][2]).abs()) > 1e-5).copied().collect();
    let formen = ohne_haare(putzen(vereint(krumm.iter().map(|t| vec![t.iter().map(|p| [p[0], p[1]]).collect()]).collect())));
    let mut fl: Vec<Flaechen> = Vec::new();
    for form in formen {
        let bb = BBox::of(&von(&form[0]));
        let in_bb = |q: P| q.x >= bb.min.x && q.x <= bb.max.x && q.y >= bb.min.y && q.y <= bb.max.y;
        let mm2: f64 = rest.iter().filter(|r| in_bb(r.0) && drin(&form, r.0)).map(|r| r.1).sum();
        if mm2 < 3.0 {
            continue;
        }
        let tris = krumm.iter().filter(|t| Some(P::new((t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0)).map_or(false, |m| in_bb(m) && drin(&form, m))).copied().collect();
        fl.push(Flaechen { form, tris });
    }
    if fl.is_empty() {
        return Ok(e);
    }
    super::stand::abschnitt(0.3, 1.0, || planen_mit(l, tools, settings, w, &fl)).map(|x| x.0)
}

/// Zweiter Wert: Stellen (in Teil-Lage, mit Fläche), an denen zu viel stehen bleibt
fn planen_mit(l: &Liegend, tools: &[Tool], settings: &Settings, w: &Wunsch, flaechen: &[Flaechen]) -> Result<(Ergebnis, Vec<(P, f64)>), String> {
    if l.tris.is_empty() || l.dicke < 0.05 {
        return Err("Das 3D-Teil hat keine brauchbaren Flächen.".into());
    }
    super::stand::text(|| (if flaechen.is_empty() { "Teil wird ausgewertet" } else { "3D-Flächen werden eingeplant" }).into());
    let h = Hoehen::neu(l);
    let mut b = Bau { tools, contours: Vec::new(), hinweise: Vec::new(), frei: Vec::new() };
    let r = &w.rohteil;
    if r.z > 0.0 && r.z < l.dicke - 0.01 {
        return Err(format!("Das Rohteil ist mit {} mm dünner als das Teil ({} mm).", fmt(r.z), fmt(l.dicke)));
    }
    if b.fraeser().next().is_none() {
        return Err("In der Werkzeugliste ist kein Schaftfräser.".into());
    }
    let dick = if r.z > 0.0 { r.z - l.dicke } else { 0.0 };
    // z0 = Oberkante des Teils, gemessen ab Oberkante Rohteil
    let z0 = if w.planen && dick > 0.01 { -dick } else { 0.0 };
    let unten = z0 - l.dicke;
    // krumme Dreiecke, die nach oben schauen
    let hebt = |t: &[[f64; 3]; 3]| (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]);
    let eben_z = |t: &[[f64; 3]; 3]| (t[0][2] - t[1][2]).abs().max((t[0][2] - t[2][2]).abs()) < 1e-5;
    let krumm: Vec<[[f64; 3]; 3]> = l.tris.iter().filter(|t| hebt(t) > 1e-7 && !eben_z(t)).copied().collect();
    let ring = |e: &crate::step::koerper::EbeneFlaeche| -> Vec<Vec<[f64; 2]>> { e.loops.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect()).collect() };
    // Schatten des ganzen Teils
    let mut alle: Vec<Vec<Vec<[f64; 2]>>> = l.eben.iter().map(ring).collect();
    alle.extend(krumm.iter().map(|t| vec![t.iter().map(|p| [p[0], p[1]]).collect()]));
    let schatten = putzen(vereint(alle));
    if schatten.is_empty() {
        return Err("Der Umriss des Teils ließ sich nicht bestimmen.".into());
    }
    if schatten.len() > 1 && !w.lage_fest {
        b.hinweise.push(format!("Das 3D-Modell besteht aus {} getrennten Teilen – alle werden gefräst.", schatten.len()));
    }
    let voll: Formen = schatten.iter().map(|s| vec![s[0].clone()]).collect();
    // darüber liegendes Material ab Höhe z
    let schutz = |z: f64| -> Formen {
        let mut a: Vec<Vec<Vec<[f64; 2]>>> = l.eben.iter().filter(|e| e.oben && e.z > z + 1e-4).map(ring).collect();
        for t in &krumm {
            // Teil des Dreiecks oberhalb von z
            let mut v: Vec<[f64; 2]> = Vec::new();
            for i in 0..3 {
                let (p, q) = (t[i], t[(i + 1) % 3]);
                let (pz, qz) = (p[2] - z - 1e-4, q[2] - z - 1e-4);
                if pz > 0.0 {
                    v.push([p[0], p[1]]);
                }
                if (pz > 0.0) != (qz > 0.0) {
                    let s = pz / (pz - qz);
                    v.push([p[0] + (q[0] - p[0]) * s, p[1] + (q[1] - p[1]) * s]);
                }
            }
            if v.len() > 2 && area(&von(&v)).abs() > 1e-7 {
                a.push(vec![v]);
            }
        }
        putzen(vereint(a))
    };
    let mut m: Vec<Merkmal> = Vec::new();
    let gross_fr = b.fraeser().map(|t| t.diameter).fold(0.0, f64::max);

    // ---- Planen
    if z0 < -1e-6 {
        let f = groesser(&voll, (0.6 * gross_fr + 1.0).min(gross_fr));
        let kann: Vec<(u32, f64)> = b.fraeser().map(|t| (t.id, flaeche(&f) * -z0 / abtrag(t))).collect();
        let ci: Vec<usize> = f.iter().map(|s| b.kontur(von(&s[0]))).collect();
        let mut o = Operation::new(OpKind::Tasche, 0, ci);
        o.name = "Planen".into();
        o.depth = -z0;
        o.insel = Some(false);
        o.entry = Entry::Rampe;
        b.frei.push((f, z0));
        m.push(Merkmal { op: o, kann, region: None, z_ende: z0 });
        b.hinweise.push(format!("Rohteil {} mm dicker als das Teil: Die Oberseite wird zuerst geplant.", fmt(dick)));
    } else if dick > 0.01 {
        b.hinweise.push(format!("Rohteil {} mm dicker als das Teil: Unten bleibt so viel stehen. Zum Trennen umspannen und die Rückseite planen.", fmt(dick)));
    }

    // ---- Löcher
    let loch = loecher(l, &h);
    let ist_loch = |lp: &[P]| fit_circle(lp, 0.01).map_or(false, |(c, r)| loch.iter().any(|o| o.mitte.dist(c) < 0.02 && (o.d - 2.0 * r).abs() < 0.03));

    // ---- Ebenen von oben nach unten: Taschen und Absätze
    let mut zs: Vec<f64> = l.eben.iter().filter(|e| e.oben && e.z < -0.005 && e.z > -l.dicke + 0.005).map(|e| e.z).collect();
    zs.sort_by(|p, q| q.total_cmp(p));
    zs.dedup_by(|p, q| (*p - *q).abs() < 2e-3);
    for z in zs {
        // Böden von Löchern macht die Bohrung
        let boeden: Vec<P> = l.eben.iter().filter(|e| e.oben && (e.z - z).abs() < 3e-3 && !e.loops.iter().max_by(|p, q| area(p).abs().total_cmp(&area(q).abs())).map_or(false, |l| ist_loch(l))).map(|e| e.innen).collect();
        if boeden.is_empty() {
            continue;
        }
        let p = schutz(z);
        let offen = ohne_haare(putzen(minus(&voll, &p)));
        for s in offen {
            if !boeden.iter().any(|q| drin(&s, *q)) {
                continue;
            }
            let s: Formen = vec![s];
            // passende Fräser: so groß wie möglich, ohne viel stehen zu lassen
            let ganz = flaeche(&s);
            let ziel = z0 + z;
            let top = b.oberkante(&s, ziel, 0.0);
            let tiefe = top - ziel;
            let erweitert = |r: f64| -> Formen {
                // an offenen Seiten etwas über den Rand hinaus
                let aussen = ohne_haare(putzen(minus(&minus(&groesser(&s, r + 0.3), &voll), &p)));
                if aussen.is_empty() {
                    return s.clone();
                }
                let f = putzen(s.overlay(&aussen, OverlayRule::Union, FillRule::NonZero));
                // nur was mit der Fläche zusammenhängt
                f.into_iter().filter(|f| boeden.iter().any(|q| drin(f, *q))).collect()
            };
            let mut kand: Vec<(&Tool, f64, bool)> = Vec::new();
            for t in b.fraeser() {
                if let Some(gut) = Bau::reicht(t, tiefe) {
                    kand.push((t, bleibt_von(&s, &erweitert(t.diameter / 2.0), t.diameter / 2.0), gut));
                }
            }
            nur_gute(&mut kand, 0.05 * ganz + 0.6);
            let Some(min) = kand.iter().map(|k| k.1).min_by(f64::total_cmp) else {
                b.hinweise.push(format!("Tasche bei Z {}: kein Fräser reicht {} mm tief – ausgelassen.", fmt(ziel), fmt(tiefe)));
                continue;
            };
            if min > 0.6 * ganz {
                b.hinweise.push(format!("Tasche bei Z {}: Alle Fräser sind zu groß – ausgelassen.", fmt(ziel)));
                continue;
            }
            if !kand.iter().any(|k| k.2) {
                b.hinweise.push(format!("Tasche bei Z {}: {} mm tief, mehr als die Schneidenlänge im Werkzeug. Bitte prüfen.", fmt(ziel), fmt(tiefe)));
            }
            let kann: Vec<(u32, f64)> = kand.iter().filter(|k| k.1 <= min + 0.15 * ganz).map(|k| {
                // was er stehen lässt, kostet einen zweiten Durchgang mit Wechsel
                let rest = if k.1 > min + 0.6 { 25.0 } else { 0.0 };
                (k.0.id, ganz * tiefe / abtrag(k.0) + rest)
            }).collect();
            let rm = kand.iter().filter(|k| k.1 <= min + 0.15 * ganz).map(|k| k.0.diameter / 2.0).fold(0.0, f64::max);
            let f = erweitert(rm);
            let mut o = Operation::new(OpKind::Tasche, 0, Vec::new());
            for s in &f {
                o.contours.push(b.kontur(von(&s[0])));
                for i in &s[1..] {
                    let n = b.kontur(von(i));
                    o.islands.push(n);
                }
            }
            o.insel = Some(!o.islands.is_empty());
            o.nur_inseln = true;
            o.name = if flaeche(&f) > ganz + 0.5 { format!("Absatz {} tief", fmt(-z)) } else { format!("Tasche {} tief", fmt(-z)) };
            o.z_top = top;
            o.depth = tiefe;
            b.frei.push((f.clone(), ziel));
            m.push(Merkmal { op: o, kann, region: Some((s, f, min)), z_ende: ziel });
        }
    }

    // ---- Löcher bohren oder fräsen, gleiche zusammen
    let mut gruppen: Vec<(Loch, f64, f64, Vec<P>)> = Vec::new();
    for o in &loch {
        let f: Formen = vec![vec![zu(&circle_points(o.mitte, o.d / 2.0 - 0.005, 0.02))]];
        let top = b.oberkante(&f, z0 + o.tief, 0.0);
        match gruppen.iter_mut().find(|g| (g.0.d - o.d).abs() < 0.02 && (g.1 - top).abs() < 0.005 && (g.0.tief - o.tief).abs() < 0.005 && (g.0.spitze - o.spitze).abs() < 0.005) {
            Some(g) => g.3.push(o.mitte),
            None => gruppen.push((o.clone(), top, z0 + o.tief, vec![o.mitte])),
        }
    }
    let mut kreise: Vec<usize> = Vec::new();
    // breite Löcher zuerst: das kleinere darin beginnt dann auf dem Absatz
    for i in 0..gruppen.len() {
        let (o, _, ende, mitten) = gruppen[i].clone();
        let f1: Formen = vec![vec![zu(&circle_points(mitten[0], o.d / 2.0 - 0.005, 0.02))]];
        let top = b.oberkante(&f1, ende, 0.0);
        let unten_z = if o.durch { unten - w.durch } else { ende };
        let tiefe = top - unten_z;
        let name = |a: &str| format!("{}{} {} Ø{}", if mitten.len() > 1 { format!("{} × ", mitten.len()) } else { String::new() }, a, if o.durch { "durch" } else { "" }, fmt(o.d)).replace("  ", " ");
        let mut kann: Vec<(u32, f64)> = Vec::new();
        let n = mitten.len() as f64;
        let bohrer = tools.iter().filter(|t| t.kind == ToolKind::Bohrer && (t.diameter - o.d).abs() <= 0.06).min_by(|p, q| (p.diameter - o.d).abs().total_cmp(&(q.diameter - o.d).abs()));
        let mut op = Operation::new(OpKind::Kreistasche, 0, Vec::new());
        // große Kreise sind keine Bohrungen: mit Boden eine Tasche, durchgehend ein Durchbruch
        let gross = o.d > GROSSER_KREIS;
        // flacher Boden: nur mit dem Fräser
        let kegel = o.durch || o.spitze < o.tief - 0.05;
        if let Some(t) = bohrer.filter(|_| kegel) {
            op = Operation::new(OpKind::Bohren, t.id, Vec::new());
            let sp = t.diameter / 2.0 / (t.angle.clamp(60.0, 180.0) / 2.0).to_radians().tan();
            op.depth = tiefe + if o.durch { sp } else { sp.max(o.tief - o.spitze) };
            // tiefe Löcher entspanen
            if tiefe > 3.0 * t.diameter {
                op.peck = (t.diameter * 1.5).max(1.0);
            }
            op.name = name("Bohrung");
            kann.push((t.id, n * (op.depth / if t.drill_feed > 0.0 { t.drill_feed } else { t.plunge }.max(1.0) * 60.0 * 1.3 + 2.0)));
        } else {
            let mut spaet = Vec::new();
            for t in b.fraeser().filter(|t| t.diameter <= 0.92 * o.d) {
                let zeit = n * (o.d * o.d * 0.785 * tiefe / abtrag(t) * if t.diameter * 1.9 < o.d { 1.0 } else { 1.3 } + 3.0);
                match Bau::reicht(t, tiefe) {
                    Some(true) => kann.push((t.id, zeit)),
                    Some(false) => spaet.push((t.id, zeit)),
                    None => {}
                }
            }
            if kann.is_empty() {
                if !spaet.is_empty() {
                    b.hinweise.push(format!("{}: {} mm tief, mehr als die Schneidenlänge im Werkzeug. Bitte prüfen.", name("Loch"), fmt(tiefe)));
                }
                kann = spaet;
            }
            op.name = name("Loch");
            if gross {
                op = Operation::new(OpKind::Tasche, 0, Vec::new());
                op.insel = Some(false);
                op.name = format!("{}{} Ø{}{}", if mitten.len() > 1 { format!("{} × ", mitten.len()) } else { String::new() }, if o.durch { "Durchbruch" } else { "Tasche" }, fmt(o.d), if o.durch { String::new() } else { format!(" · {} tief", fmt(tiefe)) });
                if o.durch {
                    if let Some(k) = umfahren(&kann, tools, o.d / 2.0, n * std::f64::consts::PI * o.d, tiefe) {
                        kann = k;
                        op.kind = OpKind::KonturInnen;
                        stege_setzen(&mut op, w, std::f64::consts::PI * o.d, l.dicke);
                    }
                }
            }
            op.depth = tiefe;
        }
        if kann.is_empty() {
            b.hinweise.push(format!("{}: Dafür ist kein Werkzeug in der Liste (Bohrer Ø{} oder kleinerer Fräser) – ausgelassen.", name("Loch"), fmt(o.d)));
            continue;
        }
        op.z_top = top;
        for c in &mitten {
            let k = b.kreis(*c, o.d / 2.0);
            op.contours.push(k);
            b.frei.push((vec![vec![zu(&circle_points(*c, o.d / 2.0 + 0.005, 0.02))]], unten_z));
        }
        let ks = op.contours.clone();
        kreise.extend(&ks);
        m.push(Merkmal { op, kann, region: None, z_ende: unten_z });
        if w.gewinde.iter().any(|g| (g - o.d).abs() < 0.03) {
            if let Some(g) = thread::guess(o.d, true) {
                let mut t: Vec<&Tool> = tools.iter().filter(|t| t.kind == ToolKind::Gewindefraeser && t.diameter < o.d - 0.1).collect();
                t.sort_by(|p, q| q.diameter.total_cmp(&p.diameter));
                match t.first() {
                    Some(t) => {
                        let mut op = Operation::new(OpKind::GewindeInnen, t.id, ks);
                        op.name = format!("Gewinde {}", g.name);
                        op.thread.standard = g.name.into();
                        op.thread.major = g.major;
                        op.thread.pitch = g.pitch;
                        op.thread.angle = g.angle;
                        op.z_top = top;
                        op.depth = if o.durch { top - unten } else { (top - ende - g.pitch).max(g.pitch) };
                        m.push(Merkmal { op, kann: vec![(t.id, 0.0)], region: None, z_ende: unten_z });
                    }
                    None => b.hinweise.push(format!("Gewinde {}: kein Gewindefräser unter Ø{} in der Werkzeugliste. Von Hand schneiden.", g.name, fmt(o.d))),
                }
            }
        }
    }

    // ---- Durchbrüche, die keine Kreise sind
    let mut ausschnitte: Vec<usize> = Vec::new();
    for lp in schatten.iter().flat_map(|s| s[1..].iter()) {
        let pts = von(lp);
        if ist_loch(&pts) {
            continue;
        }
        let f = formen(vec![pts.clone()]);
        let ganz = flaeche(&f);
        let ende = unten - w.durch;
        let top = b.oberkante(&f, ende, 0.0);
        let tiefe = top - ende;
        let ri = innenradius(&f);
        let mut kand: Vec<(&Tool, f64, bool)> = b.fraeser().filter_map(|t| Bau::reicht(t, tiefe).map(|g| (t, ganz - erreicht(&f, t.diameter / 2.0), g))).collect();
        nur_gute(&mut kand, 0.05 * ganz + 0.3);
        let Some(min) = kand.iter().map(|k| k.1).min_by(f64::total_cmp).filter(|m| *m < 0.6 * ganz) else {
            b.hinweise.push(format!("Durchbruch {}: kein passender Fräser (Breite {} mm, Tiefe {} mm) – ausgelassen.", masse(&pts), fmt(2.0 * ri), fmt(tiefe)));
            continue;
        };
        if !kand.iter().any(|k| k.2) {
            b.hinweise.push(format!("Durchbruch {}: {} mm tief, mehr als die Schneidenlänge im Werkzeug. Bitte prüfen.", masse(&pts), fmt(tiefe)));
        }
        let k = b.kontur(pts.clone());
        ausschnitte.push(k);
        let kann: Vec<(u32, f64)> = kand.iter().filter(|k| k.1 <= min + 0.05 * ganz + 0.3).map(|k| (k.0.id, ganz * tiefe / abtrag(k.0))).collect();
        let per = perimeter(&pts, true);
        // breite Öffnungen nur umfahren (Stege halten das Mittelstück), schmale ganz räumen
        let rund = umfahren(&kann, tools, ri, per, tiefe);
        let umfahren = rund.is_some();
        let kann = rund.unwrap_or(kann);
        let mut o = Operation::new(if umfahren { OpKind::KonturInnen } else { OpKind::Tasche }, 0, vec![k]);
        o.z_top = top;
        o.depth = tiefe;
        o.insel = Some(false);
        o.name = format!("Durchbruch {}", masse(&pts));
        if umfahren {
            stege_setzen(&mut o, w, per, l.dicke);
        }
        b.frei.push((f.clone(), ende));
        m.push(Merkmal { op: o, kann, region: (!umfahren).then(|| (f.clone(), f, min)), z_ende: ende });
    }

    // ---- Außenkontur
    let mut aussen: Vec<usize> = Vec::new();
    {
        let ende = unten - w.durch;
        let top = z0.min(0.0);
        let tiefe = top - ende;
        let umrisse: Vec<(Vec<P>, BBox)> = schatten.iter().map(|s| von(&s[0])).map(|l| (simplify(&l, true, 0.02), BBox::of(&l))).collect();
        for s in schatten.iter().filter(|_| !w.ohne_aussen) {
            let pts = von(&s[0]);
            // Innenecken der Außenkontur: was ein Fräser nicht ausfräst
            let form = formen(vec![pts.clone()]);
            let bb = BBox::of(&pts);
            let rahmen = |r: f64| vec![P::new(bb.min.x - 3.0 * r, bb.min.y - 3.0 * r), P::new(bb.max.x + 3.0 * r, bb.min.y - 3.0 * r), P::new(bb.max.x + 3.0 * r, bb.max.y + 3.0 * r), P::new(bb.min.x - 3.0 * r, bb.max.y + 3.0 * r)];
            let ganz = flaeche(&form);
            let mut kand: Vec<(&Tool, f64, bool)> = b.fraeser().filter_map(|t| Bau::reicht(t, tiefe).map(|g| (t, {
                let r = t.diameter / 2.0;
                let luft = minus(&formen(vec![rahmen(r)]), &form);
                // Ecken des Rahmens selbst zählen nicht
                (flaeche(&luft) - erreicht(&luft, r) - (4.0 - std::f64::consts::PI) * r * r).max(0.0)
            }, g))).collect();
            // Fräser, die ins Nachbarteil schneiden würden, nur nehmen, wenn es keinen anderen gibt
            let luecke = abstand(&pts, &umrisse);
            if kand.iter().any(|k| k.0.diameter <= luecke + 0.02) {
                kand.retain(|k| k.0.diameter <= luecke + 0.02);
            }
            nur_gute(&mut kand, 0.002 * ganz + 0.3);
            let Some(min) = kand.iter().map(|k| k.1).min_by(f64::total_cmp) else {
                b.hinweise.push(format!("Außenkontur: kein Fräser reicht {} mm tief – ausgelassen.", fmt(tiefe)));
                continue;
            };
            if !kand.iter().any(|k| k.2) {
                b.hinweise.push(format!("Außenkontur: {} mm tief, mehr als die Schneidenlänge im Werkzeug. Bitte prüfen.", fmt(tiefe)));
            }
            let per = perimeter(&pts, true);
            let k = b.kontur(pts);
            aussen.push(k);
            let mut o = Operation::new(OpKind::KonturAussen, 0, vec![k]);
            o.name = "Außenkontur".into();
            o.z_top = top;
            o.depth = tiefe;
            o.entry = Entry::Kontur;
            o.tabs = w.stege && !(z0 >= -1e-6 && dick > 0.01);
            o.tab_count = ((per / 90.0).round() as u32).clamp(3, 16);
            o.tab_height = o.tab_height.min(l.dicke * 0.4) + w.durch;
            let kann = kand.iter().filter(|k| k.1 <= min + 0.002 * ganz + 0.3).map(|k| (k.0.id, per * (tiefe / k.0.stepdown.max(0.05)).ceil() / k.0.feed.max(1.0) * 60.0)).collect();
            m.push(Merkmal { op: o, kann, region: None, z_ende: ende });
        }
    }

    // ---- Fasen an Außenkontur, Löchern und Durchbrüchen
    if w.fasen {
        let mut fasen: Vec<(Vec<usize>, f64, f64, bool)> = Vec::new();
        for (k, innen) in aussen.iter().map(|k| (*k, false)).chain(ausschnitte.iter().chain(&kreise).map(|k| (*k, true))) {
            if let Some((breite, oben)) = fase_an(&b.contours[k].pts, innen, &h) {
                match fasen.iter_mut().find(|f| (f.1 - breite).abs() < 0.03 && (f.2 - oben).abs() < 0.01 && f.3 == innen) {
                    Some(f) => f.0.push(k),
                    None => fasen.push((vec![k], breite, oben, innen)),
                }
            }
        }
        for (ks, breite, oben, innen) in fasen {
            let t = tools.iter().filter(|t| t.kind == ToolKind::Fasenfraeser && (t.angle - 90.0).abs() < 0.5).find(|t| t.tip_d / 2.0 + breite + 0.25 <= t.diameter / 2.0);
            match t {
                Some(t) => {
                    let mut o = Operation::new(OpKind::Fase, t.id, ks);
                    o.name = format!("Fase {} × 45°", fmt(breite));
                    o.chamfer = breite;
                    o.z_top = z0 + oben;
                    o.fase_innen = Some(innen);
                    m.push(Merkmal { op: o, kann: vec![(t.id, 0.0)], region: None, z_ende: z0 + oben - breite });
                }
                None => b.hinweise.push(format!("Fase {} mm: kein passender Fasenfräser 90° in der Liste – ausgelassen.", fmt(breite))),
            }
        }
    }

    // ---- Werkzeuge so wählen, dass wenig gewechselt wird (ein Wechsel zählt wie eine Minute Fräsen)
    let mut wahl: Vec<usize> = m.iter().map(|m| (0..m.kann.len()).min_by(|&p, &q| m.kann[p].1.total_cmp(&m.kann[q].1)).unwrap()).collect();
    loop {
        let mut used: Vec<u32> = m.iter().zip(&wahl).map(|(m, &k)| m.kann[k].0).collect();
        used.sort_unstable();
        used.dedup();
        let mut best: Option<(f64, Vec<usize>)> = None;
        for &t in &used {
            let mut neu = wahl.clone();
            let mut mehr = 0.0;
            let geht = m.iter().enumerate().all(|(i, f)| {
                if f.kann[wahl[i]].0 != t {
                    return true;
                }
                match (0..f.kann.len()).filter(|&k| f.kann[k].0 != t && used.contains(&f.kann[k].0)).min_by(|&p, &q| f.kann[p].1.total_cmp(&f.kann[q].1)) {
                    Some(k) => {
                        mehr += f.kann[k].1 - f.kann[wahl[i]].1;
                        neu[i] = k;
                        true
                    }
                    None => false,
                }
            });
            if geht && mehr < 60.0 && best.as_ref().map_or(true, |b| mehr < b.0) {
                best = Some((mehr, neu));
            }
        }
        match best {
            Some(x) => wahl = x.1,
            None => break,
        }
    }
    let used: Vec<u32> = m.iter().zip(&wahl).map(|(m, &k)| m.kann[k].0).collect();
    let mut ops: Vec<Operation> = Vec::new();
    for (f, &k) in m.iter().zip(&wahl) {
        let mut o = f.op.clone();
        o.tool_id = f.kann[k].0;
        let Some(t) = tools.iter().find(|t| t.id == o.tool_id) else { continue };
        if o.kind == OpKind::Tasche || o.kind == OpKind::Kreistasche {
            o.entry = if o.name == "Planen" { Entry::Rampe } else { Entry::Helix };
        }
        ops.push(o.clone());
        // Ecken und enge Stellen mit einem kleineren Fräser nachräumen
        if let Some((s, reg, min)) = &f.region {
            let bleibt = |t: &Tool| bleibt_von(s, reg, t.diameter / 2.0);
            if bleibt(t) > min + 0.6 {
                let tief = f.op.z_top - f.z_ende;
                let mut kl: Vec<(&Tool, f64)> = tools.iter().filter(|x| x.kind == ToolKind::Schaftfraeser && x.diameter < t.diameter - 0.01 && Bau::reicht(x, tief).is_some()).map(|x| (x, bleibt(x))).filter(|x| x.1 < min + 0.6).collect();
                // am liebsten einer, der ohnehin gebraucht wird, sonst der größte
                kl.sort_by(|p, q| used.contains(&q.0.id).cmp(&used.contains(&p.0.id)).then(q.0.diameter.total_cmp(&p.0.diameter)));
                if let Some((x, _)) = kl.first() {
                    let mut r = o.clone();
                    r.tool_id = x.id;
                    r.rest_tool = t.id;
                    r.name = format!("{} – Ecken", o.name);
                    r.entry = Entry::Rampe;
                    ops.push(r);
                }
            }
        }
    }
    let mut ops = zusammenfassen(ops);
    // ---- 3D-Flächen
    // (auch ohne krumme Flächen: die 3D-Ansicht zeigt damit das Original)
    let netz = if krumm.is_empty() && w.lage_fest { None } else { Some(super::relief::merken(&l.tris)) };
    let relief = |grenze: bool| netz.map(|netz| super::relief::Relief { netz, lage: super::anordnen::Abb::schieben(P::new(0.0, 0.0)), z0, grenze });
    let mut zu3d: Vec<usize> = Vec::new();
    for (nr, f) in flaechen.iter().enumerate() {
        let tief = f.tris.iter().flatten().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let tiefe = -tief;
        let kann = |k: &dyn Fn(&Tool) -> bool| -> Vec<&Tool> {
            let alle: Vec<&Tool> = tools.iter().filter(|t| k(t)).collect();
            let lang: Vec<&Tool> = alle.iter().copied().filter(|t| Bau::reicht(t, tiefe).is_some()).collect();
            lang
        };
        let grob = kann(&|t| t.kind == ToolKind::Schaftfraeser || t.kind == ToolKind::Torusfraeser);
        let mut fein = kann(&|t| t.kind == ToolKind::Kugelfraeser);
        if fein.is_empty() {
            let h = "Für glatte 3D-Flächen fehlt ein Kugelfräser, der tief genug kommt. Geschlichtet wird mit einem Schaftfräser – auf Schrägen bleiben feine Stufen. Kugelfräser in der Werkzeugliste anlegen und noch einmal starten.";
            if !b.hinweise.iter().any(|x| x == h) {
                b.hinweise.push(h.into());
            }
            fein = grob.clone();
        }
        let (Some(t1), Some(t2), t3) = super::relief::werkzeuge(netz.unwrap_or(0), &f.tris, &grob, &fein) else {
            b.hinweise.push(format!("3D-Fläche: kein Fräser reicht {} mm tief – ausgelassen.", fmt(tiefe)));
            continue;
        };
        // die Fräsermitte darf so weit über die Fläche hinaus, dass auch ihr Rand sauber wird
        let weit = (t1.diameter / 2.0 + 0.5).max(t2.diameter / 2.0 + 0.1);
        let namen = if flaechen.len() > 1 { format!(" {}", nr + 1) } else { String::new() };
        for g in groesser(&vec![f.form.clone()], weit) {
            let mut ks = g.iter().map(|r| {
                let k = b.kontur(von(r));
                zu3d.push(k);
                k
            });
            let Some(k) = ks.next() else { continue };
            let inseln: Vec<usize> = ks.collect();
            for (art, t) in [(OpKind::Schruppen3d, Some(t1)), (OpKind::Schlichten3d, Some(t2)), (OpKind::Schlichten3d, t3)] {
                let Some(t) = t else { continue };
                let mut o = Operation::new(art, t.id, vec![k]);
                o.name = format!("{}{namen}", art.label());
                o.islands = inseln.clone();
                o.z_top = z0;
                o.depth = tiefe;
                // waagrechte Flächen macht der Schaftfräser als Tasche
                o.ohne_eben = art == OpKind::Schlichten3d;
                if ops.last().map_or(false, |l| l.kind == OpKind::Schlichten3d && l.contours == o.contours) {
                    o.rest_tool = t2.id;
                    o.name += " – Reste";
                }
                ops.push(o);
            }
        }
    }
    for (k, c) in b.contours.iter_mut().enumerate() {
        if zu3d.contains(&k) {
            c.relief = relief(true);
        } else if aussen.contains(&k) {
            c.relief = relief(false);
        }
    }
    let mut p = Project { contours: b.contours, ops, tools: tools.to_vec(), settings: settings.clone(), stock: Some(w.rohteil.clone()), ..Default::default() };
    // ins Rohteil legen
    let lage = if w.lage_fest {
        let d = p.ops.iter().filter(|o| o.kind == OpKind::KonturAussen).filter_map(|o| p.tools.iter().find(|t| t.id == o.tool_id)).map(|t| t.diameter).fold(0.0, f64::max);
        let rand = aussen.iter().flat_map(|&i| p.contours[i].pts.iter()).map(|q| w.rohteil.margin(*q)).fold(f64::INFINITY, f64::min);
        if rand < -1e-6 {
            b.hinweise.insert(0, format!("Achtung: Die Zeichnung ragt {} mm über das Rohteil hinaus.", fmt(-rand)));
        } else if rand < d - 0.05 {
            b.hinweise.push(format!("Am Rand sind nur {} mm Platz, der Fräser hat Ø{}. Er läuft dort über das Rohteil hinaus – Spannmittel beachten.", fmt(rand), fmt(d)));
        }
        super::anordnen::Abb::schieben(P::new(0.0, 0.0))
    } else {
        einlegen(&mut p, &aussen, &w.rohteil, &mut b.hinweise)
    };
    analyze_nesting(&mut p.contours);
    p.ops = ordnen(&p);
    let prog = super::stand::abschnitt(0.4, 0.9, || cam::generate(&p));
    super::stand::text(|| "Ergebnis wird mit dem Teil verglichen".into());
    b.hinweise.extend(prog.errors.iter().map(|e| format!("Fehler: {e}")));
    b.hinweise.extend(prog.warnings.iter().filter(|w| w.contains("Nachbarteil")).map(|w| format!("Achtung: {w}")));
    let (zeit, mut fehlt, rest) = vergleichen(&p, &prog, &h, l, z0, w, &lage);
    b.hinweise.append(&mut fehlt);
    // von oben nicht erreichbar
    let hinten: f64 = l.tris.iter().filter(|t| hebt(t) < -1e-7 && (t[0][2] + t[1][2] + t[2][2]) / 3.0 > -l.dicke + 0.01).map(|t| -hebt(t) / 2.0).sum();
    if hinten > 0.5 {
        b.hinweise.push("Von unten ist auch etwas zu fräsen (Taschen, Fasen oder Hinterschnitte an der Rückseite). Das geht nur nach dem Umspannen und ist nicht im Programm.".into());
    }
    Ok((Ergebnis { minuten: zeit / 60.0, werkzeuge: laufweg::tool_changes(&p.ops), contours: p.contours, ops: p.ops, hinweise: b.hinweise }, rest))
}

/// ab diesem Durchmesser ist ein Kreis eine Tasche oder ein Durchbruch und kein Loch mehr
const GROSSER_KREIS: f64 = 20.0;

/// Durchbruch umfahren statt räumen: Fräser mit Zeit, wenn das bei halber Breite `ri` geht und schneller ist
fn umfahren(raeumen: &[(u32, f64)], tools: &[Tool], ri: f64, per: f64, tiefe: f64) -> Option<Vec<(u32, f64)>> {
    let k: Vec<(u32, f64)> = raeumen.iter().filter_map(|k| tools.iter().find(|t| t.id == k.0)).filter(|t| ri > 2.2 * t.diameter).map(|t| (t.id, per * (tiefe / t.stepdown.max(0.05)).ceil() / t.feed.max(1.0) * 60.0)).collect();
    let min = |v: &[(u32, f64)]| v.iter().map(|k| k.1).fold(f64::INFINITY, f64::min);
    // die Stege wegzuputzen kostet auch Zeit
    (min(&k) + 20.0 < min(raeumen)).then_some(k)
}
fn stege_setzen(o: &mut Operation, w: &Wunsch, per: f64, dicke: f64) {
    o.entry = Entry::Kontur;
    o.tabs = w.stege;
    o.tab_count = ((per / 90.0).round() as u32).clamp(2, 12);
    o.tab_height = o.tab_height.min(dicke * 0.4) + w.durch;
}

/// Reihenfolge mit den wenigsten Werkzeugwechseln. Vorher kommt nur, was wirklich vorher sein muss.
fn ordnen(p: &Project) -> Vec<Operation> {
    let o = &p.ops;
    let n = o.len();
    let bb: Vec<BBox> = o.iter().map(|o| super::anordnen::bbox_of(p, &o.contours.iter().copied().collect())).collect();
    let nah = |i: usize, j: usize| bb[i].min.x <= bb[j].max.x && bb[j].min.x <= bb[i].max.x && bb[i].min.y <= bb[j].max.y && bb[j].min.y <= bb[i].max.y;
    let muss = |i: usize, j: usize| -> bool {
        let (a, b) = (&o[i], &o[j]);
        let spaet = |o: &Operation| match o.kind {
            OpKind::KonturAussen => 3,
            OpKind::Fase | OpKind::Schlichten3d => 1,
            _ => 0,
        };
        // Außenkontur zuletzt, Fase nach dem, was sie berührt
        if spaet(b) == 3 && spaet(a) < 3 {
            return true;
        }
        if spaet(a) > spaet(b) {
            return false;
        }
        // 3D schruppen gleich nach dem Planen
        if a.kind == OpKind::Schruppen3d && b.kind != OpKind::Schruppen3d && nah(i, j) && b.z_top <= a.z_top + 1e-6 {
            return true;
        }
        if b.kind == OpKind::Schruppen3d && a.kind != OpKind::Schruppen3d && a.z_top <= b.z_top + 1e-6 {
            return false;
        }
        nah(i, j) && (b.z_top < a.z_top - 1e-6 || spaet(b) > spaet(a) || b.rest_tool != 0 && a.rest_tool == 0 && a.kind == b.kind && b.z_top <= a.z_top + 1e-6 || b.kind == OpKind::GewindeInnen && a.kind != b.kind && a.contours.iter().any(|c| b.contours.contains(c)))
    };
    let vor: Vec<Vec<usize>> = (0..n).map(|j| (0..n).filter(|&i| i != j && muss(i, j)).collect()).collect();
    // Suche über die Werkzeugfolge: mit einem Werkzeug immer alles machen, was schon geht
    let mut tools: Vec<u32> = o.iter().map(|o| o.tool_id).collect();
    tools.sort_unstable();
    tools.dedup();
    let voll = |fertig: &mut Vec<bool>, t: u32| -> Vec<usize> {
        let mut neu = Vec::new();
        while let Some(j) = (0..n).find(|&j| !fertig[j] && o[j].tool_id == t && vor[j].iter().all(|&i| fertig[i])) {
            fertig[j] = true;
            neu.push(j);
        }
        neu
    };
    let mut stand: Vec<(Vec<bool>, Vec<usize>)> = vec![(vec![false; n], Vec::new())];
    for _ in 0..n {
        let mut next: Vec<(Vec<bool>, Vec<usize>)> = Vec::new();
        for (f, l) in &stand {
            if l.len() == n {
                return l.iter().map(|&i| o[i].clone()).collect();
            }
            for &t in &tools {
                let mut g = f.clone();
                let neu = voll(&mut g, t);
                if !neu.is_empty() && !next.iter().any(|x| x.0 == g) {
                    let mut k = l.clone();
                    k.extend(neu);
                    next.push((g, k));
                }
            }
        }
        // die weitesten behalten
        next.sort_by_key(|x| std::cmp::Reverse(x.1.len()));
        next.truncate(3000);
        if next.is_empty() {
            break;
        }
        stand = next;
    }
    match stand.into_iter().find(|s| s.1.len() == n) {
        Some(s) => s.1.iter().map(|&i| o[i].clone()).collect(),
        None => laufweg::order_ops(p).iter().map(|&i| o[i].clone()).collect(),
    }
}

fn fmt(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').replace('.', ",")
}
fn masse(l: &[P]) -> String {
    let b = BBox::of(l);
    format!("{} × {}", fmt(b.max.x - b.min.x), fmt(b.max.y - b.min.y))
}

/// 45°-Fase oben an dieser Kante? Liefert (Breite, Höhe der Oberkante)
fn fase_an(l: &[P], innen: bool, h: &Hoehen) -> Option<(f64, f64)> {
    let w = LoopWalkerLite::neu(l);
    let gegen = area(l) > 0.0;
    let mut mass: Vec<(f64, f64)> = Vec::new();
    let n = 24;
    for k in 0..n {
        let (q, d) = w.at(w.per * (k as f64 + 0.37) / n as f64);
        // ins Material: bei der Außenkontur nach innen, beim Loch nach außen
        let links = d.left();
        let dir = if gegen != innen { links } else { links.mul(-1.0) };
        let hoch = |e: f64| {
            let p = q.add(dir.mul(e));
            h.bei(p.x, p.y)
        };
        let Some(h0) = hoch(0.03) else { continue };
        let mut e = 0.08;
        let mut vor = h0;
        while e < 12.0 {
            let Some(v) = hoch(e) else { break };
            if v < vor + 0.01 {
                break;
            }
            vor = v;
            e += 0.05;
        }
        let breite = vor - h0 + 0.03;
        if breite < 0.12 {
            mass.push((0.0, vor));
            continue;
        }
        // gerade Flanke unter 45°?
        let gut = [0.25, 0.5, 0.75].iter().all(|f| hoch(breite * f).map_or(false, |v| (v - (vor - breite * (1.0 - f))).abs() < 0.04 + 0.02 * breite));
        mass.push(if gut { (breite, vor) } else { (0.0, vor) });
    }
    let ja: Vec<&(f64, f64)> = mass.iter().filter(|m| m.0 > 0.0).collect();
    if ja.len() * 10 < mass.len() * 8 || ja.is_empty() {
        return None;
    }
    let mut b: Vec<f64> = ja.iter().map(|m| m.0).collect();
    b.sort_by(f64::total_cmp);
    let breite = b[b.len() / 2];
    let oben = ja.iter().map(|m| m.1).fold(f64::NEG_INFINITY, f64::max);
    ja.iter().all(|m| (m.0 - breite).abs() < 0.08 && (m.1 - oben).abs() < 0.02).then_some(((breite * 50.0).round() / 50.0, oben))
}

/// Punkt und Richtung auf einem geschlossenen Zug
struct LoopWalkerLite<'a> {
    l: &'a [P],
    per: f64,
}
impl<'a> LoopWalkerLite<'a> {
    fn neu(l: &'a [P]) -> Self {
        LoopWalkerLite { l, per: perimeter(l, true) }
    }
    fn at(&self, s: f64) -> (P, P) {
        let mut s = s.rem_euclid(self.per.max(1e-9));
        for k in 0..self.l.len() {
            let (a, b) = (self.l[k], self.l[(k + 1) % self.l.len()]);
            let d = a.dist(b);
            if s <= d && d > 1e-12 {
                return (a.lerp(b, s / d), b.sub(a).norm());
            }
            s -= d;
        }
        (self.l[0], P::new(1.0, 0.0))
    }
}

/// Drehung und Verschiebung aller Konturen ins Rohteil: vorne links mit Platz für den Fräser, in der günstigeren Lage
fn einlegen(p: &mut Project, aussen: &[usize], r: &Rohteil, hin: &mut Vec<String>) -> super::anordnen::Abb {
    use super::anordnen::Abb;
    let teil: Vec<P> = aussen.iter().flat_map(|&i| p.contours[i].pts.iter().copied()).collect();
    let teil = if teil.is_empty() { p.contours.iter().flat_map(|c| c.pts.iter().copied()).collect() } else { teil };
    let d = p.ops.iter().filter(|o| o.kind == OpKind::KonturAussen).filter_map(|o| p.tools.iter().find(|t| t.id == o.tool_id)).map(|t| t.diameter).fold(0.0, f64::max);
    let platz = d + 1.0;
    let b = r.bbox();
    let mut best: Option<((i32, f64), Abb)> = None;
    for g in [0.0, 90.0, 45.0, 30.0, 60.0, 15.0, 75.0] {
        let m = Abb::drehen(g, P::new(0.0, 0.0));
        let bb = BBox::of(&teil.iter().map(|q| m.p(*q)).collect::<Vec<_>>());
        let (bw, bh) = (bb.max.x - bb.min.x, bb.max.y - bb.min.y);
        let (fx, fy) = (r.w - bw, r.h - bh);
        // Rand: so viel wie der Fräser braucht, sonst mittig
        let (ox, oy) = if r.rund { (r.c.x - bw / 2.0, r.c.y - bh / 2.0) } else { (b.min.x + platz.min(fx / 2.0), b.min.y + platz.min(fy / 2.0)) };
        let mut m2 = m;
        m2.t = P::new(ox - bb.min.x, oy - bb.min.y);
        let rand = teil.iter().map(|q| r.margin(m2.p(*q))).fold(f64::INFINITY, f64::min);
        let stufe = if rand >= platz - 0.05 { 0 } else if rand >= -1e-6 { 1 } else { 2 };
        // so viel Platte wie möglich am Stück übrig lassen; schräg nur, wenn es sonst nicht passt
        let rest = -(fx.max(0.0) * r.h).max(fy.max(0.0) * r.w) + if g % 90.0 != 0.0 { 1e9 } else { 0.0 } + if stufe == 2 { -rand * 1e12 } else { 0.0 } + g * 1e-6;
        if best.as_ref().map_or(true, |b| (stufe, rest) < b.0) {
            best = Some(((stufe, rest), m2));
        }
    }
    let ((stufe, _), m) = best.unwrap();
    if stufe == 2 {
        hin.insert(0, "Achtung: Das Teil passt nicht ganz aufs Rohteil. Maße prüfen.".into());
    } else if stufe == 1 {
        hin.push(format!("Am Rand ist weniger Platz als der Fräser braucht ({} mm). Der Fräser läuft dort über das Rohteil hinaus – Spannmittel beachten.", fmt(platz)));
    }
    let alle = (0..p.contours.len()).collect();
    super::anordnen::anwenden(p, &alle, m);
    m
}

/// Fertiges Programm simulieren und mit dem 3D-Teil vergleichen
fn vergleichen(p: &Project, prog: &cam::Program, h: &Hoehen, l: &Liegend, z0: f64, w: &Wunsch, lage: &super::anordnen::Abb) -> (f64, Vec<String>, Vec<(P, f64)>) {
    let mut hin = Vec::new();
    let (segs, zeit) = cam::timed(&prog.moves, P3::new(0.0, 0.0, p.settings.safe_z), p.settings.rapid_feed);
    let mut bb = p.part_bbox();
    if !bb.is_valid() || segs.is_empty() {
        return (zeit, hin, Vec::new());
    }
    bb.add(P::new(bb.min.x - 1.0, bb.min.y - 1.0));
    bb.add(P::new(bb.max.x + 1.0, bb.max.y + 1.0));
    let span = (bb.max.x - bb.min.x).max(bb.max.y - bb.min.y);
    let mut hm = cam::HeightMap::with_res(bb, 0.0, z0 - l.dicke - w.durch.max(0.05), (span / 0.1).clamp(200.0, 900.0));
    // Eilgang nie durch stehendes Material
    let mut crash: Option<P3> = None;
    for s in segs.iter().filter(|s| s.rapid && s.a.z.min(s.b.z) < -1e-6 && s.a.xy().dist(s.b.xy()) > 1e-6) {
        hm.advance(&segs, s.t0);
        let r = s.tool.as_ref().map_or(1.0, |t| t.diameter / 2.0) - 2.0 * hm.cell;
        let n = (s.a.dist(s.b) / 0.7).ceil().max(1.0) as usize;
        for k in 0..=n {
            let f = k as f64 / n as f64;
            let (q, z) = (s.a.xy().lerp(s.b.xy(), f), s.a.z + (s.b.z - s.a.z) * f);
            for a in 0..12 {
                let c = P::polar(q, r.max(0.0), a as f64 * std::f64::consts::PI / 6.0);
                let (i, j) = ((c.x - hm.x0) / hm.cell, (c.y - hm.y0) / hm.cell);
                if i >= 0.0 && j >= 0.0 && (i as usize) < hm.nx && (j as usize) < hm.ny && hm.h[j as usize * hm.nx + i as usize] as f64 > z + 0.06 {
                    crash.get_or_insert(P3::new(q.x, q.y, z));
                }
            }
        }
    }
    if let Some(c) = crash {
        hin.push(format!("Achtung: Eilgang durch Material bei X {} Y {} Z {}. Programm so nicht fahren!", fmt(c.x), fmt(c.y), fmt(c.z)));
    }
    hm.advance(&segs, zeit + 1.0);
    // zurück ins Teil
    let det = lage.m[0] * lage.m[3] - lage.m[1] * lage.m[2];
    let rueck = |q: P| {
        let d = q.sub(lage.t);
        P::new((lage.m[3] * d.x - lage.m[1] * d.y) / det, (-lage.m[2] * d.x + lage.m[0] * d.y) / det)
    };
    let (nx, ny) = (hm.nx, hm.ny);
    let soll: Vec<Option<f64>> = (0..nx * ny).map(|k| rueck(P::new(hm.x0 + ((k % nx) as f64 + 0.5) * hm.cell, hm.y0 + ((k / nx) as f64 + 0.5) * hm.cell))).map(|q| h.bei(q.x, q.y).map(|z| z + z0)).collect();
    // Gewindegänge schneiden mit Absicht in die Wand
    let gew: Vec<(P, f64)> = p.ops.iter().filter(|o| o.kind == OpKind::GewindeInnen).flat_map(|o| o.contours.iter().map(move |&c| (c, o.thread.major / 2.0 + 0.3))).filter_map(|(c, r)| p.contours.get(c).map(|c| (c.center(), r))).collect();
    // 1 = zu tief, 2 = zu viel stehen geblieben
    let mut art = vec![0u8; nx * ny];
    for j in 2..ny.saturating_sub(2) {
        for i in 2..nx.saturating_sub(2) {
            let k = j * nx + i;
            let (mut lo, mut hi, mut aussen) = (f64::INFINITY, f64::NEG_INFINITY, false);
            for b in j - 2..=j + 2 {
                for a in i - 2..=i + 2 {
                    match soll[b * nx + a] {
                        Some(z) => {
                            lo = lo.min(z);
                            hi = hi.max(z);
                        }
                        None => aussen = true,
                    }
                }
            }
            let ist = hm.h[k] as f64;
            let im_gewinde = || gew.iter().any(|g| g.0.dist(P::new(hm.x0 + (i as f64 + 0.5) * hm.cell, hm.y0 + (j as f64 + 0.5) * hm.cell)) < g.1);
            if soll[k].is_some() && !aussen && ist < lo - 0.08 && !im_gewinde() {
                art[k] = 1;
            } else if soll[k].is_some() && ist > hi + 0.08 {
                art[k] = 2;
            }
        }
    }
    let mut seen = vec![false; nx * ny];
    let mut reste: Vec<(u8, f64, f64, P)> = Vec::new();
    let mut stellen: Vec<(P, f64)> = Vec::new();
    for s in 0..nx * ny {
        if art[s] == 0 || seen[s] {
            continue;
        }
        let mut st = vec![s];
        let mut teil = Vec::new();
        seen[s] = true;
        let (mut n, mut max, mut schlimm) = (0usize, 0.0f64, s);
        while let Some(k) = st.pop() {
            n += 1;
            teil.push(k);
let d = (hm.h[k] as f64 - soll[k].unwrap_or(0.0)).abs();
            if d > max {
                (max, schlimm) = (d, k);
            }
            for q in [k.wrapping_sub(1), k + 1, k.wrapping_sub(nx), k + nx] {
                if q < nx * ny && !seen[q] && art[q] == art[s] {
                    seen[q] = true;
                    st.push(q);
                }
            }
        }
        let a = n as f64 * hm.cell * hm.cell;
        if a > 1.0 && art[s] == 2 {
            stellen.extend(teil.iter().map(|k| (rueck(P::new(hm.x0 + ((k % nx) as f64 + 0.5) * hm.cell, hm.y0 + ((k / nx) as f64 + 0.5) * hm.cell)), hm.cell * hm.cell)));
        }
        if a > 0.25 {
            reste.push((art[s], a, max, P::new(hm.x0 + ((schlimm % nx) as f64 + 0.5) * hm.cell, hm.y0 + ((schlimm / nx) as f64 + 0.5) * hm.cell)));
        }
    }
    reste.sort_by(|p, q| q.1.total_cmp(&p.1));
    let zero = p.zero_xyz().0;
    let ort = |r: &(u8, f64, f64, P)| format!("X {} Y {}", fmt(r.3.x - zero.x), fmt(r.3.y - zero.y));
    let zu_tief: Vec<_> = reste.iter().filter(|r| r.0 == 1).collect();
    if let Some(r) = zu_tief.first() {
        hin.push(format!("Achtung: An {} Stellen wird ins Teil gefräst, am stärksten bei {} ({} mm zu tief). Bitte in der Simulation prüfen.", zu_tief.len(), ort(r), fmt(r.2)));
    }
    let steht: Vec<_> = reste.iter().filter(|r| r.0 == 2).collect();
    let klein = steht.iter().filter(|r| r.1 < 6.0).count();
    if klein > 0 {
        hin.push(format!("In {} Ecken bleibt etwas stehen, weil der Fräser rund ist (scharfe Innenecken gehen nicht). Bei Bedarf einen kleineren Fräser in die Werkzeugliste aufnehmen.", klein));
    }
    for r in steht.iter().filter(|r| r.1 >= 6.0).take(5) {
        hin.push(format!("Nicht fertig bei {}: {} mm² bleiben bis zu {} mm zu hoch (Rundung, Schräge oder Freiform – bitte von Hand ergänzen).", ort(r), r.1.round(), fmt(r.2)));
    }
    (zeit, hin, stellen)
}
