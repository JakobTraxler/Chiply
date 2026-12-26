//! Taschen räumen: merkt sich auf einem Raster, was in einer Ebene schon frei ist.
//! Damit wird nur einmal je Ebene ins volle Material eingetaucht, dazwischen in der Tiefe
//! verbunden oder kurz abgehoben und in schon freiem Bereich abgesenkt.
//! Dazu die Strategien „Spirale“ und „Adaptiv“ (gleichbleibender Eingriff).

use crate::fraes::cam::LoopWalker;
use crate::fraes::geom::*;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::f64::consts::PI;
use std::sync::Mutex;

/// Raster „hier ist auf dieser Tiefe schon gefräst“
pub struct Frei {
    x0: f64,
    y0: f64,
    pub h: f64,
    nx: usize,
    ny: usize,
    v: Vec<bool>,
    r: f64,
}

impl Frei {
    pub fn new(bb: BBox, r: f64, cell: f64, max_cells: f64) -> Self {
        let (w, d) = (bb.max.x - bb.min.x + 4.0 * r, bb.max.y - bb.min.y + 4.0 * r);
        let h = cell.max((w * d / max_cells).sqrt());
        let nx = (w / h).ceil() as usize + 1;
        let ny = (d / h).ceil() as usize + 1;
        Frei { x0: bb.min.x - 2.0 * r, y0: bb.min.y - 2.0 * r, h, nx, ny, v: vec![false; nx * ny], r }
    }
    /// Zellen vorab als frei markieren (Restmaterial: Bereich des größeren Werkzeugs)
    pub fn fill(&mut self, f: &dyn Fn(P) -> bool) {
        for j in 0..self.ny {
            for i in 0..self.nx {
                let q = P::new(self.x0 + (i as f64 + 0.5) * self.h, self.y0 + (j as f64 + 0.5) * self.h);
                if f(q) {
                    self.v[j * self.nx + i] = true;
                }
            }
        }
    }
    /// Zeilenweise über die Zellen innerhalb des Kreises; `f` bekommt den Indexbereich, true = abbrechen
    fn rows(&self, c: P, r: f64, mut f: impl FnMut(usize, usize) -> bool) -> bool {
        if r <= 0.0 {
            return false;
        }
        let j0 = ((c.y - r - self.y0) / self.h - 0.5).ceil().max(0.0) as usize;
        let j1 = ((c.y + r - self.y0) / self.h - 0.5).floor();
        if j1 < 0.0 {
            return false;
        }
        for j in j0..=(j1 as usize).min(self.ny - 1) {
            let dy = self.y0 + (j as f64 + 0.5) * self.h - c.y;
            let w = (r * r - dy * dy).max(0.0).sqrt();
            let i0 = ((c.x - w - self.x0) / self.h - 0.5).ceil().max(0.0) as usize;
            let i1 = ((c.x + w - self.x0) / self.h - 0.5).floor();
            if i1 < i0 as f64 {
                continue;
            }
            let i1 = (i1 as usize).min(self.nx - 1);
            if i0 <= i1 && f(j * self.nx + i0, j * self.nx + i1 + 1) {
                return true;
            }
        }
        false
    }
    pub fn stamp(&mut self, c: P) {
        let mut spans: Vec<(usize, usize)> = Vec::with_capacity(64);
        self.rows(c, self.r, |a, b| {
            spans.push((a, b));
            false
        });
        for (a, b) in spans {
            self.v[a..b].fill(true);
        }
    }
    pub fn stamp_path(&mut self, pts: &[P]) {
        let Some(&p0) = pts.first() else { return };
        self.stamp(p0);
        let mut last = p0;
        for w in pts.windows(2) {
            let n = (w[0].dist(w[1]) / (1.5 * self.h)).ceil().max(1.0) as usize;
            for k in 1..=n {
                let q = w[0].lerp(w[1], k as f64 / n as f64);
                if q.dist(last) >= self.h || k == n && q.dist(last) > 0.3 * self.h {
                    self.stamp(q);
                    last = q;
                }
            }
        }
    }
    /// neu zerspante Fläche (Zellen), wenn das Werkzeug an c steht
    pub fn new_cells(&self, c: P) -> usize {
        let mut n = 0;
        self.rows(c, self.r, |a, b| {
            n += self.v[a..b].iter().filter(|x| !**x).count();
            false
        });
        n
    }
    /// steht das Werkzeug hier ganz im Freien?
    pub fn clear(&self, c: P) -> bool {
        !self.rows(c, self.r - 1.3 * self.h, |a, b| self.v[a..b].iter().any(|x| !*x))
    }
    /// streng geprüft: hier steht höchstens noch ein Hauch (unter einer Rasterbreite), Eilgang erlaubt
    pub fn frei_fuer_eilgang(&self, a: P, b: P) -> bool {
        let n = (a.dist(b) / (self.r * 0.15)).ceil().max(1.0) as usize;
        (0..=n).all(|k| !self.rows(a.lerp(b, k as f64 / n as f64), self.r - 0.4 * self.h, |x, y| self.v[x..y].iter().any(|c| !*c)))
    }
    pub fn corridor(&self, a: P, b: P) -> bool {
        let n = (a.dist(b) / (self.r * 0.3)).ceil().max(1.0) as usize;
        (0..=n).all(|k| self.clear(a.lerp(b, k as f64 / n as f64)))
    }
}

#[derive(PartialEq)]
struct Node(f64, i64, i64);
impl Eq for Node {}
impl PartialOrd for Node {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Node {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal).then(self.1.cmp(&o.1)).then(self.2.cmp(&o.2))
    }
}

