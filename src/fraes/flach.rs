//! Fräsbahnen für die Anzeige vorbereiten: Bei tausenden Löchern liegen Durchgänge vieler Tiefen genau
//! übereinander. Für die Draufsicht zählt jede Strecke nur einmal, gezeichnet wird nur, was im Bild ist,
//! und nur so fein, wie es der Bildschirm zeigen kann.

use super::cam::{TimedSeg, P3};
use super::geom::*;
use egui::{Color32, Pos2, Rect, Shape, Stroke};
use std::collections::HashSet;

/// zusammenhängender Linienzug in der Draufsicht (Punkte relativ zu `Flach::base`)
struct Zug {
    pts: Vec<[f32; 2]>,
    /// Zeit in Sekunden an jedem Punkt
    t: Vec<f32>,
    rapid: bool,
    op: Option<usize>,
    lo: [f32; 2],
    hi: [f32; 2],
}

#[derive(Default)]
pub struct Flach {
    pub base: P,
    zuege: Vec<Zug>,
}

impl Flach {
    pub fn new(segs: &[TimedSeg]) -> Self {
        let mut f = Flach { base: segs.first().map_or(P::new(0.0, 0.0), |s| s.a.xy()), zuege: Vec::new() };
        let mut seen: HashSet<([i64; 4], Option<usize>, bool)> = HashSet::new();
        let q = |v: f64| (v * 500.0).round() as i64;
        let rel = |p: &P3| [(p.x - f.base.x) as f32, (p.y - f.base.y) as f32];
        let mut open = false;
        let mut end = P3::new(f64::NAN, 0.0, 0.0);
        for s in segs {
            if (s.a.x - s.b.x).abs() + (s.a.y - s.b.y).abs() < 1e-6 {
                // nur auf oder ab
                if open {
                    end = s.b;
                }
                continue;
            }
            if !seen.insert(([q(s.a.x), q(s.a.y), q(s.b.x), q(s.b.y)], s.op, s.rapid)) {
                open = false;
                continue;
            }
            let (a, b) = (rel(&s.a), rel(&s.b));
            let go_on = open && end.xy().dist(s.a.xy()) < 1e-6 && f.zuege.last().map_or(false, |z| z.rapid == s.rapid && z.op == s.op && z.pts.len() < 1000);
            if !go_on {
                f.zuege.push(Zug { pts: vec![a], t: vec![s.t0 as f32], rapid: s.rapid, op: s.op, lo: a, hi: a });
            }
            let z = f.zuege.last_mut().unwrap();
            z.pts.push(b);
            z.t.push((s.t0 + s.dur) as f32);
            for k in 0..2 {
                z.lo[k] = z.lo[k].min(b[k]);
                z.hi[k] = z.hi[k].max(b[k]);
            }
            open = true;
            end = s.b;
        }
        f
    }

    /// Anzahl der Linienzüge und Punkte
    #[cfg(test)]
    pub fn size(&self) -> (usize, usize) {
        (self.zuege.len(), self.zuege.iter().map(|z| z.pts.len()).sum())
    }

    /// `o` = Bildschirmpunkt von `base`, `s` = Pixel je mm, `until` = nur bis zu dieser Zeit
    pub fn shapes(&self, clip: Rect, o: Pos2, s: f64, until: Option<f64>, style: &dyn Fn(bool, Option<usize>) -> Option<Strich>) -> Vec<Shape> {
        let mut out = Vec::new();
        let clip = clip.expand(3.0);
        let at = |p: &[f32; 2]| Pos2::new((o.x as f64 + p[0] as f64 * s) as f32, (o.y as f64 - p[1] as f64 * s) as f32);
        let end = until.map(|t| t as f32);
        let mut last_style = None;
        let vis = |z: &Zug| Rect::from_two_pos(at(&z.lo), at(&z.hi)).intersects(clip);
        // sehr viele Eilgänge im Bild: durchgezogen, einzelne Striche sieht man dann ohnehin nicht
        let solid = self.zuege.iter().filter(|z| z.rapid && vis(z)).count() > 600;
        for z in &self.zuege {
            if end.map_or(false, |t| z.t[0] > t) {
                break;
            }
            if !vis(z) {
                continue;
            }
            let key = (z.rapid, z.op);
            let st = match last_style {
                Some((k, st)) if k == key => st,
                _ => {
                    let st = style(z.rapid, z.op);
                    last_style = Some((key, st));
                    st
                }
            };
            let Some(st) = st else { continue };
            let n = end.map_or(z.pts.len(), |t| z.t.partition_point(|&x| x <= t));
            let mut pts: Vec<Pos2> = thin(z.pts[..n].iter().map(at));
            if let (Some(t), true) = (end, n < z.pts.len() && n > 0) {
                let f = (t - z.t[n - 1]) / (z.t[n] - z.t[n - 1]).max(1e-9);
                let (a, b) = (at(&z.pts[n - 1]), at(&z.pts[n]));
                pts.push(a + (b - a) * f.clamp(0.0, 1.0));
            }
            if pts.len() < 2 {
                continue;
            }
            if st.dash && !solid {
                for w in pts.windows(2) {
                    if let Some(c) = clip_line(w[0], w[1], clip) {
                        out.extend(Shape::dashed_line(&c, st.stroke, 4.0, 4.0));
                    }
                }
            } else {
                out.push(Shape::line(pts, st.stroke));
            }
        }
        out
    }
}

#[derive(Clone, Copy)]
pub struct Strich {
    pub stroke: Stroke,
    pub dash: bool,
}

impl Strich {
    pub fn new(w: f32, c: Color32, dash: bool) -> Self {
        Strich { stroke: Stroke::new(w, c), dash }
    }
}

