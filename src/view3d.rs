//! 3D-Kamera und Geometrie (Rotationskörper, Gewinde, Quader, Extrusion) für die GPU-Darstellung (gl3d).

use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};

pub type V3 = [f64; 3];

/// Orbit-Kamera (orthografisch). Welt: X = Drehachse (Z der Maschine), Y = vorne, Z = oben.
#[derive(Clone, Debug)]
pub struct Cam3 {
    /// Drehung um die Hochachse
    pub yaw: f64,
    /// Blick von oben (0 = waagrecht, π/2 = von oben)
    pub elev: f64,
    /// Pixel je mm
    pub s: f64,
    pub c: V3,
    pub pan: Vec2,
    pub fitted: bool,
}

impl Default for Cam3 {
    fn default() -> Self {
        Cam3 { yaw: -0.45, elev: 0.42, s: 4.0, c: [0.0; 3], pan: Vec2::ZERO, fitted: false }
    }
}

impl Cam3 {
    /// Ansichtskoordinaten: (rechts, oben, Tiefe weg vom Betrachter)
    pub fn view(&self, p: V3) -> V3 {
        let (x, y, z) = (p[0] - self.c[0], p[1] - self.c[1], p[2] - self.c[2]);
        let (sy, cy) = self.yaw.sin_cos();
        let xr = x * cy - y * sy;
        let yr = x * sy + y * cy;
        let (se, ce) = self.elev.sin_cos();
        let up = z * ce + yr * se;
        let depth = yr * ce - z * se;
        [xr, up, depth]
    }
    pub fn dir(&self, n: V3) -> V3 {
        let (sy, cy) = self.yaw.sin_cos();
        let xr = n[0] * cy - n[1] * sy;
        let yr = n[0] * sy + n[1] * cy;
        let (se, ce) = self.elev.sin_cos();
        [xr, n[2] * ce + yr * se, yr * ce - n[2] * se]
    }
    pub fn screen(&self, rect: Rect, p: V3) -> Pos2 {
        let v = self.view(p);
        let cen = rect.center() + self.pan;
        Pos2::new(cen.x + (v[0] * self.s) as f32, cen.y - (v[1] * self.s) as f32)
    }
    /// Ansicht auf eine Box einpassen
    pub fn fit(&mut self, lo: V3, hi: V3, rect: Rect) {
        self.c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let diag = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt().max(1.0);
        self.s = ((rect.width().min(rect.height()) as f64) / diag * 0.95).clamp(0.02, 500.0);
        self.pan = Vec2::ZERO;
        self.fitted = true;
    }
    /// Maus: links drehen, rechts/Mitte verschieben, Rad zoomen (zur Mausposition)
    pub fn input(&mut self, ui: &egui::Ui, resp: &egui::Response, rotate_with_left: bool) {
        if rotate_with_left && resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            // das Teil folgt der Maus: nach rechts ziehen dreht die Vorderseite nach rechts
            self.yaw += d.x as f64 * 0.01;
            self.elev = (self.elev + d.y as f64 * 0.01).clamp(-1.45, 1.55);
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            self.pan += resp.drag_delta();
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let f = (scroll as f64 * 0.0025).exp();
                let old = self.s;
                self.s = (self.s * f).clamp(0.02, 5000.0);
                let k = (self.s / old) as f32;
                if let Some(m) = resp.hover_pos() {
                    let cen = resp.rect.center();
                    let rel = m - cen;
                    self.pan = (self.pan - rel) * k + rel;
                }
            }
        }
    }
}

pub use crate::gl3d::{rgba, MeshData};
use eframe::egui::Color32;

pub fn line(painter: &egui::Painter, rect: Rect, cam: &Cam3, a: V3, b: V3, stroke: Stroke) {
    painter.line_segment([cam.screen(rect, a), cam.screen(rect, b)], stroke);
}

/// Punkt (z, r) bei Winkel θ um die X-Achse
pub fn rev_pt(z: f64, r: f64, th: f64) -> V3 {
    [z, r * th.cos(), r * th.sin()]
}

/// Vorzeichenbehaftete Fläche eines Polygons (z, r)
fn area2(pts: &[(f64, f64)]) -> f64 {
    let n = pts.len();
    let mut a = 0.0;
    for i in 0..n {
        let (x1, y1) = pts[i];
        let (x2, y2) = pts[(i + 1) % n];
        a += x1 * y2 - x2 * y1;
    }
    a / 2.0
}

