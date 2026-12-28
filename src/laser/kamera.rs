//! Webcam: Kalibrierung und entzerrte Draufsicht auf den Bauraum.

use crate::fraes::geom::P;
use serde::{Deserialize, Serialize};

/// Bauraum → Kamerabild: Perspektive und Linsenwölbung
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Kalib {
    /// Bildgröße, für die sie gilt
    pub w: f64,
    pub h: f64,
    /// 3 × 3, Bauraum in mm → entwölbte Bildpunkte
    pub m: [f64; 9],
    /// Wölbung, bezogen auf die halbe Diagonale
    pub k: f64,
    /// mittlere Abweichung in mm
    pub fehler: f64,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KameraEin {
    pub an: bool,
    pub name: String,
    pub kalib: Option<Kalib>,
    /// 0 … 100 %
    pub deckkraft: f64,
    /// Live-Bild im Reiter „Maschine“
    pub live: bool,
}

/// lineares Gleichungssystem (Gauß mit Zeilentausch)
fn loesen<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for i in 0..N {
        let p = (i..N).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        if a[p][i].abs() < 1e-12 {
            return None;
        }
        a.swap(i, p);
        b.swap(i, p);
        for r in 0..N {
            if r != i {
                let f = a[r][i] / a[i][i];
                for c in i..N {
                    a[r][c] -= f * a[i][c];
                }
                b[r] -= f * b[i];
            }
        }
    }
    let mut x = [0.0; N];
    for i in 0..N {
        x[i] = b[i] / a[i][i];
    }
    Some(x)
}

/// Perspektive aus Punktpaaren (kleinste Quadrate), mindestens vier
fn perspektive(von: &[P], nach: &[P]) -> Option<[f64; 9]> {
    // auf Größenordnung 1 bringen, sonst wird es ungenau
    let norm = |v: &[P]| {
        let n = v.len() as f64;
        let c = v.iter().fold(P::new(0.0, 0.0), |a, q| a.add(*q)).mul(1.0 / n);
        let s = v.iter().map(|q| q.dist(c)).sum::<f64>() / n;
        (c, 1.0 / s.max(1e-9))
    };
    let ((ca, sa), (cb, sb)) = (norm(von), norm(nach));
    let mut m = [[0.0; 8]; 8];
    let mut r = [0.0; 8];
    for (p, q) in von.iter().zip(nach) {
        let (x, y) = ((p.x - ca.x) * sa, (p.y - ca.y) * sa);
        let (u, v) = ((q.x - cb.x) * sb, (q.y - cb.y) * sb);
        for (z, t) in [([x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y], u), ([0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y], v)] {
            for i in 0..8 {
                for k in 0..8 {
                    m[i][k] += z[i] * z[k];
                }
                r[i] += z[i] * t;
            }
        }
    }
    let h = loesen(m, r)?;
    let h = [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0];
    // Normierung zurückrechnen: B⁻¹ · H · A
    let a = [sa, 0.0, -sa * ca.x, 0.0, sa, -sa * ca.y, 0.0, 0.0, 1.0];
    let b = [1.0 / sb, 0.0, cb.x, 0.0, 1.0 / sb, cb.y, 0.0, 0.0, 1.0];
    let mal = |a: [f64; 9], b: [f64; 9]| {
        let mut o = [0.0; 9];
        for i in 0..3 {
            for k in 0..3 {
                o[i * 3 + k] = (0..3).map(|n| a[i * 3 + n] * b[n * 3 + k]).sum();
            }
        }
        o
    };
    Some(mal(b, mal(h, a)))
}

fn anwenden(m: &[f64; 9], p: P) -> P {
    let w = m[6] * p.x + m[7] * p.y + m[8];
    P::new((m[0] * p.x + m[1] * p.y + m[2]) / w, (m[3] * p.x + m[4] * p.y + m[5]) / w)
}

impl Kalib {
    /// gewölbter Bildpunkt → gerade gerechnet
    fn gerade(&self, q: P) -> P {
        let c = P::new(self.w / 2.0, self.h / 2.0);
        let d = q.sub(c);
        let r2 = d.dot(d) / (c.dot(c));
        c.add(d.mul(1.0 + self.k * r2))
    }

    fn gewoelbt(&self, u: P) -> P {
        let c = P::new(self.w / 2.0, self.h / 2.0);
        let e = u.sub(c);
        let ru = (e.dot(e) / c.dot(c)).sqrt();
        // r·(1 + k r²) = ru
        let mut r = ru;
        for _ in 0..20 {
            let f = r * (1.0 + self.k * r * r) - ru;
            let a = 1.0 + 3.0 * self.k * r * r;
            if a.abs() < 0.05 {
                break;
            }
            r -= f / a;
        }
        if ru < 1e-12 { c } else { c.add(e.mul(r / ru)) }
    }

    pub fn ins_bild(&self, feld: P) -> P {
        self.gewoelbt(anwenden(&self.m, feld))
    }

