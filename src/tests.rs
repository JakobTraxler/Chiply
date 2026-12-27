use crate::geom::*;
use crate::step;

#[test]
fn step_welle() {
    let Ok(t) = std::fs::read_to_string(input("welle.step")) else { return };
    let r = step::import_step(&t).unwrap();
    println!("{}  ignoriert {}", r.info, r.ignored_faces);
    for s in &r.profile.segs {
        println!("{:?} -> {:?} {:?} axis {}", (s.a.x, s.a.y), (s.b.x, s.b.y), s.kind, s.axis);
    }
    println!("loops {} area {:?}", r.profile.loops.len(), r.profile.loops.iter().map(|l| area(l)).collect::<Vec<_>>());
}

#[test]
fn step_buchse() {
    let Ok(t) = std::fs::read_to_string(input("buchse.stp")) else { return };
    let r = step::import_step(&t).unwrap();
    println!("{}  ignoriert {}", r.info, r.ignored_faces);
    for s in &r.profile.segs {
        println!("{:?} -> {:?} {:?} axis {}", (s.a.x, s.a.y), (s.b.x, s.b.y), s.kind, s.axis);
    }
    println!("loops {} area {:?}", r.profile.loops.len(), r.profile.loops.iter().map(|l| area(l)).collect::<Vec<_>>());
}

use crate::lathe::*;

use crate::sketch::*;
use crate::profile::Corner as _C;
use crate::sketch::{SkEdge, SkPt};

fn welle_project() -> Option<LProject> {
    let t = std::fs::read_to_string(input("welle.step")).ok()?;
    let r = step::import_step(&t).unwrap();
    let mut tools = default_tools();
    tools[4].diameter = 6.0;
    tools[4].name = "Bohrer Ø6".into();
    tools[5].min_bore = 5.0;
    let mut p = LProject { base: r.profile, tools, ..Default::default() };
    p.stock.diameter = 32.0;
    p.name = "welle".into();
    // Ø14-Ende zuerst (rechts): Teil nicht drehen -> rechts = zmax = Ø14
    p.split = 70.0;
    p.stickout = [115.0, 45.0];
    let mut th = ThreadOp {
        name: "M20".into(), major: 20.0, pitch: 2.5, angle: 60.0, right_hand: true,
        z_a: 35.0, z_b: 14.0, surf_r: 10.0, surf_z1: 14.0, surf_z2: 35.0, passes: 8, spring: 1, flank: true,
        relief: true, relief_d: 0.0, relief_w: 0.0, relief_r: 0.0, run_in: 5.0,
        relief_kind: ReliefKind::A, relief_angle: 30.0, tpi: 0.0, starts: 1, depth: 0.0, taper: 0.0, run_out: -1.0,
    };
    relief_defaults(&mut th, false);
    let mut thread_op = LOp::new(LOpKind::GewindeAussen, 1, 4);
    thread_op.thread = Some(th);
    p.ops = vec![
        LOp::new(LOpKind::Plandrehen, 1, 1),
        LOp::new(LOpKind::SchruppenAussen, 1, 1),
        LOp::new(LOpKind::SchlichtenAussen, 1, 2),
        LOp::new(LOpKind::Einstechen, 1, 3),
        thread_op,
        LOp::new(LOpKind::Abstechen, 1, 3),
        LOp::new(LOpKind::Plandrehen, 2, 1),
        LOp::new(LOpKind::SchruppenAussen, 2, 1),
        LOp::new(LOpKind::SchlichtenAussen, 2, 2),
        { let mut o = LOp::new(LOpKind::Bohren, 2, 5); o.depth = 25.0; o },
        LOp::new(LOpKind::SchruppenInnen, 2, 6),
        LOp::new(LOpKind::SchlichtenInnen, 2, 6),
    ];
    Some(p)
}

/// Kollisionsprüfung: Schneidenmitte nie näher als rn an Material
fn check_no_gouge(p: &LProject, setup: u8) {
    assert!(gouge_points(p, setup) > 100);
}

/// Schneidet nirgends ins Fertigteil; liefert die Zahl der geprüften Punkte
fn gouge_points(p: &LProject, setup: u8) -> usize {
    let prog = generate(p, setup);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    println!("Aufspannung {}: Warnungen {:?}", setup, prog.warnings);
    let prof = p.machine_profile(setup);
    let region = &prof.loops;
    assert_eq!(region.len(), 1, "Profil nicht geschlossen");
    let idx = EdgeIndex::new(region, 1.0);
    let mut tool: Option<LTool> = None;
    let mut op_kind = None;
    let mut pos = P::new(100.0, 100.0);
    let mut checked = 0;
    for m in &prog.moves {
        match m {
            LMv::Tool(t) => tool = Some(t.clone()),
            LMv::OpStart(i) => op_kind = Some(p.ops[*i].kind),
            LMv::Rapid(q) | LMv::Feed(q, _) | LMv::Thread(q, _) => {
                let t = tool.as_ref().unwrap();
                let kind = op_kind.unwrap();
                for k in 0..=10 {
                    let tip = pos.lerp(*q, k as f64 / 10.0);
                    let rn = t.nose_r;
                    match (t.kind, kind) {
                        (LToolKind::Aussen, LOpKind::SchruppenAussen | LOpKind::SchlichtenAussen) => {
                            let o = t.nose_offset();
                            let c = P::new(tip.x + o.x, tip.y + o.y);
                            if c.y > 0.0 {
                                let d = idx.min_dist(c);
                                assert!(!idx.inside(c) || d < 1e-6, "{:?}: Mitte im Material {:?}", kind, c);
                                assert!(d >= rn - 0.004, "{:?}: Kollision d={} bei {:?}", kind, d, c);
                                checked += 1;
                            }
                        }
                        (LToolKind::Innen, _) => {
                            let c = P::new(tip.x + rn, tip.y - rn);
                            let d = idx.min_dist(c);
                            assert!(d >= rn - 0.004, "{:?}: Kollision innen d={} bei {:?}", kind, d, c);
                            checked += 1;
                        }
                        (LToolKind::Stech, LOpKind::Einstechen) => {
                            for j in 0..=8 {
                                let b = P::new(tip.x + 0.001 + (t.width - 0.002) * j as f64 / 8.0, tip.y + 0.001);
                                assert!(!idx.inside(b), "Stechstahl im Material bei {:?}", b);
                            }
                            checked += 1;
                        }
                        _ => {}
                    }
                }
                pos = *q;
            }
            _ => {}
        }
    }
    let code = write_gcode(&prog, "welle");
    std::fs::write(out(&format!("welle_A{}.nc", setup)), &code).unwrap();
    checked as usize
}

#[test]
fn lathe_welle_no_gouge() {
    let Some(p) = welle_project() else { return };
    check_no_gouge(&p, 1);
    check_no_gouge(&p, 2);
    std::fs::write(out("welle.dcam"), serde_json::to_string(&p).unwrap()).unwrap();
    std::fs::write(out("welle_profil.dxf"), p.effective().0.to_dxf()).unwrap();
}

#[test]
fn sketch_solver() {
    let mut s = Sketch::example();
    let err = s.solve(None);
    assert!(err < 1e-6, "Rest {}", err);
    let p = s.to_profile().unwrap();
    let a = area(&p.loops[0]);
    println!("Fläche {}", a);
    assert!((a - (10.0 * 25.0 + 15.0 * 20.0)).abs() < 1.0);
    // Ø ändern -> Punkte folgen
    for c in s.cons.iter_mut() {
        if let Con::Dia(1, _) = c {
            c.set_value(24.0);
        }
        if let Con::ZPos(2, _) = c {
            c.set_value(30.0);
        }
    }
    let err = s.solve(None);
    assert!(err < 1e-6);
    assert!((s.pts[2].r - 12.0).abs() < 1e-6 && (s.pts[1].r - 12.0).abs() < 1e-6);
    assert!((s.pts[2].z + 30.0).abs() < 1e-6 && (s.pts[3].z + 30.0).abs() < 1e-6);
    // Kegel: Linie 3->4 schräg mit 30°
    s.cons.retain(|c| *c != Con::H(3));
    s.cons.push(Con::Ang(3, 20.0));
    let err = s.solve(None);
    assert!(err < 1e-6, "Rest {}", err);
    let (a, b) = s.edge_line(3);
    let ang = (b.y - a.y).atan2(b.x - a.x).to_degrees().abs();
    println!("Winkel {}", ang);
    assert!((ang - 20.0).abs() < 1e-4 || (ang - 160.0).abs() < 1e-4);
    // Ziehen eines Punkts ohne Bemaßung bewegt ihn
    let mut s2 = Sketch::example();
    s2.cons.retain(|c| !matches!(c, Con::Dia(3, _)));
    s2.solve(Some((3, P::new(-25.0, 20.0))));
    assert!(s2.pts[3].r > 15.5 && (s2.pts[4].r - s2.pts[3].r).abs() < 1e-6);
}

#[test]
fn dxf_profile_roundtrip() {
    let Some(p) = welle_project() else { return };
    let (eff, _) = p.effective();
    let dxf = eff.to_dxf();
    let back = crate::profile::profile_from_dxf(&dxf).unwrap();
    let a1: f64 = eff.loops.iter().map(|l| area(l)).sum();
    let a2: f64 = back.loops.iter().map(|l| area(l)).sum();
    println!("Fläche {} / {}", a1, a2);
    assert!((a1 - a2).abs() < 0.5);
}

#[test]
fn step_variants() {
    for f in ["revol_spline.step", "revol_nurbs.step", "welle.step", "buchse.stp"] {
        let Ok(t) = std::fs::read_to_string(input(f)) else { continue };
        match step::import_step(&t) {
            Ok(r) => {
                let a: f64 = r.profile.loops.iter().map(|l| area(l)).sum();
                println!("{}: OK {} ignoriert {} Fläche {:.3}", f, r.info, r.ignored_faces, a);
            }
            Err(e) => println!("{}: FEHLER {}", f, e),
        }
    }
}

fn user_part() -> LProject {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let mut sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(-17.0, 27.0), pt(-37.5, 27.0), pt(-37.5, 21.5), pt(-52.0, 11.5), pt(-68.0, 11.5), pt(-68.0, 18.75), pt(-99.0, 18.75), pt(-99.0, 0.0)],
        edges: (0..8).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
        cons: vec![], frei: false };
    sk.edges[0].radius = 29.9;
    sk.edges[3].radius = -15.0;
    let prof = sk.to_profile().unwrap();
    let mut tools = default_tools();
    // neutraler Schlichtmeißel VDJN-artig
    let mut n = tools[1].clone();
    n.id = 9;
    n.name = "Neutral VNMG".into();
    n.hand = Hand::N;
    tools.push(n);
    let mut l = tools[1].clone();
    l.id = 10;
    l.name = "Links VCMT".into();
    l.hand = Hand::L;
    tools.push(l);
    let mut p = LProject { base: prof, tools, name: "user".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 56.0;
    p.flipped = true; // Ø37,5-Ende zuerst? -> Aufspannung 2 ist das Ende mit den kleiner werdenden Ø
    p.flipped = false;
    p.split = 50.0;
    p
}

#[test]
fn pockets_and_hands() {
    for (name, tool_rough, tool_fin) in [("rechts", 1u32, 2u32), ("neutral", 1, 9), ("links", 10, 10)] {
        let mut p = user_part();
        p.ops = vec![
            LOp::new(LOpKind::Plandrehen, 2, 1),
            LOp::new(LOpKind::SchruppenAussen, 2, tool_rough),
            LOp::new(LOpKind::SchlichtenAussen, 2, tool_fin),
        ];
        if name == "links" {
            // links-Meißel braucht vorher normales Schruppen
            p.ops.insert(1, LOp::new(LOpKind::SchruppenAussen, 2, 1));
        }
        println!("--- {} ---", name);
        check_no_gouge(&p, 2);
        let prog = generate(&p, 2);
        // wie tief kommt das Schlichten in die Tasche (Ø23 zwischen Z-31 und Z-47 in Aufspannung 2)?
        let mut min_r = f64::INFINITY;
        let mut op = None;
        for m in &prog.moves {
            match m {
                LMv::OpStart(i) => op = Some(p.ops[*i].kind),
                LMv::Feed(q, _) if op == Some(LOpKind::SchlichtenAussen) && q.x < -32.0 && q.x > -46.0 => min_r = min_r.min(q.y),
                _ => {}
            }
        }
        println!("tiefster Schlichtpunkt in der Tasche: r {:.2} (Soll 11,5 - rε)", min_r);
        std::fs::write(out(&format!("user_{}.dcam", name)), serde_json::to_string(&p).unwrap()).unwrap();
    }
}

/// Testdateien: Testdateien/ im Projektordner
fn input(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Testdateien").join(name)
}

/// Ausgaben: DREHCAM_TEST_OUT oder Temp-Ordner
fn out(name: &str) -> std::path::PathBuf {
    let dir = std::env::var_os("DREHCAM_TEST_OUT").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&dir);
    dir.join(name)
}

/// Teil mit Bund in der Mitte und Kegel davor/dahinter (wie im Screenshot): Schruppen soll
/// einen Bereich fertig machen, bevor es auf die andere Seite des Bunds wechselt.
#[test]
fn roughing_region_by_region() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(0.0, 3.0), pt(-3.0, 14.0), pt(-12.0, 18.0), pt(-22.0, 18.0), pt(-27.0, 13.0), pt(-47.0, 13.0), pt(-47.0, 0.0)],
        edges: (0..7).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
        cons: vec![], frei: false };
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), name: "bund".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 65.0;
    p.split = 47.0;
    p.ops = vec![LOp::new(LOpKind::SchruppenAussen, 1, 1)];
    check_no_gouge(&p, 1);
    let prog = generate(&p, 1);
    // Wechsel zwischen „vor dem Bund“ (z > -12) und „hinter dem Bund“ (z < -22) bei Schnitten unter r 18 zählen
    let mut side: Option<bool> = None;
    let mut switches = 0;
    for m in &prog.moves {
        if let LMv::Feed(q, _) = m {
            if q.y < 17.0 {
                let s = if q.x > -12.0 { Some(true) } else if q.x < -22.0 { Some(false) } else { None };
                if let Some(s) = s {
                    if side.is_some() && side != Some(s) {
                        switches += 1;
                    }
                    side = Some(s);
                }
            }
        }
    }
    println!("Seitenwechsel beim Schruppen unter dem Bund: {}", switches);
    assert!(switches <= 2, "Schruppen springt {} mal zwischen den Bereichen", switches);
    std::fs::write(out("bund.dcam"), serde_json::to_string(&p).unwrap()).unwrap();
}

