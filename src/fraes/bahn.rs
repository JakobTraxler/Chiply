//! Fläche, die der Fräser in der Draufsicht wirklich abträgt (wie in Estlcam): jede Bahn in voller Breite
//! mit runden Enden, dahinter in Rot der Teil einer Tasche, den der Fräser nicht erreicht.

use super::cam::{PreviewSeg, P3};
use super::geom::*;
use super::model::*;
use egui::{Color32, Pos2};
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
        m.vertices = self
            .v
            .iter()
            .map(|v| {
                let r = v.r * s + edge;
                egui::epaint::Vertex { pos: Pos2::new(o.x + v.c[0] * s + v.n[0] * r, o.y - v.c[1] * s - v.n[1] * r), uv: egui::epaint::WHITE_UV, color: col }
            })
            .collect();
        m.indices = self.i.clone();
        p.add(egui::Shape::mesh(m));
    }
}

#[derive(Default)]
pub struct Bahn {
    rest: Net,
    ops: Vec<(Net, [u8; 3])>,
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
            let mut net = Net::default();
            if let Some(t) = p.tool(op.tool_id).filter(|_| op.enabled) {
                // Durchgänge in verschiedenen Tiefen liegen übereinander: jede Strecke nur einmal
                let mut seen: HashSet<[i64; 6]> = HashSet::new();
                let mut last: Option<(P, P, f64)> = None; // Ende, Richtung, Radius
                for s in segs.iter().filter(|s| !s.rapid && s.op == Some(oi)) {
                    let w = |q: &P3| half_width(t, op.z_top - q.z);
                    let (a, e) = (s.a.xy(), s.b.xy());
                    if s.a.z.min(s.b.z) >= op.z_top - 1e-6 {
                        last = None;
                        continue;
                    }
                    let q = |v: f64| (v * 500.0).round() as i64;
                    let (ra, rb) = (w(&s.a), w(&s.b));
                    if !seen.insert([q(a.x), q(a.y), q(e.x), q(e.y), q(ra), q(rb)]) {
                        last = None;
                        continue;
                    }
                    let d = e.sub(a);
                    let len = d.len();
                    if len < 1e-6 {
                        net.fan(e, ra.max(rb), 0.0, std::f64::consts::TAU);
                        last = None;
                        continue;
                    }
                    let d = P::new(d.x / len, d.y / len);
                    let n = P::new(-d.y, d.x);
                    let k = [net.add(a, n, ra), net.add(e, n, rb), net.add(e, P::new(-n.x, -n.y), rb), net.add(a, P::new(-n.x, -n.y), ra)];
                    net.i.extend([k[0], k[1], k[2], k[0], k[2], k[3]]);
                    let ang = d.y.atan2(d.x);
                    let half = std::f64::consts::FRAC_PI_2;
                    match last.filter(|l| l.0.dist(a) < 1e-6) {
                        Some((_, d0, r0)) => {
                            // Ecke außen abrunden
                            let turn = (d0.x * d.y - d0.y * d.x).atan2(d0.x * d.x + d0.y * d.y);
                            let from = d0.y.atan2(d0.x) - half * turn.signum();
                            net.fan(a, r0.max(ra), from, turn);
                        }
                        None => net.fan(a, ra, ang + half, std::f64::consts::PI),
                    }
                    // Ende immer rund: die nächste Strecke kann schon gezeichnet sein
                    net.fan(e, rb, ang - half, std::f64::consts::PI);
                    last = Some((e, d, rb));
                }
            }
            b.ops.push((net, op.kind.color()));
        }
        b
    }

    pub fn paint(&self, p: &egui::Painter, o: Pos2, s: f32) {
        let r = p.clip_rect().shrink(0.25);
        crate::theme::protect_clip(r);
        let p = &p.with_clip_rect(r);
        self.rest.paint(p, o, s, 0.0, mix([255, 60, 60], 0.75));
        for (net, c) in &self.ops {
            net.paint(p, o, s, 1.2, mix(*c, 0.95));
            net.paint(p, o, s, 0.0, mix(*c, 0.38));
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
