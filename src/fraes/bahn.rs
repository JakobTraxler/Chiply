//! Fläche, die der Fräser in der Draufsicht wirklich abträgt (wie in Estlcam): jede Bahn in voller Breite
//! mit runden Enden, dahinter in Rot der Teil einer Tasche, den der Fräser nicht erreicht.

use super::cam::{PreviewSeg, P3};
use super::geom::*;
use super::model::*;
use egui::{Color32, Pos2, Rect};
use std::collections::HashSet;

/// Punkt = Mitte + Richtung · Radius; der Radius bekommt beim Zeichnen den Rand in Pixeln dazu
#[derive(Clone, Copy)]
struct V {
    c: [f32; 2],
    n: [f32; 2],
    r: f32,
}

#[derive(Default)]
struct Net {
    v: Vec<V>,
    i: Vec<u32>,
    /// Umriss mit Fräserradius
    lo: [f32; 2],
    hi: [f32; 2],
}

impl Net {
    fn add(&mut self, c: P, n: P, r: f64) -> u32 {
        self.v.push(V { c: [c.x as f32, c.y as f32], n: [n.x as f32, n.y as f32], r: r as f32 });
        self.v.len() as u32 - 1
    }
    /// Kreisausschnitt um c vom Winkel a über den Winkel w
    fn fan(&mut self, c: P, r: f64, a: f64, w: f64) {
        let n = ((w.abs() / 0.2).ceil() as usize).max(1);
        let m = self.add(c, P::new(0.0, 0.0), 0.0);
        for k in 0..=n {
            let t = a + w * k as f64 / n as f64;
            let v = self.add(c, P::new(t.cos(), t.sin()), r);
            if k > 0 {
                self.i.extend([m, v - 1, v]);
            }
        }
    }
    fn paint(&self, p: &egui::Painter, o: Pos2, s: f32, edge: f32, col: Color32) {
        if self.i.is_empty() {
            return;
        }
        let mut m = egui::Mesh::default();
        self.add_to(&mut m, o, s, edge, col);
        p.add(egui::Shape::mesh(m));
    }
    fn add_to(&self, m: &mut egui::Mesh, o: Pos2, s: f32, edge: f32, col: Color32) {
        let base = m.vertices.len() as u32;
        m.vertices.extend(self.v.iter().map(|v| {
            let r = v.r * s + edge;
            egui::epaint::Vertex { pos: Pos2::new(o.x + v.c[0] * s + v.n[0] * r, o.y - v.c[1] * s - v.n[1] * r), uv: egui::epaint::WHITE_UV, color: col }
        }));
        m.indices.extend(self.i.iter().map(|i| i + base));
    }
}

