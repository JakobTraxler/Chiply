//! Konturen verschieben, drehen, spiegeln, skalieren, vervielfältigen, verbinden, gruppieren.

use crate::fraes::cam;
use crate::fraes::geom::*;
use crate::fraes::model::*;
use std::collections::BTreeSet;

/// Lineare Abbildung mit Verschiebung
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Abb {
    pub m: [f64; 4],
    pub t: P,
}

impl Abb {
    pub fn schieben(d: P) -> Abb {
        Abb { m: [1.0, 0.0, 0.0, 1.0], t: d }
    }
    fn um(m: [f64; 4], c: P) -> Abb {
        Abb { m, t: P::new(c.x - m[0] * c.x - m[1] * c.y, c.y - m[2] * c.x - m[3] * c.y) }
    }
    pub fn drehen(grad: f64, c: P) -> Abb {
        let (s, k) = grad.to_radians().sin_cos();
        Abb::um([k, -s, s, k], c)
    }
    /// links/rechts bzw. oben/unten vertauschen
    pub fn spiegeln(lr: bool, c: P) -> Abb {
        Abb::um(if lr { [-1.0, 0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0, -1.0] }, c)
    }
    pub fn skalieren(fx: f64, fy: f64, c: P) -> Abb {
        Abb::um([fx, 0.0, 0.0, fy], c)
    }
    /// erst diese Abbildung, dann `b`
    pub fn dann(&self, b: &Abb) -> Abb {
        let (a, m) = (&self.m, &b.m);
        Abb { m: [m[0] * a[0] + m[1] * a[2], m[0] * a[1] + m[1] * a[3], m[2] * a[0] + m[3] * a[2], m[2] * a[1] + m[3] * a[3]], t: b.p(self.t) }
    }
    pub fn p(&self, q: P) -> P {
        P::new(self.m[0] * q.x + self.m[1] * q.y + self.t.x, self.m[2] * q.x + self.m[3] * q.y + self.t.y)
    }
    fn contour(&self, c: &Contour) -> Contour {
        let mut o = c.clone();
        for q in o.pts.iter_mut() {
            *q = self.p(*q);
        }
        let (a, b) = (P::new(self.m[0], self.m[2]), P::new(self.m[1], self.m[3]));
        o.circle = c.circle.filter(|_| (a.len() - b.len()).abs() < 1e-9 && a.dot(b).abs() < 1e-9).map(|(m, r)| (self.p(m), r * a.len()));
        o.from_sketch = false;
        if let Some(r) = o.relief.as_mut() {
            r.lage = r.lage.dann(self);
        }
        o
    }
}

pub fn bbox_of(p: &Project, ids: &BTreeSet<usize>) -> BBox {
    let mut b = BBox::empty();
    for c in ids.iter().filter_map(|&i| p.contours.get(i)) {
        let x = c.bbox();
        b.add(x.min);
        b.add(x.max);
    }
    b
}

/// gewählte Konturen verändern
pub fn anwenden(p: &mut Project, ids: &BTreeSet<usize>, a: Abb) {
    // von Hand gesetzte Haltestege wandern mit ihrer Kontur
    for k in 0..p.ops.len() {
        for m in 0..p.ops[k].tab_at.len() {
            let q = p.ops[k].tab_at[m];
            if ids.iter().any(|i| p.ops[k].contours.contains(i) && p.contours.get(*i).map_or(false, |c| cam::auf_kontur(c, q))) {
                p.ops[k].tab_at[m] = a.p(q);
            }
        }
    }
    for &i in ids {
        if let Some(c) = p.contours.get_mut(i) {
            *c = a.contour(c);
        }
    }
    // Startpunkte mitnehmen, wenn die ganze Bearbeitung bewegt wurde
    for o in p.ops.iter_mut() {
        if !o.contours.is_empty() && o.contours.iter().all(|c| ids.contains(c)) {
            o.start_pt = o.start_pt.map(|q| a.p(q));
        }
    }
    // Texte bleiben änderbar, solange sie nur verschoben, gedreht oder gleichmäßig skaliert werden
    let (u, v) = (P::new(a.m[0], a.m[2]), P::new(a.m[1], a.m[3]));
    let gleich = (u.len() - v.len()).abs() < 1e-9 && u.dot(v).abs() < 1e-9 && u.cross(v) > 0.0;
    let contours = &p.contours;
    p.texts.retain_mut(|t| {
        let mut its = contours.iter().enumerate().filter(|(_, c)| c.group == t.group).map(|(i, _)| ids.contains(&i));
        let (some, all) = its.try_fold((false, true), |s: (bool, bool), x| Some((s.0 || x, s.1 && x))).unwrap_or((false, false));
        if !some {
            return true;
        }
        if !all || !gleich {
            return false;
        }
        let q = a.p(P::new(t.x, t.y));
        t.x = q.x;
        t.y = q.y;
        t.angle += u.angle().to_degrees();
        t.height *= u.len();
        true
    });
    analyze_nesting(&mut p.contours);
}