/// Freistich als eigener Schritt: Drehmeißel und Stechmeißel, ohne Verletzung der Kontur,
/// Gewinde läuft in den Freistich aus.
#[test]
fn relief_operation() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    // Welle: Ø20 (Gewinde M20) von 0 bis -30, Bund Ø30 bis -50
    let sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-30.0, 10.0), pt(-30.0, 15.0), pt(-50.0, 15.0), pt(-50.0, 0.0)],
        edges: (0..5).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
        cons: vec![], frei: false };
    for (name, tool) in [("dreh", 2u32), ("stech", 3)] {
        let prof = sk.to_profile().unwrap();
        let mut p = LProject { base: prof, tools: default_tools(), name: "freistich".into(), sketch: Some(sk.clone()), ..Default::default() };
        p.stock.diameter = 32.0;
        p.split = 50.0;
        let mut rl = ReliefOp { surf_r: 10.0, surf_z1: -30.0, surf_z2: 0.0, z_shoulder: -30.0, dir: 1.0, pitch: 2.5, ..Default::default() };
        rl.apply_defaults();
        let bottom = rl.d / 2.0;
        let mut fr = LOp::new(LOpKind::Freistich, 1, tool);
        fr.relief = Some(rl.clone());
        let th = ThreadOp {
            name: "M20".into(), major: 20.0, pitch: 2.5, angle: 60.0, right_hand: true,
            z_a: 0.0, z_b: rl.range().0, surf_r: 10.0, surf_z1: rl.range().0, surf_z2: 0.0, passes: 6, spring: 1, flank: true,
            relief: false, relief_d: 0.0, relief_w: 0.0, relief_r: 0.0, run_in: 5.0,
            relief_kind: ReliefKind::A, relief_angle: 30.0, tpi: 0.0, starts: 1, depth: 0.0, taper: 0.0, run_out: -1.0,
        };
        let mut tho = LOp::new(LOpKind::GewindeAussen, 1, 4);
        tho.thread = Some(th);
        p.ops = vec![LOp::new(LOpKind::SchruppenAussen, 1, 1), LOp::new(LOpKind::SchlichtenAussen, 1, 2), fr, tho];
        check_no_gouge(&p, 1);
        let prog = generate(&p, 1);
        assert!(prog.errors.is_empty(), "{:?}", prog.errors);
        // Freistich-Grund erreicht?
        let mut op = None;
        let mut min_r = f64::INFINITY;
        let mut thread_end = f64::INFINITY;
        for m in &prog.moves {
            match m {
                LMv::OpStart(i) => op = Some(p.ops[*i].kind),
                LMv::Feed(q, _) if op == Some(LOpKind::Freistich) => min_r = min_r.min(q.y),
                LMv::Thread(q, _) => thread_end = thread_end.min(q.x),
                _ => {}
            }
        }
        // Schruppen/Schlichten dürfen nicht in den Freistich (macht der eigene Schritt)
        println!("{}: tiefster Punkt {:.3} (Grund r {:.3}), Gewindeende z {:.2}, Hinweise {:?}", name, min_r, bottom, thread_end, prog.warnings);
        assert!((min_r - bottom).abs() < 0.05 || (name == "dreh" && (min_r - bottom).abs() < 0.05), "Freistich-Grund nicht erreicht");
        let (a, b) = rl.range();
        assert!(thread_end < a && thread_end > b, "Gewinde endet nicht im Freistich");
        std::fs::write(out(&format!("freistich_{}.dcam", name)), serde_json::to_string(&p).unwrap()).unwrap();
    }
}

/// Neue Skizzen-Beziehungen und geschlossener Umriss (Formdrehmeißel)
#[test]
fn sketch_relations_and_tool_outline() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    // schiefes Viereck: Linie 0 und 1 sollen rechtwinklig, 1 und 3 parallel, 0 und 2 gleich lang werden
    let mut sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(4.0, 1.0), pt(5.0, 7.0), pt(-1.0, 6.0)],
        edges: vec![SkEdge { a: 0, b: 1, radius: 0.0 }, SkEdge { a: 1, b: 2, radius: 0.0 }, SkEdge { a: 2, b: 3, radius: 0.0 }, SkEdge { a: 3, b: 0, radius: 0.0 }],
        cons: vec![Con::Axis(0), Con::ZPos(0, 0.0), Con::Perp(0, 1), Con::Par(1, 3), Con::Equal(0, 2)], frei: false };
    let err = sk.solve(None);
    assert!(err < 1e-6, "Restfehler {}", err);
    let d = |e: usize| {
        let ed = sk.edges[e];
        sk.pts[ed.b].p().sub(sk.pts[ed.a].p())
    };
    let dot = d(0).x * d(1).x + d(0).y * d(1).y;
    let cross = d(1).x * d(3).y - d(1).y * d(3).x;
    assert!(dot.abs() < 1e-5, "nicht rechtwinklig: {}", dot);
    assert!(cross.abs() < 1e-5, "nicht parallel: {}", cross);
    assert!((d(0).len() - d(2).len()).abs() < 1e-5, "nicht gleich lang");
    let poly = sk.closed_polygon().expect("geschlossen");
    assert_eq!(poly.len(), 4);
    assert!(poly[0].len() < 1e-9, "Spitze nicht im Nullpunkt");
    // offener Zug -> Fehler
    sk.edges.pop();
    assert!(sk.closed_polygon().is_err());
}

/// Werkzeugkorrekturen, Pausen, Kanten brechen, Kegelgewinde, Werkstoff
#[test]
fn offsets_pauses_edges_taper() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-30.0, 10.0), pt(-30.0, 15.0), pt(-50.0, 15.0), pt(-50.0, 0.0)],
        edges: (0..5).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
        cons: vec![], frei: false };
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), name: "korr".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 32.0;
    p.split = 50.0;
    p.edge_break = 0.5;
    // Kanten brechen: Stirnkante, Bundkante außen -> 2 Fasen (Ecken auf der Achse und Hohlkehle bleiben)
    let (eff, _) = p.effective();
    let fasen = eff.segs.iter().filter(|s| (s.a.x - s.b.x).abs() > 1e-6 && (s.a.y - s.b.y).abs() > 1e-6).count();
    assert_eq!(fasen, 3, "erwartet: Stirnkante, Bundkante und Kante bei Z-50");
    let mut fin = LOp::new(LOpKind::SchlichtenAussen, 1, 2);
    fin.pause_after = true;
    fin.msg = "Ø 20 messen".into();
    let mut pause = LOp::new(LOpKind::Pause, 1, 1);
    pause.msg = "Rändeln".into();
    // NPT-artiges Kegelgewinde 1:16 auf Ø20
    let th = ThreadOp {
        name: "kegel".into(), major: 20.0, pitch: 1.5, angle: 60.0, right_hand: true,
        z_a: 0.0, z_b: -20.0, surf_r: 10.0, surf_z1: -30.0, surf_z2: 0.0, passes: 5, spring: 0, flank: true,
        relief: false, relief_d: 0.0, relief_w: 0.0, relief_r: 0.0, run_in: 4.0,
        relief_kind: ReliefKind::A, relief_angle: 30.0, tpi: 0.0, starts: 1, depth: 0.0, taper: 1.0 / 16.0, run_out: -1.0,
    };
    let mut tho = LOp::new(LOpKind::GewindeAussen, 1, 4);
    tho.thread = Some(th);
    p.ops = vec![LOp::new(LOpKind::SchruppenAussen, 1, 1), fin, pause, tho];
    check_no_gouge(&p, 1);
    // Werkstoff Alu: Drehzahl ×2,5
    p.material = "Aluminium".into();
    p.mat = Material { name: "Aluminium".into(), vc: 2.5, f: 1.3, note: String::new(), kc: 0.0 };
    p.machine.max_rpm = 99999.0;
    p.machine.max_feed = 99999.0;
    let prog = generate(&p, 1);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    // Schnittwerte des Werkzeugs für Aluminium: n = vc·1000/(π·D)
    let c = p.tool(1).unwrap().cut_for("Aluminium").expect("Alu-Werte");
    let n = (c.vc * 1000.0 / (std::f64::consts::PI * 32.0)).round();
    assert!(prog.moves.iter().any(|m| matches!(m, LMv::Spindle(x, _, _) if (*x - n).abs() < 1.0)), "Werkstoff-Schnittwerte fehlen");
    // fehlende Werte -> rote Meldung
    let mut q = p.clone();
    q.tools[0].cut.clear();
    assert!(generate(&q, 1).errors.iter().any(|e| e.contains("keine Schnittwerte")));
    // Kegelgewinde: G33 mit X und Z, Radius am Anfang kleiner als am Ende
    let thr: Vec<(P, P)> = {
        let mut pos = P::new(0.0, 0.0);
        let mut v = vec![];
        for m in &prog.moves {
            match m {
                LMv::Rapid(q) | LMv::Feed(q, _) => pos = *q,
                LMv::Thread(q, _) => {
                    v.push((pos, *q));
                    pos = *q;
                }
                _ => {}
            }
        }
        v
    };
    assert!(!thr.is_empty());
    let (a, b) = thr[thr.len() - 1];
    println!("Kegelgewinde letzter Durchgang: {:?} -> {:?}", a, b);
    assert!(b.y > a.y + 0.5, "Kegel nicht ausgegeben");
    // Korrekturen: T2 mit X+0,2 / Z-1,5 eingemessen, Verschleiß X -0,04
    let mut m = Machine::default();
    m.ref_tool = 1;
    {
        let o = m.offset_mut(2);
        o.x = 0.2;
        o.z = -1.5;
        o.has_x = true;
        o.has_z = true;
        o.wear_x = -0.04;
    }
    let plain = write_gcode(&prog, "korr");
    let mach = write_gcode_ex(&prog, "korr", Some(&m));
    assert!(plain.matches("M0").count() >= 2, "Pausen fehlen");
    assert!(mach.contains("(Korrektur T2: X0.16 Z-1.5)"), "Korrektur-Kommentar fehlt");
    // erste Bewegung mit T2: X um 0,16 größer, Z um 1,5 kleiner als in der Vorschau
    let first_after = |code: &str, tag: &str| -> Vec<String> {
        let i = code.lines().position(|l| l.contains(tag)).unwrap();
        code.lines().skip(i).filter(|l| l.starts_with("G0 ")).take(2).map(|s| s.to_string()).collect()
    };
    let a = first_after(&plain, "T2 M6");
    let b = first_after(&mach, "T2 M6");
    let num = |s: &str, c: char| -> f64 { s.split_whitespace().find(|w| w.starts_with(c)).unwrap()[1..].parse().unwrap() };
    assert!((num(&b[0], 'X') - num(&a[0], 'X') - 0.16).abs() < 1e-6, "{:?} {:?}", a, b);
    assert!((num(&b[1], 'Z') - num(&a[1], 'Z') + 1.5).abs() < 1e-6, "{:?} {:?}", a, b);
    // M0-Werkzeugwechsel
    m.tc_m0 = true;
    let m0 = write_gcode_ex(&prog, "korr", Some(&m));
    assert!(!m0.contains("M6") && m0.contains("(MSG, Werkzeug T2"), "M0-Modus");
}

/// Einstich von Hand und Abstechen mit bemaßter Lage
#[test]
fn manual_groove_and_partoff() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-30.0, 10.0), pt(-30.0, 15.0), pt(-50.0, 15.0), pt(-50.0, 0.0)],
        edges: (0..5).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
        cons: vec![], frei: false };
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), name: "einstich".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 32.0;
    p.split = 50.0;
    let refs = p.ref_faces();
    assert!(refs.iter().any(|f| (f.0 + 30.0).abs() < 1e-6), "Absatz bei 30 fehlt: {:?}", refs);
    let mut ein = LOp::new(LOpKind::Einstechen, 1, 3);
    ein.groove = Some(GrooveSpec { surf_r: 10.0, surf_z1: -30.0, surf_z2: 0.0, pos: PosRef { z_ref: 0.0, dist: 10.0, dir: -1.0 }, width: 3.0, d: 17.0 });
    let mut ab = LOp::new(LOpKind::Abstechen, 1, 3);
    ab.part_pos = Some(PosRef { z_ref: -30.0, dist: 15.0, dir: -1.0 }); // Teil 45 mm lang
    p.ops = vec![LOp::new(LOpKind::SchruppenAussen, 1, 1), LOp::new(LOpKind::SchlichtenAussen, 1, 2), ein, ab];
    let (e, w) = p.effective();
    println!("eff warn {:?}, segs {}", w, e.segs.len());
    check_no_gouge(&p, 1);
    let prog = generate(&p, 1);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    let mut cur = None;
    let mut groove_min = f64::INFINITY;
    let mut groove_z = (f64::INFINITY, f64::NEG_INFINITY);
    let mut part_z = None;
    for m in &prog.moves {
        match m {
            LMv::OpStart(i) => cur = Some(p.ops[*i].kind),
            LMv::Feed(q, _) if cur == Some(LOpKind::Einstechen) => {
                groove_min = groove_min.min(q.y);
                groove_z = (groove_z.0.min(q.x), groove_z.1.max(q.x));
            }
            LMv::Feed(q, _) if cur == Some(LOpKind::Abstechen) => part_z = Some(q.x),
            _ => {}
        }
    }
    // Stechmeißel 2 mm, Bezug linke Ecke: Positionen -13 … -12
    println!("Einstich: tiefster r {:.3}, Z {:.2} … {:.2}; Abstich bei {:?} {:?}", groove_min, groove_z.0, groove_z.1, part_z, prog.warnings);
    assert!((groove_min - 8.5).abs() < 1e-6);
    assert!((groove_z.0 + 13.0).abs() < 1e-6 && (groove_z.1 + 12.0).abs() < 1e-6);
    let w = p.tool(3).unwrap().width;
    assert!((part_z.unwrap() - (-45.0 - w)).abs() < 1e-6);
    // Schruppen/Schlichten gehen nicht in den Einstich
    let mut cur = None;
    for m in &prog.moves {
        match m {
            LMv::OpStart(i) => cur = Some(p.ops[*i].kind),
            LMv::Feed(q, _) if matches!(cur, Some(LOpKind::SchruppenAussen | LOpKind::SchlichtenAussen)) => {
                assert!(!(q.x < -10.2 && q.x > -12.8 && q.y < 9.9), "Drehmeißel im Einstich bei {:?}", q);
            }
            _ => {}
        }
    }
    std::fs::write(out("einstich.dcam"), serde_json::to_string(&p).unwrap()).unwrap();
}

/// Onshape exportiert rotierte Splines als B-Spline-Fläche (nicht als SURFACE_OF_REVOLUTION)
#[test]
fn step_onshape_bspline_surface() {
    let Ok(t) = std::fs::read_to_string(input("onshape_spline.step")) else { return };
    let r = step::import_step(&t).unwrap();
    println!("{}", r.info);
    let bb = r.profile.bbox();
    assert!((bb.max.x - bb.min.x - 250.344).abs() < 0.01);
    // die Freiformfläche wird als Kurve übernommen (größter Ø ca. 135 mm), nicht als Gerade
    assert!(bb.max.y * 2.0 > 130.0 && bb.max.y * 2.0 < 140.0, "Ø {}", bb.max.y * 2.0);
    assert!(r.profile.segs.len() > 50);
    assert_eq!(r.ignored_faces, 0);
}

/// Sacklochbohrung: automatische Bohrtiefe, Bohrstange kommt bis zum Grund
#[test]
fn blind_bore_inner_turning() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = Sketch {
        pts: vec![pt(-40.0, 0.0), pt(-40.0, 12.5), pt(0.0, 12.5), pt(0.0, 25.0), pt(-60.0, 25.0), pt(-60.0, 0.0)],
        edges: (0..5).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
        cons: vec![], frei: false };
    let prof = sk.to_profile().unwrap();
    let mut tools = default_tools();
    tools[4].diameter = 16.0;
    let mut p = LProject { base: prof, tools, name: "sackloch".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 50.0;
    p.split = 60.0;
    assert_eq!(p.auto_drill_depth(1), Some(40.0));
    // Ø16, 118°: die Spitze (4,81 mm) bleibt im flachen Grund
    let tip = 8.0 / 59f64.to_radians().tan();
    let d = p.auto_drill_depth_for(1, 8.0, tip, false).unwrap();
    assert!(d + tip <= 40.0 + 1e-9 && d + tip > 39.9, "{} + {}", d, tip);
    assert_eq!(p.auto_drill_depth_for(1, 8.0, tip, true), Some(40.0));
    // Bohrer größer als die Bohrung: keine automatische Tiefe
    assert_eq!(p.auto_drill_depth_for(1, 13.0, 7.0, false), None);
    let run = |p: &LProject| {
        let prog = generate(p, 1);
        let mut cur = None;
        let mut zmin = f64::INFINITY;
        for m in &prog.moves {
            match m {
                LMv::OpStart(i) => cur = Some(p.ops[*i].kind),
                LMv::Feed(q, _) if cur == Some(LOpKind::SchruppenInnen) => {
                    assert!(q.y > -0.41, "hinter der Drehmitte: {:?}", q);
                    zmin = zmin.min(q.x)
                }
                _ => {}
            }
        }
        (zmin, prog)
    };
    let mut drill = LOp::new(LOpKind::Bohren, 1, 5);
    drill.depth = 0.0; // automatisch
    drill.drill_over = true; // voller Ø bis zum Grund, damit die Bohrstange hinkommt
    p.ops = vec![drill, LOp::new(LOpKind::SchruppenInnen, 1, 6)];
    let (zmin, prog) = run(&p);
    println!("auto: Bohrstange bis {:.2}, {:?} {:?}", zmin, prog.warnings, prog.errors);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    assert!(zmin < -39.0 && zmin > -40.5, "Bohrstange bis {}", zmin);
    p.ops.push(LOp::new(LOpKind::SchlichtenInnen, 1, 6));
    check_no_gouge(&p, 1);
    p.ops.pop();
    // zu kurz gebohrt -> Hinweis
    p.ops[0].depth = 30.0;
    let (zmin, prog) = run(&p);
    println!("30 mm: Bohrstange bis {:.2}, {:?}", zmin, prog.warnings);
    assert!(zmin > -30.5);
    assert!(prog.warnings.iter().any(|w| w.contains("Bohrstange kommt nicht ganz hinein")), "{:?}", prog.warnings);
}

