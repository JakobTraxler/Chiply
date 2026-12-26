//! Laufweg optimieren: Reihenfolge der Löcher, Linien und Bearbeitungen.

use crate::fraes::geom::*;
use crate::fraes::model::*;

/// Kürzeste Reihenfolge (nächster Nachbar, danach verbessert durch Umdrehen und Verschieben von Stücken).
/// `ends` = Anfang und Ende je Teil; `flip` = Teile dürfen rückwärts gefahren werden.
/// Liefert (Index, rückwärts).
pub fn order_items(ends: &[(P, P)], flip: bool, start: P) -> Vec<(usize, bool)> {
    let n = ends.len();
    if n == 0 {
        return Vec::new();
    }
    // nächster Nachbar
    let mut used = vec![false; n];
    let mut tour: Vec<(usize, bool)> = Vec::with_capacity(n);
    let mut cur = start;
    for _ in 0..n {
        let mut best = (f64::INFINITY, 0usize, false);
        for i in 0..n {
            if used[i] {
                continue;
            }
            let d = ends[i].0.dist(cur);
            if d < best.0 - 1e-9 {
                best = (d, i, false);
            }
            if flip && ends[i].1.dist(cur) < best.0 - 1e-9 {
                best = (ends[i].1.dist(cur), i, true);
            }
        }
        used[best.1] = true;
        cur = if best.2 { ends[best.1].0 } else { ends[best.1].1 };
        tour.push((best.1, best.2));
    }
    let sym = flip || ends.iter().all(|e| e.0.dist(e.1) < 1e-9);
    let a = |t: (usize, bool)| if t.1 { ends[t.0].1 } else { ends[t.0].0 };
    let b = |t: (usize, bool)| if t.1 { ends[t.0].0 } else { ends[t.0].1 };
    let rounds = if n > 1500 { 3 } else { 40 };
    for _ in 0..rounds {
        let mut any = false;
        if sym {
            // Stück i..=j umdrehen
            for i in 0..n {
                let before = if i == 0 { start } else { b(tour[i - 1]) };
                for j in i + 1..n {
                    let old = before.dist(a(tour[i])) + if j + 1 < n { b(tour[j]).dist(a(tour[j + 1])) } else { 0.0 };
                    let new = before.dist(b(tour[j])) + if j + 1 < n { a(tour[i]).dist(a(tour[j + 1])) } else { 0.0 };
                    if new < old - 1e-6 {
                        tour[i..=j].reverse();
                        for t in &mut tour[i..=j] {
                            t.1 = !t.1;
                        }
                        any = true;
                    }
                }
            }
        }
        // Stück mit 1–3 Teilen an eine andere Stelle setzen
        for len in 1..=3usize.min(n - 1) {
            let mut i = 0;
            while i + len <= n {
                let before = if i == 0 { start } else { b(tour[i - 1]) };
                let (sa, sb) = (a(tour[i]), b(tour[i + len - 1]));
                let gain = before.dist(sa) + if i + len < n { sb.dist(a(tour[i + len])) - before.dist(a(tour[i + len])) } else { 0.0 };
                if gain > 1e-6 {
                    let mut best = (1e-6, usize::MAX);
                    for k in 0..=n {
                        if k >= i && k <= i + len {
                            continue;
                        }
                        let p = if k == 0 { start } else { b(tour[k - 1]) };
                        let cost = p.dist(sa) + if k < n { sb.dist(a(tour[k])) - p.dist(a(tour[k])) } else { 0.0 };
                        if gain - cost > best.0 {
                            best = (gain - cost, k);
                        }
                    }
                    if best.1 != usize::MAX {
                        let seg: Vec<_> = tour.drain(i..i + len).collect();
                        let k = if best.1 > i { best.1 - len } else { best.1 };
                        for (z, t) in seg.into_iter().enumerate() {
                            tour.insert(k + z, t);
                        }
                        any = true;
                    }
                }
                i += 1;
            }
        }
        if !any {
            break;
        }
    }
    if !flip {
        for t in &mut tour {
            t.1 = false;
        }
    }
    tour
}

/// Punkte (Löcher) in kurzer Reihenfolge
pub fn order_points(pts: &[P], start: P) -> Vec<usize> {
    let e: Vec<(P, P)> = pts.iter().map(|p| (*p, *p)).collect();
    order_items(&e, false, start).into_iter().map(|t| t.0).collect()
}

fn rank(k: OpKind) -> i32 {
    match k {
        OpKind::AufLinie | OpKind::VCarve => 0,
        OpKind::Bohren => 1,
        OpKind::GewindeInnen => 2,
        OpKind::Tasche | OpKind::Kreistasche => 3,
        OpKind::Schruppen3d => -1,
        OpKind::KonturInnen => 4,
        OpKind::Fase | OpKind::GewindeAussen | OpKind::Schlichten3d => 5,
        OpKind::KonturAussen => 6,
    }
}