/// alle Konturen, die mit `i` in einer Gruppe sind (oder nur `i`)
pub fn gruppe_von(p: &Project, i: usize) -> Vec<usize> {
    match p.contours.get(i).map(|c| c.group) {
        Some(g) if g != 0 => p.contours.iter().enumerate().filter(|(_, c)| c.group == g).map(|x| x.0).collect(),
        Some(_) => vec![i],
        None => vec![],
    }
}

/// Kopien anlegen; Bearbeitungen der Vorlage gelten auch für die Kopien. Liefert die neuen Konturen.
pub fn kopieren(p: &mut Project, ids: &BTreeSet<usize>, lagen: &[Abb]) -> BTreeSet<usize> {
    let mut neu = BTreeSet::new();
    // Haltestege von Hand, die zur Vorlage gehören
    let stege: Vec<Vec<P>> = p.ops.iter().map(|o| o.tab_at.iter().copied().filter(|q| ids.iter().any(|i| o.contours.contains(i) && p.contours.get(*i).map_or(false, |c| cam::auf_kontur(c, *q)))).collect()).collect();
    for a in lagen {
        for (o, s) in p.ops.iter_mut().zip(&stege) {
            o.tab_at.extend(s.iter().map(|q| a.p(*q)));
        }
        let mut map: Vec<(usize, usize)> = Vec::new();
        let mut groups: Vec<(u32, u32)> = Vec::new();
        for &i in ids {
            let Some(c) = p.contours.get(i) else { continue };
            let mut c = a.contour(c);
            if c.group != 0 {
                let g = match groups.iter().find(|g| g.0 == c.group) {
                    Some(g) => g.1,
                    None => {
                        let n = next_group(p) + groups.len() as u32;
                        groups.push((c.group, n));
                        n
                    }
                };
                c.group = g;
            }
            map.push((i, p.contours.len()));
            neu.insert(p.contours.len());
            p.contours.push(c);
        }
        for o in p.ops.iter_mut() {
            for (alt, n) in &map {
                if o.contours.contains(alt) {
                    o.contours.push(*n);
                }
                if o.islands.contains(alt) {
                    o.islands.push(*n);
                }
            }
        }
    }
    analyze_nesting(&mut p.contours);
    neu
}

pub fn next_group(p: &Project) -> u32 {
    p.contours.iter().map(|c| c.group).chain(p.texts.iter().map(|t| t.group)).max().unwrap_or(0) + 1
}