/// Weg in der Tiefe von a nach b (Zwischenpunkte + b). `ok(p, q)` prüft ein gerades Stück.
pub fn route(a: P, b: P, step: f64, ok: &dyn Fn(P, P) -> bool, max_len: f64) -> Option<Vec<P>> {
    if ok(a, b) {
        return Some(vec![b]);
    }
    let at = |i: i64, j: i64| P::new(a.x + i as f64 * step, a.y + j as f64 * step);
    let mut dist: HashMap<(i64, i64), (f64, (i64, i64))> = HashMap::new();
    let mut heap = BinaryHeap::new();
    dist.insert((0, 0), (0.0, (0, 0)));
    heap.push(Node(a.dist(b), 0, 0));
    let mut done: std::collections::HashSet<(i64, i64)> = Default::default();
    let mut goal = None;
    let mut n = 0;
    while let Some(Node(_, i, j)) = heap.pop() {
        if !done.insert((i, j)) {
            continue;
        }
        n += 1;
        if n > 6000 {
            return None;
        }
        let p = at(i, j);
        let g = dist[&(i, j)].0;
        if p.dist(b) <= 1.6 * step && ok(p, b) {
            goal = Some((i, j));
            break;
        }
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let k = (i + di, j + dj);
            if done.contains(&k) {
                continue;
            }
            let q = at(k.0, k.1);
            let ng = g + p.dist(q);
            if ng + q.dist(b) > max_len || dist.get(&k).map_or(false, |d| d.0 <= ng) || !ok(p, q) {
                continue;
            }
            dist.insert(k, (ng, (i, j)));
            heap.push(Node(ng + q.dist(b), k.0, k.1));
        }
    }
    let mut k = goal?;
    let mut pts = vec![b, at(k.0, k.1)];
    while k != (0, 0) {
        k = dist[&k].1;
        pts.push(at(k.0, k.1));
    }
    pts.reverse();
    // Ecken abkürzen
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < pts.len() {
        let mut j = pts.len() - 1;
        while j > i + 1 && !ok(pts[i], pts[j]) {
            j -= 1;
        }
        out.push(pts[j]);
        i = j;
    }
    Some(out)
}

/// Bahn eines Taschenschritts
pub enum Cut {
    /// geschlossene Schleife (Anfang frei wählbar)
    Loop(Vec<P>),
    /// offene Bahn
    Line(Vec<P>),
    /// offene Bahn, die nur aus freiem Bereich heraus begonnen wird
    Row(Vec<P>),
    /// Wirbelbahn: Punkte, Mitte des ersten Kreises
    Troch(Vec<P>, P),
}

/// Punkte je Wirbel
pub const TROCH_K: usize = 24;
/// Liegt das Bahnstück zum Punkt j auf der Rückseite des Wirbels (in der Luft)?
pub fn troch_air(j: usize) -> bool {
    j > TROCH_K && (14..=23).contains(&(j % TROCH_K))
}

impl Cut {
    pub fn closed_pts(&self) -> Vec<P> {
        match self {
            Cut::Loop(l) => {
                let mut v = l.clone();
                v.extend(l.first().copied());
                v
            }
            Cut::Line(l) | Cut::Row(l) | Cut::Troch(l, _) => l.clone(),
        }
    }
}

pub enum Enter {
    /// Helix um c mit Radius, dann zum Bahnanfang
    Helix(P, f64),
    /// Helix auf dem ersten Wirbel um c
    Wirbel(P),
    /// Rampe entlang der Schleife (endet am Anfang der Schleife)
    RampLoop(Vec<P>),
    /// Rampe hin und her auf dem Anfang der offenen Bahn
    RampLine(Vec<P>),
    Senkrecht,
    /// in ein vorgebohrtes Loch, dann diesen Weg zum Bahnanfang
    Loch(P, Vec<P>),
}

pub enum Step {
    /// ins volle Material eintauchen; endet bei `start` auf Tiefe
    Enter { start: P, how: Enter },
    /// abheben, hinüber, in freiem Bereich absenken
    Hop(P),
    /// in der Tiefe fahren
    Go(Vec<P>),
    /// kurz seitlich ins Material zum Anfang der nächsten Bahn (Adaptiv Speed)
    Seite(P),
    /// in der Tiefe durch geräumten Bereich, schneller als beim Schneiden; das letzte Stück normal
    Luft(Vec<P>),
    /// im schon geräumten Bereich im Eilgang knapp über dem Grund fahren
    Frei(Vec<P>),
    /// Wirbelbahn
    Troch(Vec<P>),
}

pub struct Ctx<'a> {
    pub bb: BBox,
    pub r: f64,
    pub stepover: f64,
    /// gerades Stück liegt ganz in der erlaubten Fläche
    pub safe: &'a dyn Fn(P, P) -> bool,
    pub helix_fits: &'a dyn Fn(P, f64) -> bool,
    /// Helix-Radius (None = Rampe), Rampe erlaubt?
    pub helix: Option<f64>,
    pub ramp: bool,
    pub drill: Option<P>,
    /// so weit darf es vom Ende einer Bahn direkt durchs Material zur nächsten gehen (0 = nie)
    pub direkt: f64,
    pub pre: Option<&'a dyn Fn(P) -> bool>,
    /// Sekunden je mm in der Tiefe und fester Aufwand für einmal Abheben
    pub s_per_mm: f64,
    pub hop_s: f64,
    /// Sekunden je mm im Eilgang
    pub s_rapid: f64,
    /// Bahn an der Wand (wird immer ganz gefahren)
    pub wand: &'a dyn Fn(P) -> bool,
}