/// Bearbeitungen so ordnen, dass wenig Werkzeugwechsel und kurze Wege entstehen.
/// Was fachlich vorher kommen muss (Bohrung vor Gewinde, Tasche vor dem, was in ihr liegt,
/// Außenkontur zuletzt), bleibt vorher.
pub fn order_ops(p: &Project) -> Vec<usize> {
    let ops = &p.ops;
    let n = ops.len();
    let bb: Vec<BBox> = ops
        .iter()
        .map(|o| {
            let mut b = BBox::empty();
            for c in o.contours.iter().filter_map(|&i| p.contours.get(i)) {
                let x = c.bbox();
                b.add(x.min);
                b.add(x.max);
            }
            b
        })
        .collect();
    let overlap = |i: usize, j: usize| bb[i].is_valid() && bb[j].is_valid() && bb[i].min.x <= bb[j].max.x && bb[j].min.x <= bb[i].max.x && bb[i].min.y <= bb[j].max.y && bb[j].min.y <= bb[i].max.y;
    // before[j] = alle, die vor j kommen müssen
    let must = |i: usize, j: usize| -> bool {
        let (a, b) = (&ops[i], &ops[j]);
        if b.kind == OpKind::KonturAussen && a.kind != OpKind::KonturAussen {
            return true;
        }
        if a.kind == OpKind::KonturAussen && b.kind != OpKind::KonturAussen {
            return false;
        }
        if !overlap(i, j) {
            return false;
        }
        // beginnt b erst auf dem Grund von a?
        if b.z_top < a.z_top - 1e-6 {
            return true;
        }
        if a.z_top < b.z_top - 1e-6 {
            return false;
        }
        if a.kind == OpKind::Tasche && b.kind == OpKind::Tasche && (a.rest_tool != 0 || b.rest_tool != 0) {
            return b.rest_tool != 0 && (a.rest_tool == 0 || i < j);
        }
        // Kernloch gefräst: vor dem Gewinde darin
        let teilt = || a.contours.iter().any(|c| b.contours.contains(c));
        if a.kind == OpKind::Kreistasche && b.kind == OpKind::GewindeInnen && teilt() {
            return true;
        }
        if a.kind == OpKind::GewindeInnen && b.kind == OpKind::Kreistasche && teilt() {
            return false;
        }
        let (ra, rb) = (rank(a.kind), rank(b.kind));
        ra < rb || (ra == rb && i < j && a.contours.iter().any(|c| b.contours.contains(c)))
    };
    let before: Vec<Vec<usize>> = (0..n).map(|j| (0..n).filter(|&i| i != j && must(i, j)).collect()).collect();
    let mut tools: Vec<u32> = Vec::new();
    for o in ops {
        if !tools.contains(&o.tool_id) {
            tools.push(o.tool_id);
        }
    }
    let run = |first: u32| -> (usize, f64, Vec<usize>) {
        let mut done = vec![false; n];
        let mut out = Vec::with_capacity(n);
        let mut tool = first;
        let mut cur = P::new(0.0, 0.0);
        let (mut changes, mut way) = (0, 0.0);
        while out.len() < n {
            let ready: Vec<usize> = (0..n).filter(|&j| !done[j] && before[j].iter().all(|&i| done[i])).collect();
            // Kreis in den Bedingungen: in der Listenreihenfolge weitermachen
            let ready = if ready.is_empty() { vec![(0..n).find(|&j| !done[j]).unwrap()] } else { ready };
            let near = |v: &[usize]| {
                v.iter().copied().min_by(|&x, &y| {
                    let d = |i: usize| if bb[i].is_valid() { bb[i].center().dist(cur) } else { 0.0 };
                    (rank(ops[x].kind), d(x)).partial_cmp(&(rank(ops[y].kind), d(y))).unwrap()
                })
            };
            let same: Vec<usize> = ready.iter().copied().filter(|&j| ops[j].tool_id == tool).collect();
            let j = near(&same).unwrap_or_else(|| {
                // Werkzeug wechseln: das nehmen, das am meisten auf einmal erledigt
                let mut best = (0usize, ready[0]);
                for &r in &ready {
                    let id = ops[r].tool_id;
                    let mut d = done.clone();
                    let mut c = 0;
                    loop {
                        let next = (0..n).find(|&k| !d[k] && ops[k].tool_id == id && before[k].iter().all(|&i| d[i]));
                        match next {
                            Some(k) => {
                                d[k] = true;
                                c += 1;
                            }
                            None => break,
                        }
                    }
                    // Werkzeug danach nicht mehr nötig: bevorzugen
                    let left = (0..n).filter(|&k| !d[k] && ops[k].tool_id == id).count();
                    let score = if left == 0 { 1000 + c } else { c };
                    if score > best.0 {
                        best = (score, r);
                    }
                }
                best.1
            });
            if ops[j].tool_id != tool || out.is_empty() {
                changes += 1;
            }
            tool = ops[j].tool_id;
            if bb[j].is_valid() {
                way += cur.dist(bb[j].center());
                cur = bb[j].center();
            }
            done[j] = true;
            out.push(j);
        }
        (changes, way, out)
    };
    tools
        .iter()
        .map(|&t| run(t))
        .min_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap())
        .map(|r| r.2)
        .unwrap_or_default()
}

/// Anzahl der Werkzeuge, die der Reihe nach eingespannt werden
pub fn tool_changes(ops: &[Operation]) -> usize {
    let mut last = None;
    let mut n = 0;
    for o in ops.iter().filter(|o| o.enabled) {
        if last != Some(o.tool_id) {
            n += 1;
            last = Some(o.tool_id);
        }
    }
    n
}