/// Bearbeitungen eines Teils auf alle gleichen Teile übertragen (auch gedreht oder gespiegelt liegende).
/// Gibt zurück, auf wie viele Teile und Konturen.
pub fn uebertragen(p: &mut Project, vorlage: &BTreeSet<usize>, teile: &[BTreeSet<usize>]) -> (usize, usize) {
    // Merkmal einer Kontur, das Drehen und Spiegeln nicht ändert: Fläche, Umfang, Abstand zur Mitte des Umrisses
    let merkmal = |p: &Project, t: &BTreeSet<usize>| -> Vec<(usize, [f64; 3])> {
        let gross = t.iter().copied().max_by(|a, b| area(&p.contours[*a].pts).abs().total_cmp(&area(&p.contours[*b].pts).abs()));
        let m = gross.map_or(P::new(0.0, 0.0), |i| schwerpunkt(&p.contours[i].pts));
        t.iter().map(|&i| (i, [area(&p.contours[i].pts).abs().sqrt(), perimeter(&p.contours[i].pts, p.contours[i].closed), schwerpunkt(&p.contours[i].pts).dist(m)])).collect()
    };
    let v = merkmal(p, vorlage);
    let gleich = |a: &[f64; 3], b: &[f64; 3]| (a[0] - b[0]).abs() < 0.03 && (a[1] - b[1]).abs() < 0.03 + 0.001 * a[1] && (a[2] - b[2]).abs() < 0.05;
    let (mut n, mut m) = (0, 0);
    for t in teile.iter().filter(|t| t.len() == vorlage.len() && t.is_disjoint(vorlage)) {
        let w = merkmal(p, t);
        let mut frei = w.clone();
        // jede Kontur der Vorlage braucht genau ein Gegenstück
        let paare: Option<Vec<(usize, usize)>> = v.iter().map(|(i, a)| frei.iter().position(|(_, b)| gleich(a, b)).map(|k| (*i, frei.swap_remove(k).0))).collect();
        let Some(paare) = paare else { continue };
        n += 1;
        for o in p.ops.iter_mut() {
            for (alt, neu) in &paare {
                if o.contours.contains(alt) && !o.contours.contains(neu) {
                    o.contours.push(*neu);
                    m += 1;
                }
                if o.islands.contains(alt) && !o.islands.contains(neu) {
                    o.islands.push(*neu);
                }
            }
        }
    }
    (n, m)
}

/// Schwerpunkt der Linie
fn schwerpunkt(l: &[P]) -> P {
    let (mut s, mut u) = (P::new(0.0, 0.0), 0.0);
    for k in 0..l.len() {
        let (a, b) = (l[k], l[(k + 1) % l.len()]);
        let d = a.dist(b);
        s = s.add(a.add(b).mul(d / 2.0));
        u += d;
    }
    if u > 1e-12 { s.mul(1.0 / u) } else { l.first().copied().unwrap_or(P::new(0.0, 0.0)) }
}

/// Weitere Zeichnung rechts neben alles Vorhandene (auch das Rohteil) setzen, unten bündig; gibt die neuen Konturen zurück
pub fn dazu(p: &mut Project, neu: Vec<Contour>) -> BTreeSet<usize> {
    let mut da = bbox_of(p, &(0..p.contours.len()).collect());
    if let Some(s) = &p.stock {
        let b = s.bbox();
        da.add(b.min);
        da.add(b.max);
    }
    let mut b = BBox::empty();
    for c in &neu {
        let k = c.bbox();
        b.add(k.min);
        b.add(k.max);
    }
    let v = if da.is_valid() && b.is_valid() { P::new(da.max.x + 10.0 - b.min.x, da.min.y - b.min.y) } else { P::new(0.0, 0.0) };
    let a = Abb::schieben(v);
    let n = p.contours.len();
    p.contours.extend(neu.iter().map(|c| a.contour(c)));
    analyze_nesting(&mut p.contours);
    (n..p.contours.len()).collect()
}

/// Konturen löschen; Bearbeitungen und Indizes werden angepasst
pub fn loeschen(p: &mut Project, ids: &BTreeSet<usize>) {
    let mut map = Vec::with_capacity(p.contours.len());
    let mut n = 0;
    for i in 0..p.contours.len() {
        if ids.contains(&i) {
            map.push(None);
        } else {
            map.push(Some(n));
            n += 1;
        }
    }
    let mut i = 0;
    p.contours.retain(|_| {
        i += 1;
        map[i - 1].is_some()
    });
    for o in p.ops.iter_mut() {
        o.contours = o.contours.iter().filter_map(|&c| map.get(c).copied().flatten()).collect();
        o.islands = o.islands.iter().filter_map(|&c| map.get(c).copied().flatten()).collect();
    }
    let used: BTreeSet<u32> = p.contours.iter().map(|c| c.group).collect();
    p.texts.retain(|t| used.contains(&t.group));
    analyze_nesting(&mut p.contours);
}