/// Geschlossenen Querschnitt (z, r ≥ 0) um die X-Achse drehen – Winkel a0..a1, weich schattiert.
/// `col_of(i)` gibt die Farbe der Kante i (von Punkt i zu i+1). Ist der Winkel kleiner als 360°,
/// werden die Schnittflächen geschlossen (Halbschnitt).
pub fn revolve(out: &mut MeshData, loop_pts: &[(f64, f64)], a0: f64, a1: f64, nseg: usize, col_of: &dyn Fn(usize) -> Color32, cut_col: Color32) {
    let n = loop_pts.len();
    if n < 3 {
        return;
    }
    let ccw = area2(loop_pts) > 0.0;
    let full = (a1 - a0).abs() >= std::f64::consts::TAU - 1e-9;
    let nseg = nseg.max(6);
    let angs: Vec<f64> = (0..=nseg).map(|k| a0 + (a1 - a0) * k as f64 / nseg as f64).collect();
    for i in 0..n {
        let (z1, r1) = loop_pts[i];
        let (z2, r2) = loop_pts[(i + 1) % n];
        if r1.abs() < 1e-9 && r2.abs() < 1e-9 {
            continue; // auf der Achse
        }
        let (dz, dr) = (z2 - z1, r2 - r1);
        if dz.abs() < 1e-12 && dr.abs() < 1e-12 {
            continue;
        }
        let (nz, nr) = if ccw { (dr, -dz) } else { (-dr, dz) };
        let l = (nz * nz + nr * nr).sqrt();
        let (nz, nr) = (nz / l, nr / l);
        let c = rgba(col_of(i));
        let base = (out.v.len() / 10) as u32;
        for th in &angs {
            let nrm = [nz, nr * th.cos(), nr * th.sin()];
            out.vertex(rev_pt(z1, r1, *th), nrm, c);
            out.vertex(rev_pt(z2, r2, *th), nrm, c);
        }
        for k in 0..nseg as u32 {
            let (a, b, cc, d) = (base + 2 * k, base + 2 * k + 1, base + 2 * k + 3, base + 2 * k + 2);
            out.tri(a, b, cc);
            out.tri(a, cc, d);
        }
    }
    // Kanten dort, wo die Kontur knickt
    let dir = |i: usize| {
        let (a, b) = (loop_pts[i % n], loop_pts[(i + 1) % n]);
        let l = (b.0 - a.0).hypot(b.1 - a.1);
        (l > 1e-9).then(|| ((b.0 - a.0) / l, (b.1 - a.1) / l))
    };
    for i in 0..n {
        let j = (i + 1) % n;
        let (z, r) = loop_pts[j];
        let (Some(d0), Some(d1)) = (dir(i), dir(j)) else { continue };
        if r < 1e-6 || (d0.0 * d1.1 - d0.1 * d1.0).atan2(d0.0 * d1.0 + d0.1 * d1.1).abs() < 0.3 {
            continue;
        }
        let c = rgba(if col_of(i).a() > 0 { col_of(i) } else { col_of(j) });
        if c[3] < 0.5 {
            continue;
        }
        for w in angs.windows(2) {
            out.edge(rev_pt(z, r, w[0]), rev_pt(z, r, w[1]), c);
        }
    }
    if !full {
        for th in [a0, a1] {
            for i in 0..n {
                let (a, b) = (loop_pts[i], loop_pts[(i + 1) % n]);
                out.edge(rev_pt(a.0, a.1, th), rev_pt(b.0, b.1, th), rgba(cut_col));
            }
        }
        let tris = triangulate(loop_pts);
        let cc = rgba(cut_col);
        for (th, sgn) in [(a0, -1.0), (a1, 1.0)] {
            let nrm = [0.0, -sgn * th.sin(), sgn * th.cos()];
            for [a, b, c] in &tris {
                out.flat_tri([rev_pt(loop_pts[*a].0, loop_pts[*a].1, th), rev_pt(loop_pts[*b].0, loop_pts[*b].1, th), rev_pt(loop_pts[*c].0, loop_pts[*c].1, th)], nrm, cc);
            }
        }
    }
}