/// Dicke Welle stark abdrehen: zwischen den Schnitten nicht jedes Mal bis zum Rohteil-Ø zurückfahren
#[test]
fn thick_stock_short_retracts() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    // Ø30 vorne, Bund Ø80, dahinter Ø30 (Tasche), dann Ø100 bis zum Futter
    let sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(0.0, 15.0), pt(-60.0, 15.0), pt(-60.0, 40.0), pt(-80.0, 40.0), pt(-80.0, 15.0), pt(-120.0, 15.0), pt(-120.0, 50.0), pt(-150.0, 50.0), pt(-150.0, 0.0)],
        edges: (0..9).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
        cons: vec![], frei: false };
    let prof = sk.to_profile().unwrap();
    let mut tools = default_tools();
    tools[0].doc = 3.0;
    // neutraler Meißel kann in die Tasche
    tools[1].hand = Hand::N;
    tools[1].insert = Insert::V35;
    let mut p = LProject { base: prof, tools, name: "dick".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 200.0;
    p.split = 150.0;
    p.ops = vec![LOp::new(LOpKind::SchruppenAussen, 1, 1), LOp::new(LOpKind::SchruppenAussen, 1, 2)];
    p.ops[1].doc = 2.0;
    check_no_gouge(&p, 1);
    let prog = generate(&p, 1);
    let mut cur = None;
    let mut high = 0;
    let mut rapids = 0;
    for m in &prog.moves {
        match m {
            LMv::OpStart(i) => cur = Some(*i),
            LMv::Rapid(q) if cur.is_some() => {
                rapids += 1;
                if q.y > 95.0 {
                    high += 1;
                }
            }
            _ => {}
        }
    }
    println!("Eilgänge {}, davon {} über r95; Warnungen {:?}", rapids, high, prog.warnings);
    // nur Anfahren, erste Schnitte oben und Schrittende dürfen so hoch sein
    assert!(high <= 12, "{} Eilgänge bis zum Rohteil-Ø", high);
}

/// ISO-Bezeichnungen von Platten und Haltern übernehmen
#[test]
fn iso_codes() {
    let mut t = LTool::default();
    t.apply_insert_code("CNMG 120408").unwrap();
    assert_eq!(t.insert, Insert::C80);
    assert!((t.edge_len - 12.9).abs() < 1e-9 && (t.nose_r - 0.8).abs() < 1e-9 && (t.thickness() - 4.76).abs() < 1e-9);
    assert_eq!(t.clearance, 0.0);
    t.apply_insert_code("VCMT160404-PF").unwrap();
    assert_eq!(t.insert, Insert::V35);
    assert!((t.nose_r - 0.4).abs() < 1e-9 && (t.clearance - 7.0).abs() < 1e-9);
    t.apply_insert_code("DCMT 11T304").unwrap();
    assert!((t.thickness() - 3.97).abs() < 1e-9 && (t.edge_len - 11.6).abs() < 1e-9);
    t.apply_insert_code("RCMT 10T3M0").unwrap();
    assert_eq!(t.insert, Insert::R);
    assert!((t.nose_r - 5.0).abs() < 1e-9);
    assert!(t.apply_insert_code("XYZ").is_err());
    let mut g = LTool::default();
    g.apply_insert_code("16ER 1.5 ISO").unwrap();
    assert_eq!(g.kind, LToolKind::GewindeAussen);
    assert!((g.pitch_min - 1.5).abs() < 1e-9 && (g.pitch_max - 1.5).abs() < 1e-9 && g.flank_angle == 60.0);
    g.apply_insert_code("16IR AG55").unwrap();
    assert_eq!(g.kind, LToolKind::GewindeInnen);
    assert!(g.pitch_min == 0.5 && g.pitch_max == 3.0 && g.flank_angle == 55.0);
    let mut h = LTool::default();
    h.apply_holder_code("PCLNR 2020K12").unwrap();
    assert!(h.kappa == 95.0 && h.hand == Hand::R && h.shank == 20.0 && h.holder_len == 125.0);
    h.apply_holder_code("SVJBL 2525M16").unwrap();
    assert!(h.kappa == 93.0 && h.hand == Hand::L && h.insert == Insert::V35 && h.holder_len == 150.0);
    let mut b = LTool::default();
    b.apply_holder_code("S20S-SCLCR09").unwrap();
    assert_eq!(b.kind, LToolKind::Innen);
    assert!(b.bar_d == 20.0 && b.holder_len == 250.0 && b.kappa == 95.0 && b.reach == 60.0);
    assert!(b.total_width() > 20.0);
    // Leistung: vc 200, ap 2, f 0,25, kc 2000 -> 3,33 kW
    assert!((turn_power_kw(2000.0, 200.0, 2.0, 0.25) - 3.333).abs() < 0.01);
}

/// Leistung aus dem abgetragenen Volumen: bei gleicher Drehzahl sinkt sie mit dem Ø,
/// mit nachgeführter Drehzahl (gleiche Schnittgeschwindigkeit) bleibt sie gleich
#[test]
fn power_and_rpm_follow() {
    let Ok(txt) = std::fs::read_to_string(input("welle.dcam")) else { return };
    let mut p: LProject = serde_json::from_str(&txt).unwrap();
    let mats = default_materials();
    p.mat = mats.iter().find(|m| m.name == p.material).cloned().unwrap_or_default();
    p.machine = Machine::default();
    p.machine.max_rpm = 5000.0;
    let passes = |p: &LProject| -> Vec<(f64, f64, f64)> {
        let prog = generate(p, 1);
        let code = write_gcode(&prog, "t");
        let r_out = p.stock.diameter / 2.0;
        let sp = crate::sim::parse(&code, p.machine.rapid, P::new(p.stock.face1 + 3.0, r_out + 3.0));
        let face = p.stock.face1;
        let z0 = (face - p.stock_len()).max(p.jaw_z(1).unwrap_or(-1e9) - 2.0);
        let g = crate::sim::RadField::new(z0, face + 2.0, 0.0, r_out, face);
        let vcum = g.removal_profile(&sp, &p.tools);
        let kc = material_kc(&p.mat);
        let mut out = Vec::new();
        for (i, s) in sp.segs.iter().enumerate() {
            // lange Längsschnitte des Schruppmeißels über die ganze Länge
            if s.tool == 1 && s.kind != crate::sim::SKind::Rapid && s.a.x > 0.5 && s.b.x < -60.0 && (s.a.y - s.b.y).abs() < 0.01 {
                let v0 = if i == 0 { 0.0 } else { vcum[i - 1] };
                out.push((s.a.y, s.rpm, kc * (vcum[i] - v0) / s.dur * 1e-6));
            }
        }
        out
    };
    let ops_follow = p.ops.clone();
    for op in p.ops.iter_mut() {
        op.rpm_follow = false;
    }
    let fixed = passes(&p);
    println!("feste Drehzahl: {:?}", fixed);
    assert!(fixed.len() >= 4);
    for w in fixed.windows(2) {
        assert!(w[1].0 < w[0].0 && w[1].2 < w[0].2 + 1e-3, "kleinerer Ø, gleiche Drehzahl -> weniger Leistung: {:?}", w);
        assert!((w[1].1 - w[0].1).abs() < 0.5);
    }
    p.ops = ops_follow;
    let follow = passes(&p);
    println!("nachgeführt: {:?}", follow);
    for w in follow.windows(2) {
        assert!(w[1].1 > w[0].1, "Drehzahl steigt mit kleinerem Ø: {:?}", w);
        assert!((w[1].2 / w[0].2 - 1.0).abs() < 0.05, "Leistung bleibt gleich: {:?}", w);
    }
}

/// Bohrung, die sich kegelig verjüngt (wie im Bild vom 25.11.): der Bohrer darf nur so tief, wie die Bohrung seinen Ø hat
#[test]
fn drill_depth_tapered_bore() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = Sketch {
        pts: vec![pt(-26.0, 0.0), pt(-26.0, 3.5), pt(-15.0, 9.0), pt(0.0, 9.0), pt(0.0, 20.0), pt(-60.0, 20.0), pt(-60.0, 0.0)],
        edges: (0..6).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(),
        cons: vec![], frei: false };
    let mut p = LProject { base: sk.to_profile().unwrap(), tools: default_tools(), name: "kegel".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 40.0;
    p.split = 60.0;
    let r = 5.0;
    let tip = r / 59f64.to_radians().tan();
    let d = p.auto_drill_depth_for(1, r, tip, false).unwrap();
    println!("Ø10: voller Ø bis {} mm, Spitze bis {:.2}", d, d + tip);
    // Bohrung hat Ø10 bei z = -15 - (9-5)/0.5 = -23
    assert!((d - 23.0).abs() < 0.02, "{}", d);
    // mit „Spitze darf über den Grund“ ändert sich nichts, weil die Kegelwand begrenzt
    assert!((p.auto_drill_depth_for(1, r, tip, true).unwrap() - 23.0).abs() < 0.02);
}

/// Abstand zweier paralleler Linien als Maß
#[test]
fn sketch_line_distance() {
    let mut sk = Sketch::example();
    sk.cons.retain(|c| !matches!(c, Con::ZPos(4, _)));
    let (a1, b1) = sk.edge_line(2);
    let (a2, b2) = sk.edge_line(4);
    let v = crate::sketch::line_dist(a1, b1, a2.lerp(b2, 0.5));
    assert!((v.abs() - 20.0).abs() < 1e-9);
    sk.cons.push(Con::Dist(2, 4, v));
    let ci = sk.cons.len() - 1;
    sk.cons[ci].set_value(30.0);
    let err = sk.solve(None);
    assert!(err < 1e-6, "{}", err);
    assert!((sk.pts[4].z + 55.0).abs() < 1e-6 && (sk.pts[5].z + 55.0).abs() < 1e-6, "{:?}", sk.pts);
    // Linie mit Maß löschen nimmt das Maß mit
    sk.remove_edge(4);
    assert!(!sk.cons.iter().any(|c| matches!(c, Con::Dist(..))));
}

