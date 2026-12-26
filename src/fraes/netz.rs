//! Werkstück der Simulation als 3D-Netz in Kacheln: erneuert wird nur, wo der Fräser gerade war.
use super::cam::{self, KACHEL};
use super::geom::P;
use crate::gl3d::MeshData;
use crate::simkit;
use eframe::egui::Color32;
use std::sync::Arc;

#[derive(Default)]
pub struct Netz {
    /// welches Höhenfeld (Nummer), helle Ansicht
    key: Option<(u64, bool)>,
    /// Stand und Netz je Kachel
    teile: Vec<(u32, Arc<MeshData>)>,
    rand: (u64, Arc<MeshData>),
}

impl Netz {
    pub fn stand(&self) -> u64 {
        self.key.map_or(0, |k| k.0) ^ self.teile.iter().map(|t| t.0 as u64).sum::<u64>().wrapping_mul(1 << 20)
    }
    /// Geänderte Kacheln neu bauen
    pub fn update(&mut self, hm: &cam::HeightMap) {
        let key = Some((hm.id, crate::theme::is_light()));
        if self.key != key || self.teile.len() != hm.stand.len() {
            self.key = key;
            self.teile = vec![(u32::MAX, Arc::default()); hm.stand.len()];
            self.rand = (u64::MAX, Arc::default());
        }
        let neu: Vec<usize> = (0..hm.stand.len()).filter(|&k| self.teile[k].0 != hm.stand[k]).collect();
        if neu.is_empty() {
            return;
        }
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
        if neu.len() < 6 || cores < 2 {
            for k in neu {
                self.teile[k] = (hm.stand[k], Arc::new(kachel(hm, k)));
            }
        } else {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let fertig = std::sync::Mutex::new(Vec::with_capacity(neu.len()));
            std::thread::scope(|sc| {
                for _ in 0..cores.min(neu.len()) {
                    sc.spawn(|| loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&k) = neu.get(i) else { break };
                        let m = Arc::new(kachel(hm, k));
                        fertig.lock().unwrap().push((k, m));
                    });
                }
            });
            for (k, m) in fertig.into_inner().unwrap() {
                self.teile[k] = (hm.stand[k], m);
            }
        }
        // Seitenwände nur, wenn sich am Rand etwas getan hat (rundes Rohteil: immer)
        let (tx, ty) = hm.kacheln();
        let sum = (0..hm.stand.len()).filter(|k| hm.round.is_some() || k % tx == 0 || k % tx == tx - 1 || k / tx == 0 || k / tx == ty - 1).map(|k| hm.stand[k] as u64).sum();
        if self.rand.0 != sum {
            self.rand = (sum, Arc::new(rand_mesh(hm)));
        }
    }
    pub fn meshes(&self) -> impl Iterator<Item = Arc<MeshData>> + '_ {
        self.teile.iter().map(|t| &t.1).chain(std::iter::once(&self.rand.1)).filter(|m| !m.is_empty()).cloned()
    }
}