/// Gewinde als Schraubenfläche zwischen z1 und z2 (Maschinen-Z). Außen: Spitzen auf r_crest,
/// Grund um `depth` tiefer; innen umgekehrt. `lead` = Steigung × Gänge, Rechts-/Linksgewinde.
#[allow(clippy::too_many_arguments)]
pub fn thread_mesh(out: &mut MeshData, z1: f64, z2: f64, r_crest: f64, depth: f64, pitch: f64, lead: f64, right: bool, internal: bool, a0: f64, a1: f64, nseg: usize, col: Color32) {
    let (zlo, zhi) = (z1.min(z2), z1.max(z2));
    if zhi - zlo < 1e-3 || pitch <= 0.0 {
        return;
    }
    let nz = (((zhi - zlo) / (pitch / 14.0)).ceil() as usize).clamp(2, 6000);
    let nseg = nseg.max(12);
    let sgn = if right { 1.0 } else { -1.0 };
    // Profil 0..1 (0 = Spitze, 1 = Grund) mit kleinen Abflachungen
    let prof = |u: f64| -> f64 {
        let u = u - u.floor();
        let v = 1.0 - (2.0 * u - 1.0).abs(); // 0 an den Spitzen, 1 in der Mitte
        (v * 1.2 - 0.08).clamp(0.0, 1.0)
    };
    let radius = |z: f64, th: f64| -> f64 {
        let u = (z + sgn * th / std::f64::consts::TAU * lead) / pitch;
        let f = prof(u);
        if internal {
            r_crest + depth * f
        } else {
            r_crest - depth * f
        }
    };
    let c = rgba(col);
    let base = (out.v.len() / 10) as u32;
    let cols = nseg + 1;
    for i in 0..=nz {
        let z = zlo + (zhi - zlo) * i as f64 / nz as f64;
        for k in 0..=nseg {
            let th = a0 + (a1 - a0) * k as f64 / nseg as f64;
            let r = radius(z, th);
            // Normale aus der Steigung des Radius in z und θ
            let e = 1e-3;
            let drdz = (radius(z + e, th) - radius(z - e, th)) / (2.0 * e);
            let drdt = (radius(z, th + e) - radius(z, th - e)) / (2.0 * e);
            let (s, cth) = th.sin_cos();
            // Fläche P(z,θ) = (z, r cosθ, r sinθ)
            let pz = [1.0, drdz * cth, drdz * s];
            let pt = [0.0, drdt * cth - r * s, drdt * s + r * cth];
            let mut nrm = [pz[1] * pt[2] - pz[2] * pt[1], pz[2] * pt[0] - pz[0] * pt[2], pz[0] * pt[1] - pz[1] * pt[0]];
            // nach außen (außen) bzw. zur Achse (innen) zeigen lassen
            let radial = nrm[1] * cth + nrm[2] * s;
            if (radial < 0.0) != internal {
                nrm = [-nrm[0], -nrm[1], -nrm[2]];
            }
            out.vertex(rev_pt(z, r, th), nrm, c);
        }
    }
    for i in 0..nz as u32 {
        for k in 0..nseg as u32 {
            let a = base + i * cols as u32 + k;
            let b = a + 1;
            let d = a + cols as u32;
            let e = d + 1;
            out.tri(a, b, e);
            out.tri(a, e, d);
        }
    }
}