/// Beispiel „Drehteil komplett“: alle Dreh-Schritte in zwei Aufspannungen.
/// Mit DREHCAM_WRITE_EXAMPLES=1 wird es nach Testdateien/ geschrieben.
pub fn complex_lathe_part() -> LProject {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let ptc = |z: f64, r: f64, c: _C| SkPt { z, r, corner: c };
    // Teilekoordinaten: rechte Stirn z = 0, Teil nach links bis z = -90
    let pts = vec![
        pt(-22.0, 0.0),                      // Grund Bohrung rechts (Ø14, 22 tief)
        pt(-22.0, 7.0),
        ptc(0.0, 7.0, _C::Fase(0.5)),        // Fase in der Bohrung
        ptc(0.0, 12.0, _C::Fase(1.5)),       // M24×1,5 mit Anfas
        pt(-24.0, 12.0),                     // Gewinde bis zum Bund, Freistich als eigener Schritt
        ptc(-24.0, 15.0, _C::Fase(0.5)),
        pt(-35.0, 15.0),                     // Ø30
        pt(-45.0, 18.0),                     // Kegel auf Ø36
        ptc(-55.0, 18.0, _C::Radius(1.0)),   // Ø36 mit Einstich, Hohlkehle R1 zum Bund
        ptc(-55.0, 23.0, _C::Fase(1.0)),     // Bund Ø46
        ptc(-65.0, 23.0, _C::Fase(1.0)),
        pt(-65.0, 20.0),                     // Ø40 – Aufspannung 2
        ptc(-90.0, 20.0, _C::Fase(1.0)),
        ptc(-90.0, 7.2, _C::Fase(0.5)),      // Kernloch M16×1,5 von links
        pt(-75.0, 7.2),
        pt(-75.0, 0.0),
    ];
    let n = pts.len();
    let sk = Sketch { pts, edges: (0..n - 1).map(|i| SkEdge { a: i, b: i + 1, radius: 0.0 }).collect(), cons: vec![], frei: false };
    let prof = sk.to_profile().unwrap();
    let mut tools = default_tools();
    // Bohrstange (Gesamtbreite 11) braucht mind. Ø11,5 – deshalb mit Ø12 vorbohren
    tools[4].diameter = 12.0;
    tools[4].name = "HSS-Bohrer Ø12".into();
    let mut p = LProject { base: prof, tools, name: "drehteil_komplett".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 50.0;
    p.split = 60.0; // Trennlinie bei z = -60 (im Bund)
    p.material = "Baustahl".into();
    p.edge_break = 0.2;

    // Freistich DIN 76 für M24×1,5 am Bund
    let mut rl = ReliefOp { surf_r: 12.0, surf_z1: -24.0, surf_z2: 0.0, z_shoulder: -24.0, dir: 1.0, pitch: 1.5, ..Default::default() };
    rl.apply_defaults();
    let mut fr = LOp::new(LOpKind::Freistich, 1, 2);
    fr.relief = Some(rl.clone());
    let th_out = ThreadOp {
        name: "M24×1,5".into(), major: 24.0, pitch: 1.5, angle: 60.0, right_hand: true,
        z_a: 0.0, z_b: rl.range().0, surf_r: 12.0, surf_z1: rl.range().0, surf_z2: 0.0, passes: 8, spring: 1, flank: true,
        relief: false, relief_d: 0.0, relief_w: 0.0, relief_r: 0.0, run_in: 4.0,
        relief_kind: ReliefKind::A, relief_angle: 30.0, tpi: 0.0, starts: 1, depth: 0.0, taper: 0.0, run_out: -1.0,
    };
    let mut g_out = LOp::new(LOpKind::GewindeAussen, 1, 4);
    g_out.thread = Some(th_out);
    // Einstich von Hand auf Ø36: 3 breit, Grund Ø32, 4 mm vom Kegelende
    let mut ein = LOp::new(LOpKind::Einstechen, 1, 3);
    ein.groove = Some(GrooveSpec { surf_r: 18.0, surf_z1: -55.0, surf_z2: -45.0, pos: PosRef { z_ref: -45.0, dist: 4.0, dir: -1.0 }, width: 3.0, d: 32.0 });
    let mut zent1 = LOp::new(LOpKind::Bohren, 1, 8);
    zent1.depth = 3.0;
    zent1.name = "Zentrieren".into();
    let mut bohr1 = LOp::new(LOpKind::Bohren, 1, 5);
    bohr1.depth = 0.0; // automatisch
    bohr1.drill_over = true; // voller Ø bis zum flachen Grund, damit die Bohrstange hinkommt
    let mut pause = LOp::new(LOpKind::Pause, 1, 1);
    pause.name = "Gewinde prüfen".into();
    pause.msg = "Gewinde M24×1,5 mit Lehrring prüfen".into();
    // Abstechen als Alternative zur 2. Aufspannung (ausgeschaltet – zum Ausprobieren einschalten)
    let mut ab = LOp::new(LOpKind::Abstechen, 1, 3);
    ab.name = "Abstechen (statt Aufspannung 2)".into();
    ab.part_pos = Some(PosRef { z_ref: -65.0, dist: 2.0, dir: -1.0 });
    ab.enabled = false;

    // Aufspannung 2: Innengewinde M16×1,5 von links
    let th_in = ThreadOp {
        name: "M16×1,5".into(), major: 16.0, pitch: 1.5, angle: 60.0, right_hand: true,
        z_a: -90.0, z_b: -78.0, surf_r: 7.2, surf_z1: -90.0, surf_z2: -75.0, passes: 8, spring: 1, flank: true,
        relief: false, relief_d: 0.0, relief_w: 0.0, relief_r: 0.0, run_in: 4.0,
        relief_kind: ReliefKind::A, relief_angle: 30.0, tpi: 0.0, starts: 1, depth: 0.0, taper: 0.0, run_out: -1.0,
    };
    let mut g_in = LOp::new(LOpKind::GewindeInnen, 2, 7);
    g_in.thread = Some(th_in);
    let mut zent2 = LOp::new(LOpKind::Bohren, 2, 8);
    zent2.depth = 3.0;
    zent2.name = "Zentrieren".into();
    let mut bohr2 = LOp::new(LOpKind::Bohren, 2, 5);
    bohr2.depth = 0.0;
    bohr2.drill_over = true;

    p.ops = vec![
        LOp::new(LOpKind::Plandrehen, 1, 1),
        LOp::new(LOpKind::SchruppenAussen, 1, 1),
        fr,
        LOp::new(LOpKind::SchlichtenAussen, 1, 2),
        g_out,
        ein,
        zent1,
        bohr1,
        LOp::new(LOpKind::SchruppenInnen, 1, 6),
        LOp::new(LOpKind::SchlichtenInnen, 1, 6),
        pause,
        ab,
        LOp::new(LOpKind::Plandrehen, 2, 1),
        LOp::new(LOpKind::SchruppenAussen, 2, 1),
        LOp::new(LOpKind::SchlichtenAussen, 2, 2),
        zent2,
        bohr2,
        LOp::new(LOpKind::SchruppenInnen, 2, 6),
        LOp::new(LOpKind::SchlichtenInnen, 2, 6),
        g_in,
    ];
    p
}

#[test]
fn example_complex_lathe_part() {
    let mut p = complex_lathe_part();
    let mats = default_materials();
    p.mat = mats.iter().find(|m| m.name == p.material).cloned().unwrap_or_default();
    for setup in [1u8, 2] {
        check_no_gouge(&p, setup);
        let prog = generate(&p, setup);
        println!("Aufspannung {}: {} Sätze, Fehler {:?}\nHinweise {:?}", setup, prog.moves.len(), prog.errors, prog.warnings);
        assert!(prog.errors.is_empty(), "Aufspannung {}: {:?}", setup, prog.errors);
        // jeder Schritt dieser Aufspannung erzeugt Bewegungen
        for (i, op) in p.ops.iter().enumerate().filter(|(_, o)| o.setup == setup && o.kind != LOpKind::Pause && o.enabled) {
            let mut n = 0;
            let mut cur = None;
            for m in &prog.moves {
                match m {
                    LMv::OpStart(k) => cur = Some(*k),
                    LMv::Feed(..) | LMv::Thread(..) if cur == Some(i) => n += 1,
                    _ => {}
                }
            }
            assert!(n > 0, "Schritt {} „{}“ erzeugt nichts", i, op.name);
        }
    }
    let json = serde_json::to_string_pretty(&p).unwrap();
    std::fs::write(out("drehteil_komplett.dcam"), &json).unwrap();
    if std::env::var_os("DREHCAM_WRITE_EXAMPLES").is_some() {
        std::fs::write(input("drehteil_komplett.dcam"), &json).unwrap();
    }
}

/// Fräs-Skizze: geschlossene Konturen, offene Linienzüge und Kreise werden erkannt
#[test]
fn mill_sketch_loops() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let mut sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(100.0, 0.0), pt(100.0, 60.0), pt(0.0, 60.0), pt(10.0, 70.0), pt(30.0, 75.0), pt(50.0, 30.0)],
        edges: vec![
            SkEdge { a: 0, b: 1, radius: 0.0 },
            SkEdge { a: 1, b: 2, radius: 0.0 },
            SkEdge { a: 2, b: 3, radius: 0.0 },
            SkEdge { a: 3, b: 0, radius: 0.0 },
            SkEdge { a: 4, b: 5, radius: 0.0 },
        ],
        cons: vec![Con::H(0), Con::V(1), Con::Circle(6, 20.0)], frei: false };
    sk.cleanup();
    assert_eq!(sk.pts.len(), 7, "Kreismittelpunkt darf nicht weggeräumt werden");
    let loops = sk.mill_loops(0.01);
    assert_eq!(loops.len(), 3);
    assert!(loops.iter().any(|(p, closed, c)| *closed && c.is_none() && p.len() == 4));
    assert!(loops.iter().any(|(p, closed, _)| !*closed && p.len() == 2));
    let circ = loops.iter().find(|l| l.2.is_some()).unwrap();
    assert!((circ.2.unwrap().1 - 10.0).abs() < 1e-9 && circ.1);
    // Kreis lässt sich mit dem Löser verschieben (Mittelpunkt ist ein normaler Punkt)
    sk.cons.push(Con::ZPos(6, 40.0));
    sk.solve(None);
    assert!((sk.pts[6].z - 40.0).abs() < 1e-6);
    // Rundung R5 und Fase 2 an Ecken des Rechtecks werden übernommen (auch am Startpunkt)
    for (i, c) in [(0usize, _C::Radius(5.0)), (2, _C::Fase(2.0))] {
        let k = sk.pts.iter().position(|p| (p.z - [0.0, 100.0][i / 2]).abs() < 1e-9 && (p.r - [0.0, 60.0][i / 2]).abs() < 1e-9).unwrap();
        sk.pts[k].corner = c;
    }
    let loops = sk.mill_loops(0.01);
    let rect = loops.iter().find(|(p, closed, c)| *closed && c.is_none() && p.len() > 4).expect("Rechteck mit Ecken");
    let pts = &rect.0;
    assert!(pts.windows(2).all(|w| w[0].dist(w[1]) > 1e-7) && pts[0].dist(*pts.last().unwrap()) > 1e-7, "keine doppelten Punkte");
    assert!(!pts.iter().any(|q| q.dist(P::new(0.0, 0.0)) < 1.0), "Ecke 0/0 muss verrundet sein");
    assert!(!pts.iter().any(|q| q.dist(P::new(100.0, 60.0)) < 1.0), "Ecke 100/60 muss gefast sein");
    let a = crate::geom::area(pts).abs();
    let want = 6000.0 - (25.0 - std::f64::consts::PI * 25.0 / 4.0) - 2.0;
    assert!((a - want).abs() < 0.05, "Fläche {} statt {}", a, want);
}

// ------------------------------------------------------------------ weitere Beispielteile

/// Skizze aus Punkten; `arcs` = (Kantenindex, Radius), `closed` = letzte Kante zurück zum Anfang
fn sk_from(pts: Vec<SkPt>, arcs: &[(usize, f64)], closed: bool) -> Sketch {
    let n = pts.len();
    let m = if closed { n } else { n - 1 };
    let edges = (0..m).map(|i| SkEdge { a: i, b: (i + 1) % n, radius: arcs.iter().find(|a| a.0 == i).map_or(0.0, |a| a.1) }).collect();
    Sketch { pts, edges, cons: vec![], frei: false }
}

#[allow(clippy::too_many_arguments)]
fn thread_op(name: &str, major: f64, pitch: f64, rh: bool, starts: u32, z_a: f64, z_b: f64, surf_r: f64, sz1: f64, sz2: f64) -> ThreadOp {
    ThreadOp {
        name: name.into(), major, pitch, angle: 60.0, right_hand: rh,
        z_a, z_b, surf_r, surf_z1: sz1, surf_z2: sz2, passes: 8, spring: 1, flank: true,
        relief: false, relief_d: 0.0, relief_w: 0.0, relief_r: 0.0, run_in: (2.0 * pitch + 1.0).max(4.0),
        relief_kind: ReliefKind::A, relief_angle: 30.0, tpi: 0.0, starts, depth: 0.0, taper: 0.0, run_out: -1.0,
    }
}

fn named(mut o: LOp, name: &str) -> LOp {
    o.name = name.into();
    o
}

/// Prüft ein Beispiel wie `example_complex_lathe_part` und schreibt es (mit DREHCAM_WRITE_EXAMPLES=1 nach Testdateien/)
fn check_and_write_lathe(mut p: LProject, file: &str) {
    let mats = default_materials();
    p.mat = mats.iter().find(|m| m.name == p.material).cloned().unwrap_or_default();
    assert!(mats.iter().any(|m| m.name == p.material), "Werkstoff {}", p.material);
    let setups: Vec<u8> = [1u8, 2].into_iter().filter(|s| p.ops.iter().any(|o| o.setup == *s)).collect();
    for setup in setups {
        check_no_gouge(&p, setup);
        let prog = generate(&p, setup);
        println!("{} Aufspannung {}: {} Sätze\n  Fehler {:?}\n  Hinweise {:?}", file, setup, prog.moves.len(), prog.errors, prog.warnings);
        assert!(prog.errors.is_empty(), "{} Aufspannung {}: {:?}", file, setup, prog.errors);
        for (i, op) in p.ops.iter().enumerate().filter(|(_, o)| o.setup == setup && o.kind != LOpKind::Pause && o.enabled) {
            let mut n = 0;
            let mut cur = None;
            for m in &prog.moves {
                match m {
                    LMv::OpStart(k) => cur = Some(*k),
                    LMv::Feed(..) | LMv::Thread(..) if cur == Some(i) => n += 1,
                    _ => {}
                }
            }
            assert!(n > 0, "{}: Schritt {} „{}“ erzeugt nichts", file, i, op.name);
        }
    }
    let json = serde_json::to_string_pretty(&p).unwrap();
    std::fs::write(out(file), &json).unwrap();
    if std::env::var_os("DREHCAM_WRITE_EXAMPLES").is_some() {
        std::fs::write(input(file), &json).unwrap();
    }
}

/// Griff mit Kugelkopf, Taille (Hohlradius) und Rändelzone – Aluminium, eine Aufspannung, abstechen
#[test]
fn example_griff() {
    let pt = |z: f64, r: f64, c: _C| SkPt { z, r, corner: c };
    let n = _C::None;
    let sk = sk_from(
        vec![
            pt(0.0, 0.0, n),
            pt(-15.0, 15.0, n),
            pt(-27.0, 9.0, n),
            pt(-45.0, 12.0, n),
            pt(-48.0, 14.0, _C::Fase(0.5)),
            pt(-70.0, 14.0, _C::Fase(0.5)),
            pt(-70.0, 9.0, _C::Radius(0.5)),
            pt(-85.0, 9.0, _C::Fase(1.0)),
            pt(-85.0, 0.0, n),
        ],
        &[(0, 15.0), (1, 15.0), (2, -14.0)],
        false,
    );
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), name: "drehteil_griff".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 32.0;
    p.split = 1000.0;
    p.material = "Aluminium".into();
    let mut fin = LOp::new(LOpKind::SchlichtenAussen, 1, 2);
    fin.css = true;
    let mut face = LOp::new(LOpKind::Plandrehen, 1, 1);
    face.face_finish = true;
    let mut pause = LOp::new(LOpKind::Pause, 1, 1);
    pause.name = "Rändeln".into();
    pause.msg = "Zone Ø28 (Z −48 … −70) von Hand rändeln".into();
    p.ops = vec![
        face,
        LOp::new(LOpKind::SchruppenAussen, 1, 1),
        fin,
        named(LOp::new(LOpKind::Einstechen, 1, 3), "Einstechen (automatisch, Taille)"),
        pause,
        LOp::new(LOpKind::Abstechen, 1, 3),
    ];
    check_and_write_lathe(p, "drehteil_griff.dcam");
}

/// Flanschbuchse aus Rohr: O-Ring-Nut, Innenstufen, Innen-Freistich und Innengewinde M30×1,5 – Edelstahl, zwei Aufspannungen
#[test]
fn example_flanschbuchse() {
    let pt = |z: f64, r: f64, c: _C| SkPt { z, r, corner: c };
    let n = _C::None;
    let sk = sk_from(
        vec![
            pt(0.0, 16.0, _C::Fase(1.0)),
            pt(0.0, 25.0, _C::Fase(1.0)),
            pt(-30.0, 25.0, _C::Radius(1.0)),
            pt(-30.0, 40.0, _C::Fase(1.0)),
            pt(-42.0, 40.0, _C::Fase(1.0)),
            pt(-42.0, 22.5, n),
            pt(-50.0, 22.5, _C::Fase(0.5)),
            pt(-50.0, 14.2, _C::Fase(1.0)),
            pt(-38.0, 14.2, n),
            pt(-38.0, 13.0, n),
            pt(-20.0, 13.0, n),
            pt(-20.0, 16.0, n),
        ],
        &[],
        true,
    );
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), name: "drehteil_flanschbuchse".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 85.0;
    p.stock.bore = 20.0;
    p.split = 36.0;
    p.material = "Edelstahl".into();
    p.edge_break = 0.3;
    let mut nut = LOp::new(LOpKind::Einstechen, 1, 3);
    nut.name = "O-Ring-Nut 3,2 × Ø44".into();
    nut.groove = Some(GrooveSpec { surf_r: 25.0, surf_z1: -30.0, surf_z2: 0.0, pos: PosRef { z_ref: 0.0, dist: 12.0, dir: -1.0 }, width: 3.2, d: 44.0 });
    let mut um = LOp::new(LOpKind::Pause, 1, 1);
    um.name = "Umspannen".into();
    um.msg = "Teil umdrehen, am Ø50 spannen (weiche Backen)".into();
    let mut rl = ReliefOp { internal: true, surf_r: 14.2, surf_z1: -50.0, surf_z2: -38.0, z_shoulder: -38.0, dir: -1.0, pitch: 1.5, ..Default::default() };
    rl.apply_defaults();
    let mut fr = LOp::new(LOpKind::Freistich, 2, 6);
    fr.relief = Some(rl.clone());
    let mut g = LOp::new(LOpKind::GewindeInnen, 2, 7);
    g.thread = Some(thread_op("M30×1,5", 30.0, 1.5, true, 1, -50.0, rl.range().0, 14.2, -50.0, rl.range().0));
    p.ops = vec![
        LOp::new(LOpKind::Plandrehen, 1, 1),
        LOp::new(LOpKind::SchruppenAussen, 1, 1),
        LOp::new(LOpKind::SchlichtenAussen, 1, 2),
        nut,
        LOp::new(LOpKind::SchruppenInnen, 1, 6),
        LOp::new(LOpKind::SchlichtenInnen, 1, 6),
        um,
        LOp::new(LOpKind::Plandrehen, 2, 1),
        LOp::new(LOpKind::SchruppenAussen, 2, 1),
        LOp::new(LOpKind::SchlichtenAussen, 2, 2),
        LOp::new(LOpKind::SchruppenInnen, 2, 6),
        fr,
        LOp::new(LOpKind::SchlichtenInnen, 2, 6),
        g,
    ];
    check_and_write_lathe(p, "drehteil_flanschbuchse.dcam");
}