/// Oberfläche einer Kachel (Normalen, Wände, Kanten)
fn kachel(hm: &cam::HeightMap, k: usize) -> MeshData {
    let mut m = MeshData::default();
    let (nx, ny) = (hm.nx, hm.ny);
    if nx < 2 || ny < 2 {
        return m;
    }
    let (tx, _) = hm.kacheln();
    let (i0, j0) = (k % tx * KACHEL, k / tx * KACHEL);
    // letzte Gitterpunkte (gemeinsam mit der Nachbarkachel)
    let (i1, j1) = ((i0 + KACHEL).min(nx - 1), (j0 + KACHEL).min(ny - 1));
    if i1 <= i0 || j1 <= j0 {
        return m;
    }
    let w = i1 - i0 + 1;
    let c = hm.cell;
    let h = |i: usize, j: usize| (hm.h[j * nx + i] as f64).max(hm.bottom);
    let xs = |i: usize| hm.x0 + (i as f64 + 0.5) * c;
    let ys = |j: usize| hm.y0 + (j as f64 + 0.5) * c;
    // rundes Rohteil: Punkte außerhalb auf den Rand ziehen, Dreiecke ganz außerhalb weglassen
    let out = |i: usize, j: usize| hm.round.map_or(false, |(m, r)| P::new(xs(i), ys(j)).dist(m) > r);
    let xy = |i: usize, j: usize| -> [f64; 2] {
        let p = P::new(xs(i), ys(j));
        match hm.round {
            Some((m, r)) if p.dist(m) > r => {
                let k = r / p.dist(m);
                [m.x + (p.x - m.x) * k, m.y + (p.y - m.y) * k]
            }
            _ => [p.x, p.y],
        }
    };
    // ab diesem Höhensprung zwischen Nachbarn ist es eine Wand (keine Schräge)
    let steep = (2.5 * c).max(0.05);
    let span = (hm.top - hm.bottom).max(0.01);
    let top_col = crate::gl3d::rgba(simkit::ROH3);
    let cut = crate::gl3d::rgba(simkit::FERTIG3);
    let col_at = |z: f64| -> [f32; 4] {
        let f = ((hm.top - z) / span).clamp(0.0, 1.0) as f32;
        if f < 1e-3 {
            top_col
        } else {
            let l = 1.0 - 0.18 * f;
            [cut[0] * l, cut[1] * l, cut[2] * l, 1.0]
        }
    };
    let wall_col = |z_lo: f64, z_hi: f64| -> [f32; 4] {
        let c = col_at(0.5 * (z_lo + z_hi));
        [c[0] * 0.92, c[1] * 0.92, c[2] * 0.95, 1.0]
    };
    // Hauch Überlappung, damit zwischen großen und kleinen Dreiecken keine Ritzen blitzen
    let eps = 0.02 * c;
    // ganz ebene Kachel: zwei Dreiecke
    if hm.round.is_none() {
        let z = h(i0, j0);
        if (j0..=j1).all(|j| (i0..=i1).all(|i| (h(i, j) - z).abs() < 1e-6)) {
            if !(hm.thick && z <= hm.bottom + 1e-4) {
                m.flat_quad([[xs(i0) - eps, ys(j0) - eps, z], [xs(i1) + eps, ys(j0) - eps, z], [xs(i1) + eps, ys(j1) + eps, z], [xs(i0) - eps, ys(j1) + eps, z]], [0.0, 0.0, 1.0], col_at(z));
            }
            return m;
        }
    }
    // ebene Blöcke in der Kachel ebenso zusammenfassen; Gitterpunkte nur, wo sie gebraucht werden
    const B: usize = 4;
    let bw = (i1 - i0).div_ceil(B);
    let mut eben = vec![false; bw * (j1 - j0).div_ceil(B)];
    let mut noetig = vec![false; w * (j1 - j0 + 1)];
    for (b, e) in eben.iter_mut().enumerate() {
        let (a0, b0) = (i0 + b % bw * B, j0 + b / bw * B);
        let (a1, b1) = ((a0 + B).min(i1), (b0 + B).min(j1));
        let z = h(a0, b0);
        *e = hm.round.is_none() && (b0..=b1).all(|j| (a0..=a1).all(|i| (h(i, j) - z).abs() < 1e-6));
        if !*e {
            for j in b0..=b1 {
                noetig[(j - j0) * w + a0 - i0..=(j - j0) * w + a1 - i0].fill(true);
            }
        }
    }
    // gleiche Blöcke nebeneinander zu einem Streifen
    for bj in 0..eben.len() / bw {
        let mut bi = 0;
        while bi < bw {
            if !eben[bj * bw + bi] {
                bi += 1;
                continue;
            }
            let (a, b0) = (bi, j0 + bj * B);
            let z = h(i0 + a * B, b0);
            while bi < bw && eben[bj * bw + bi] && (h(i0 + bi * B, b0) - z).abs() < 1e-6 {
                bi += 1;
            }
            if hm.thick && z <= hm.bottom + 1e-4 {
                continue;
            }
            let (x0, x1, y0, y1) = (xs(i0 + a * B) - eps, xs((i0 + bi * B).min(i1)) + eps, ys(b0) - eps, ys((b0 + B).min(j1)) + eps);
            m.flat_quad([[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]], [0.0, 0.0, 1.0], col_at(z));
        }
    }
    let mut nr = vec![0u32; noetig.len()];
    // gemeinsame Gitterpunkte für alle glatten Stellen (Normale nur aus Nachbarn ohne Wand)
    for j in j0..=j1 {
        for i in i0..=i1 {
            if !noetig[(j - j0) * w + i - i0] {
                continue;
            }
            let hc = h(i, j);
            let grad = |a: Option<f64>, b: Option<f64>| -> f64 {
                let mut g = 0.0;
                let mut n = 0.0;
                if let Some(v) = a.filter(|v| (v - hc).abs() < steep) {
                    g += hc - v;
                    n += 1.0;
                }
                if let Some(v) = b.filter(|v| (v - hc).abs() < steep) {
                    g += v - hc;
                    n += 1.0;
                }
                if n > 0.0 {
                    g / (n * c)
                } else {
                    0.0
                }
            };
            let gx = grad((i > 0).then(|| h(i - 1, j)), (i + 1 < nx).then(|| h(i + 1, j)));
            let gy = grad((j > 0).then(|| h(i, j - 1)), (j + 1 < ny).then(|| h(i, j + 1)));
            nr[(j - j0) * w + i - i0] = m.vertex([xy(i, j)[0], xy(i, j)[1], hc], [-gx, -gy, 1.0], col_at(hc));
        }
    }
    // Schnittpunkt der Wand auf der Kante zwischen tieferer Zelle lo und höherer Zelle hi
    let cross = |lo: (usize, usize), hi: (usize, usize)| -> [f64; 2] {
        let (kl, kh) = (lo.1 * nx + lo.0, hi.1 * nx + hi.0);
        let pl = xy(lo.0, lo.1);
        let ph = xy(hi.0, hi.1);
        let len = ((ph[0] - pl[0]).powi(2) + (ph[1] - pl[1]).powi(2)).sqrt().max(1e-9);
        let hl = hm.h[kl];
        // Wand von der unberührten Oberfläche: Abstand zur gesamten gefrästen Fläche (jede Tiefe)
        if hm.h[kh] as f64 >= hm.top - 1e-3 && hm.sda[kl].is_finite() && hm.sda[kh].is_finite() && hm.sda[kl] < 0.0 && hm.sda[kh] >= 0.0 {
            let (a, b) = (-hm.sda[kl] as f64, hm.sda[kh] as f64);
            let t = if a + b > 1e-9 { (a / (a + b)).clamp(0.02, 0.98) } else { 0.5 };
            return [pl[0] + (ph[0] - pl[0]) * t, pl[1] + (ph[1] - pl[1]) * t];
        }
        let dl = if hm.sd[kl].is_finite() { (-hm.sd[kl] as f64).max(0.0) } else { 0.5 * len };
        let t = if (hm.zn[kh] - hl).abs() <= 0.15 && hm.sdn[kh].is_finite() && dl + (hm.sdn[kh] as f64) > 1e-9 {
            dl / (dl + hm.sdn[kh] as f64)
        } else {
            dl / len
        };
        let t = t.clamp(0.02, 0.98);
        [pl[0] + (ph[0] - pl[0]) * t, pl[1] + (ph[1] - pl[1]) * t]
    };
    let up = [0.0, 0.0, 1.0];
    let pos = |q: (usize, usize), z: f64| [xy(q.0, q.1)[0], xy(q.0, q.1)[1], z];
    let tri = |m: &mut MeshData, a: (usize, usize), b: (usize, usize), cc: (usize, usize)| {
        let ids = [a, b, cc];
        if ids.iter().all(|q| out(q.0, q.1)) {
            return;
        }
        let hs = [h(a.0, a.1), h(b.0, b.1), h(cc.0, cc.1)];
        let hmax = hs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let hmin = hs.iter().copied().fold(f64::INFINITY, f64::min);
        // ganz durchgefräst: offen
        if hm.thick && hmax <= hm.bottom + 1e-4 {
            return;
        }
        if hmax - hmin < steep {
            let v = |q: (usize, usize)| nr[(q.1 - j0) * w + q.0 - i0];
            // Rand einer Schräge an der unberührten Oberfläche (V-Nut, Fase): sauber teilen, Kante zeichnen
            let voll = |q: (usize, usize)| hm.h[q.1 * nx + q.0] as f64 >= hm.top - 1e-3;
            let hi = [voll(a), voll(b), voll(cc)];
            if hi[0] == hi[1] && hi[1] == hi[2] {
                m.tri(v(a), v(b), v(cc));
                return;
            }
            let lone = if hi[0] != hi[1] && hi[0] != hi[2] { 0 } else if hi[1] != hi[0] && hi[1] != hi[2] { 1 } else { 2 };
            let (p, q, r) = (ids[lone], ids[(lone + 1) % 3], ids[(lone + 2) % 3]);
            let naht = |o: (usize, usize)| -> [f64; 3] {
                let (lo, up) = if hi[lone] { (o, p) } else { (p, o) };
                let (sl, su) = (hm.sda[lo.1 * nx + lo.0] as f64, hm.sda[up.1 * nx + up.0] as f64);
                let t = if sl < 0.0 && su >= 0.0 && su.is_finite() { (-sl / (su - sl)).clamp(0.02, 0.98) } else { 0.5 };
                let (l, u) = (xy(lo.0, lo.1), xy(up.0, up.1));
                [l[0] + (u[0] - l[0]) * t, l[1] + (u[1] - l[1]) * t, hm.top]
            };
            let (x1, x2) = (naht(q), naht(r));
            // Normale der Schräge aus der gefrästen Ecke, damit beide Seiten der Naht ihren eigenen Ton haben
            let nrm = |m: &MeshData, g: (usize, usize)| -> [f64; 3] {
                let o = v(g) as usize * 10 + 3;
                [m.v[o] as f64, m.v[o + 1] as f64, m.v[o + 2] as f64]
            };
            let low = if hi[lone] { q } else { p };
            let nl = nrm(m, low);
            let cl = col_at(h(low.0, low.1));
            let mk = |m: &mut MeshData, x: [f64; 3], full: bool| if full { m.vertex(x, up, top_col) } else { m.vertex(x, nl, cl) };
            let eck = |m: &mut MeshData, g: (usize, usize), full: bool| if full { m.vertex(pos(g, hm.top), up, top_col) } else { v(g) };
            let (a0, a1, a2) = (eck(m, p, hi[lone]), mk(m, x1, hi[lone]), mk(m, x2, hi[lone]));
            m.tri(a0, a1, a2);
            let (b0, b1, b2, b3) = (mk(m, x1, !hi[lone]), eck(m, q, !hi[lone]), eck(m, r, !hi[lone]), mk(m, x2, !hi[lone]));
            m.tri(b0, b1, b2);
            m.tri(b0, b2, b3);
            m.edge(x1, x2, top_col);
            return;
        }
        // Wand: eine Ecke steht allein auf der einen Seite
        let mid = 0.5 * (hmax + hmin);
        let high = [hs[0] > mid, hs[1] > mid, hs[2] > mid];
        let lone = if high[0] != high[1] && high[0] != high[2] {
            0
        } else if high[1] != high[0] && high[1] != high[2] {
            1
        } else {
            2
        };
        let (o1, o2) = ((lone + 1) % 3, (lone + 2) % 3);
        let (pl, p1, p2) = (ids[lone], ids[o1], ids[o2]);
        let (hl, h1, h2) = (hs[lone], hs[o1], hs[o2]);
        let x1 = if high[lone] { cross(p1, pl) } else { cross(pl, p1) };
        let x2 = if high[lone] { cross(p2, pl) } else { cross(pl, p2) };
        let open = |z: f64| hm.thick && z <= hm.bottom + 1e-4;
        // allein stehende Ecke
        let cl = col_at(hl);
        if !open(hl) {
            let a0 = m.vertex(pos(pl, hl), up, cl);
            let a1 = m.vertex([x1[0], x1[1], hl], up, cl);
            let a2 = m.vertex([x2[0], x2[1], hl], up, cl);
            m.tri(a0, a1, a2);
        }
        // die beiden anderen
        if !open(h1.max(h2)) {
        let b1 = m.vertex([x1[0], x1[1], h1], up, col_at(h1));
        let b2 = m.vertex(pos(p1, h1), up, col_at(h1));
        let b3 = m.vertex(pos(p2, h2), up, col_at(h2));
        let b4 = m.vertex([x2[0], x2[1], h2], up, col_at(h2));
        m.tri(b1, b2, b3);
        m.tri(b1, b3, b4);
        }
        // senkrechte Wand zwischen den Schnittpunkten, Normale zur tieferen Seite
        let d = [x2[0] - x1[0], x2[1] - x1[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if l > 1e-9 {
            let mut n = [-d[1] / l, d[0] / l, 0.0];
            let lowp = if high[lone] { xy(p1.0, p1.1) } else { xy(pl.0, pl.1) };
            if (lowp[0] - x1[0]) * n[0] + (lowp[1] - x1[1]) * n[1] < 0.0 {
                n = [-n[0], -n[1], 0.0];
            }
            let wc = wall_col(hl.min(h1).min(h2), hl.max(h1).max(h2));
            let w0 = m.vertex([x1[0], x1[1], hl], n, wc);
            let w1 = m.vertex([x2[0], x2[1], hl], n, wc);
            let w2 = m.vertex([x2[0], x2[1], h2], n, wc);
            let w3 = m.vertex([x1[0], x1[1], h1], n, wc);
            m.tri(w0, w1, w2);
            m.tri(w0, w2, w3);
            let ec = col_at(hl.max(h1).max(h2));
            m.edge([x1[0], x1[1], hl], [x2[0], x2[1], hl], ec);
            m.edge([x1[0], x1[1], h1], [x2[0], x2[1], h2], ec);
        }
    };
    for j in j0..j1 {
        for i in i0..i1 {
            if eben[(j - j0) / B * bw + (i - i0) / B] {
                continue;
            }
            let (a, b, cc, d) = ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1));
            // Diagonale mit dem kleineren Höhenunterschied
            if (h(a.0, a.1) - h(cc.0, cc.1)).abs() <= (h(b.0, b.1) - h(d.0, d.1)).abs() {
                tri(&mut m, a, b, cc);
                tri(&mut m, a, cc, d);
            } else {
                tri(&mut m, a, b, d);
                tri(&mut m, b, cc, d);
            }
        }
    }
    m
}