/// Ablauf einer Ebene planen (gilt für alle Ebenen gleich)
pub fn plan(seq: Vec<Cut>, cx: &Ctx) -> Vec<Step> {
    let mut frei = Frei::new(cx.bb, cx.r, cx.r / 14.0, 3.0e6);
    if let Some(f) = cx.pre {
        frei.fill(f);
    }
    let mut out: Vec<Step> = Vec::new();
    let mut pos: Option<P> = None;
    let mut drill = cx.drill;
    let mut seq: std::collections::VecDeque<Cut> = seq.into();
    while let Some(cut) = seq.pop_front() {
        let mut cut = cut;
        // Innere Schleifen nur dort fahren, wo wirklich noch etwas steht
        if let (Cut::Loop(l), Some(p)) = (&cut, pos) {
            if !(cx.wand)(l[0]) {
                if let Some(parts) = noch_voll(&frei, l, p, cx.r) {
                    for l in parts.into_iter().rev() {
                        seq.push_front(Cut::Row(l));
                    }
                    continue;
                }
            }
        }
        match (&mut cut, pos.or(drill)) {
            (Cut::Loop(l), Some(p)) => *l = rotate_to_point(l, p),
            (Cut::Line(l), Some(p)) if pos.is_some() && l.len() > 1 && l[l.len() - 1].dist(p) + 1e-6 < l[0].dist(p) => l.reverse(),
            _ => {}
        }
        let row = matches!(cut, Cut::Row(_));
        let start = match &cut {
            Cut::Loop(l) | Cut::Line(l) | Cut::Row(l) | Cut::Troch(l, _) => match l.first() {
                Some(p) => *p,
                None => continue,
            },
        };
        let mut start = start;
        let near = 1.6 * cx.stepover;
        let link = |a: P, b: P, frei: &Frei| (cx.safe)(a, b) && (a.dist(b) <= near && !row || {
            // nur das letzte Stück darf noch Material sehen
            let d = a.dist(b);
            let e = if row { b } else { a.lerp(b, ((d - near) / d).max(0.0)) };
            frei.corridor(a, e)
        });
        let mut entered = false;
        if let Some(p) = pos.filter(|p| link(*p, start, &frei)) {
            if p.dist(start) > 1e-9 {
                out.push(Step::Go(vec![start]));
            }
        } else if let Some(p) = pos.filter(|p| {
            // weiter weg nur, wo der Bogen flach an der Wand ausläuft und auf dem Weg kaum noch etwas steht
            let d = p.dist(start);
            row && cx.direkt > 0.0 && d <= cx.direkt.max(4.0 * cx.r) && (cx.safe)(*p, start) && (d <= cx.direkt || frei.new_cells(start) as f64 * frei.h * frei.h <= d * cx.direkt)
        }) {
            frei.stamp_path(&[p, start]);
            out.push(if p.dist(start) <= cx.direkt { Step::Seite(start) } else { Step::Go(vec![start]) });
        } else {
            // freie Stelle neben dem Anfang suchen
            let mut q = None;
            if pos.is_some() || cx.pre.is_some() {
                if frei.clear(start) {
                    q = Some(start);
                } else {
                    let rmax = 2.2 * cx.r + cx.stepover;
                    let dr = cx.r / 6.0;
                    let mut k = 1;
                    'such: while k as f64 * dr <= rmax {
                        let rr = k as f64 * dr;
                        let m = (2.0 * PI * rr / dr).ceil() as usize;
                        for i in 0..m {
                            let c = P::polar(start, rr, 2.0 * PI * i as f64 / m as f64);
                            if frei.clear(c) && (cx.safe)(c, start) {
                                q = Some(c);
                                break 'such;
                            }
                        }
                        k += 1;
                    }
                }
            }
            if let Some(q) = q {
                // im Eilgang durch den freien Bereich, wenn das schneller ist als abheben
                let fast = pos.and_then(|p| {
                    let hop = cx.hop_s + p.dist(q) * cx.s_rapid;
                    let max = (hop - 0.12) / cx.s_rapid;
                    if p.dist(q) > max {
                        return None;
                    }
                    let w = route(p, q, cx.r / 2.5, &|a, b| (cx.safe)(a, b) && frei.frei_fuer_eilgang(a, b), max)?;
                    let mut len = 0.0;
                    let mut a = p;
                    for b in &w {
                        len += a.dist(*b);
                        a = *b;
                    }
                    // jede Ecke kostet Bremsen und Beschleunigen
                    (len * cx.s_rapid + 0.12 + 0.06 * w.len() as f64 <= hop).then_some(w)
                });
                if let Some(w) = fast {
                    out.push(Step::Frei(w));
                    if q.dist(start) > 1e-9 {
                        out.push(Step::Go(vec![start]));
                    }
                } else {
                let way = pos.and_then(|p| {
                    let hop = cx.hop_s + p.dist(q) / 50.0;
                    let max = (hop / cx.s_per_mm).max(1.0);
                    if p.dist(q) > max {
                        return None;
                    }
                    route(p, q, cx.r / 2.5, &|a, b| (cx.safe)(a, b) && frei.corridor(a, b), max)
                });
                match way {
                    Some(w) => {
                        out.push(Step::Luft(w));
                        if q.dist(start) > 1e-9 {
                            out.push(Step::Go(vec![start]));
                        }
                    }
                    None => {
                        out.push(Step::Hop(q));
                        if q.dist(start) > 1e-9 {
                            out.push(Step::Go(vec![start]));
                        }
                    }
                }
                }
            } else {
                // ins volle Material
                entered = true;
                let mut how = None;
                if let Some(d) = drill.take() {
                    if let Some(w) = route(d, start, cx.r / 1.5, cx.safe, 1e6) {
                        how = Some(Enter::Loch(d, w));
                    }
                }
                if how.is_none() {
                    if let (Cut::Troch(_, c), true) = (&cut, cx.ramp) {
                        how = Some(Enter::Wirbel(*c));
                    }
                }
                if let (None, Some(rh)) = (&how, cx.helix) {
                    let mut cands = vec![start];
                    match &cut {
                        Cut::Loop(l) => {
                            let w = LoopWalker::new(l);
                            cands.extend((1..24).map(|i| w.at(w.per * i as f64 / 24.0)));
                            cands.push(BBox::of(l).center());
                        }
                        Cut::Line(l) | Cut::Row(l) | Cut::Troch(l, _) => {
                            if l.len() > 1 {
                                cands.push(l[0].lerp(l[1], 0.5));
                                cands.push(l[0].add(l[1].sub(l[0]).norm().mul((2.0 * rh + 0.2).min(l[0].dist(l[1])))));
                            }
                        }
                    }
                    for (i, c) in cands.iter().enumerate() {
                        if !(cx.helix_fits)(*c, rh) {
                            continue;
                        }
                        if let Cut::Loop(l) = &mut cut {
                            if i > 0 && i < 24 {
                                *l = rotate_to_point(l, *c);
                                start = l[0];
                            }
                        }
                        if (cx.safe)(*c, start) {
                            how = Some(Enter::Helix(*c, rh));
                            break;
                        }
                    }
                }
                let how = how.unwrap_or_else(|| match (&cut, cx.ramp) {
                    (Cut::Loop(l), true) => Enter::RampLoop(l.clone()),
                    (Cut::Line(l) | Cut::Row(l), true) => Enter::RampLine(l.clone()),
                    _ => Enter::Senkrecht,
                });
                out.push(Step::Enter { start, how });
            }
        }
        let _ = entered;
        let end = match cut {
            Cut::Loop(mut l) => {
                l.push(l[0]);
                frei.stamp_path(&l);
                let e = l[0];
                l.remove(0);
                out.push(Step::Go(l));
                e
            }
            Cut::Line(l) | Cut::Row(l) => {
                frei.stamp_path(&l);
                let e = *l.last().unwrap();
                out.push(Step::Go(l[1..].to_vec()));
                e
            }
            Cut::Troch(l, _) => {
                frei.stamp_path(&l);
                let e = *l.last().unwrap();
                out.push(Step::Troch(l));
                e
            }
        };
        pos = Some(end);
    }
    out
}