/// Gewindespindel: M20×1,5 Linksgewinde mit Freistich, Lagersitz, Kegel 1:5, Bund,
/// zweigängiges Gewinde mit Auslaufnut, Zentrierungen – Vergütungsstahl, zwei Aufspannungen
#[test]
fn example_gewindespindel() {
    let pt = |z: f64, r: f64, c: _C| SkPt { z, r, corner: c };
    let n = _C::None;
    let sk = sk_from(
        vec![
            pt(0.0, 0.0, n),
            pt(0.0, 10.0, _C::Fase(1.5)),
            pt(-18.0, 10.0, n),
            pt(-18.0, 12.5, _C::Fase(0.5)),
            pt(-40.0, 12.5, n),
            pt(-58.0, 14.3, n),
            pt(-58.0, 15.5, _C::Fase(0.5)),
            pt(-72.0, 15.5, _C::Fase(0.5)),
            pt(-72.0, 12.0, n),
            pt(-122.0, 12.0, _C::Fase(1.5)),
            pt(-122.0, 0.0, n),
        ],
        &[],
        false,
    );
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), name: "drehteil_gewindespindel".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 32.0;
    p.split = 65.0;
    p.material = "Vergütungsstahl".into();
    let mut rl = ReliefOp { surf_r: 10.0, surf_z1: -18.0, surf_z2: 0.0, z_shoulder: -18.0, dir: 1.0, pitch: 1.5, ..Default::default() };
    rl.apply_defaults();
    let mut fr = LOp::new(LOpKind::Freistich, 1, 2);
    fr.relief = Some(rl.clone());
    let mut g1 = LOp::new(LOpKind::GewindeAussen, 1, 4);
    g1.thread = Some(thread_op("M20×1,5 LH", 20.0, 1.5, false, 1, 0.0, rl.range().0, 10.0, rl.range().0, 0.0));
    let mut fin1 = LOp::new(LOpKind::SchlichtenAussen, 1, 2);
    fin1.css = true;
    let mut chk = LOp::new(LOpKind::Pause, 1, 1);
    chk.name = "Messen".into();
    chk.msg = "Lagersitz Ø25 messen, Gewinde M20×1,5 LH prüfen".into();
    let mut nut = LOp::new(LOpKind::Einstechen, 2, 3);
    nut.name = "Gewindeauslauf 4 × Ø20".into();
    nut.groove = Some(GrooveSpec { surf_r: 12.0, surf_z1: -122.0, surf_z2: -72.0, pos: PosRef { z_ref: -72.0, dist: 0.0, dir: -1.0 }, width: 4.0, d: 20.0 });
    let mut g2 = LOp::new(LOpKind::GewindeAussen, 2, 4);
    g2.thread = Some(thread_op("M24×3 zweigängig", 24.0, 3.0, true, 2, -122.0, -74.0, 12.0, -122.0, -72.0));
    p.ops = vec![
        LOp::new(LOpKind::Plandrehen, 1, 1),
        LOp::new(LOpKind::SchruppenAussen, 1, 1),
        fr,
        fin1,
        g1,
        chk,
        LOp::new(LOpKind::Plandrehen, 2, 1),
        LOp::new(LOpKind::SchruppenAussen, 2, 1),
        LOp::new(LOpKind::SchlichtenAussen, 2, 2),
        nut,
        g2,
    ];
    check_and_write_lathe(p, "drehteil_gewindespindel.dcam");
}

/// Düse: Außenkegel, Hohlkehle, Innenkegel, Durchgangsbohrung Ø6 – Messing, zwei Bohrer, kleine Bohrstange, abstechen
#[test]
fn example_duese() {
    let pt = |z: f64, r: f64, c: _C| SkPt { z, r, corner: c };
    let n = _C::None;
    let sk = sk_from(
        vec![
            pt(0.0, 8.0, _C::Fase(0.5)),
            pt(0.0, 11.0, _C::Fase(0.5)),
            pt(-8.0, 11.0, n),
            pt(-20.0, 14.0, n),
            pt(-28.0, 14.0, n),
            pt(-36.0, 14.0, n),
            pt(-45.0, 14.0, _C::Fase(0.5)),
            pt(-45.0, 3.0, _C::Fase(0.3)),
            pt(-24.0, 3.0, n),
            pt(-12.0, 8.0, n),
        ],
        &[(4, -5.0)],
        true,
    );
    let prof = sk.to_profile().unwrap();
    let mut tools = default_tools();
    let base_drill = tools[4].clone();
    tools.push(LTool { id: 9, name: "HSS-Bohrer Ø6".into(), diameter: 6.0, ..base_drill });
    let base_bar = tools[5].clone();
    tools.push(LTool { id: 10, name: "Bohrstange klein S06 R0.2".into(), nose_r: 0.2, min_bore: 7.0, reach: 50.0, edge_len: 4.0, doc: 0.3, ..base_bar });
    let mut p = LProject { base: prof, tools, name: "drehteil_duese".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 30.0;
    p.split = 1000.0;
    p.material = "Messing".into();
    let mut zent = LOp::new(LOpKind::Bohren, 1, 8);
    zent.depth = 3.0;
    zent.name = "Zentrieren".into();
    let mut b10 = LOp::new(LOpKind::Bohren, 1, 5);
    b10.depth = 0.0; // automatisch: so tief, wie der Innenkegel es erlaubt
    b10.name = "Vorbohren Ø10 (Tiefe automatisch)".into();
    let mut b6 = LOp::new(LOpKind::Bohren, 1, 9);
    b6.depth = 48.0;
    b6.peck = 6.0;
    b6.name = "Durchbohren Ø6".into();
    p.ops = vec![
        LOp::new(LOpKind::Plandrehen, 1, 1),
        zent,
        b10,
        b6,
        LOp::new(LOpKind::SchruppenAussen, 1, 1),
        LOp::new(LOpKind::SchlichtenAussen, 1, 2),
        LOp::new(LOpKind::SchruppenInnen, 1, 10),
        LOp::new(LOpKind::SchlichtenInnen, 1, 10),
        LOp::new(LOpKind::Abstechen, 1, 3),
    ];
    check_and_write_lathe(p, "drehteil_duese.dcam");
}

/// Schlichten außen nimmt die Stirnfläche mit: von der Mitte nach außen
#[test]
fn finish_includes_front_face() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = sk_from(vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-30.0, 10.0), pt(-30.0, 14.0), pt(-50.0, 14.0), pt(-50.0, 0.0)], &[], false);
    let mut p = LProject { base: sk.to_profile().unwrap(), tools: default_tools(), ..Default::default() };
    p.stock.diameter = 30.0;
    p.split = 1000.0;
    p.ops = vec![LOp::new(LOpKind::SchlichtenAussen, 1, 2)];
    let prog = generate(&p, 1);
    let mut pos = P::new(0.0, 0.0);
    let mut face_cut = false;
    for m in &prog.moves {
        match m {
            LMv::Feed(q, _) => {
                // senkrecht an der Stirn (Z ≈ 0) von nahe der Mitte nach außen
                if (q.x - pos.x).abs() < 1e-6 && q.x.abs() < 0.05 && pos.y < 1.0 && q.y > 9.0 {
                    face_cut = true;
                }
                pos = *q;
            }
            LMv::Rapid(q) => pos = *q,
            _ => {}
        }
    }
    assert!(face_cut, "Stirnfläche wird beim Schlichten nicht mitgenommen");
    // ausgeschaltet: keine Stirn
    p.ops[0].finish_faces = false;
    let prog = generate(&p, 1);
    assert!(!prog.moves.iter().any(|m| matches!(m, LMv::Feed(q, _) if q.y < 1.0)));
}

/// neue Maße (Onshape-artig): senkrecht, direkt, Punkt–Linie, Winkel zwischen Linien
#[test]
fn sketch_new_dimensions() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    // Dreieck + freier Punkt
    let mut sk = Sketch {
        pts: vec![pt(0.0, 0.0), pt(40.0, 0.0), pt(10.0, 30.0), pt(60.0, 20.0)],
        edges: vec![SkEdge { a: 0, b: 1, radius: 0.0 }, SkEdge { a: 1, b: 2, radius: 0.0 }, SkEdge { a: 2, b: 0, radius: 0.0 }],
        cons: vec![Con::ZPos(0, 0.0), Con::Dia(0, 0.0), Con::H(0), Con::Len(0, 40.0)], frei: false };
    sk.cons.push(Con::DistR(2, 0, 25.0));
    sk.cons.push(Con::Ang2(0, 2, -120.0));
    sk.cons.push(Con::PtLine(3, 0, 12.0));
    sk.cons.push(Con::DistP(3, 1, 22.0));
    let err = sk.solve(None);
    assert!(err < 1e-6, "{}", err);
    let p = |i: usize| sk.pts[i].p();
    assert!((p(2).y - 25.0).abs() < 1e-6);
    // Linie 2 → 0 unter 60° zur Grundlinie: Punkt 2 liegt bei x = 25/tan60
    assert!((p(2).x - 25.0 / 60f64.to_radians().tan()).abs() < 1e-4, "{:?}", p(2));
    assert!((p(3).y - 12.0).abs() < 1e-6);
    assert!((p(3).dist(p(1)) - 22.0).abs() < 1e-6);
    let _ = p;
    // Werte ändern
    let i = sk.cons.iter().position(|c| matches!(c, Con::DistP(..))).unwrap();
    sk.cons[i].set_value(30.0);
    assert!(sk.solve(None) < 1e-6);
    assert!((sk.pts[3].p().dist(sk.pts[1].p()) - 30.0).abs() < 1e-6);
    // Punkt löschen nimmt seine Maße mit
    sk.remove_point(3);
    assert!(!sk.cons.iter().any(|c| matches!(c, Con::PtLine(..) | Con::DistP(..))));
}

/// Eilgänge dürfen nicht durch noch vorhandenes Material fahren (Material wird mit dem Programm mitgeführt).
/// Gibt je Schritt die Anzahl der Kollisionen zurück.
fn rapid_collisions(p: &LProject, setup: u8) -> Vec<(String, usize, P, P)> {
    rapid_collisions_grid(p, setup).0
}

fn rapid_collisions_grid(p: &LProject, setup: u8) -> (Vec<(String, usize, P, P)>, crate::sim::StockGrid) {
    let prog = generate(p, setup);
    let face = if setup == 1 { p.stock.face1 } else { p.stock.face2 };
    let len = p.stock_len();
    let mut g = crate::sim::StockGrid::with_res(face - len, face + 0.0, p.stock.bore / 2.0, p.stock.diameter / 2.0, 900.0);
    if setup == 2 {
        // Ergebnis von Aufspannung 1 übernehmen (Teil umgedreht)
        let g1 = rapid_collisions_grid(p, 1).1;
        for j in 0..g.nr {
            for i in 0..g.nz {
                let z2 = g.z0 + (i as f64 + 0.5) * g.cell;
                let r = (j as f64 + 0.5) * g.cell;
                let z1 = p.to_machine(1, p.to_part(2, z2));
                g.cells[j * g.nz + i] = if g1.at(z1, r) || z1 < g1.z0 { g.cells[j * g.nz + i] } else { 0 };
            }
        }
    }
    let mut tool: Option<LTool> = None;
    let mut pos = P::new(face + 20.0, p.stock.diameter / 2.0 + 20.0);
    let mut op = String::new();
    let mut out = Vec::new();
    for m in &prog.moves {
        match m {
            LMv::Tool(t) => tool = Some(t.clone()),
            LMv::OpStart(i) => op = p.ops.get(*i).map(|o| o.name.clone()).unwrap_or_default(),
            LMv::Rapid(q) => {
                let n = ((pos.dist(*q) / 0.1).ceil() as usize).max(1);
                let hit = (1..=n).any(|k| g.hits(tool.as_ref(), pos.lerp(*q, k as f64 / n as f64)));
                if hit {
                    out.push((op.clone(), 1, pos, *q));
                }
                pos = *q;
            }
            LMv::Feed(q, _) | LMv::Thread(q, _) => {
                let n = ((pos.dist(*q) / (g.cell * 0.5)).ceil() as usize).max(1);
                let mut bar = false;
                for k in 1..=n {
                    let x = pos.lerp(*q, k as f64 / n as f64);
                    if let Some(t) = tool.as_ref() {
                        bar |= g.bar_hits(t, x);
                    }
                    g.stamp(tool.as_ref(), x);
                }
                if bar {
                    out.push((format!("{} (Stangenrücken)", op), 1, pos, *q));
                }
                pos = *q;
            }
            _ => {}
        }
    }
    (out, g)
}

#[test]
fn examples_no_rapid_collisions() {
    let mats = default_materials();
    let mut total = 0;
    for f in ["drehteil_komplett.dcam", "drehteil_griff.dcam", "drehteil_flanschbuchse.dcam", "drehteil_gewindespindel.dcam", "drehteil_duese.dcam"] {
        let Ok(t) = std::fs::read_to_string(input(f)) else { continue };
        let mut p: LProject = serde_json::from_str(&t).unwrap();
        p.mat = mats.iter().find(|m| m.name == p.material).cloned().unwrap_or_default();
        let mut col = rapid_collisions(&p, 1);
        if p.ops.iter().any(|o| o.setup == 2) {
            col.extend(rapid_collisions(&p, 2).into_iter().map(|(o, n, a, b)| (format!("A2 {}", o), n, a, b)));
        }
        for (op, _, a, b) in &col {
            println!("{}: „{}“ Eilgang {:?} -> {:?}", f, op, (a.x, a.y), (b.x, b.y));
        }
        total += col.len();
    }
    assert_eq!(total, 0, "Eilgänge durch Material");
}

/// Schlichten mit Höchst-Schnitttiefe: wo der Schruppmeißel nicht hinkam (Griff-Taille), wird in Stufen
/// von höchstens `fin_max` vorgeschlichtet – jede Stufe liegt höchstens `fin_max` unter der vorigen
#[test]
fn finish_max_depth_griff() {
    let Ok(t) = std::fs::read_to_string(input("drehteil_griff.dcam")) else { return };
    let mut p: LProject = serde_json::from_str(&t).unwrap();
    p.mat = default_materials().into_iter().find(|m| m.name == p.material).unwrap_or_default();
    let fin = p.ops.iter().position(|o| o.kind == LOpKind::SchlichtenAussen).unwrap();
    let count = |p: &LProject| -> (usize, Vec<f64>) {
        let prog = generate(p, 1);
        let mut cur = None;
        let mut n = 0;
        // Radien der Durchgänge über der tiefsten Stelle der Taille (z ≈ −34)
        let mut rs = Vec::new();
        let mut pos = P::new(0.0, 0.0);
        for m in &prog.moves {
            match m {
                LMv::OpStart(k) => cur = Some(*k),
                LMv::Feed(q, _) => {
                    if cur == Some(fin) {
                        n += 1;
                        if (pos.x - (-34.0)) * (q.x - (-34.0)) <= 0.0 && (q.x - pos.x).abs() > 1e-9 {
                            let t = (-34.0 - pos.x) / (q.x - pos.x);
                            rs.push(pos.y + (q.y - pos.y) * t);
                        }
                    }
                    pos = *q;
                }
                LMv::Rapid(q) | LMv::Thread(q, _) => pos = *q,
                _ => {}
            }
        }
        (n, rs)
    };
    p.ops[fin].fin_max = 0.0;
    let (n0, rs0) = count(&p);
    p.ops[fin].fin_max = 1.0;
    let (n1, mut rs1) = count(&p);
    println!("ohne Grenze {} Sätze {:?}, mit 1 mm {} Sätze", n0, rs0, n1);
    assert!(n1 > n0, "keine Vorschlicht-Durchgänge");
    rs1.sort_by(|a, b| b.partial_cmp(a).unwrap());
    rs1.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    println!("Durchgänge bei z −34: {:?}", rs1);
    for w in rs1.windows(2) {
        assert!(w[0] - w[1] <= 1.0 + 0.05, "Stufe {:.2} > 1 mm", w[0] - w[1]);
    }
}

/// Fläche über der Trennlinie: in A1 ausnehmen, in A2 über die Trennlinie hinaus komplett schlichten
#[test]
fn exclude_face_and_past_split() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = sk_from(vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-20.0, 10.0), pt(-20.0, 15.0), pt(-60.0, 15.0), pt(-60.0, 12.0), pt(-80.0, 12.0), pt(-80.0, 0.0)], &[], false);
    let mut p = LProject { base: sk.to_profile().unwrap(), tools: default_tools(), ..Default::default() };
    p.stock.diameter = 34.0;
    p.split = 40.0; // mitten in der Ø30-Fläche
    let mut f1 = LOp::new(LOpKind::SchlichtenAussen, 1, 2);
    f1.exclude = vec![(-60.0, -20.0)];
    let mut f2 = LOp::new(LOpKind::SchlichtenAussen, 2, 2);
    f2.past_split = true;
    f2.z_stop = 62.0;
    let mut r1 = LOp::new(LOpKind::SchruppenAussen, 1, 1);
    r1.exclude = vec![(-60.0, -20.0)];
    p.ops = vec![r1, f1, LOp::new(LOpKind::SchruppenAussen, 2, 1), f2];
    // A1: kein Schlichtschnitt auf der Ø30-Fläche
    let prog = generate(&p, 1);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    let mut cur = None;
    for m in &prog.moves {
        match m {
            LMv::OpStart(k) => cur = Some(*k),
            LMv::Feed(q, _) if cur == Some(1) => assert!(!(q.x < -21.0 && q.x > -39.0 && (q.y - 15.0).abs() < 0.3), "A1 schlichtet die ausgenommene Fläche bei {:?}", q),
            LMv::Feed(q, _) if cur == Some(0) => assert!(!(q.x < -22.0 && q.x > -38.0 && q.y < 16.5), "A1 schruppt die ausgenommene Fläche bei {:?}", q),
            _ => {}
        }
    }
    // A2: Schlichten reicht über die Trennlinie bis ans andere Ende der Fläche
    assert!(p.stickout_eff(2) >= 62.0, "Ausspannlänge A2 {}", p.stickout_eff(2));
    let prog = generate(&p, 2);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    let far = p.to_machine(2, -20.0);
    let mut reach = 0.0f64;
    let mut cur = None;
    for m in &prog.moves {
        match m {
            LMv::OpStart(k) => cur = Some(*k),
            LMv::Feed(q, _) if cur == Some(3) && (q.y - 15.0).abs() < 0.3 => reach = reach.min(q.x),
            _ => {}
        }
    }
    println!("A2 schlichtet Ø30 bis Z{:.2} (Flächenende bei Z{:.2})", reach, far);
    assert!(reach <= far + 0.5, "A2 erreicht das Flächenende nicht");
}

