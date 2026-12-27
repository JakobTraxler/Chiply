//! Geladene Konturen (DXF, STEP, SVG) als Skizze mit Linien, Bögen, Rundungen und Kreisen öffnen.

use super::model::*;
use crate::geom::P;
use crate::profile::{Corner, SegKind};
use crate::sketch::{Con, SkEdge, SkPt, Sketch};

/// ab so vielen Linien und Bögen wird die Skizze zäh
pub const GRENZE: usize = 4000;

fn tangente(s: &crate::profile::PSeg, ende: bool) -> P {
    match s.kind {
        SegKind::Line => s.b.sub(s.a).norm(),
        SegKind::Arc { c, ccw } => {
            let q = if ende { s.b } else { s.a };
            let l = q.sub(c).norm().left();
            if ccw { l } else { l.mul(-1.0) }
        }
    }
}

/// `basis` = vorhandene Skizze, zu der die Konturen dazukommen; `tol` = erlaubte Abweichung in mm
pub fn skizze(p: &Project, welche: &[usize], basis: Option<Sketch>, tol: f64) -> Sketch {
    let mut sk = basis.unwrap_or_default();
    sk.frei = true;
    let punkt = |sk: &mut Sketch, q: P, corner: Corner| {
        sk.pts.push(SkPt { z: q.x, r: q.y, corner });
        sk.pts.len() - 1
    };
    for c in welche.iter().filter_map(|&i| p.contours.get(i)) {
        if let Some((m, r)) = c.circle {
            let i = punkt(&mut sk, P::new(m.x, m.y), Corner::None);
            sk.cons.push(Con::Circle(i, (2000.0 * r).round() / 1000.0));
            continue;
        }
        let pts: Vec<P> = c.pts.iter().map(|q| P::new(q.x, q.y)).collect();
        let segs = if tol > 0.02 { crate::bogen::grob(&pts, c.closed, tol) } else { crate::bogen::zerlegen(&pts, c.closed, tol) };
        let n = segs.len();
        if n == 0 {
            continue;
        }
        let linie = |i: usize| matches!(segs[i % n].kind, SegKind::Line);
        // Rundung zwischen zwei Linien: als Rundung an der gedachten Ecke, dann bleibt sie beim Ändern erhalten
        let mut ecke: Vec<Option<(P, f64, f64)>> = (0..n)
            .map(|i| {
                let SegKind::Arc { c: m, .. } = segs[i].kind else { return None };
                if !c.closed && (i == 0 || i + 1 == n) || n < 3 || !linie(i + n - 1) || !linie(i + 1) {
                    return None;
                }
                let (v, w) = (&segs[(i + n - 1) % n], &segs[(i + 1) % n]);
                let (t1, t2) = (tangente(v, true), tangente(w, false));
                let gleich = |a: P, b: P| a.cross(b).abs() < 0.03 && a.dot(b) > 0.0;
                let quer = t1.cross(t2);
                if !gleich(t1, tangente(&segs[i], false)) || !gleich(t2, tangente(&segs[i], true)) || quer.abs() < 0.05 {
                    return None;
                }
                let l = w.a.sub(v.b).cross(t2) / quer;
                (l > 0.0).then(|| (v.b.add(t1.mul(l)), segs[i].a.dist(m), l))
            })
            .collect();
        // Platz: die Skizze kürzt jede Linie an einer Ecke höchstens um knapp die Hälfte
        loop {
            let ort = |i: usize, vorn: bool| {
                // Ende der Linie i, verlängert bis zur gedachten Ecke
                let k = if vorn { (i + n - 1) % n } else { (i + 1) % n };
                ecke[k].map_or(if vorn { segs[i].a } else { segs[i].b }, |e| e.0)
            };
            let eng = (0..n).find(|&i| {
                ecke[i].map_or(false, |(_, _, l)| {
                    let (v, w) = ((i + n - 1) % n, (i + 1) % n);
                    ort(v, true).dist(ort(v, false)) * 0.489 < l || ort(w, true).dist(ort(w, false)) * 0.489 < l
                })
            });
            match eng {
                Some(i) => ecke[i] = None,
                None => break,
            }
        }
        // Punkte und Kanten
        let runden = |r: f64| if (r * 100.0 - (r * 100.0).round()).abs() < 0.4 { (r * 100.0).round() / 100.0 } else { (r * 10000.0).round() / 10000.0 };
        let mut erste = None;
        let mut letzter = None;
        let kanten0 = sk.edges.len();
        let folge: Vec<usize> = (0..n).filter(|&i| ecke[i].is_none()).collect();
        for (k, &i) in folge.iter().enumerate() {
            let s = &segs[i];
            let a = match letzter {
                Some(a) => a,
                None => {
                    let v = (i + n - 1) % n;
                    let q = if c.closed || i > 0 { ecke[v].map(|e| (e.0, Corner::Radius(runden(e.1)))) } else { None };
                    let (q, co) = q.unwrap_or((s.a, Corner::None));
                    punkt(&mut sk, q, co)
                }
            };
            erste.get_or_insert(a);
            let b = if c.closed && k + 1 == folge.len() {
                erste.unwrap()
            } else {
                let w = (i + 1) % n;
                let (q, co) = ecke[w].filter(|_| c.closed || i + 1 < n).map_or((s.b, Corner::None), |e| (e.0, Corner::Radius(runden(e.1))));
                punkt(&mut sk, q, co)
            };
            let radius = match s.kind {
                SegKind::Line => 0.0,
                SegKind::Arc { c: m, .. } => s.a.dist(m) * if s.b.sub(s.a).cross(m.sub(s.a)) > 0.0 { 1.0 } else { -1.0 },
            };
            sk.edges.push(SkEdge { a, b, radius });
            letzter = Some(b);
        }
        // waagrecht/senkrecht festhalten; bei sehr vielen Kanten nicht, das macht das Ziehen zäh
        if sk.edges.len() - kanten0 <= 120 {
            for e in kanten0..sk.edges.len() {
                let k = sk.edges[e];
                let d = sk.pts[k.b].p().sub(sk.pts[k.a].p());
                if k.radius == 0.0 && d.y.abs() < 1e-4 && d.x.abs() > 0.01 {
                    sk.cons.push(Con::H(e));
                } else if k.radius == 0.0 && d.x.abs() < 1e-4 && d.y.abs() > 0.01 {
                    sk.cons.push(Con::V(e));
                }
            }
        }
    }
    sk
}
