//! G-Code automatisch (Drehen): aus dem Profil des Teils und dem Rohteil entstehen alle Schritte für eine oder zwei Aufspannungen.
//!
//! Es werden mehrere Arbeitspläne aufgestellt (Teil so herum oder umgedreht, verschiedene Trennlinien), jeder wird
//! mit dem Rohteil durchgerechnet und mit dem fertigen Profil verglichen. Der beste gewinnt.

use crate::geom::{EdgeIndex, P};
use crate::lathe::*;
use crate::sim::{self, StockGrid};

#[derive(Clone, Debug)]
pub struct Wunsch {
    pub d: f64,
    /// Bohrung des Rohteils (Rohr), 0 = voll
    pub bohrung: f64,
    /// Länge des Rohteils, 0 = lange Stange
    pub laenge: f64,
    /// Aufmaß an den Stirnflächen
    pub aufmass: f64,
}

pub struct Ergebnis {
    pub p: LProject,
    pub hinweise: Vec<String>,
    pub minuten: f64,
    /// stehen gebliebenes Material im Halbschnitt, mm²
    pub rest: f64,
}

struct Pruefung {
    /// stehen gebliebenes Material in mm² (Halbschnitt), größte Stelle
    rest: f64,
    stelle: Option<P>,
    /// ins Teil geschnitten, mm²
    verletzt: f64,
    eilgang: usize,
}

/// Programm einer Aufspannung auf dem Material abfahren
fn abfahren(p: &LProject, setup: u8, g: &mut StockGrid) -> usize {
    let prog = generate(p, setup);
    let face = if setup == 1 { p.stock.face1 } else { p.stock.face2 };
    let mut tool: Option<LTool> = None;
    let mut pos = P::new(face + 20.0, p.stock.diameter / 2.0 + 20.0);
    let mut hits = 0;
    for m in &prog.moves {
        match m {
            LMv::Tool(t) => tool = Some(t.clone()),
            LMv::Rapid(q) => {
                let n = ((pos.dist(*q) / 0.25).ceil() as usize).max(1);
                hits += (1..=n).any(|k| g.hits(tool.as_ref(), pos.lerp(*q, k as f64 / n as f64))) as usize;
                pos = *q;
            }
            LMv::Feed(q, _) | LMv::Thread(q, _) => {
                let n = ((pos.dist(*q) / (g.cell * 0.5)).ceil() as usize).max(1);
                for k in 1..=n {
                    g.stamp(tool.as_ref(), pos.lerp(*q, k as f64 / n as f64));
                }
                pos = *q;
            }
            _ => {}
        }
    }
    hits
}

fn pruefen(p: &LProject) -> Pruefung {
    let len = p.stock_len();
    let neu = |face: f64| StockGrid::with_res(face - len, face, p.stock.bore / 2.0, p.stock.diameter / 2.0, 700.0);
    let mut g = neu(p.stock.face1);
    let mut eilgang = abfahren(p, 1, &mut g);
    let mut setup = 1;
    if p.ops.iter().any(|o| o.enabled && o.setup == 2) {
        let mut g2 = neu(p.stock.face2);
        let ab = p.ops.iter().find(|o| o.enabled && o.setup == 1 && o.kind == LOpKind::Abstechen).map(|o| p.part_off_edge(o, 1));
        for j in 0..g2.nr {
            for i in 0..g2.nz {
                let z2 = g2.z0 + (i as f64 + 0.5) * g2.cell;
                let r = (j as f64 + 0.5) * g2.cell;
                let z1 = p.to_machine(1, p.to_part(2, z2));
                // abgestochen: der Rest der Stange ist weg
                let weg = z1 >= g.z0 && !g.at(z1, r) || ab.map_or(z1 < g.z0, |a| z1 < a - 0.01);
                if weg {
                    g2.cells[j * g2.nz + i] = 0;
                }
            }
        }
        eilgang += abfahren(p, 2, &mut g2);
        g = g2;
        setup = 2;
    }
    let prof = p.machine_profile(setup);
    let idx = EdgeIndex::new(&prof.loops, 1.0);
    let l = p.length();
    let (mut rest, mut verletzt) = (0.0, 0.0);
    // größte zusammenhängende Stelle grob: Schwerpunkt je 5 mm Länge
    let mut faecher = vec![(0.0, 0.0, 0.0); (l / 5.0) as usize + 2];
    let a = g.cell * g.cell;
    for j in 0..g.nr {
        for i in 0..g.nz {
            let q = P::new(g.z0 + (i as f64 + 0.5) * g.cell, (j as f64 + 0.5) * g.cell);
            if q.x > 0.0 || q.x < -l {
                continue;
            }
            let da = g.cells[j * g.nz + i] != 0;
            let innen = idx.inside(q);
            if da == innen || idx.min_dist(q) < 1.6 * g.cell + 0.08 {
                continue;
            }
            if da {
                rest += a;
                let f = &mut faecher[(-q.x / 5.0) as usize];
                f.0 += a;
                f.1 += a * q.x;
                f.2 += a * q.y;
            } else {
                verletzt += a;
            }
        }
    }
    let stelle = faecher.iter().filter(|f| f.0 > 0.0).max_by(|p, q| p.0.total_cmp(&q.0)).map(|f| P::new(p.to_machine(1, p.to_part(setup, f.1 / f.0)), f.2 / f.0));
    Pruefung { rest, stelle, verletzt, eilgang }
}