/// Fehler vom 27.11.: Bei „Flächen ausnehmen“ fuhr das Schlichten mit „max. Schnitttiefe“
/// seine Vorstufen trotzdem in den ausgenommenen Bereich (Teil Ø20 mit Freistich A, Bund Ø30, Rohteil Ø40).
#[test]
fn exclude_zone_no_finishing_prepasses() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = sk_from(vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-25.0, 10.0), pt(-25.0, 15.0), pt(-45.0, 15.0), pt(-45.0, 0.0)], &[], false);
    for rough_excl in [false, true] {
        let mut p = LProject { base: sk.to_profile().unwrap(), tools: default_tools(), name: "ausnehmen".into(), sketch: Some(sk.clone()), ..Default::default() };
        p.stock.diameter = 40.0;
        p.stock.length = 56.0;
        p.split = 37.0;
        let mut rl = ReliefOp { surf_r: 10.0, surf_z1: -25.0, surf_z2: 0.0, z_shoulder: -25.0, dir: 1.0, pitch: 1.5, ..Default::default() };
        rl.apply_defaults();
        let mut fr = LOp::new(LOpKind::Freistich, 1, 2);
        fr.relief = Some(rl);
        let mut ro = LOp::new(LOpKind::SchruppenAussen, 1, 1);
        if rough_excl {
            ro.exclude = vec![(-44.5, -25.0)];
        }
        let mut fi = LOp::new(LOpKind::SchlichtenAussen, 1, 2);
        fi.exclude = vec![(-44.5, -25.0)];
        p.ops = vec![ro, LOp::new(LOpKind::Plandrehen, 1, 1), fr, fi];
        let prog = generate(&p, 1);
        assert!(prog.errors.is_empty(), "{:?}", prog.errors);
        // Maschinen-Z des Bereichs
        let (za, zb) = (p.to_machine(1, -44.5), p.to_machine(1, -25.0));
        let (lo, hi) = (za.min(zb), za.max(zb));
        let rn = p.tools.iter().find(|t| t.id == 2).map(|t| t.nose_r).unwrap_or(0.4);
        let mut cur = None;
        let mut n_fin = 0;
        for m in &prog.moves {
            match m {
                LMv::OpStart(k) => cur = Some(*k),
                LMv::Feed(q, _) if cur == Some(3) => {
                    n_fin += 1;
                    // Schneidenspitze nur bis an den Rand (Radius + Sicherheit), nie mitten im Bereich unterhalb des Rohteils
                    assert!(!(q.x > lo + rn + 0.6 && q.x < hi - rn - 0.6 && q.y < 19.9), "Schlichten (Schruppen ausgenommen: {}) fährt in den ausgenommenen Bereich: {:?}", rough_excl, q);
                }
                LMv::Feed(q, _) if cur == Some(0) && rough_excl => {
                    assert!(!(q.x > lo + rn + 0.6 && q.x < hi - rn - 0.6 && q.y < 19.9), "Schruppen fährt in den ausgenommenen Bereich: {:?}", q);
                }
                _ => {}
            }
        }
        assert!(n_fin > 3, "Schlichten ohne Bahnen");
        check_no_gouge(&p, 1);
        if let Ok(dir) = std::env::var("DREHCAM_TEST_OUT") {
            std::fs::write(format!("{}/ausnehmen_{}.dcam", dir, rough_excl), serde_json::to_string_pretty(&p).unwrap()).unwrap();
        }
    }
}

/// Fehler vom 27.11.: Fläche beim Schruppen ausgenommen, danach Einstich darin – der Stechmeißel
/// fuhr im Eilgang bis knapp über den Fertig-Ø und damit ins stehengebliebene Rohteil.
#[test]
fn groove_respects_remaining_stock() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = sk_from(vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-25.0, 10.0), pt(-25.0, 15.0), pt(-45.0, 15.0), pt(-45.0, 0.0)], &[], false);
    for (manual, excl) in [(true, true), (true, false), (false, true)] {
        let mut p = LProject { base: sk.to_profile().unwrap(), tools: default_tools(), name: "einstich_rest".into(), sketch: Some(sk.clone()), ..Default::default() };
        p.stock.diameter = 45.0;
        p.stock.length = 57.0;
        p.split = 38.0;
        let mut ro = LOp::new(LOpKind::SchruppenAussen, 1, 1);
        if excl {
            ro.exclude = vec![(-44.5, -25.0)];
        }
        let mut ein = LOp::new(LOpKind::Einstechen, 1, 3);
        if manual {
            ein.groove = Some(GrooveSpec { surf_r: 15.0, surf_z1: -45.0, surf_z2: -25.0, pos: PosRef { z_ref: -25.0, dist: 7.0, dir: -1.0 }, width: 4.0, d: 25.0 });
        }
        p.ops = vec![ro, LOp::new(LOpKind::Plandrehen, 1, 1), ein];
        let prog = generate(&p, 1);
        if !manual {
            // ohne Einstichform gibt es hier nichts zu stechen – nur keine Kollision
            assert!(prog.errors.is_empty(), "{:?}", prog.errors);
        }
        assert!(prog.errors.is_empty(), "{:?}", prog.errors);
        let col = rapid_collisions(&p, 1);
        assert!(col.is_empty(), "manuell {} / ausgenommen {}: Eilgang ins Material: {:?}", manual, excl, &col[..col.len().min(3)]);
    }
}

/// Nullpunkt beim Drehen: Z0 an Fertigteil (Standard), Rohteil, Futter oder frei – nur Z wird verschoben, X bleibt Durchmesser
#[test]
fn lathe_zero_point_shifts_z_only() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = sk_from(vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-25.0, 10.0), pt(-25.0, 15.0), pt(-45.0, 15.0), pt(-45.0, 0.0)], &[], false);
    let mut p = LProject { base: sk.to_profile().unwrap(), tools: default_tools(), name: "null".into(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 40.0;
    p.stock.face1 = 1.5;
    p.ops = vec![LOp::new(LOpKind::Plandrehen, 1, 1), LOp::new(LOpKind::SchruppenAussen, 1, 1)];
    let words = |code: &str, w: char| -> Vec<f64> {
        code.lines()
            .filter(|l| !l.starts_with('('))
            .flat_map(|l| l.split_whitespace().filter(|t| t.starts_with(w)).filter_map(|t| t[1..].parse::<f64>().ok()).collect::<Vec<_>>())
            .collect()
    };
    let base = write_gcode(&generate(&p, 1), "n");
    let (z0, x0) = (words(&base, 'Z'), words(&base, 'X'));
    assert!(z0.iter().any(|z| z.abs() < 1e-6), "Standard: Planfläche bei Z0");
    for (mode, expect) in [(LZeroMode::Rohteil, 1.5), (LZeroMode::Futter, p.jaw_z(1).unwrap()), (LZeroMode::Frei, 3.0)] {
        p.zero = LZero { mode, shift: 3.0 };
        let code = write_gcode(&generate(&p, 1), "n");
        let (z1, x1) = (words(&code, 'Z'), words(&code, 'X'));
        assert_eq!(x0, x1, "{:?}: X darf sich nicht ändern", mode);
        assert_eq!(z0.len(), z1.len());
        for (a, b) in z0.iter().zip(z1.iter()) {
            assert!((a - expect - b).abs() < 2e-3, "{:?}: Z {} → {} (erwartet Verschiebung {})", mode, a, b, expect);
        }
    }
}

#[test]
fn iso_catalog_all_parse() {
    use crate::lathe::{LTool, LToolKind};
    for (_, code, kind, holder, _) in crate::lathe::ISO_CATALOG {
        let mut t = LTool::default();
        t.kind = *kind;
        let pure = code.trim_end_matches(" innen");
        t.apply_insert_code(pure).unwrap_or_else(|e| panic!("{}: {}", code, e));
        let _ = holder;
        match *kind {
            LToolKind::Stech => assert!(t.width >= 2.0 && t.width <= 4.0, "{}", code),
            LToolKind::GewindeAussen | LToolKind::GewindeInnen => assert_eq!(t.kind, *kind, "{}", code),
            _ => assert!(t.edge_len > 3.0 || t.nose_r > 2.0, "{}: l={} r={}", code, t.edge_len, t.nose_r),
        }
    }
    // genaue Schneidenlängen
    let mut t = LTool::default();
    t.apply_insert_code("DCMT 11T304").unwrap();
    assert!((t.edge_len - 11.6).abs() < 1e-9 && (t.nose_r - 0.4).abs() < 1e-9 && (t.thick - 3.97).abs() < 1e-9);
    t.apply_insert_code("RCMT 10T3M0").unwrap();
    assert!((t.nose_r - 5.0).abs() < 1e-9);
}

#[test]
fn finishing_strategies() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = sk_from(vec![pt(0.0, 0.0), pt(0.0, 10.0), pt(-25.0, 10.0), pt(-25.0, 15.0), pt(-45.0, 15.0), pt(-45.0, 0.0)], &[], false);
    let mut counts = Vec::new();
    for st in FinStrategy::ALL {
        let mut p = LProject { base: sk.to_profile().unwrap(), tools: default_tools(), name: "schlichten".into(), sketch: Some(sk.clone()), ..Default::default() };
        p.stock.diameter = 34.0;
        p.stock.length = 50.0;
        p.split = 37.0;
        let mut fi = LOp::new(LOpKind::SchlichtenAussen, 1, 2);
        fi.fin_strategy = st;
        fi.fin_max = 1.0;
        p.ops = vec![LOp::new(LOpKind::Plandrehen, 1, 1), fi];
        let prog = generate(&p, 1);
        assert!(prog.errors.is_empty(), "{:?}: {:?}", st, prog.errors);
        check_no_gouge(&p, 1);
        // waagrechte Längsschnitte im Schlichtschritt zählen
        let mut cur = None;
        let mut last: Option<P> = None;
        let (mut feeds, mut horiz) = (0, 0);
        for m in &prog.moves {
            match m {
                LMv::OpStart(k) => cur = Some(*k),
                LMv::Feed(q, _) if cur == Some(1) => {
                    feeds += 1;
                    if let Some(l) = last {
                        if (l.y - q.y).abs() < 1e-6 && (l.x - q.x).abs() > 2.0 && q.y > 10.5 {
                            horiz += 1;
                        }
                    }
                    last = Some(*q);
                }
                LMv::Rapid(q) => last = Some(*q),
                _ => {}
            }
        }
        counts.push((st, feeds, horiz));
    }
    let get = |s: FinStrategy| counts.iter().find(|c| c.0 == s).unwrap();
    assert!(get(FinStrategy::Achsparallel).2 >= 4, "{:?}", counts);
    assert!(get(FinStrategy::NurKontur).1 < get(FinStrategy::Konturparallel).1, "{:?}", counts);
    assert!(get(FinStrategy::NurKontur).1 < get(FinStrategy::Achsparallel).1, "{:?}", counts);
}

/// Jede Platte des Katalogs: programmierte Spitze liegt an der gezeichneten Schneide, Größe nach Norm-Inkreis
#[test]
fn insert_shapes_match_reference_point() {
    for (_, code, kind, holder, _) in ISO_CATALOG {
        let mut t = LTool { kind: *kind, ..Default::default() };
        let _ = t.apply_insert_code(code.trim_end_matches(" innen"));
        t.kind = *kind;
        let _ = t.apply_holder_code(holder);
        t.kind = *kind;
        let s = t.shape();
        assert!(s.len() >= 3, "{}", code);
        let inner = matches!(kind, LToolKind::Innen | LToolKind::GewindeInnen);
        let ry: Vec<f64> = s.iter().map(|p| if inner { -p.y } else { p.y }).collect();
        let y0 = ry.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(y0.abs() < 0.02, "{} {}: Spitze radial {:.3}", code, holder, y0);
        if matches!(kind, LToolKind::Aussen | LToolKind::Innen) && t.hand == Hand::R && t.kappa >= 90.0 {
            let z0 = s.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
            assert!(z0.abs() < 0.02, "{} {}: Spitze axial {:.3}", code, holder, z0);
        }
        // Ecken: Dreieck 3, Trigon 6, sonst 4
        if matches!(kind, LToolKind::Aussen | LToolKind::Innen) && t.insert != Insert::R {
            let n = match t.insert {
                Insert::T60 => 3,
                Insert::W80 => 6,
                _ => 4,
            };
            assert_eq!(t.corners().len(), n, "{}", code);
        }
    }
    let mut t = LTool::default();
    for (code, ic, l) in [("CNMG 120408", 12.7, 12.9), ("DNMG 150608", 12.7, 15.5), ("DCMT 070204", 6.35, 7.75), ("VNMG 160404", 9.525, 16.6), ("TNMG 160404", 9.525, 16.5), ("WNMG 080408", 12.7, 8.7), ("SNMG 120408", 12.7, 12.7)] {
        let _ = t.apply_insert_code(code);
        assert!((t.insert_ic() - ic).abs() < 0.01, "{} IC {}", code, t.insert_ic());
        assert!((t.edge_true() - l).abs() < 0.06, "{} l {}", code, t.edge_true());
    }
}

/// Durchgänge ↔ Zustellung: gewählte Anzahl kommt genau so heraus
#[test]
fn passes_and_doc_convert_both_ways() {
    let Some(mut p) = welle_project() else { return };
    p.ops = vec![LOp::new(LOpKind::Plandrehen, 1, 1), LOp::new(LOpKind::SchruppenAussen, 1, 1)];
    p.stock.face1 = 2.0;
    for oi in [0usize, 1] {
        let total = generate(&p, 1).passes.iter().find(|x| x.0 == oi).unwrap().3;
        for n in 1..=25u32 {
            p.ops[oi].doc = (total / n as f64 * 1000.0).ceil() / 1000.0;
            let g = generate(&p, 1);
            assert_eq!(g.passes.iter().find(|x| x.0 == oi).unwrap().1, n, "Schritt {} mit {} Durchgängen", oi, n);
        }
        p.ops[oi].doc = 0.0;
    }
}

/// Werte je Bearbeitungsart, eigene Schnittgeschwindigkeit und Höchstdrehzahl des Werkzeugs
#[test]
fn tool_values_per_operation() {
    let Some(mut p) = welle_project() else { return };
    let ti = p.tools.iter().position(|t| t.id == 1).unwrap();
    p.tools[ti].fin = [250.0, 0.07, 0.0];
    p.ops = vec![LOp::new(LOpKind::SchruppenAussen, 1, 1), LOp::new(LOpKind::SchlichtenAussen, 1, 1)];
    let v = generate(&p, 1).vals;
    assert!((v[1].2 - 0.07).abs() < 1e-9 && (v[1].3 - 250.0).abs() < 1.0, "{:?}", v);
    assert!((v[0].2 - p.tools[ti].f_rev()).abs() < 1e-9, "{:?}", v);
    p.ops[0].vc = 100.0;
    assert!((generate(&p, 1).vals[0].3 - 100.0).abs() < 0.5);
    p.tools[ti].max_rpm = 600.0;
    let g = generate(&p, 1);
    for m in &g.moves {
        match m {
            LMv::Spindle(n, ..) | LMv::Speed(n) => assert!(*n <= 600.0 + 1e-6, "{}", n),
            _ => {}
        }
    }
}