/// Konturen einer Gruppe durch neue ersetzen (Text geändert), Bearbeitungen bleiben zugeordnet
pub fn ersetzen(p: &mut Project, group: u32, neu: Vec<(Vec<P>, bool)>) -> BTreeSet<usize> {
    let alt: BTreeSet<usize> = p.contours.iter().enumerate().filter(|(_, c)| c.group == group).map(|x| x.0).collect();
    let ops: Vec<usize> = p.ops.iter().enumerate().filter(|(_, o)| o.contours.iter().any(|c| alt.contains(c))).map(|x| x.0).collect();
    let isl: Vec<usize> = p.ops.iter().enumerate().filter(|(_, o)| o.islands.iter().any(|c| alt.contains(c))).map(|x| x.0).collect();
    let keep = p.texts.clone();
    loeschen(p, &alt);
    p.texts = keep;
    let first = p.contours.len();
    for (pts, closed) in neu {
        let circle = if closed { fit_circle(&pts, 0.01) } else { None };
        p.contours.push(Contour { pts, closed, circle, depth: 0, parent: None, from_sketch: false, group, relief: None });
    }
    let ids: BTreeSet<usize> = (first..p.contours.len()).collect();
    for o in ops {
        p.ops[o].contours.extend(ids.iter().copied());
    }
    for o in isl {
        p.ops[o].islands.extend(ids.iter().copied());
    }
    analyze_nesting(&mut p.contours);
    ids
}