/// Stücke der Schleife, an denen noch Material steht, der Reihe nach ab dem nächsten bei `p`.
/// None = überall (Schleife ganz fahren), leer = nirgends.
fn noch_voll(frei: &Frei, l: &[P], p: P, r: f64) -> Option<Vec<Vec<P>>> {
    let w = LoopWalker::new(l);
    let n = ((w.per / (r / 8.0)).ceil() as usize).max(12);
    let at = |i: usize| w.at(w.per * (i % n) as f64 / n as f64);
    let mut hot: Vec<bool> = (0..n).map(|i| frei.new_cells(at(i)) > 0).collect();
    if hot.iter().all(|x| !*x) {
        return Some(Vec::new());
    }
    // je eine Stelle Zugabe an beiden Enden; kurze freie Stücke mitfahren (Umweg lohnt nicht)
    let h = hot.clone();
    for i in 0..n {
        hot[i] = h[i] || h[(i + 1) % n] || h[(i + n - 1) % n];
    }
    let gap = ((2.0 * r / (w.per / n as f64)).ceil() as usize).max(2);
    let Some(s0) = hot.iter().position(|x| !*x) else { return None };
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n {
        if !hot[(s0 + i) % n] {
            i += 1;
            continue;
        }
        let a = i;
        while i < n && hot[(s0 + i) % n] {
            i += 1;
        }
        match runs.last_mut() {
            Some(q) if a - q.1 < gap => q.1 = i - 1,
            _ => runs.push((a, i - 1)),
        }
    }
    // Lücke über den Anfang hinweg
    if runs.len() > 1 && runs[0].0 + n - runs[runs.len() - 1].1 < gap {
        let f = runs.remove(0);
        runs.last_mut().unwrap().1 = f.1 + n;
    }
    if runs.len() == 1 && runs[0].1 - runs[0].0 + gap >= n {
        return None;
    }
    let first = (0..runs.len()).min_by(|&a, &b| at(s0 + runs[a].0).dist(p).total_cmp(&at(s0 + runs[b].0).dist(p)))?;
    let m = runs.len();
    Some(
        (0..m)
            .map(|k| runs[(first + k) % m])
            .map(|(a, b)| simplify(&(a..=b).map(|i| at(s0 + i)).collect::<Vec<_>>(), false, 0.001))
            .filter(|l| l.len() > 1)
            .collect(),
    )
}

fn loop_dist(l: &[P], p: P) -> f64 {
    let n = l.len();
    (0..n).map(|i| dist_point_seg(p, l[i], l[(i + 1) % n])).fold(f64::INFINITY, f64::min)
}