/// Ohrenschneiden: Dreiecke eines einfachen Polygons (Indizes)
pub fn triangulate(pts: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = pts.len();
    let mut out = Vec::new();
    if n < 3 {
        return out;
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if area2(pts) < 0.0 {
        idx.reverse();
    }
    let cr = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let inside = |p: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)| cr(a, b, p) > 1e-12 && cr(b, c, p) > 1e-12 && cr(c, a, p) > 1e-12;
    let mut guard = 0;
    while idx.len() > 3 && guard < 4 * n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let c2 = cr(a, b, c);
            if c2 <= 1e-12 {
                if c2.abs() <= 1e-12 {
                    // kollinear: Punkt entfernen
                    idx.remove(i);
                    cut = true;
                    break;
                }
                continue;
            }
            if idx.iter().any(|&k| k != ia && k != ib && k != ic && inside(pts[k], a, b, c)) {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(i);
            cut = true;
            break;
        }
        if !cut {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// Quader (achsparallel)
pub fn boxed(out: &mut MeshData, lo: V3, hi: V3, col: Color32) {
    let c = rgba(col);
    let p = |x: usize, y: usize, z: usize| [if x == 0 { lo[0] } else { hi[0] }, if y == 0 { lo[1] } else { hi[1] }, if z == 0 { lo[2] } else { hi[2] }];
    out.flat_quad([p(0, 0, 0), p(0, 1, 0), p(0, 1, 1), p(0, 0, 1)], [-1.0, 0.0, 0.0], c);
    out.flat_quad([p(1, 0, 0), p(1, 0, 1), p(1, 1, 1), p(1, 1, 0)], [1.0, 0.0, 0.0], c);
    out.flat_quad([p(0, 0, 0), p(0, 0, 1), p(1, 0, 1), p(1, 0, 0)], [0.0, -1.0, 0.0], c);
    out.flat_quad([p(0, 1, 0), p(1, 1, 0), p(1, 1, 1), p(0, 1, 1)], [0.0, 1.0, 0.0], c);
    out.flat_quad([p(0, 0, 0), p(1, 0, 0), p(1, 1, 0), p(0, 1, 0)], [0.0, 0.0, -1.0], c);
    out.flat_quad([p(0, 0, 1), p(0, 1, 1), p(1, 1, 1), p(1, 0, 1)], [0.0, 0.0, 1.0], c);
    for (a, b) in [(0, 1), (0, 2), (0, 4), (1, 3), (1, 5), (2, 3), (2, 6), (3, 7), (4, 5), (4, 6), (5, 7), (6, 7)] {
        let q = |k: usize| p(k >> 2 & 1, k >> 1 & 1, k & 1);
        out.edge(q(a), q(b), c);
    }
}

/// Quader, um die X-Achse auf Winkel θ gedreht (Backen des Futters)
pub fn boxed_rot(out: &mut MeshData, lo: V3, hi: V3, th: f64, col: Color32) {
    let mut tmp = MeshData::default();
    boxed(&mut tmp, lo, hi, col);
    let (s, c) = th.sin_cos();
    let rot = move |p: V3| [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c];
    tmp.transform(rot, rot);
    out.append(&tmp);
}

/// Ebenes Polygon (in der Ebene u-v) um ±t/2 senkrecht dazu aufdicken.
/// `map(u, v, w)` setzt Ebenenkoordinaten und Dickenrichtung in Weltkoordinaten um.
pub fn extrude(out: &mut MeshData, poly: &[(f64, f64)], t: f64, col: Color32, map: &dyn Fn(f64, f64, f64) -> V3) {
    let n = poly.len();
    if n < 3 {
        return;
    }
    let c = rgba(col);
    let tris = triangulate(poly);
    let nw = {
        let a = map(0.0, 0.0, 1.0);
        let b = map(0.0, 0.0, 0.0);
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    };
    for (w, sg) in [(t / 2.0, 1.0), (-t / 2.0, -1.0)] {
        for [a, b, cc] in &tris {
            out.flat_tri([map(poly[*a].0, poly[*a].1, w), map(poly[*b].0, poly[*b].1, w), map(poly[*cc].0, poly[*cc].1, w)], [nw[0] * sg, nw[1] * sg, nw[2] * sg], c);
        }
    }
    for i in 0..n {
        let (a, b, e) = (poly[i], poly[(i + 1) % n], poly[(i + 2) % n]);
        for w in [-t / 2.0, t / 2.0] {
            out.edge(map(a.0, a.1, w), map(b.0, b.1, w), c);
        }
        let turn = ((b.0 - a.0) * (e.1 - b.1) - (b.1 - a.1) * (e.0 - b.0)).atan2((b.0 - a.0) * (e.0 - b.0) + (b.1 - a.1) * (e.1 - b.1));
        if turn.abs() > 0.3 {
            out.edge(map(b.0, b.1, -t / 2.0), map(b.0, b.1, t / 2.0), c);
        }
    }
    let ccw = area2(poly) > 0.0;
    for i in 0..n {
        let (u1, v1) = poly[i];
        let (u2, v2) = poly[(i + 1) % n];
        let (du, dv) = (u2 - u1, v2 - v1);
        let (nu, nv) = if ccw { (dv, -du) } else { (-dv, du) };
        let o = map(0.0, 0.0, 0.0);
        let q = map(nu, nv, 0.0);
        let nrm = [q[0] - o[0], q[1] - o[1], q[2] - o[2]];
        out.flat_quad([map(u1, v1, -t / 2.0), map(u2, v2, -t / 2.0), map(u2, v2, t / 2.0), map(u1, v1, t / 2.0)], nrm, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulate_l_shape() {
        let pts = vec![(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)];
        let t = triangulate(&pts);
        assert_eq!(t.len(), 4);
        let a: f64 = t.iter().map(|[a, b, c]| area2(&[pts[*a], pts[*b], pts[*c]]).abs()).sum();
        assert!((a - 6.0).abs() < 1e-9);
    }

    #[test]
    fn revolve_normals_point_outward() {
        for pts in [vec![(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)], vec![(0.0, 5.0), (10.0, 5.0), (10.0, 0.0), (0.0, 0.0)]] {
            let mut m = MeshData::default();
            revolve(&mut m, &pts, 0.0, std::f64::consts::TAU, 16, &|_| Color32::WHITE, Color32::WHITE);
            for k in 0..m.v.len() / 10 {
                let o = k * 10;
                if m.v[o + 9] > 1.5 {
                    continue; // Kante: dort steht die Richtung
                }
                let (p, n) = ([m.v[o] as f64, m.v[o + 1] as f64, m.v[o + 2] as f64], [m.v[o + 3] as f64, m.v[o + 4] as f64, m.v[o + 5] as f64]);
                let radial = p[1] * n[1] + p[2] * n[2];
                let on_face = n[0].abs() > 0.5;
                assert!(on_face || radial > 0.0, "{:?} {:?}", p, n);
                if on_face {
                    assert!((p[0] < 5.0) == (n[0] < 0.0));
                }
            }
        }
    }

    #[test]
    fn thread_mesh_radii() {
        let mut m = MeshData::default();
        thread_mesh(&mut m, -10.0, 0.0, 10.0, 0.92, 1.5, 1.5, true, false, 0.0, std::f64::consts::TAU, 32, Color32::WHITE);
        let rs: Vec<f64> = (0..m.v.len() / 10).map(|k| ((m.v[k * 10 + 1] as f64).powi(2) + (m.v[k * 10 + 2] as f64).powi(2)).sqrt()).collect();
        let (lo, hi) = rs.iter().fold((f64::MAX, 0.0f64), |a, r| (a.0.min(*r), a.1.max(*r)));
        assert!((hi - 10.0).abs() < 1e-3 && (lo - (10.0 - 0.92)).abs() < 1e-2, "{} {}", lo, hi);
    }
}

/// Hintergrund der 3D-Ansicht
pub const BG3: Color32 = Color32::from_rgb(38, 43, 52);

/// Kontur (z, r) vereinfachen: Rasterstufen der Simulation werden wieder glatte Zylinder und Kegel.
/// Farbe je Kante; geglättet wird nur innerhalb gleicher Farbe.
pub fn smooth_profile(pts: &[(f64, f64)], col: &[Color32], tol: f64) -> (Vec<(f64, f64)>, Vec<Color32>) {
    let mut p = Vec::new();
    let mut c = Vec::new();
    let mut i = 0;
    while i < pts.len() {
        let mut j = i;
        while j + 1 < pts.len() && col[j + 1] == col[i] {
            j += 1;
        }
        // Punkte i..=j+1 mit gleicher Kantenfarbe
        let end = (j + 1).min(pts.len() - 1);
        let mut keep = vec![i, end];
        let mut stack = vec![(i, end)];
        while let Some((a, b)) = stack.pop() {
            let (d, l) = ((pts[b].0 - pts[a].0, pts[b].1 - pts[a].1), (pts[b].0 - pts[a].0).hypot(pts[b].1 - pts[a].1).max(1e-12));
            let far = (a + 1..b).map(|k| (((pts[k].0 - pts[a].0) * d.1 - (pts[k].1 - pts[a].1) * d.0).abs() / l, k)).max_by(|x, y| x.0.total_cmp(&y.0));
            if let Some((e, k)) = far.filter(|f| f.0 > tol) {
                let _ = e;
                keep.push(k);
                stack.push((a, k));
                stack.push((k, b));
            }
        }
        keep.sort();
        keep.dedup();
        for k in keep {
            if k < end || end == pts.len() - 1 && j == end {
                p.push(pts[k]);
                c.push(col[i]);
            }
        }
        i = j + 1;
    }
    (p, c)
}

#[test]
fn smooth_profile_removes_steps() {
    let a = Color32::RED;
    let b = Color32::BLUE;
    // Kegel mit Rasterstufen, dann Zylinder in anderer Farbe
    let mut pts: Vec<(f64, f64)> = (0..100).map(|k| (k as f64 * 0.1, 5.0 + (k as f64 * 0.05 / 0.1).floor() * 0.1)).collect();
    let mut col = vec![a; 100];
    pts.extend([(10.0, 10.0), (20.0, 10.0), (20.0, 0.0), (0.0, 0.0)]);
    col.extend([b; 4]);
    let (p, c) = smooth_profile(&pts, &col, 0.12);
    assert_eq!(p.len(), c.len());
    assert!(p.len() < 10, "{:?}", p);
    assert_eq!((p[0], *p.last().unwrap()), (pts[0], *pts.last().unwrap()));
}

/// Prisma zwischen zwei gleich langen Umrissen (oben bei w0, unten bei w1), z. B. Platte mit Freiwinkel
pub fn prism(out: &mut MeshData, top: &[(f64, f64)], bot: &[(f64, f64)], w0: f64, w1: f64, col: Color32, map: &dyn Fn(f64, f64, f64) -> V3) {
    let n = top.len();
    if n < 3 || bot.len() != n {
        return;
    }
    let c = rgba(col);
    let sub = |a: V3, b: V3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: V3, b: V3| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let norm = |a: V3| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-12);
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let up = norm(sub(map(0.0, 0.0, w0), map(0.0, 0.0, w1)));
    for (p, w, s) in [(top, w0, 1.0), (bot, w1, -1.0)] {
        for [a, b, d] in triangulate(p) {
            out.flat_tri([map(p[a].0, p[a].1, w), map(p[b].0, p[b].1, w), map(p[d].0, p[d].1, w)], [up[0] * s, up[1] * s, up[2] * s], c);
        }
    }
    // Normale nach außen
    let mid = top.iter().fold((0.0, 0.0), |m, q| (m.0 + q.0 / n as f64, m.1 + q.1 / n as f64));
    for i in 0..n {
        let j = (i + 1) % n;
        let q = [map(top[i].0, top[i].1, w0), map(top[j].0, top[j].1, w0), map(bot[j].0, bot[j].1, w1), map(bot[i].0, bot[i].1, w1)];
        let mut nn = norm(cross(sub(q[1], q[0]), sub(q[3], q[0])));
        let o = sub(q[0], map(mid.0, mid.1, w0));
        if nn[0] * o[0] + nn[1] * o[1] + nn[2] * o[2] < 0.0 {
            nn = [-nn[0], -nn[1], -nn[2]];
        }
        out.flat_quad(q, nn, c);
        out.edge(q[0], q[1], c);
        out.edge(q[3], q[2], c);
        let k = (j + 1) % n;
        let (a, b, e) = (top[i], top[j], top[k]);
        if ((b.0 - a.0) * (e.1 - b.1) - (b.1 - a.1) * (e.0 - b.0)).atan2((b.0 - a.0) * (e.0 - b.0) + (b.1 - a.1) * (e.1 - b.1)).abs() > 0.3 {
            out.edge(q[1], q[2], c);
        }
    }
}

/// Spiralnut auf einem Werkzeug entlang der X-Achse: dunkles Band mit Kanten, von z0 bis z1
pub fn flute(out: &mut MeshData, r_at: &dyn Fn(f64) -> f64, z0: f64, z1: f64, phase: f64, width: f64, lead: f64, col: Color32) {
    let n = (((z1 - z0) / lead.max(0.1) * 40.0).ceil() as usize).clamp(8, 400);
    let c = rgba(col);
    let at = |k: usize, d: f64| {
        let z = z0 + (z1 - z0) * k as f64 / n as f64;
        let a = phase + (z - z0) / lead * std::f64::consts::TAU + d;
        (rev_pt(z, r_at(z) * 1.004 + 0.01, a), [0.0, a.cos(), a.sin()])
    };
    const M: usize = 4;
    for k in 0..n {
        for m in 0..M {
            let (d0, d1) = (width * m as f64 / M as f64, width * (m + 1) as f64 / M as f64);
            let q = [at(k, d0), at(k, d1), at(k + 1, d1), at(k + 1, d0)];
            let v = q.map(|q| out.vertex(q.0, q.1, c));
            out.tri(v[0], v[1], v[2]);
            out.tri(v[0], v[2], v[3]);
        }
        for d in [0.0, width] {
            out.edge(at(k, d).0, at(k + 1, d).0, c);
        }
    }
}