/// Linienzug in voller Breite: runde Enden, flache Knicke mit gemeinsamen Punkten, scharfe Ecken abgerundet
fn zug(nets: &mut Vec<Net>, path: &mut Vec<(P, f64)>) {
    let full = std::mem::take(path);
    // Zwischenpunkte weglassen, die weniger als 0,01 mm ausmachen
    let mut p: Vec<(P, f64)> = Vec::with_capacity(full.len());
    let mut from = 0;
    for k in 0..full.len() {
        if k > 0 && k + 1 < full.len() && k - from < 12 {
            let (a, b) = (full[from], full[k + 1]);
            let flat = (from + 1..=k).all(|m| dist_point_seg(full[m].0, a.0, b.0) < 0.01 && (full[m].1 - a.1).abs() < 0.005 && (b.1 - a.1).abs() < 0.005);
            if flat || full[k].0.dist(full[from].0) < 1e-6 {
                continue;
            }
        }
        p.push(full[k]);
        from = k;
    }
    let Some(&first) = p.first() else { return };
    let mut net = Net::default();
    let tau = std::f64::consts::TAU;
    let half = std::f64::consts::FRAC_PI_2;
    let mut last: Option<(P, u32, u32, f64)> = None; // Richtung, linker und rechter Punkt, Radius
    for w in p.windows(2) {
        let ((a, ra), (e, rb)) = (w[0], w[1]);
        let d = e.sub(a);
        let len = d.len();
        if len < 1e-6 {
            continue;
        }
        let d = P::new(d.x / len, d.y / len);
        let n = P::new(-d.y, d.x);
        let m = P::new(-n.x, -n.y);
        let (l, r) = match last {
            None => {
                net.fan(a, ra, d.y.atan2(d.x) + half, std::f64::consts::PI);
                (net.add(a, n, ra), net.add(a, m, ra))
            }
            Some((d0, l0, r0, rr)) => {
                let turn = (d0.x * d.y - d0.y * d.x).atan2(d0.x * d.x + d0.y * d.y);
                if turn.abs() < 0.15 {
                    // flacher Knick: beide Stücke teilen sich die Randpunkte auf der Winkelhalbierenden
                    let k = 1.0 / (turn / 2.0).cos();
                    let h = P::polar(P::new(0.0, 0.0), k, d0.y.atan2(d0.x) + turn / 2.0 + half);
                    for (i, h) in [(l0, h), (r0, P::new(-h.x, -h.y))] {
                        net.v[i as usize].n = [h.x as f32, h.y as f32];
                    }
                    (l0, r0)
                } else {
                    net.fan(a, rr.max(ra), d0.y.atan2(d0.x) - half * turn.signum(), turn);
                    (net.add(a, n, ra), net.add(a, m, ra))
                }
            }
        };
        let (l1, r1) = (net.add(e, n, rb), net.add(e, m, rb));
        net.i.extend([l, l1, r1, l, r1, r]);
        last = Some((d, l1, r1, rb));
    }
    match last {
        Some((d, _, _, r)) => net.fan(p[p.len() - 1].0, r, d.y.atan2(d.x) - half, std::f64::consts::PI),
        None => net.fan(first.0, p.iter().map(|q| q.1).fold(0.0, f64::max), 0.0, tau),
    }
    (net.lo, net.hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for (q, r) in &p {
        for (k, v) in [q.x, q.y].into_iter().enumerate() {
            net.lo[k] = net.lo[k].min((v - r) as f32);
            net.hi[k] = net.hi[k].max((v + r) as f32);
        }
    }
    nets.push(net);
}

#[derive(Default)]
pub struct Bahn {
    rest: Net,
    ops: Vec<(Vec<Net>, [u8; 3])>,
}

/// Farbe auf den Zeichnungsgrund gemischt (hell und dunkel getrennt, wird von theme.rs nicht umgerechnet)
fn mix(c: [u8; 3], f: f32) -> Color32 {
    let bg: [f32; 3] = if crate::theme::is_light() { [250.0, 251.0, 253.0] } else { [24.0, 26.0, 30.0] };
    let m = |k: usize| (bg[k] + (c[k] as f32 - bg[k]) * f) as u8;
    Color32::from_rgb(m(0), m(1), m(2))
}

/// halbe Schnittbreite auf der Oberfläche (V-Stichel: je nach Tiefe)
fn half_width(t: &Tool, below: f64) -> f64 {
    let r = t.diameter / 2.0;
    if t.kind.is_vbit() {
        (t.tip_d.max(0.0) / 2.0 + below.max(0.0) * (t.angle.clamp(1.0, 179.0) / 2.0).to_radians().tan()).min(r)
    } else {
        r
    }
}

impl Bahn {
    #[cfg(test)]
    pub fn groesse(&self) -> (usize, usize) {
        (self.ops.iter().map(|o| o.0.len()).sum(), self.ops.iter().flat_map(|o| o.0.iter()).map(|n| n.v.len()).sum())
    }
    pub fn new(p: &Project, segs: &[PreviewSeg]) -> Self {
        let mut b = Bahn::default();
        for op in p.ops.iter().filter(|o| o.enabled) {
            if op.kind == OpKind::Tasche {
                for (ci, isl) in pocket_areas(p, op) {
                    let rings: Vec<&[P]> = std::iter::once(ci).chain(isl).map(|i| p.contours[i].pts.as_slice()).collect();
                    fill(&mut b.rest, &rings);
                }
            }
        }
        for (oi, op) in p.ops.iter().enumerate() {
            let mut nets: Vec<Net> = Vec::new();
            if let Some(t) = p.tool(op.tool_id).filter(|_| op.enabled) {
                // Durchgänge in verschiedenen Tiefen liegen übereinander: jede Strecke nur einmal
                let mut seen: HashSet<[i64; 6]> = HashSet::new();
                let mut path: Vec<(P, f64)> = Vec::new();
                for s in segs.iter().filter(|s| !s.rapid && s.op == Some(oi)) {
                    let w = |q: &P3| half_width(t, op.z_top - q.z);
                    let (a, e) = (s.a.xy(), s.b.xy());
                    let q = |v: f64| (v * 500.0).round() as i64;
                    let (ra, rb) = (w(&s.a), w(&s.b));
                    if s.a.z.min(s.b.z) >= op.z_top - 1e-6 || !seen.insert([q(a.x), q(a.y), q(e.x), q(e.y), q(ra), q(rb)]) {
                        zug(&mut nets, &mut path);
                        continue;
                    }
                    if path.last().map_or(false, |l| l.0.dist(a) > 1e-6) || path.len() > 2000 {
                        zug(&mut nets, &mut path);
                    }
                    if path.is_empty() {
                        path.push((a, ra));
                    }
                    path.push((e, rb));
                }
                zug(&mut nets, &mut path);
            }
            b.ops.push((nets, op.kind.color()));
        }
        b
    }

    /// `wahl`: gewählte Bearbeitung – sie leuchtet, die anderen treten zurück
    pub fn paint(&self, p: &egui::Painter, o: Pos2, s: f32, wahl: Option<usize>) {
        let r = p.clip_rect().shrink(0.25);
        crate::theme::protect_clip(r);
        let p = &p.with_clip_rect(r);
        self.rest.paint(p, o, s, 0.0, mix([255, 60, 60], 0.75));
        let folge = (0..self.ops.len()).filter(|i| Some(*i) != wahl).chain(wahl.filter(|w| *w < self.ops.len()));
        for i in folge {
            let (nets, c) = &self.ops[i];
            let stark = match wahl {
                None => [(1.2, 0.95), (0.0, 0.38)],
                Some(w) if w == i => [(2.6, 1.0), (0.0, 0.62)],
                Some(_) => [(1.0, 0.36), (0.0, 0.14)],
            };
            // nur was im Bild liegt, und alles in einem Netz
            let vis: Vec<&Net> = nets.iter().filter(|n| Rect::from_two_pos(Pos2::new(o.x + n.lo[0] * s, o.y - n.lo[1] * s), Pos2::new(o.x + n.hi[0] * s, o.y - n.hi[1] * s)).expand(2.0).intersects(r)).collect();
            for (edge, f) in stark {
                let mut m = egui::Mesh::default();
                for n in &vis {
                    n.add_to(&mut m, o, s, edge, mix(*c, f));
                }
                if !m.is_empty() {
                    p.add(egui::Shape::mesh(m));
                }
            }
        }
    }
}

/// Fläche mit Löchern (gerade/ungerade) in Trapeze zerlegen
fn fill(net: &mut Net, rings: &[&[P]]) {
    let mut ys: Vec<f64> = rings.iter().flat_map(|r| r.iter().map(|p| p.y)).collect();
    if ys.len() > 6000 {
        return;
    }
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let z = P::new(0.0, 0.0);
    for w in ys.windows(2) {
        let (y0, y1) = (w[0], w[1]);
        let ym = 0.5 * (y0 + y1);
        let mut xs: Vec<(f64, f64, f64)> = Vec::new();
        for r in rings {
            for k in 0..r.len() {
                let (a, b) = (r[k], r[(k + 1) % r.len()]);
                if (a.y > ym) != (b.y > ym) {
                    let x = |y: f64| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y);
                    xs.push((x(ym), x(y0), x(y1)));
                }
            }
        }
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for c in xs.chunks_exact(2) {
            let k = net.add(P::new(c[0].1, y0), z, 0.0);
            net.add(P::new(c[1].1, y0), z, 0.0);
            net.add(P::new(c[1].2, y1), z, 0.0);
            net.add(P::new(c[0].2, y1), z, 0.0);
            net.i.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
        }
    }
}

/// Fläche der Dreiecke ohne Überlappung (Trapeze)
#[test]
fn fill_has_right_area() {
    let sq = |x: f64, y: f64, s: f64| vec![P::new(x, y), P::new(x + s, y), P::new(x + s, y + s), P::new(x, y + s)];
    let l = vec![P::new(0.0, 0.0), P::new(20.0, 0.0), P::new(20.0, 8.0), P::new(9.0, 12.0), P::new(5.0, 20.0), P::new(0.0, 20.0)];
    let hole = sq(2.0, 2.0, 4.0);
    let mut n = Net::default();
    fill(&mut n, &[&l, &hole]);
    let a: f64 = n.i.chunks(3).map(|t| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|k| n.v[k as usize].c);
        (((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0).abs() as f64
    }).sum();
    assert!((a - (area(&l).abs() - 16.0)).abs() < 1e-3, "{}", a);
}

/// Dreiecke einer Fläche mit Löchern (für die Symbole)
pub fn triangles(rings: &[&[P]]) -> Vec<[f32; 2]> {
    let mut n = Net::default();
    fill(&mut n, rings);
    n.i.iter().map(|&k| n.v[k as usize].c).collect()
}