    pub fn ins_feld(&self, bild: P) -> Option<P> {
        let u = self.gerade(bild);
        // Umkehrung der Perspektive: zwei Gleichungen
        let m = &self.m;
        let l = loesen([[m[0] - u.x * m[6], m[1] - u.x * m[7]], [m[3] - u.y * m[6], m[4] - u.y * m[7]]], [u.x * m[8] - m[2], u.y * m[8] - m[5]])?;
        Some(P::new(l[0], l[1]))
    }

    /// Aus Punktpaaren (Bauraum in mm, angeklickt im Bild). Ab sechs Punkten wird auch die Wölbung bestimmt.
    pub fn neu(feld: &[P], bild: &[P], w: f64, h: f64) -> Result<Kalib, String> {
        if feld.len() != bild.len() || feld.len() < 4 {
            return Err("Es braucht mindestens vier Punkte.".into());
        }
        let mit = |k: f64| -> Option<(f64, Kalib)> {
            let mut c = Kalib { w, h, m: [0.0; 9], k, fehler: 0.0 };
            let g: Vec<P> = bild.iter().map(|q| c.gerade(*q)).collect();
            c.m = perspektive(feld, &g)?;
            let mut s = 0.0;
            for (f, b) in feld.iter().zip(bild) {
                s += c.ins_feld(*b)?.dist(*f).powi(2);
            }
            c.fehler = (s / feld.len() as f64).sqrt();
            c.fehler.is_finite().then_some((c.fehler, c))
        };
        let mut best = mit(0.0);
        if feld.len() >= 6 {
            let (mut lo, mut hi) = (-0.3, 0.8);
            for _ in 0..5 {
                let d = (hi - lo) / 20.0;
                for i in 0..=20 {
                    let v = mit(lo + d * i as f64);
                    if let Some(v) = v {
                        if best.as_ref().map_or(true, |b| v.0 < b.0) {
                            best = Some(v);
                        }
                    }
                }
                let k = best.as_ref().map_or(0.0, |b| b.1.k);
                (lo, hi) = (k - d, k + d);
            }
        }
        let Some((f, k)) = best else { return Err("Aus diesen Punkten lässt sich nichts rechnen. Liegen drei auf einer Linie?".into()) };
        if f > 10.0 {
            return Err(format!("Die Punkte passen nicht zusammen (Abweichung {f:.0} mm). Bitte in der Reihenfolge der Nummern anklicken."));
        }
        Ok(k)
    }

    /// für eine andere Auflösung derselben Kamera
    pub fn fuer(&self, w: f64, h: f64) -> Option<Kalib> {
        let f = w / self.w;
        if (h / self.h - f).abs() > 0.01 * f {
            return None;
        }
        let mut k = *self;
        k.w = w;
        k.h = h;
        for i in 0..6 {
            k.m[i] *= f;
        }
        Some(k)
    }
}

/// Farbbild
#[derive(Clone, Default)]
pub struct Farbbild {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

/// Tabelle, die aus einem Kamerabild die Draufsicht macht
pub struct Draufsicht {
    pub w: usize,
    pub h: usize,
    /// Stelle im Kamerabild je Punkt (−1 = außerhalb)
    ort: Vec<[f32; 2]>,
    quelle: [usize; 2],
}

impl Draufsicht {
    pub fn neu(k: &Kalib, feld: [f64; 2], quelle: [usize; 2]) -> Option<Draufsicht> {
        let k = k.fuer(quelle[0] as f64, quelle[1] as f64)?;
        let pro = (1100.0 / feld[0].max(feld[1])).min(4.0);
        let (w, h) = ((feld[0] * pro).round().max(1.0) as usize, (feld[1] * pro).round().max(1.0) as usize);
        let mut ort = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let q = k.ins_bild(P::new((i as f64 + 0.5) / w as f64 * feld[0], (1.0 - (j as f64 + 0.5) / h as f64) * feld[1]));
                let drin = q.x >= 0.5 && q.y >= 0.5 && q.x < quelle[0] as f64 - 1.5 && q.y < quelle[1] as f64 - 1.5;
                ort.push(if drin { [q.x as f32 - 0.5, q.y as f32 - 0.5] } else { [-1.0, -1.0] });
            }
        }
        Some(Draufsicht { w, h, ort, quelle })
    }

    pub fn passt(&self, b: &Farbbild) -> bool {
        self.quelle == [b.w, b.h]
    }

    /// RGB-Punkte der Draufsicht, Zeile 0 = hinten
    pub fn rechnen(&self, b: &Farbbild) -> Vec<u8> {
        let mut o = vec![40u8; self.w * self.h * 3];
        for (z, q) in o.chunks_exact_mut(3).zip(&self.ort) {
            if q[0] < 0.0 {
                continue;
            }
            let (x, y) = (q[0] as usize, q[1] as usize);
            let (fx, fy) = (q[0] - x as f32, q[1] - y as f32);
            let i = (y * b.w + x) * 3;
            let u = i + b.w * 3;
            for c in 0..3 {
                let a = b.rgb[i + c] as f32 * (1.0 - fx) + b.rgb[i + 3 + c] as f32 * fx;
                let d = b.rgb[u + c] as f32 * (1.0 - fx) + b.rgb[u + 3 + c] as f32 * fx;
                z[c] = (a * (1.0 - fy) + d * fy) as u8;
            }
        }
        o
    }
}