/// Runde Schneide dicht abgetastet: nirgends tiefer als die Kontur, bei allen Beispielteilen und Drehschritten.
/// Auch die gezeichnete Schnittlinie darf nicht ins Fertigteil laufen.
#[test]
fn round_nose_never_cuts_contour() {
    let mut n = 0;
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/Testdateien");
    let mut list: Vec<(String, LProject)> = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let f = e.path();
        if f.extension().map_or(false, |x| x == "dcam") {
            list.push((f.display().to_string(), serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap()));
        }
    }
    // wie im gemeldeten Bild: Welle ohne Trennlinie, alles in einer Aufspannung
    if let Some(mut p) = welle_project() {
        p.split = p.length();
        p.stickout = [93.0, 0.0];
        list.push(("welle 93".into(), p.clone()));
        p.flipped = true;
        list.push(("welle 93 gedreht".into(), p));
    }
    for (name, p) in &list {
        for setup in [1u8, 2] {
            let prog = generate(p, setup);
            let prof = p.machine_profile(setup);
            let idx = EdgeIndex::new(&prof.loops, 1.0);
            let (mut tool, mut kind, mut pos) = (None::<LTool>, LOpKind::Pause, P::new(100.0, 100.0));
            let (mut worst, mut worst_line) = (0.0f64, 0.0f64);
            for m in &prog.moves {
                match m {
                    LMv::Tool(t) => tool = Some(t.clone()),
                    LMv::OpStart(i) => kind = p.ops[*i].kind,
                    LMv::Rapid(q) | LMv::Feed(q, _) => {
                        let feed = matches!(m, LMv::Feed(..));
                        if let Some(t) = tool.as_ref().filter(|t| matches!(t.kind, LToolKind::Aussen | LToolKind::Innen) && t.nose_r > 0.0 && kind != LOpKind::Plandrehen) {
                            let k = ((pos.dist(*q) / 0.02).ceil() as usize).max(1);
                            for j in 0..=k {
                                let c = pos.lerp(*q, j as f64 / k as f64).add(t.nose_offset());
                                if c.y < 0.05 {
                                    continue;
                                }
                                let d = if idx.inside(c) { -idx.min_dist(c) } else { idx.min_dist(c) };
                                if t.nose_r - d > worst {
                                    worst = t.nose_r - d;
                                }
                                n += 1;
                            }
                            if feed && pos.dist(*q) > 1e-6 {
                                for c in cut_line(t, &[pos, *q]) {
                                    if c.y > 0.05 && idx.inside(c) {
                                        worst_line = worst_line.max(idx.min_dist(c));
                                    }
                                }
                            }
                        }
                        pos = *q;
                    }
                    LMv::Thread(q, _) => pos = *q,
                    _ => {}
                }
            }
            println!("{} A{}: Schneide {:.4} mm, Linie {:.4} mm in der Kontur", name, setup, worst, worst_line);
            assert!(worst < 0.006, "{} A{}: {:.4} mm zu tief", name, setup, worst);
            assert!(worst_line < 0.006, "{} A{}: Linie {:.4} mm in der Kontur", name, setup, worst_line);
        }
    }
    assert!(n > 10000);
}

/// Schruppen mit dem Stechmeißel: Schneide bleibt überall über Kontur + Aufmaß, seitlich nie zu viel Last,
/// und danach steht nirgends mehr als erlaubt
#[test]
fn stech_rough_covers_contour_without_gouge() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/Testdateien");
    let mut parts = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let f = e.path();
        if f.extension().map_or(true, |x| x != "dcam") {
            continue;
        }
        let mut p: LProject = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let t = LTool { id: 77, name: "Stech 3".into(), kind: LToolKind::Stech, width: 3.0, max_depth: 40.0, ..Default::default() };
        p.tools.push(t);
        p.material = String::new();
        for setup in [1u8, 2] {
            for (peck, contour, st) in [(0.0, true, StechStrategy::Stege), (1.5, true, StechStrategy::Stege), (0.0, false, StechStrategy::Stege), (0.0, true, StechStrategy::Ueberlappend), (0.0, true, StechStrategy::Stechdrehen)] {
                let mut op = LOp::new(LOpKind::SchruppenAussen, setup, 77);
                op.stech_strategy = st;
                op.allowance = 0.3;
                op.peck = peck;
                op.contour_pass = contour;
                p.ops = vec![op];
                let t0 = std::time::Instant::now();
                let g = generate(&p, setup);
                let ms = t0.elapsed().as_millis();
                assert!(g.errors.is_empty(), "{:?}", g.errors);
                let prof = p.machine_profile(setup);
                let idx = EdgeIndex::new(&prof.loops, 1.0);
                let stock_r = p.stock.diameter / 2.0;
                let z_lim = p.z_limit(setup);
                let face = if setup == 1 { p.stock.face1 } else { p.stock.face2 };
                if z_lim > -1.0 {
                    continue;
                }
                // Materialmodell 0,02 mm
                let dz = 0.02;
                let m = ((face - z_lim) / dz) as usize;
                let mut mat = vec![stock_r; m];
                let mut pos = P::new(50.0, 50.0);
                let mut side: f64 = 0.0;
                for mv in &g.moves {
                    let (q, feed) = match mv {
                        LMv::Rapid(q) => (*q, false),
                        LMv::Feed(q, _) => (*q, true),
                        _ => continue,
                    };
                    let k = ((pos.dist(q) / 0.02).ceil() as usize).max(1);
                    for j in 0..=k {
                        let c = pos.lerp(q, j as f64 / k as f64);
                        if c.y < stock_r + 0.1 {
                            for u in 0..=12 {
                                let b = P::new(c.x + 0.001 + 2.998 * u as f64 / 12.0, c.y);
                                let d = if idx.inside(b) { -idx.min_dist(b) } else { idx.min_dist(b) };
                                assert!(b.x < z_lim || b.y < 1e-6 || d > 0.3 - 0.015 || b.x > 0.35, "{:?} A{}: {:.3} mm Abstand bei {:?}", f, setup, d, b);
                            }
                            let (a, z) = ((((c.x - z_lim) / dz).ceil().max(0.0)) as usize, (((c.x + 3.0 - z_lim) / dz).floor().max(0.0)) as usize);
                            for i in a..z.min(m) {
                                if !feed {
                                    assert!(mat[i] <= c.y + 0.02, "{:?}: Eilgang ins Material bei {:?} ({:.2})", f, c, mat[i]);
                                }
                                if (q.x - pos.x).abs() > 1e-6 && feed {
                                    // einzelne Rasterzelle zählt nicht (0,02 mm breit)
                                    if i > a {
                                        side = side.max(mat[i] - c.y);
                                    }
                                }
                                mat[i] = mat[i].min(c.y);
                            }
                        }
                    }
                    pos = q;
                }
                let n = g.passes.first().map_or(0, |x| x.1);
                println!("{:?} {} A{} Rückzug {} Abfahren {}: {} Einstiche, seitlich {:.2} mm, {} Bewegungen, {} ms", st, f.file_name().unwrap().to_string_lossy(), setup, peck, contour, n, side, g.moves.len(), ms);
                // Stechdrehen fährt gewollt mit der vollen Schicht seitlich
                let lim = if st == StechStrategy::Stechdrehen { 1.56 } else { 0.56 };
                assert!(side <= lim, "{:?} seitlich {:.2}", st, side);
                if contour {
                    // überall bis aufs Aufmaß heruntergearbeitet, wo die Schneide hinkommt
                    let reach: Vec<f64> = (0..m).map(|i| (0..=15).map(|k| crate::tests::outline_r(&prof.loops, z_lim + i as f64 * dz + (k as f64 - 7.5) * 0.4)).fold(0.0, f64::max)).collect();
                    for i in 160..m.saturating_sub(160) {
                        assert!(mat[i] <= reach[i].min(stock_r) + 0.9, "{:?} {:?} A{}: bei Z{:.2} steht noch {:.2} über {:.2}", st, f, setup, z_lim + i as f64 * dz, mat[i], reach[i]);
                    }
                }
                parts += 1;
            }
        }
    }
    assert!(parts > 10);
}

#[test]
fn thread_core_diameters() {
    let base = |major: f64, pitch: f64, angle: f64| {
        let mut o = LOp::new(LOpKind::GewindeAussen, 1, 4);
        o.thread = Some(ThreadOp { name: "x".into(), major, pitch, angle, right_hand: true, z_a: 0.0, z_b: -10.0, surf_r: major / 2.0, surf_z1: -10.0, surf_z2: 0.0, passes: 8, spring: 1, flank: true, relief: false, relief_d: 0.0, relief_w: 0.0, relief_r: 0.0, run_in: 5.0, relief_kind: ReliefKind::A, relief_angle: 30.0, tpi: 0.0, starts: 1, depth: 0.0, taper: 0.0, run_out: -1.0 });
        o.thread.unwrap()
    };
    // Tr 20x4: d3 = 15,5, D1 = 16, D4 = 20,5 (DIN 103)
    let t = base(20.0, 4.0, 30.0);
    assert!((thread_core_d(&t, false) - 15.5).abs() < 1e-6);
    assert!((thread_core_d(&t, true) - 16.0).abs() < 1e-6);
    assert!((thread_core_d(&t, true) + 2.0 * thread_depth(&t, true) - 20.5).abs() < 1e-6);
    // M20: d3 = 16,933, D1 = 17,294
    let t = base(20.0, 2.5, 60.0);
    assert!((thread_core_d(&t, false) - 16.933).abs() < 0.002);
    assert!((thread_core_d(&t, true) - 17.294).abs() < 0.002);
}

/// Außenradius des Teils bei z
fn outline_r(loops: &[Vec<P>], z: f64) -> f64 {
    let mut r = 0.0f64;
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if z >= a.x.min(b.x) && z <= a.x.max(b.x) {
                r = r.max(if (b.x - a.x).abs() < 1e-9 { a.y.max(b.y) } else { a.y + (b.y - a.y) * (z - a.x) / (b.x - a.x) });
            }
        }
    }
    r
}

/// Plan- und konturparalleles Schruppen: keine Kollision, Aufmaß bleibt, vorne ist geräumt
#[test]
fn rough_directions() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/Testdateien");
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let f = e.path();
        if f.extension().map_or(true, |x| x != "dcam") {
            continue;
        }
        let mut p: LProject = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        for setup in [1u8, 2] {
            for d in RoughDir::ALL {
                let Some(mut op) = p.ops.iter().find(|o| o.setup == setup && o.kind == LOpKind::SchruppenAussen && p.tool(o.tool_id).map_or(false, |t| t.kind == LToolKind::Aussen)).cloned() else { continue };
                op.enabled = true;
                op.rough_dir = d;
                op.exclude.clear();
                op.past_split = false;
                op.z_stop = 0.0;
                let mut face = LOp::new(LOpKind::Plandrehen, setup, op.tool_id);
                face.enabled = true;
                let mut q = p.clone();
                q.ops = vec![face, op.clone()];
                let g = generate(&q, setup);
                assert!(g.errors.is_empty(), "{:?}", g.errors);
                let hits = rapid_collisions(&q, setup);
                assert!(hits.is_empty(), "{:?} A{} {:?}: Eilgang im Material {:?}", f, setup, d, hits.first());
                check_no_gouge(&q, setup);
                let cuts = g.moves.iter().filter(|m| matches!(m, LMv::Feed(..))).count();
                println!("{:?} {} A{}: {} Schnitte {:?}", d, f.file_name().unwrap().to_string_lossy(), setup, cuts, g.warnings.iter().filter(|w| w.contains("Schulter")).collect::<Vec<_>>());
                assert!(cuts > 4 || g.warnings.iter().any(|w| w.contains("bringt hier nichts")));
                n += 1;
            }
        }
    }
    p_done(n);
}

fn p_done(n: usize) {
    assert!(n > 10, "{}", n);
}

/// Stechmeißel: zwischen den Einstichen unten bleiben, nicht kreuz und quer springen
#[test]
fn stech_rough_stays_low() {
    let p: LProject = serde_json::from_str(&std::fs::read_to_string(input("drehteil_stechschruppen.dcam")).unwrap()).unwrap();
    for st in StechStrategy::ALL {
        let mut q = p.clone();
        for o in q.ops.iter_mut() {
            o.stech_strategy = st;
        }
        let g = generate(&q, 1);
        let oi = q.ops.iter().position(|o| o.kind == LOpKind::SchruppenAussen).unwrap();
        let (mut on, mut z_way, mut pos) = (false, 0.0, P::new(0.0, 0.0));
        for m in &g.moves {
            match m {
                LMv::OpStart(i) => on = *i == oi,
                LMv::Rapid(q) => {
                    if on {
                        z_way += (q.x - pos.x).abs();
                    }
                    pos = *q;
                }
                LMv::Feed(q, _) | LMv::Thread(q, _) => pos = *q,
                _ => {}
            }
        }
        println!("{:?}: {:.0} mm Eilgang in Z", st, z_way);
        assert!(z_way < 700.0, "{:?} {}", st, z_way);
    }
}

/// Steigung ändern macht das Gewinde nicht tiefer
#[test]
fn thread_depth_stays_when_pitch_changes() {
    use crate::lathe::*;
    let mut t = ThreadOp { pitch: 1.5, angle: 60.0, major: 20.0, depth: 0.0, ..Default::default() };
    let h = thread_depth(&t, false);
    t.pitch = 2.5;
    keep_depth(&mut t, false, 1.5);
    assert!((thread_depth(&t, false) - h).abs() < 1e-3);
    t.pitch = 1.0;
    keep_depth(&mut t, false, 2.5);
    assert!((thread_depth(&t, false) - h).abs() < 1e-3);
    assert!((norm_depth(&t, false) - 0.6134).abs() < 1e-6);
}

// ------------------------------------------------------------------ Belastungstests: Testdateien/Belastung

fn stress_lathe(mut p: LProject, name: &str, limit_s: f64) {
    let mats = default_materials();
    p.name = name.into();
    p.mat = mats.iter().find(|m| m.name == p.material).cloned().unwrap_or_default();
    let t0 = std::time::Instant::now();
    for setup in [1u8, 2] {
        if !p.ops.iter().any(|o| o.setup == setup) {
            continue;
        }
        let prog = generate(&p, setup);
        println!("{} Aufspannung {}: {} Sätze, Fehler {:?}\n  Hinweise {:?}", name, setup, prog.moves.len(), prog.errors, prog.warnings);
        assert!(prog.moves.iter().all(|m| match m { LMv::Feed(q, ..) | LMv::Rapid(q) => q.x.is_finite() && q.y.is_finite(), _ => true }));
        if prog.errors.is_empty() {
            check_no_gouge(&p, setup);
        }
    }
    let t = t0.elapsed().as_secs_f64();
    println!("  {:.2} s", t);
    assert!(t < limit_s, "{}: zu langsam ({:.1} s)", name, t);
    if std::env::var_os("DREHCAM_WRITE_EXAMPLES").is_some() {
        std::fs::write(input(&format!("Belastung/{}.dcam", name)), serde_json::to_string(&p).unwrap()).unwrap();
    }
}

fn all_outside(css: bool) -> Vec<LOp> {
    let mut fin = LOp::new(LOpKind::SchlichtenAussen, 1, 2);
    fin.css = css;
    vec![LOp::new(LOpKind::Plandrehen, 1, 1), LOp::new(LOpKind::SchruppenAussen, 1, 1), fin, named(LOp::new(LOpKind::Einstechen, 1, 3), "Einstechen (automatisch)"), LOp::new(LOpKind::Abstechen, 1, 3)]
}