/// Offene Linien der Auswahl an den nächstgelegenen Enden verbinden (auch über Lücken).
/// `schliessen` = zum Schluss Anfang und Ende verbinden. Liefert die neue Kontur.
pub fn verbinden(p: &mut Project, ids: &BTreeSet<usize>, schliessen: bool) -> Result<usize, String> {
    let mut rest: Vec<Vec<P>> = ids.iter().filter_map(|&i| p.contours.get(i)).filter(|c| !c.closed).map(|c| c.pts.clone()).collect();
    if rest.is_empty() {
        return Err("Zum Verbinden offene Linien wählen – geschlossene Konturen sind schon fertig".into());
    }
    let mut l = rest.remove(0);
    while !rest.is_empty() {
        let mut best = (f64::INFINITY, 0, 0);
        for (i, r) in rest.iter().enumerate() {
            let (a, b, s, e) = (l[0], *l.last().unwrap(), r[0], *r.last().unwrap());
            for (k, d) in [b.dist(s), b.dist(e), a.dist(e), a.dist(s)].into_iter().enumerate() {
                if d < best.0 {
                    best = (d, i, k);
                }
            }
        }
        let mut r = rest.remove(best.1);
        match best.2 {
            0 => {}
            1 => r.reverse(),
            2 => std::mem::swap(&mut l, &mut r),
            _ => {
                r.reverse();
                std::mem::swap(&mut l, &mut r);
            }
        }
        let skip = usize::from(l.last().unwrap().dist(r[0]) < 1e-6);
        l.extend_from_slice(&r[skip..]);
    }
    let zu = schliessen || l.len() > 2 && l[0].dist(*l.last().unwrap()) < 0.02;
    if zu {
        while l.len() > 3 && l[0].dist(*l.last().unwrap()) < 0.02 {
            l.pop();
        }
        if l.len() < 3 {
            return Err("Daraus lässt sich keine geschlossene Kontur machen".into());
        }
    }
    let weg: BTreeSet<usize> = ids.iter().copied().filter(|&i| p.contours.get(i).map_or(false, |c| !c.closed)).collect();
    // Bearbeitungen, in denen eines der Stücke war, bekommen die neue Kontur
    let ops: Vec<usize> = p.ops.iter().enumerate().filter(|(_, o)| o.contours.iter().any(|c| weg.contains(c))).map(|x| x.0).collect();
    loeschen(p, &weg);
    let l = simplify(&l, zu, 1e-5);
    let circle = if zu { fit_circle(&l, 0.01) } else { None };
    p.contours.push(Contour { pts: l, closed: zu, circle, depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
    let n = p.contours.len() - 1;
    for o in ops {
        p.ops[o].contours.push(n);
    }
    analyze_nesting(&mut p.contours);
    Ok(n)
}

/// Kopierte Konturen mit den Bearbeitungen, zu denen sie gehören
#[derive(Clone, Debug, Default)]
pub struct Zwischenablage {
    stuecke: Vec<(Contour, Vec<(String, bool)>)>,
}

impl Zwischenablage {
    pub fn aus(p: &Project, ids: &BTreeSet<usize>) -> Self {
        let stuecke = ids
            .iter()
            .filter_map(|&i| {
                let c = p.contours.get(i)?.clone();
                let mut o: Vec<(String, bool)> = p.ops.iter().filter(|o| o.contours.contains(&i)).map(|o| (o.name.clone(), false)).collect();
                o.extend(p.ops.iter().filter(|o| o.islands.contains(&i)).map(|o| (o.name.clone(), true)));
                Some((c, o))
            })
            .collect();
        Zwischenablage { stuecke }
    }
    pub fn leer(&self) -> bool {
        self.stuecke.is_empty()
    }
    pub fn mitte(&self) -> P {
        let mut b = BBox::empty();
        for q in self.stuecke.iter().flat_map(|s| s.0.pts.iter()) {
            b.add(*q);
        }
        b.center()
    }
    /// einfügen, Mitte bei `m`; gleichnamige Bearbeitungen gelten auch für die Kopien
    pub fn einfuegen(&self, p: &mut Project, m: P) -> BTreeSet<usize> {
        let a = Abb::schieben(m.sub(self.mitte()));
        let basis = next_group(p);
        let mut gruppen: Vec<u32> = Vec::new();
        let mut neu = BTreeSet::new();
        for (c, ops) in &self.stuecke {
            let mut c = a.contour(c);
            if c.group != 0 {
                let k = gruppen.iter().position(|g| *g == c.group).unwrap_or_else(|| {
                    gruppen.push(c.group);
                    gruppen.len() - 1
                });
                c.group = basis + k as u32;
            }
            let n = p.contours.len();
            p.contours.push(c);
            neu.insert(n);
            for (name, insel) in ops {
                if let Some(o) = p.ops.iter_mut().find(|o| &o.name == name) {
                    if *insel { &mut o.islands } else { &mut o.contours }.push(n);
                }
            }
        }
        analyze_nesting(&mut p.contours);
        neu
    }
}

/// Auswahl als DXF (mm), Kreise bleiben Kreise. X0 Y0 liegt an der linken unteren Ecke der Auswahl.
pub fn als_dxf(p: &Project, ids: &BTreeSet<usize>) -> String {
    let o = bbox_of(p, ids).min;
    let mut s = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for c in ids.iter().filter_map(|&i| p.contours.get(i)) {
        if let Some((m, r)) = c.circle {
            s += &format!("0\nCIRCLE\n8\n0\n10\n{:.6}\n20\n{:.6}\n40\n{:.6}\n", m.x - o.x, m.y - o.y, r);
        } else {
            s += &format!("0\nLWPOLYLINE\n8\n0\n90\n{}\n70\n{}\n", c.pts.len(), c.closed as i32);
            for q in &c.pts {
                s += &format!("10\n{:.6}\n20\n{:.6}\n", q.x - o.x, q.y - o.y);
            }
        }
    }
    s + "0\nENDSEC\n0\nEOF\n"
}