/// Schleifen (Ebene 0 = Wand) in eine Reihenfolge von innen nach außen bringen, Arm für Arm.
/// Liefert Schleife und true, wenn sie die einzige Fortsetzung der vorigen ist (Spirale möglich).
pub fn nest_order(levels: Vec<Vec<Vec<P>>>, mut cur: P) -> Vec<(Vec<P>, bool)> {
    let mut parent: Vec<Option<usize>> = Vec::new();
    let mut loops: Vec<Vec<P>> = Vec::new();
    let mut prev: Vec<usize> = Vec::new();
    for lev in levels {
        let mut here = Vec::new();
        for l in lev {
            let pick = |ids: &[usize]| {
                ids.iter().copied().min_by(|&a, &b| {
                    let d = |i: usize| (0..8).map(|k| loop_dist(&loops[i], l[k * l.len() / 8])).fold(0.0, f64::max);
                    d(a).partial_cmp(&d(b)).unwrap()
                })
            };
            let par = pick(&prev);
            here.push(loops.len());
            loops.push(l);
            parent.push(par);
        }
        prev = here;
    }
    let n = loops.len();
    let mut kids = vec![0usize; n];
    for p in parent.iter().flatten() {
        kids[*p] += 1;
    }
    let mut open = kids.clone();
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    let mut last: Option<usize> = None;
    for _ in 0..n {
        let next = last.and_then(|l| parent[l]).filter(|&p| open[p] == 0 && !done[p]);
        let chain = next.map_or(false, |p| kids[p] == 1);
        let i = next.unwrap_or_else(|| {
            (0..n)
                .filter(|&i| !done[i] && open[i] == 0)
                .min_by(|&a, &b| loop_dist(&loops[a], cur).partial_cmp(&loop_dist(&loops[b], cur)).unwrap())
                .unwrap()
        });
        done[i] = true;
        if let Some(p) = parent[i] {
            open[p] -= 1;
        }
        let l = rotate_to_point(&loops[i], cur);
        cur = l[0];
        out.push((l, chain));
        last = Some(i);
    }
    out
}

/// Übergang von der inneren auf die äußere Schleife in einer Runde (Spirale)
pub fn morph(inner: &[P], outer: &[P], maxgap: f64, safe: &dyn Fn(P, P) -> bool) -> Option<Vec<P>> {
    let w = LoopWalker::new(outer);
    let wi = LoopWalker::new(inner);
    let step = 0.5f64.min(w.per / 48.0);
    let n = (w.per / step).ceil() as usize;
    let mut ss: Vec<f64> = (0..=n).map(|i| w.per * i as f64 / n as f64).collect();
    ss.extend(w.cum.iter().copied());
    ss.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut out: Vec<P> = Vec::with_capacity(ss.len());
    for s in ss {
        let p = w.at(s.min(w.per - 1e-9));
        let q = wi.at(nearest_s(&wi, p));
        if q.dist(p) > maxgap {
            return None;
        }
        let x = q.lerp(p, s / w.per);
        if let Some(l) = out.last() {
            if l.dist(x) < 1e-4 {
                continue;
            }
            if l.dist(x) > maxgap || !safe(*l, x) {
                return None;
            }
        }
        out.push(x);
    }
    Some(simplify(&out, false, 0.004))
}

/// konturparallele Schleifen zu einer durchgehenden Spirale verbinden, wo es geht
pub fn spiral(order: Vec<(Vec<P>, bool)>, stepover: f64, safe: &dyn Fn(P, P) -> bool) -> Vec<Cut> {
    let mut out: Vec<Cut> = Vec::new();
    // letzte Schleife, auf der wir stehen, die aber noch nicht ganz gefahren ist
    let mut half: Option<Vec<P>> = None;
    let mut last: Option<Vec<P>> = None;
    for (l, chain) in order {
        let from = half.clone().or_else(|| last.clone());
        if let (true, Some(f)) = (chain, from) {
            let l2 = rotate_to_point(&l, f[0]);
            if let Some(m) = morph(&f, &l2, 2.2 * stepover, safe) {
                match out.last_mut() {
                    Some(Cut::Row(r)) if half.is_some() => r.extend_from_slice(&m[1..]),
                    _ => out.push(Cut::Row(m)),
                }
                half = Some(l2.clone());
                last = Some(l2);
                continue;
            }
        }
        if let Some(h) = half.take() {
            out.push(Cut::Loop(h));
        }
        last = Some(l.clone());
        out.push(Cut::Loop(l));
    }
    if let Some(h) = half {
        out.push(Cut::Loop(h));
    }
    out
}