/// Welle mit 70 Absätzen: Nuten, Kegel, Hohlkehlen, Kugeln, winzige Stufen
#[test]
fn stress_lathe_many_steps() {
    let n = _C::None;
    let pt = |z: f64, r: f64, c: _C| SkPt { z, r, corner: c };
    let mut v = vec![pt(0.0, 0.0, n), pt(0.0, 8.0, _C::Fase(0.5))];
    let mut z = 0.0;
    let mut arcs = Vec::new();
    for k in 0..35 {
        let r = 9.0 + 8.0 * ((k * 5 % 11) as f64 / 11.0);
        let r2 = if k % 4 == 1 { r + 2.0 } else { r };
        z -= 0.4 + (k % 3) as f64 * 0.3;
        v.push(pt(z, r, n));
        z -= 2.2 + (k % 5) as f64;
        if k % 6 == 3 {
            arcs.push((v.len() - 1, -12.0));
        }
        v.push(pt(z, r2, if k % 7 == 2 { _C::Radius(0.2) } else { n }));
    }
    v.push(pt(z - 2.0, 18.0, n));
    v.push(pt(z - 10.0, 18.0, n));
    v.push(pt(z - 10.0, 0.0, n));
    let sk = sk_from(v, &arcs, false);
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 40.0;
    p.split = 1000.0;
    p.material = "Aluminium".into();
    p.ops = all_outside(true);
    stress_lathe(p, "quaelwelle_70_stufen", 25.0);
}

/// Nadel: 300 mm lang, Ø6 aus Ø60 – viel Material, dünner Rest
#[test]
fn stress_lathe_needle() {
    let n = _C::None;
    let pt = |z: f64, r: f64| SkPt { z, r, corner: n };
    let sk = sk_from(vec![pt(0.0, 0.0), pt(-1.0, 0.2), pt(-40.0, 3.0), pt(-300.0, 3.0), pt(-300.0, 28.0), pt(-310.0, 28.0), pt(-310.0, 0.0)], &[], false);
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 60.0;
    p.split = 1000.0;
    p.material = "Baustahl".into();
    p.ops = all_outside(true);
    p.ops[1].doc = 0.25;
    stress_lathe(p, "quaelnadel_300mm", 25.0);
}

/// Schwalbenschwanz und Hinterschnitte, in die kein Meißel hineinkommt
#[test]
fn stress_lathe_undercuts() {
    let pt = |z: f64, r: f64| SkPt { z, r, corner: _C::None };
    let sk = sk_from(vec![pt(0.0, 0.0), pt(0.0, 15.0), pt(-6.0, 15.0), pt(-2.0, 8.0), pt(-14.0, 8.0), pt(-10.0, 15.0), pt(-20.0, 15.0), pt(-20.0, 5.0), pt(-20.8, 5.0), pt(-20.8, 15.0), pt(-30.0, 15.0), pt(-36.0, 6.0), pt(-42.0, 15.0), pt(-55.0, 15.0), pt(-55.0, 0.0)], &[], false);
    let prof = sk.to_profile().unwrap();
    let mut p = LProject { base: prof, tools: default_tools(), sketch: Some(sk), ..Default::default() };
    p.stock.diameter = 32.0;
    p.split = 1000.0;
    p.material = "Edelstahl".into();
    p.ops = all_outside(false);
    stress_lathe(p, "quaelteil_hinterschnitte", 15.0);
}

/// G-Code automatisch beim Drehen: nichts verletzt, keine Eilgänge im Material, (fast) nichts vergessen
#[test]
fn auto_lathe_program_is_clean() {
    use crate::drehauto::*;
    for (datei, laenge, rest) in [("welle.step", 0.0, 4.0), ("buchse.stp", 0.0, 1.0), ("onshape_spline.step", 0.0, 60.0), ("revol_spline.step", 0.0, 6.0), ("welle.step", 100.0, 4.0)] {
        let t = std::fs::read_to_string(input(datei)).unwrap();
        let mut tools = default_tools();
        if datei != "buchse.stp" {
            tools.push(LTool { id: 20, name: "Bohrer Ø6".into(), diameter: 6.0, max_depth: 80.0, ..tools[4].clone() });
            tools.push(LTool { id: 21, name: "Bohrstange klein".into(), min_bore: 5.0, ..tools[5].clone() });
        } else {
            tools.push(LTool { id: 20, name: "Bohrer Ø14".into(), diameter: 14.0, max_depth: 80.0, ..tools[4].clone() });
            tools[2].max_depth = 30.0;
        }
        let mut p = LProject { base: step::import_step(&t).unwrap().profile, tools, ..Default::default() };
        p.mat = default_materials().iter().find(|m| m.name == p.material).cloned().unwrap_or_default();
        let d = (2.0 * p.base.bbox().max.y / 2.0).ceil() * 2.0 + 2.0;
        let l = p.length();
        let w = Wunsch { d, bohrung: 0.0, laenge: if laenge > 0.0 { l + 2.0 } else { 0.0 }, aufmass: 1.0 };
        let t0 = std::time::Instant::now();
        let e = planen(&p, &w).unwrap();
        println!("== {datei} L {:.1} Ø{:.1} aus Ø{d}: {:.1} min, umgedreht {}, Trennlinie {:.1}, {:?}", l, 2.0 * p.base.bbox().max.y, e.minuten, e.p.flipped, e.p.split, t0.elapsed());
        for o in &e.p.ops {
            println!("   A{} T{} {}", o.setup, o.tool_id, o.name);
        }
        for h in &e.hinweise {
            println!("   ! {h}");
        }
        assert!(!e.hinweise.iter().any(|h| h.starts_with("Achtung")), "{:?}", e.hinweise);
        for s in [1, 2] {
            assert!(generate(&e.p, s).errors.is_empty());
        }
        assert!(e.rest <= rest, "{datei}: {} mm² bleiben stehen", e.rest);
    }
}

/// Rotationsflächen mit einem Kreisbogen als Erzeugende (bauchige Bohrung): Profil geschlossen, Volumen stimmt
#[test]
fn step_revolved_arc_closes_the_profile() {
    let mut dateien = vec!["Testdateien/test_dreh_bauchige_bohrung.step".to_string()];
    dateien.extend(std::env::var("DREHSTEP"));
    for d in dateien {
        let t = std::fs::read_to_string(&d).unwrap();
        let r = crate::step::import_step(&t).unwrap();
        assert_eq!(r.ignored_faces, 0, "{d}");
        // Guldin: Volumen des Profils um die Achse
        let v: f64 = r.profile.loops.iter().map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).map(|(p, q)| (q.x - p.x) * (p.y * p.y + p.y * q.y + q.y * q.y) / 3.0).sum::<f64>()).sum::<f64>().abs() * std::f64::consts::PI;
        let k = crate::step::koerper::lies_step(&t).unwrap().volumen().abs();
        println!("== {d}: Profil {v:.0} mm³, Körper {k:.0} mm³");
        assert!((v / k - 1.0).abs() < 0.004, "{d}: {v} gegen {k}");
    }
}

/// Gewicht beim Drehen: Rohr Ø40/Ø20 × 50
#[test]
fn lathe_volume_of_a_tube() {
    let l = vec![P::new(0.0, 10.0), P::new(0.0, 20.0), P::new(-50.0, 20.0), P::new(-50.0, 10.0)];
    let soll = std::f64::consts::PI * (400.0 - 100.0) * 50.0;
    assert!((crate::lathe::umlauf_volumen(&[l]) - soll).abs() < 1e-6 * soll);
}

/// Modellierte Gewinde: Maße, Drehrichtung und das glatte Profil danach
#[test]
fn modelled_threads_are_recognised() {
    // Datei, Norm, innen, Steigung, links, Volumen des glatten Körpers
    let wel = std::f64::consts::PI * (100.0 * 38.5 + (100.0 + 85.0 + 72.25) * 0.5 + 225.0 * 12.0);
    let mut da = 0;
    for (f, norm, innen, p, vol) in [
        ("test_dreh_gewinde_rillen.step", "M20", false, 2.5, wel),
        ("test_dreh_gewinde_wendel.step", "M20", false, 2.5, wel),
        ("test_dreh_gewinde_innen.step", "M24", true, 3.0, std::f64::consts::PI * (400.0 - 10.3761 * 10.3761) * 40.0),
    ] {
        let t = std::fs::read_to_string(format!("Testdateien/{f}")).unwrap();
        let r = crate::step::import_step(&t).unwrap();
        assert_eq!(r.gewinde.len(), 1, "{f}: {:?}", r.gewinde);
        let g = &r.gewinde[0];
        assert_eq!((g.norm().as_deref(), g.innen, g.steigung, g.winkel, g.gaenge, g.links), (Some(norm), innen, p, 60.0, 1, false), "{f}: {g:?}");
        let q = crate::gewinde::glaetten(&r.profile, g).unwrap();
        let v = crate::lathe::umlauf_volumen(&q.loops);
        assert!((v / vol - 1.0).abs() < 1e-4, "{f}: {v} statt {vol}");
        assert!(crate::gewinde::finden(&q).is_empty());
        da += 1;
    }
    assert_eq!(da, 3);
}

/// Rillen, die kein Gewinde sind, bleiben Rillen
#[test]
fn grooves_are_not_threads() {
    let teil = |flanke: f64, tiefe: f64, st: f64| {
        let mut v = vec![P::new(0.0, 0.0), P::new(0.0, 30.0)];
        for i in 0..6 {
            let z = 5.0 + i as f64 * st;
            v.extend([P::new(z, 30.0), P::new(z + flanke, 30.0 - tiefe), P::new(z + flanke + 1.0, 30.0 - tiefe), P::new(z + 2.0 * flanke + 1.0, 30.0)]);
        }
        v.extend([P::new(80.0, 30.0), P::new(80.0, 0.0)]);
        crate::profile::Profile::from_segments(v.windows(2).map(|w| crate::profile::PSeg::line(w[0], w[1])).collect())
    };
    // gerade Einstiche, Keilriemenscheibe 38°, ganz flache Rillen
    assert!(crate::gewinde::finden(&teil(0.0, 3.0, 5.0)).is_empty());
    assert!(crate::gewinde::finden(&teil(4.0 * 19f64.to_radians().tan(), 4.0, 5.0)).is_empty());
    assert!(crate::gewinde::finden(&teil(0.6, 0.5, 5.0)).is_empty());
    // Gegenprobe: 60°
    assert_eq!(crate::gewinde::finden(&teil(2.0 * 30f64.to_radians().tan(), 2.0, 4.0)).len(), 1);
}

/// Große Skizzen werden in Gruppen gelöst: gleiches Ergebnis wie im Ganzen, unbeteiligte Punkte bleiben liegen
#[test]
fn sketch_groups_solve_alone() {
    let mut sk = Sketch { frei: true, ..Default::default() };
    for k in 0..40 {
        let (x, y, n) = (k as f64 * 30.0 - 200.0, -50.0, sk.pts.len());
        for (a, b) in [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)] {
            sk.pts.push(SkPt { z: x + a, r: y + b, corner: crate::profile::Corner::None });
        }
        for i in 0..4 {
            sk.edges.push(SkEdge { a: n + i, b: n + (i + 1) % 4, radius: 0.0 });
            sk.cons.push(if i % 2 == 0 { Con::H(n + i) } else { Con::V(n + i) });
        }
    }
    let vorher = sk.clone();
    sk.cons.push(Con::Len(8, 25.0));
    assert!(sk.solve(None) < 1e-6);
    let e = sk.edges[8];
    assert!((sk.pts[e.a].p().dist(sk.pts[e.b].p()) - 25.0).abs() < 1e-6 && sk.pts[8].r < 0.0);
    assert!((0..sk.pts.len()).filter(|i| !(8..12).contains(i)).all(|i| sk.pts[i] == vorher.pts[i]));
}

/// Ganzer Ablauf beim Drehen: Teil laden, Automatik, dann jede Strategie bei jedem Schritt, beide Aufspannungen
#[test]
fn workflow_lathe_all_strategies() {
    use crate::drehauto::*;
    let extra = std::env::var("CHIPLY_ALLES").unwrap_or_default();
    let mut dateien: Vec<String> = ["welle.step", "buchse.stp", "test_dreh_gewinde_rillen.step"].iter().map(|f| input(f).to_string_lossy().to_string()).collect();
    if !extra.is_empty() {
        dateien.extend(["onshape_spline.step", "revol_spline.step", "revol_nurbs.step", "test_dreh_bauchige_bohrung.step", "test_dreh_gewinde_wendel.step", "test_dreh_gewinde_innen.step"].iter().map(|f| input(f).to_string_lossy().to_string()));
        dateien.extend(extra.split(':').filter(|f| f.ends_with(".step")).map(String::from));
    }
    let (mut n, mut schlecht) = (0, Vec::new());
    for datei in dateien {
        println!("DATEI {datei} bisher {n}, schlecht {}", schlecht.len());
        let t = std::fs::read_to_string(&datei).unwrap();
        let r = step::import_step(&t).unwrap();
        let mut prof = r.profile;
        for g in &r.gewinde {
            prof = crate::gewinde::glaetten(&prof, g).unwrap_or(prof);
        }
        let mut tools = default_tools();
        tools.push(LTool { id: 20, name: "Bohrer Ø14".into(), diameter: 14.0, max_depth: 120.0, ..tools[4].clone() });
        tools.push(LTool { id: 21, name: "Bohrer Ø6".into(), diameter: 6.0, max_depth: 120.0, ..tools[4].clone() });
        for kurz in [false, true] {
            let mut p = LProject { base: prof.clone(), tools: tools.clone(), ..Default::default() };
            p.mat = default_materials().iter().find(|m| m.name == p.material).cloned().unwrap_or_default();
            let d = (p.base.bbox().max.y).ceil() * 2.0 + 2.0;
            let e = match planen(&p, &Wunsch { d, bohrung: 0.0, laenge: if kurz { p.length() + 2.0 } else { 0.0 }, aufmass: 1.0 }) {
                Ok(e) => e,
                Err(x) => panic!("{datei}: {x}"),
            };
            for v in 0..9 {
                let mut q = e.p.clone();
                for o in q.ops.iter_mut() {
                    o.rough_dir = [RoughDir::Laengs, RoughDir::Plan, RoughDir::Kontur][v % 3];
                    o.stech_strategy = [StechStrategy::Ueberlappend, StechStrategy::Stege, StechStrategy::Stechdrehen][v / 3];
                    o.fin_strategy = [FinStrategy::Konturparallel, FinStrategy::Achsparallel, FinStrategy::NurKontur][(v + v / 3) % 3];
                    o.css = v % 2 == 0 && matches!(o.kind, LOpKind::SchlichtenAussen | LOpKind::Plandrehen);
                }
                for setup in [1u8, 2] {
                    let was = format!("{} {} Variante {v} Aufspannung {setup}", datei.rsplit('/').next().unwrap(), if kurz { "abgelängt" } else { "Stange" });
                    let prog = generate(&q, setup);
                    assert!(prog.errors.is_empty(), "{was}: {:?}", prog.errors);
                    assert!(prog.moves.iter().all(|m| match m { LMv::Feed(q, ..) | LMv::Rapid(q) => q.x.is_finite() && q.y.is_finite(), _ => true }), "{was}: ungültige Zahl");
                    gouge_points(&q, setup);
                    let c = rapid_collisions(&q, setup);
                    if !c.is_empty() {
                        schlecht.push(format!("{was}: {} Eilgänge im Material, {:?}", c.len(), c[0]));
                    }
                    assert!(!write_gcode(&prog, "t").contains("NaN"));
                    n += 1;
                }
            }
        }
    }
    println!("{n} Drehprogramme geprüft");
    assert!(schlecht.is_empty(), "{}", schlecht.join("\n"));
}

#[test]
fn edge_index_equals_full_search() {
    use crate::lathe::{env_at, Rand};
    let mut l: Vec<P> = (0..400).map(|i| P::new(-(i as f64) * 0.37, 20.0 + 6.0 * (i as f64 * 0.31).sin())).collect();
    l.extend([P::new(-147.63, 0.0), P::new(0.0, 0.0)]);
    let region = vec![l.clone(), vec![P::new(-10.0, 3.0), P::new(-10.0, 5.0), P::new(-20.0, 5.0)]];
    let rand = Rand::new(&region);
    let zs = (0..20_000).map(|i| 2.0 - i as f64 * 0.0076).chain(l.iter().flat_map(|q| [q.x, q.x + 1e-6, q.x - 1e-6]));
    for z in zs {
        for outer in [true, false] {
            assert_eq!(rand.at(z, outer), env_at(&region, z, outer), "z {z}");
        }
    }
    assert_eq!(Rand::new(&[]).at(0.0, true), None);
}