pub fn minuten(p: &LProject) -> f64 {
    [1u8, 2]
        .iter()
        .filter(|s| p.ops.iter().any(|o| o.setup == **s))
        .map(|&s| {
            let code = write_gcode(&generate(p, s), "x");
            sim::parse(&code, p.machine.rapid, P::new(p.stock.face1 + 5.0, p.stock.diameter / 2.0 + 5.0)).total / 60.0
        })
        .sum()
}

fn fmt(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').replace('.', ",")
}

/// Schritte für die jetzige Lage und Trennlinie; Hinweise sammeln
fn schritte(p: &mut LProject, abstechen: bool, hin: &mut Vec<String>) {
    p.ops.clear();
    let aussen: Vec<LTool> = p.tools.iter().filter(|t| t.kind == LToolKind::Aussen && t.can(true)).cloned().collect();
    let grob = aussen.iter().max_by(|a, b| (a.doc * a.feed_rev * if a.plunge() < 1.0 { 1.01 } else { 1.0 }).total_cmp(&(b.doc * b.feed_rev))).cloned();
    let fein = aussen.iter().filter(|t| t.nose_r <= grob.as_ref().map_or(9.0, |g| g.nose_r) + 1e-9).max_by(|a, b| (a.plunge() - 40.0 * a.nose_r).total_cmp(&(b.plunge() - 40.0 * b.nose_r))).cloned().or(grob.clone());
    let stech = p.tools.iter().filter(|t| t.kind == LToolKind::Stech).min_by(|a, b| a.width.total_cmp(&b.width)).cloned();
    let Some(grob) = grob else {
        hin.push("Kein Außendrehmeißel in der Werkzeugliste.".into());
        return;
    };
    let fein = fein.unwrap();
    let l = p.length();
    for s in [1u8, 2] {
        let prof = p.machine_profile(s);
        let rand = Rand::new(&prof.loops);
        let grenze = -p.z_split(s);
        let mut a: Vec<LOp> = Vec::new();
        let face = if s == 1 { p.stock.face1 } else { p.stock.face2 };
        if face > 0.0 && (s == 1 || grenze > 0.05 || abstechen) {
            a.push(LOp::new(LOpKind::Plandrehen, s, grob.id));
        }
        // außen schon alles fertig: nur noch eine Bohrung von der Rückseite
        let nur_loch = s == 2 && grenze <= 0.05;
        if nur_loch && (p.auto_drill_depth(2).is_none() || p.auto_drill_depth(1).map_or(false, |d| d > l - 0.1)) {
            p.ops.extend(a);
            continue;
        }
        // so weit nach innen schauen
        let tief = p.auto_drill_depth(s).unwrap_or(0.0).max(grenze).min(l);
        // Radien des Teils entlang der Achse
        let mut raus = false;
        let mut innen_max: f64 = 0.0;
        let mut z = 0.05;
        while z < tief {
            // Außen- und Innenradius des Teils an dieser Stelle
            let ro = rand.at(-z, true).unwrap_or(0.0).min(p.stock.diameter / 2.0 + 0.1);
            let ri = rand.at(-z, false);
            raus |= z < grenze && ro < p.stock.diameter / 2.0 - 0.06;
            innen_max = innen_max.max(ri.unwrap_or(0.0));
            z += 0.2;
        }
        // Bohrung von dieser Seite
        let mut loch = p.stock.bore / 2.0;
        let mut innen_op: Vec<LOp> = Vec::new();
        if innen_max > loch + 0.05 && p.auto_drill_depth(s).is_some() {
            let spitze = |t: &LTool| t.diameter / 2.0 / (t.tip_angle.clamp(60.0, 180.0) / 2.0).to_radians().tan();
            let mut b: Vec<&LTool> = p.tools.iter().filter(|t| t.kind == LToolKind::Bohrer && t.diameter > 4.0 && t.diameter / 2.0 > loch).collect();
            b.sort_by(|a, b| b.diameter.total_cmp(&a.diameter));
            let voll = p.auto_drill_depth(s).unwrap_or(0.0);
            // größter Bohrer, der (fast) so tief kommt wie die Bohrung
            let gut = b.iter().filter_map(|t| p.auto_drill_depth_for(s, t.diameter / 2.0, spitze(t), true).map(|d| (*t, d))).filter(|x| x.1 > 1.0).collect::<Vec<_>>();
            let best = gut.iter().find(|x| x.1 > voll - x.0.diameter * 0.5 - 1.0).or(gut.iter().max_by(|a, b| a.1.total_cmp(&b.1)));
            match best {
                Some((t, d)) => {
                    if t.max_depth > 0.0 && *d > t.max_depth + 0.5 {
                        hin.push(format!("Bohrer Ø{} reicht laut Werkzeugliste nur {} mm tief, gebraucht werden {} mm.", fmt(t.diameter), fmt(t.max_depth), fmt(*d)));
                    }
                    if let Some(c) = p.tools.iter().filter(|c| c.kind == LToolKind::Bohrer && c.diameter <= 4.0).max_by(|a, b| a.diameter.total_cmp(&b.diameter)) {
                        let mut o = LOp::new(LOpKind::Bohren, s, c.id);
                        o.name = "Zentrieren".into();
                        o.depth = (c.diameter * 0.8).min(3.0);
                        o.peck = 0.0;
                        innen_op.push(o);
                    }
                    let mut o = LOp::new(LOpKind::Bohren, s, t.id);
                    o.name = format!("Bohren Ø{}", fmt(t.diameter));
                    o.depth = 0.0;
                    innen_op.push(o);
                    loch = t.diameter / 2.0;
                }
                None => hin.push("Bohrung: kein passender Bohrer in der Werkzeugliste – die Bohrung fehlt im Programm.".to_string()),
            }
        }
        let mut innen_fertig: Vec<LOp> = Vec::new();
        if nur_loch && innen_max > loch + 0.05 && loch > 0.0 {
            // Ausdrehen geht nur bis zur Trennlinie – das übernimmt ein anderer Arbeitsplan
            hin.push("Die Bohrung auf der Rückseite wird nur gebohrt, nicht ausgedreht.".to_string());
        } else if innen_max > loch + 0.05 && loch > 0.0 {
            let mut t: Vec<&LTool> = p.tools.iter().filter(|t| t.kind == LToolKind::Innen).collect();
            t.sort_by(|a, b| b.total_width().total_cmp(&a.total_width()));
            match t.iter().find(|t| t.min_bore <= 2.0 * loch + 1e-6).or(t.last()) {
                Some(t) => {
                    innen_op.push(LOp::new(LOpKind::SchruppenInnen, s, t.id));
                    innen_fertig.push(LOp::new(LOpKind::SchlichtenInnen, s, t.id));
                }
                None => hin.push("Bohrung ausdrehen: kein Innendrehmeißel in der Werkzeugliste.".to_string()),
            }
        }
        let bohren: Vec<LOp> = innen_op.iter().filter(|o| o.kind == LOpKind::Bohren).cloned().collect();
        a.extend(bohren);
        if raus {
            a.push(LOp::new(LOpKind::SchruppenAussen, s, grob.id));
        }
        a.extend(innen_op.into_iter().filter(|o| o.kind != LOpKind::Bohren));
        if raus {
            let mut o = LOp::new(LOpKind::SchlichtenAussen, s, fein.id);
            // was der Schruppmeißel nicht erreicht hat, in Stufen vorschlichten
            o.fin_max = 1.0;
            a.push(o);
        }
        a.extend(innen_fertig);
        if let Some(t) = stech.as_ref().filter(|_| raus) {
            a.push(LOp::new(LOpKind::Einstechen, s, t.id));
        }
        if s == 1 && abstechen {
            match &stech {
                Some(t) => {
                    if t.max_depth > 0.0 && t.max_depth < p.stock.diameter / 2.0 - loch.min(p.stock.diameter / 2.0) - 0.01 {
                        hin.push(format!("Abstechen: Der Stechmeißel kommt nur {} mm tief, nötig sind {} mm. Den Rest absägen oder einen längeren Stechmeißel nehmen.", fmt(t.max_depth), fmt(p.stock.diameter / 2.0 - loch)));
                    } else {
                        a.push(LOp::new(LOpKind::Abstechen, s, t.id));
                    }
                }
                None => hin.push("Abstechen: kein Stechmeißel in der Werkzeugliste.".to_string()),
            }
        }
        p.ops.extend(a);
    }
    // Schritte, die nichts zu tun haben oder mit diesem Werkzeug nicht gehen, wieder heraus
    for _ in 0..8 {
        let mut weg: Option<(usize, String)> = None;
        for s in [1u8, 2] {
            let g = generate(p, s);
            let such = |liste: &[String], nur: Option<&str>| -> Option<(usize, String)> {
                liste.iter().filter(|m| nur.map_or(true, |n| m.contains(n))).find_map(|m| p.ops.iter().position(|o| o.setup == s && m.starts_with(&format!("{}:", o.name))).map(|i| (i, m.clone())))
            };
            weg = such(&g.errors, None).or_else(|| such(&g.warnings, Some("keine Einstiche gefunden"))).or_else(|| such(&g.warnings, Some("kein Material mehr zum Einstechen"))).or_else(|| such(&g.warnings, Some("ist schmaler")));
            if weg.is_some() {
                break;
            }
        }
        match weg {
            Some((i, m)) => {
                if !m.contains("keine Einstiche") && !m.contains("kein Material mehr") {
                    hin.push(format!("Aufspannung {}: {} – Schritt ausgelassen.", p.ops[i].setup, m));
                }
                p.ops.remove(i);
            }
            None => break,
        }
    }
}