/// Seitenwände, Unterkante und Schatten
fn rand_mesh(hm: &cam::HeightMap) -> MeshData {
    let mut m = MeshData::default();
    let (nx, ny) = (hm.nx, hm.ny);
    if nx < 2 || ny < 2 {
        return m;
    }
    let c = hm.cell;
    let h = |i: usize, j: usize| (hm.h[j * nx + i] as f64).max(hm.bottom);
    let xs = |i: usize| hm.x0 + (i as f64 + 0.5) * c;
    let ys = |j: usize| hm.y0 + (j as f64 + 0.5) * c;
    let top_col = crate::gl3d::rgba(simkit::ROH3);
    // Seitenwände bis zum Boden und Boden
    let wall = [top_col[0] * 0.88, top_col[1] * 0.88, top_col[2] * 0.88, 1.0];
    let bot = hm.bottom - 0.01;
    if let Some((c0, r)) = hm.round {
        // Mantel und Boden des runden Rohteils
        let n = 360usize;
        let mid = m.vertex([c0.x, c0.y, bot], [0.0, 0.0, -1.0], wall);
        let at = |k: usize| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            let (x, y) = (c0.x + r * a.cos(), c0.y + r * a.sin());
            let q = |v: f64, o: f64, m: usize| (((v - o) / c - 0.5).round().max(0.0) as usize).min(m - 1);
            (x, y, h(q(x - 0.7 * c * a.cos(), hm.x0, nx), q(y - 0.7 * c * a.sin(), hm.y0, ny)), a)
        };
        for k in 0..n {
            let (p, q) = (at(k), at(k + 1));
            let nn = |a: f64| [a.cos(), a.sin(), 0.0];
            let v = [m.vertex([p.0, p.1, p.2], nn(p.3), wall), m.vertex([q.0, q.1, q.2], nn(q.3), wall), m.vertex([q.0, q.1, bot], nn(q.3), wall), m.vertex([p.0, p.1, bot], nn(p.3), wall)];
            m.tri(v[0], v[1], v[2]);
            m.tri(v[0], v[2], v[3]);
            m.edge([p.0, p.1, p.2], [q.0, q.1, q.2], wall);
            m.edge([p.0, p.1, bot], [q.0, q.1, bot], wall);
            let b = [m.vertex([p.0, p.1, bot], [0.0, 0.0, -1.0], wall), m.vertex([q.0, q.1, bot], [0.0, 0.0, -1.0], wall)];
            m.tri(mid, b[1], b[0]);
        }
        shadow(&mut m, &(0..60).map(|k| k as f64 / 60.0 * std::f64::consts::TAU).map(|a| [c0.x + r * a.cos(), c0.y + r * a.sin()]).collect::<Vec<_>>(), bot, hm.top - bot);
        return m;
    }
    let edges: [(Vec<(usize, usize)>, [f64; 3]); 4] = [
        ((0..nx).map(|i| (i, 0)).collect(), [0.0, -1.0, 0.0]),
        ((0..nx).map(|i| (i, ny - 1)).collect(), [0.0, 1.0, 0.0]),
        ((0..ny).map(|j| (0, j)).collect(), [-1.0, 0.0, 0.0]),
        ((0..ny).map(|j| (nx - 1, j)).collect(), [1.0, 0.0, 0.0]),
    ];
    for (pts, n) in edges.iter() {
        for w in pts.windows(2) {
            let (i0, j0) = w[0];
            let (i1, j1) = w[1];
            m.flat_quad([[xs(i0), ys(j0), h(i0, j0)], [xs(i1), ys(j1), h(i1, j1)], [xs(i1), ys(j1), bot], [xs(i0), ys(j0), bot]], *n, wall);
        }
    }
    let cs = [[xs(0), ys(0)], [xs(nx - 1), ys(0)], [xs(nx - 1), ys(ny - 1)], [xs(0), ys(ny - 1)]];
    for (pts, _) in edges.iter() {
        // Oberkante: lange gerade Stücke zusammenfassen
        let mut a = 0;
        for k in 1..pts.len() {
            let z = |q: usize| h(pts[q].0, pts[q].1);
            if k + 1 == pts.len() || (z(k + 1) - z(a)).abs() > 1e-6 {
                m.edge([xs(pts[a].0), ys(pts[a].1), z(a)], [xs(pts[k].0), ys(pts[k].1), z(k)], wall);
                a = k;
            }
        }
        let (p, q) = (pts[0], pts[pts.len() - 1]);
        m.edge([xs(p.0), ys(p.1), bot], [xs(q.0), ys(q.1), bot], wall);
    }
    for (i, j) in [(0, 0), (nx - 1, 0), (nx - 1, ny - 1), (0, ny - 1)] {
        m.edge([xs(i), ys(j), h(i, j)], [xs(i), ys(j), bot], wall);
    }
    shadow(&mut m, &cs, bot, hm.top - bot);
    m
}

/// Einfarbiger Schlagschatten auf dem Tisch: Umriss in Lichtrichtung verschoben
fn shadow(m: &mut crate::gl3d::MeshData, outline: &[[f64; 2]], z: f64, height: f64) {
    let c = crate::gl3d::rgba(if crate::theme::is_light() { Color32::from_rgb(206, 212, 222) } else { Color32::from_rgb(26, 29, 35) });
    // Töne gelten auch für den Boden (Faktor 1 von oben)
    let d = height.clamp(4.0, 25.0);
    let (dx, dy) = (-0.55 * d, 0.9 * d);
    let n = outline.len();
    let up = [0.0, 0.0, 1.0];
    let p = |q: [f64; 2], s: f64| [q[0] + dx * s, q[1] + dy * s, z - 0.05];
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        m.flat_quad([p(a, 0.0), p(b, 0.0), p(b, 1.0), p(a, 1.0)], up, c);
        if i > 0 && i + 1 < n {
            m.flat_tri([p(outline[0], 1.0), p(a, 1.0), p(b, 1.0)], up, c);
        }
    }
}