/// Bogenlänge des Punkts der Schleife, der p am nächsten liegt
pub fn nearest_s(w: &LoopWalker, p: P) -> f64 {
    let n = w.pts.len();
    let mut best = (f64::INFINITY, 0.0);
    for i in 0..n {
        let a = w.pts[i];
        let ab = w.pts[(i + 1) % n].sub(a);
        let l2 = ab.dot(ab);
        let t = if l2 > 1e-18 { (p.sub(a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let d = a.add(ab.mul(t)).dist(p);
        if d < best.0 {
            best = (d, w.cum[i] + t * (w.cum[i + 1] - w.cum[i]));
        }
    }
    best.1
}

/// Schleife am Punkt der Bahn beginnen lassen, der p am nächsten liegt (Punkt wird eingefügt)
pub fn rotate_to_point(l: &[P], p: P) -> Vec<P> {
    let n = l.len();
    if n < 2 {
        return l.to_vec();
    }
    let mut best = (f64::INFINITY, 0usize, 0.0);
    for i in 0..n {
        let a = l[i];
        let ab = l[(i + 1) % n].sub(a);
        let l2 = ab.dot(ab);
        let t = if l2 > 1e-18 { (p.sub(a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let d = a.add(ab.mul(t)).dist(p);
        if d < best.0 {
            best = (d, i, t);
        }
    }
    let (_, i, t) = best;
    let q = l[i].lerp(l[(i + 1) % n], t);
    let mut v = vec![q];
    for k in 1..=n {
        let pt = l[(i + k) % n];
        if pt.dist(*v.last().unwrap()) > 1e-9 {
            v.push(pt);
        }
    }
    while v.len() > 1 && v.last().unwrap().dist(q) < 1e-9 {
        v.pop();
    }
    v
}

type Bahnen = Vec<(bool, Vec<P>)>;
static CACHE: Mutex<Vec<(u64, Bahnen)>> = Mutex::new(Vec::new());

/// Adaptives Räumen: vom Eintauchpunkt aus wächst die freie Fläche wie eine Welle um höchstens `ae` je Bahn.
/// Zuerst eine Spirale bis zur ersten Wand, danach Bögen von Wand zu Wand – das Werkzeug steckt nie
/// ganz im Material. `bnd` = erlaubte Fläche der Werkzeugmitte. true = Bahn beginnt im vollen Material.
#[allow(clippy::too_many_arguments)]
pub fn adaptive(bnd: &[Vec<P>], bb: BBox, r: f64, ae: f64, rh: f64, climb: bool, speed: bool, first: Option<P>, inside: &dyn Fn(P) -> bool, room: &dyn Fn(P, f64) -> bool) -> Bahnen {
    use std::hash::{Hash, Hasher};
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    for l in bnd {
        for p in l {
            (p.x.to_bits(), p.y.to_bits()).hash(&mut hs);
        }
        7u8.hash(&mut hs);
    }
    (r.to_bits(), ae.to_bits(), rh.to_bits(), climb, speed, first.map(|p| (p.x.to_bits(), p.y.to_bits()))).hash(&mut hs);
    let key = hs.finish();
    if let Ok(c) = CACHE.lock() {
        if let Some(e) = c.iter().find(|e| e.0 == key) {
            return e.1.clone();
        }
    }
    let out = welle(bb, r, ae, rh, climb, speed, first, inside, room);
    if let Ok(mut c) = CACHE.lock() {
        c.push((key, out.clone()));
        if c.len() > 24 {
            c.remove(0);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn welle(bb: BBox, r: f64, ae: f64, rh: f64, climb: bool, speed: bool, mut first: Option<P>, inside: &dyn Fn(P) -> bool, room: &dyn Fn(P, f64) -> bool) -> Bahnen {
    let (w, d) = (bb.max.x - bb.min.x, bb.max.y - bb.min.y);
    let g = (ae / 3.0).min(r / 8.0).max((w * d / 900_000.0).sqrt());
    let (nx, ny) = ((w / g).ceil() as usize + 2, (d / g).ceil() as usize + 2);
    let at = |i: usize, j: usize| P::new(bb.min.x + i as f64 * g, bb.min.y + j as f64 * g);
    let ok: Vec<bool> = (0..nx * ny).map(|k| inside(at(k % nx, k / nx))).collect();
    let mut seen = vec![false; nx * ny];
    let mut out: Bahnen = Vec::new();
    for _ in 0..200 {
        // Eintauchpunkt: Stelle mit dem meisten Platz in einem noch nicht geräumten Bereich
        let todo: Vec<usize> = (0..nx * ny).filter(|&k| ok[k] && !seen[k]).collect();
        if todo.is_empty() {
            break;
        }
        let space = |q: P, from: f64| -> f64 {
            let (mut lo, mut hi) = (from, from.max(r * 0.25));
            while hi < 1e4 && room(q, hi) {
                lo = hi;
                hi *= 1.5;
            }
            for _ in 0..10 {
                let m = (lo + hi) / 2.0;
                if room(q, m) {
                    lo = m
                } else {
                    hi = m
                }
            }
            lo
        };
        let c = match first.take() {
            Some(q) => q,
            None => {
                let st = (todo.len() / 4000).max(1);
                let mut b = (0.0, at(todo[0] % nx, todo[0] / nx));
                for &k in todo.iter().step_by(st) {
                    let q = at(k % nx, k / nx);
                    if room(q, b.0 * 1.01) {
                        let s = space(q, b.0);
                        if s > b.0 {
                            b = (s, q);
                        }
                    }
                }
                b.1
            }
        };
        let free = (space(c, 0.0) - 0.02).max(0.0);
        // Entfernung vom Eintauchpunkt innerhalb der Fläche (um Inseln und Ecken herum)
        let mut dist = vec![f64::INFINITY; nx * ny];
        let mut fixed = vec![false; nx * ny];
        let mut heap = BinaryHeap::new();
        let start_r = free.max(1.5 * g);
        for k in 0..nx * ny {
            if ok[k] {
                let e = at(k % nx, k / nx).dist(c);
                if e <= start_r {
                    dist[k] = e;
                    heap.push(Node(e, (k % nx) as i64, (k / nx) as i64));
                }
            }
        }
        while let Some(Node(_, i, j)) = heap.pop() {
            let (i, j) = (i as usize, j as usize);
            let k = j * nx + i;
            if fixed[k] {
                continue;
            }
            fixed[k] = true;
            seen[k] = true;
            for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (i as i64 + di, j as i64 + dj);
                if a < 0 || b < 0 || a >= nx as i64 || b >= ny as i64 {
                    continue;
                }
                let n = b as usize * nx + a as usize;
                if !ok[n] || fixed[n] {
                    continue;
                }
                let v = |i: i64, j: i64| if i < 0 || j < 0 || i >= nx as i64 || j >= ny as i64 { f64::INFINITY } else { dist[j as usize * nx + i as usize] };
                let (dx, dy) = (v(a - 1, b).min(v(a + 1, b)), v(a, b - 1).min(v(a, b + 1)));
                let (lo, hi) = (dx.min(dy), dx.max(dy));
                let e = if hi - lo >= g { lo + g } else { (lo + hi + (2.0 * g * g - (hi - lo).powi(2)).sqrt()) / 2.0 };
                if e < dist[n] - 1e-9 {
                    dist[n] = e;
                    heap.push(Node(e, a, b));
                }
            }
        }
        for k in 0..nx * ny {
            // abgeschnittene Zelle: nicht noch einmal anfangen
            if ok[k] && at(k % nx, k / nx).dist(c) < 2.0 * g {
                seen[k] = true;
            }
        }
        let far = dist.iter().zip(&fixed).filter(|x| *x.1).map(|x| *x.0).fold(0.0, f64::max);
        // Spirale bis zur ersten Wand, dann ein voller Kreis
        let turn = if climb { 1.0 } else { -1.0 };
        let mut path = vec![c];
        if free > 0.05 {
            let (mut th, mut rr) = (0.0f64, rh.min(free));
            path.push(P::polar(c, rr, 0.0));
            let mut rest = 2.0 * PI;
            while rest > 0.0 {
                let da = (2.0 * (2.0 * 0.004 / rr.max(0.05)).min(1.0).sqrt()).min(0.3);
                th += turn * da;
                if rr < free {
                    rr = (rr + ae * da / (2.0 * PI)).min(free);
                } else {
                    rest -= da;
                }
                path.push(P::polar(c, rr, th));
            }
        }
        out.push((true, path));
        // Wellenfronten
        let lines = |lv: f64| -> Vec<Vec<P>> {
            let mut segs: Vec<(P, P)> = Vec::new();
            for j in 0..ny - 1 {
                for i in 0..nx - 1 {
                    let id = [j * nx + i, j * nx + i + 1, (j + 1) * nx + i + 1, (j + 1) * nx + i];
                    if !id.iter().all(|&k| fixed[k]) {
                        continue;
                    }
                    let v = id.map(|k| dist[k]);
                    if v.iter().all(|x| *x < lv) || v.iter().all(|x| *x >= lv) {
                        continue;
                    }
                    let p = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                    // Schnittpunkte beim Umlauf; Linie so, dass das Volle (größere Entfernung) rechts liegt
                    let (mut up, mut down) = (Vec::new(), Vec::new());
                    for a in 0..4 {
                        let b = (a + 1) % 4;
                        if (v[a] < lv) != (v[b] < lv) {
                            let q = p[a].lerp(p[b], (lv - v[a]) / (v[b] - v[a]));
                            if v[a] < lv {
                                up.push(q)
                            } else {
                                down.push(q)
                            }
                        }
                    }
                    for (u, d) in up.iter().zip(&down) {
                        segs.push(if climb { (*u, *d) } else { (*d, *u) });
                    }
                }
            }
            // verketten
            let key = |p: P| ((p.x / g * 1000.0).round() as i64, (p.y / g * 1000.0).round() as i64);
            let mut from: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
            let mut ends: std::collections::HashSet<(i64, i64)> = Default::default();
            for (k, s) in segs.iter().enumerate() {
                from.entry(key(s.0)).or_default().push(k);
                ends.insert(key(s.1));
            }
            let mut used = vec![false; segs.len()];
            let mut res = Vec::new();
            for pass in 0..2 {
                for k in 0..segs.len() {
                    if used[k] || pass == 0 && ends.contains(&key(segs[k].0)) {
                        continue;
                    }
                    let mut l = vec![segs[k].0];
                    let mut cur = Some(k);
                    while let Some(m) = cur {
                        used[m] = true;
                        l.push(segs[m].1);
                        cur = from.get(&key(segs[m].1)).and_then(|v| v.iter().copied().find(|x| !used[*x]));
                    }
                    res.push(l);
                }
            }
            res
        };
        // alle Bögen sammeln; ein Bogen ist erst dran, wenn die Nachbarn der vorigen Welle gefahren sind
        struct Bogen {
            l: Vec<P>,
            need: Vec<usize>,
        }
        let mut arcs: Vec<Bogen> = Vec::new();
        let mut prev: Vec<usize> = Vec::new();
        let span = far - free;
        let n = (span / ae).ceil() as usize;
        for q in 1..=n {
            let lv = free + span * (q as f64 - if q == n { 0.35 } else { 0.0 }) / n as f64;
            let mut here = Vec::new();
            for mut l in lines(lv) {
                if perimeter(&l, false) < 0.4 * ae {
                    continue;
                }
                // glätten
                for _ in 0..2 {
                    let s = l.clone();
                    for i in 1..s.len() - 1 {
                        let m = s[i - 1].add(s[i].mul(2.0)).add(s[i + 1]).mul(0.25);
                        if inside(m) {
                            l[i] = m;
                        }
                    }
                }
                let l = simplify(&l, false, 0.005);
                let near = 1.7 * ae;
                let probe: Vec<P> = (0..=6).map(|k| l[k * (l.len() - 1) / 6]).collect();
                let need = prev.iter().copied().filter(|&a: &usize| probe.iter().any(|p| arcs[a].l.windows(2).any(|w| dist_point_seg(*p, w[0], w[1]) < near))).collect();
                here.push(arcs.len());
                arcs.push(Bogen { l, need });
            }
            prev = here;
        }
        let mut kurz: Vec<bool> = arcs.iter().map(|a| perimeter(&a.l, false) < 3.0 * r).collect();
        // nur wenn der Bereich fast nur aus engen Kanälen besteht – sonst bleibt der Eingriff mit einer Richtung gleichmäßiger
        if kurz.iter().filter(|k| **k).count() * 3 < kurz.len() * 2 {
            kurz.fill(false);
        }
        // Adaptiv Speed: jeder offene Bogen darf an beiden Enden anfangen, geschlossene Runden überall
        let rund: Vec<bool> = arcs.iter().map(|a| speed && a.l.len() > 3 && a.l[0].dist(a.l[a.l.len() - 1]) < 1.5 * g).collect();
        if speed {
            kurz.iter_mut().zip(&rund).for_each(|(k, r)| *k = !*r);
        }
        let mut done = vec![false; arcs.len()];
        let mut cur = out.last().and_then(|x| x.1.last().copied()).unwrap_or(c);
        for _ in 0..arcs.len() {
            let mut best: Option<(f64, usize)> = None;
            let mut dreh = false;
            for (k, a) in arcs.iter().enumerate() {
                if done[k] || !a.need.iter().all(|x| done[*x]) {
                    continue;
                }
                let d = if rund[k] { loop_dist(&a.l, cur) } else { a.l[0].dist(cur) };
                if best.map_or(true, |b| d < b.0) {
                    best = Some((d, k));
                    dreh = false;
                }
                // in engen Kanälen hin und her: der Rückweg wäre so lang wie der Schnitt selbst
                if kurz[k] {
                    let d = a.l[a.l.len() - 1].dist(cur);
                    if best.map_or(true, |b| d < b.0) {
                        best = Some((d, k));
                        dreh = true;
                    }
                }
            }
            let Some((_, k)) = best else { break };
            done[k] = true;
            if dreh {
                arcs[k].l.reverse();
            }
            if rund[k] {
                let mut l = std::mem::take(&mut arcs[k].l);
                l.pop();
                let mut l = rotate_to_point(&l, cur);
                l.push(l[0]);
                arcs[k].l = l;
            }
            cur = *arcs[k].l.last().unwrap();
            out.push((false, arcs[k].l.clone()));
        }
    }
    out
}

/// Was die Bahnen `seq` innerhalb der Fläche stehen lassen (große Überlappung, schmale Arme), nachräumen:
/// Zwischenbahnen, aber nur dort, wo wirklich noch etwas steht.
pub fn nachraeumen(seq: &mut Vec<Cut>, bb: BBox, r: f64, sp: f64, loops: &dyn Fn(f64) -> Vec<Vec<P>>) {
    let mut frei = Frei::new(bb, r, r / 18.0, 4.0e6);
    for c in seq.iter() {
        frei.stamp_path(&c.closed_pts());
    }
    let anfang = seq.len();
    let eps = ((0.01 * r * r / (frei.h * frei.h)) as usize).max(4);
    // letzter Durchgang nimmt auch einzelne stehen gebliebene Spitzen mit
    for (part, eps) in [(2.0, eps), (4.0, 0)] {
        let sp = sp / part;
        for k in 0..3000 {
            let lev = loops(k as f64 * sp);
            if lev.is_empty() {
                break;
            }
            for l in lev {
                let w = LoopWalker::new(&l);
                let n = ((w.per / (r / 8.0)).ceil() as usize).max(8);
                let q = |i: usize| w.at(w.per * (i % n) as f64 / n as f64);
                let hot: Vec<bool> = (0..n).map(|i| frei.new_cells(q(i)) > eps).collect();
                if hot.iter().all(|x| !*x) {
                    continue;
                }
                let s0 = hot.iter().position(|x| !*x).unwrap_or(0);
                let mut i = 0;
                while i < n {
                    if !hot[(s0 + i) % n] {
                        i += 1;
                        continue;
                    }
                    let a = i;
                    while i < n && hot[(s0 + i) % n] {
                        i += 1;
                    }
                    let run: Vec<P> = (a.saturating_sub(1)..=i).map(|m| q(s0 + m)).collect();
                    frei.stamp_path(&run);
                    let run = simplify(&run, false, 0.002);
                    if run.len() > 1 {
                        seq.push(Cut::Row(run));
                    }
                }
            }
        }
    }
    // die Reste auf kurzem Weg abfahren statt Ring für Ring quer über die Tasche
    let mut rest: Vec<Vec<P>> = seq.drain(anfang..).filter_map(|c| if let Cut::Row(l) = c { Some(l) } else { None }).collect();
    let mut cur = seq.last().and_then(|c| c.closed_pts().last().copied()).or(rest.first().map(|l| l[0])).unwrap_or(P::new(0.0, 0.0));
    while !rest.is_empty() {
        let weg = |l: &Vec<P>| l[0].dist(cur).min(l[l.len() - 1].dist(cur));
        let i = (0..rest.len()).min_by(|&a, &b| weg(&rest[a]).total_cmp(&weg(&rest[b]))).unwrap();
        let mut l = rest.swap_remove(i);
        if l[l.len() - 1].dist(cur) + 1e-6 < l[0].dist(cur) {
            l.reverse();
        }
        cur = l[l.len() - 1];
        seq.push(Cut::Row(l));
    }
}