pub fn planen(p0: &LProject, w: &Wunsch) -> Result<Ergebnis, String> {
    let l = p0.length();
    if l < 0.5 || p0.base.loops.is_empty() {
        return Err("Es ist noch kein Drehteil geladen.".into());
    }
    let dmax = 2.0 * p0.base.bbox().max.y;
    if w.d < dmax - 1e-6 {
        return Err(format!("Das Rohteil Ø{} ist dünner als das Teil (Ø{}).", fmt(w.d), fmt(dmax)));
    }
    let auf = w.aufmass.max(0.0);
    if w.laenge > 0.0 && w.laenge < l - 1e-6 {
        return Err(format!("Das Rohteil ist mit {} mm kürzer als das Teil ({} mm).", fmt(w.laenge), fmt(l)));
    }
    let ueber = if w.laenge > 0.0 { w.laenge - l } else { f64::INFINITY };
    // genug Länge zum Abstechen übrig?
    let abstechen = ueber > 2.0 * auf + 14.0;
    let (f1, f2) = if abstechen { (auf, auf.min(1.0)) } else { (auf.min(ueber / 2.0), (ueber - auf.min(ueber / 2.0)).max(0.0)) };
    let mut basis = p0.clone();
    basis.stock.diameter = w.d;
    basis.stock.bore = w.bohrung;
    basis.stock.length = w.laenge;
    basis.stock.face1 = f1;
    basis.stock.face2 = f2;
    basis.stickout = [0.0; 2];
    basis.ignored.clear();
    let mut varianten: Vec<LProject> = Vec::new();
    for flip in [false, true] {
        let mut p = basis.clone();
        p.flipped = flip;
        p.split = l;
        // Ende des größten Durchmessers und größte Bohrung von dieser Seite
        let prof = p.machine_profile(1);
        let idx = EdgeIndex::new(&prof.loops, 1.0);
        let mut enden: Vec<f64> = Vec::new();
        let (mut z, mut an) = (0.05, false);
        while z < l {
            let gross = idx.inside(P::new(-z, dmax / 2.0 - 0.06));
            if an && !gross {
                enden.push(((z - 0.05) * 10.0).round() / 10.0);
            }
            an = gross;
            z += 0.1;
        }
        let mut splits = vec![l];
        splits.extend(enden.iter().copied().filter(|e| *e > 3.0 && *e < l - 3.0));
        if !abstechen || splits.len() == 1 {
            splits.extend([l * 0.5, l * 0.65].iter().map(|v| v.round()).filter(|v| *v > 5.0 && *v < l - 5.0));
        }
        splits.dedup();
        for sp in splits.into_iter().take(5) {
            let mut q = p.clone();
            q.split = sp;
            varianten.push(q);
        }
    }
    // Jede Variante für sich durchrechnen, auf mehreren Kernen zugleich
    type Fertig = Result<(f64, LProject, Vec<String>, Pruefung, f64), String>;
    let rechnen = |mut q: LProject| -> Fertig {
        let mut hin = Vec::new();
        schritte(&mut q, abstechen, &mut hin);
        if q.ops.is_empty() {
            return Err(hin.into_iter().next().unwrap_or("Keine Bearbeitung möglich.".into()));
        }
        let pr = pruefen(&q);
        let min = minuten(&q);
        // Fehler wiegen am schwersten, dann Reste, dann Zeit; Umspannen kostet drei Minuten
        let ruest = if q.ops.iter().any(|o| o.setup == 2 && o.kind != LOpKind::Plandrehen) { 3.0 } else { 0.0 };
        let note = pr.verletzt * 1e4 + pr.eilgang as f64 * 1e4 + pr.rest * 20.0 + hin.len() as f64 * 5.0 + min + ruest;
        Ok((note, q, hin, pr, min))
    };
    let kerne = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, varianten.len().max(1));
    let naechste = std::sync::atomic::AtomicUsize::new(0);
    let fertig: Vec<std::sync::Mutex<Option<Fertig>>> = varianten.iter().map(|_| Default::default()).collect();
    std::thread::scope(|t| {
        for _ in 0..kerne {
            t.spawn(|| loop {
                let i = naechste.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(q) = varianten.get(i) else { break };
                let e = rechnen(q.clone());
                *fertig[i].lock().unwrap() = Some(e);
            });
        }
    });
    let mut best: Option<(f64, LProject, Vec<String>, Pruefung, f64)> = None;
    for f in fertig {
        let e = f.into_inner().unwrap().ok_or("Die Berechnung wurde abgebrochen.")??;
        if best.as_ref().map_or(true, |b| e.0 < b.0) {
            best = Some(e);
        }
    }
    let Some((_, p, mut hin, pr, min)) = best else { return Err("Kein Arbeitsplan gefunden.".into()) };
    if pr.verletzt > 0.3 {
        hin.insert(0, format!("Achtung: Das Programm schneidet ins Teil ({} mm² im Halbschnitt). Bitte in der Simulation prüfen.", fmt(pr.verletzt)));
    }
    if pr.eilgang > 0 {
        hin.insert(0, format!("Achtung: {} Eilgänge berühren stehendes Material. Bitte in der Simulation prüfen.", pr.eilgang));
    }
    if pr.rest > 0.6 {
        let o = pr.stelle.map(|s| format!(", am meisten rund {} mm hinter der Stirnfläche bei Ø{}", fmt(-s.x.round()), fmt((2.0 * s.y).round()))).unwrap_or_default();
        hin.push(format!("Nicht fertig: {} mm² Material (Halbschnitt) bleiben stehen{}. Dort kommt kein Werkzeug aus der Liste hin.", fmt(pr.rest), o));
    }
    if !abstechen && w.laenge > 0.0 && ueber > 2.0 * auf + 0.5 {
        hin.push(format!("Zum Abstechen ist das Rohteil zu kurz: Die Rückseite wird {} mm plangedreht.", fmt(f2)));
    }
    if p.ops.iter().any(|o| o.setup == 2) {
        hin.push("Zwei Aufspannungen: Nach der ersten umdrehen und den Nullpunkt neu setzen.".into());
    }
    let ausk = p.stickout_eff(1);
    if ausk > 4.0 * w.d {
        hin.push(format!("Das Teil steht {} mm aus dem Futter, mehr als das Vierfache des Durchmessers. Reitstock oder kleinere Zustellung verwenden.", fmt(ausk)));
    }
    Ok(Ergebnis { p, hinweise: hin, minuten: min, rest: pr.rest })
}