/// Punkte weglassen, die näher als ein halber Bildpunkt am vorigen liegen (Anfang und Ende bleiben)
pub fn thin(it: impl Iterator<Item = Pos2>) -> Vec<Pos2> {
    let mut v: Vec<Pos2> = Vec::with_capacity(it.size_hint().0.min(64));
    let mut skipped = None;
    for p in it {
        match v.last() {
            Some(l) if (l.x - p.x).abs() + (l.y - p.y).abs() < 1.0 => skipped = Some(p),
            _ => {
                v.push(p);
                skipped = None;
            }
        }
    }
    v.extend(skipped);
    v
}

/// Strecke auf das Rechteck kürzen
fn clip_line(a: Pos2, b: Pos2, r: Rect) -> Option<[Pos2; 2]> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-d.x, a.x - r.min.x), (d.x, r.max.x - a.x), (-d.y, a.y - r.min.y), (d.y, r.max.y - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    (t0 < t1).then(|| [a + d * t0, a + d * t1])
}

/// Strecke im Raum für die 3D-Ansicht
#[derive(Clone, Copy)]
pub struct Strecke {
    pub a: P3,
    pub b: P3,
    pub t0: f64,
    pub dur: f64,
    pub rapid: bool,
    pub op: Option<usize>,
}

/// Bahnen für 3D: Punkte auf (fast) gerader Linie zusammenfassen, bei sehr vielen Bewegungen gröber
pub fn strecken(segs: &[TimedSeg]) -> Vec<Strecke> {
    let tol = match segs.len() {
        0..=100_000 => 0.005,
        100_001..=400_000 => 0.03,
        _ => 0.08,
    };
    let dist = |p: P3, a: P3, b: P3| {
        let (d, e) = ([b.x - a.x, b.y - a.y, b.z - a.z], [p.x - a.x, p.y - a.y, p.z - a.z]);
        let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let t = if l2 > 1e-18 { ((e[0] * d[0] + e[1] * d[1] + e[2] * d[2]) / l2).clamp(0.0, 1.0) } else { 0.0 };
        P3::new(a.x + d[0] * t, a.y + d[1] * t, a.z + d[2] * t).dist(p)
    };
    let mut out: Vec<Strecke> = Vec::new();
    let mut mid: Vec<P3> = Vec::new();
    for s in segs {
        if s.a.dist(s.b) < 1e-9 {
            continue;
        }
        if let Some(l) = out.last_mut() {
            if l.rapid == s.rapid && l.op == s.op && mid.len() < 24 && l.b.dist(s.a) < 1e-9 {
                mid.push(l.b);
                if mid.iter().all(|p| dist(*p, l.a, s.b) < tol) {
                    l.b = s.b;
                    l.dur = s.t0 + s.dur - l.t0;
                    continue;
                }
            }
        }
        mid.clear();
        out.push(Strecke { a: s.a, b: s.b, t0: s.t0, dur: s.dur, rapid: s.rapid, op: s.op });
    }
    out
}

#[test]
fn flach_zeigt_jede_strecke_einmal() {
    let mut segs = Vec::new();
    let mut t = 0.0;
    let c = P::new(12000.0, -8000.0);
    for layer in 0..5 {
        let z = -(layer as f64);
        let pts: Vec<P3> = (0..=100).map(|k| P::polar(c, 5.0, (k % 100) as f64 * std::f64::consts::TAU / 100.0)).map(|p| P3::new(p.x, p.y, z)).collect();
        for w in pts.windows(2) {
            segs.push(TimedSeg { a: w[0], b: w[1], rapid: false, t0: t, dur: 1.0, tool: None, op: Some(0) });
            t += 1.0;
        }
    }
    let f = Flach::new(&segs);
    assert_eq!(f.size(), (1, 101));
    let st = |_: bool, _: Option<usize>| Some(Strich::new(1.0, Color32::WHITE, false));
    let clip = Rect::from_center_size(Pos2::ZERO, egui::vec2(400.0, 400.0));
    let n = |v: Vec<Shape>| v.iter().map(|s| if let Shape::Path(p) = s { p.points.len() } else { 0 }).sum::<usize>();
    // groß: alle Punkte, klein: wenige, außerhalb: nichts, halbe Zeit: halber Kreis
    assert_eq!(n(f.shapes(clip, Pos2::ZERO, 20.0, None, &st)), 101);
    assert!(n(f.shapes(clip, Pos2::ZERO, 0.5, None, &st)) < 25);
    assert!(f.shapes(clip, Pos2::new(5000.0, 0.0), 20.0, None, &st).is_empty());
    assert_eq!(n(f.shapes(clip, Pos2::ZERO, 20.0, Some(50.5), &st)), 52);
    // 3D: Länge und Ende bleiben, Abweichung klein
    let s3 = strecken(&segs);
    assert!(s3.len() <= segs.len());
    let line: Vec<TimedSeg> = (0..20).map(|k| TimedSeg { a: P3::new(k as f64, 0.0, 0.0), b: P3::new(k as f64 + 1.0, 0.0, 0.0), rapid: false, t0: k as f64, dur: 1.0, tool: None, op: Some(0) }).collect();
    let one = strecken(&line);
    assert!(one.len() == 1 && one[0].b.x == 20.0 && one[0].dur == 20.0);
    assert!(s3.windows(2).all(|w| w[0].t0 + w[0].dur <= w[1].t0 + 1e-9));
    assert_eq!(clip_line(Pos2::new(-1000.0, 0.0), Pos2::new(1000.0, 0.0), clip), Some([Pos2::new(-200.0, 0.0), Pos2::new(200.0, 0.0)]));
}
