//! Gesamttests: Werkzeugwege erzeugen und auf Kollisionen/Fehler prüfen.

use crate::fraes::cam::*;
use crate::fraes::dxf;
use crate::fraes::gcode;
use crate::fraes::geom::*;
use crate::fraes::model::*;

fn rect(x: f64, y: f64, w: f64, h: f64) -> Contour {
    Contour {
        pts: vec![P::new(x, y), P::new(x + w, y), P::new(x + w, y + h), P::new(x, y + h)],
        closed: true,
        circle: None,
        depth: 0,
        parent: None,
        from_sketch: false,
        relief: None,
        group: 0,
    }
}
fn circ(x: f64, y: f64, d: f64) -> Contour {
    Contour { pts: circle_points(P::new(x, y), d / 2.0, 0.002), closed: true, circle: Some((P::new(x, y), d / 2.0)), depth: 0, parent: None, from_sketch: false, group: 0, relief: None }
}

fn star(cx: f64, cy: f64, r1: f64, r2: f64, n: usize) -> Contour {
    let pts = (0..2 * n)
        .map(|i| {
            let r = if i % 2 == 0 { r1 } else { r2 };
            let a = std::f64::consts::PI * i as f64 / n as f64;
            P::new(cx + r * a.cos(), cy + r * a.sin())
        })
        .collect();
    Contour { pts, closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None }
}

fn project() -> Project {
    let mut contours = vec![
        rect(0.0, 0.0, 100.0, 60.0),   // 0 Außenkontur
        circ(20.0, 30.0, 8.5),        // 1 Kernloch M10
        rect(50.0, 10.0, 40.0, 40.0), // 2 Tasche
        circ(70.0, 30.0, 10.0),       // 3 Insel in Tasche
        circ(140.0, 30.0, 16.0),      // 4 Zapfen für Außengewinde M16
        star(20.0, 100.0, 15.0, 7.0, 6), // 5 Stern
    ];
    analyze_nesting(&mut contours);
    let mut ops = vec![
        Operation::new(OpKind::Tasche, 1, vec![2]),
        Operation::new(OpKind::KonturInnen, 1, vec![1]),
        Operation::new(OpKind::GewindeInnen, 5, vec![1]),
        Operation::new(OpKind::GewindeAussen, 5, vec![4]),
        Operation::new(OpKind::Tasche, 1, vec![5]),
        Operation::new(OpKind::Bohren, 3, vec![3]),
        Operation::new(OpKind::KonturAussen, 2, vec![0]),
        Operation::new(OpKind::AufLinie, 4, vec![5]),
    ];
    ops[0].insel = Some(true);
    ops[0].islands = vec![3];
    ops[2].thread = ThreadParams::default(); // M10
    ops[2].depth = 12.0;
    ops[3].thread.standard = "M16".into();
    ops[3].thread.major = 16.0;
    ops[3].thread.pitch = 2.0;
    ops[3].depth = 15.0;
    ops[6].tabs = true;
    ops[6].depth = 6.0;
    Project { contours, ops, tools: default_tools(), settings: Settings::default(), source_name: "test".into(), sketch: None, ..Default::default() }
}

#[test]
fn full_program_valid() {
    let p = project();
    let prog = generate(&p);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    println!("Warnungen: {:?}", prog.warnings);
    let out = gcode::write(&prog.moves, &p.settings, "Test");
    assert_eq!(out.files.len(), 1);
    let code = &out.files[0].1;
    let parsed = gcode::parse(code);
    assert!(parsed.errors.is_empty(), "{:?}", &parsed.errors[..parsed.errors.len().min(5)]);
    std::fs::write(std::env::temp_dir().join("test.nc"), code).unwrap();
    println!("Zeilen: {}", code.lines().count());
    // Arc-Fit muss die Datei deutlich verkleinern
    let mut p2 = p.clone();
    p2.settings.arc_fit = false;
    let code2 = gcode::write(&generate(&p2).moves, &p2.settings, "Test").files[0].1.clone();
    println!("ohne Bogenerkennung: {} Zeilen", code2.lines().count());
    assert!(code.lines().count() < code2.lines().count());
}

/// Kein Schnitt darf näher als der Werkzeugradius an die Kontur kommen
#[test]
fn no_gouging() {
    let p = project();
    let prog = generate(&p);
    let (segs, _, _) = preview(&prog.moves, P3::new(0.0, 0.0, 5.0));
    for (oi, op) in p.ops.iter().enumerate() {
        let tool = p.tool(op.tool_id).unwrap();
        let r = tool.diameter / 2.0;
        let z_bottom = op.z_top - op.depth;
        let mut region: Vec<Vec<P>> = Vec::new();
        for &ci in &op.contours {
            region.push(p.contours[ci].pts.clone());
            if op.kind == OpKind::Tasche {
                for o in p.contours.iter().filter(|o| o.parent == Some(ci)) {
                    region.push(o.pts.clone());
                }
            }
        }
        let idx = EdgeIndex::new(&region, 1.0);
        let mut n = 0;
        for s in segs.iter().filter(|s| s.op == Some(oi) && !s.rapid) {
            for k in 0..=4 {
                let q = P3::new(s.a.x + (s.b.x - s.a.x) * k as f64 / 4.0, s.a.y + (s.b.y - s.a.y) * k as f64 / 4.0, s.a.z + (s.b.z - s.a.z) * k as f64 / 4.0);
                assert!(q.z >= z_bottom - 1e-6, "{}: unter Tiefe {}", op.name, q.z);
                if q.z >= op.z_top {
                    continue;
                }
                n += 1;
                let d = idx.min_dist(q.xy());
                match op.kind {
                    OpKind::KonturInnen | OpKind::Tasche => {
                        assert!(idx.inside(q.xy()), "{} außerhalb {:?}", op.name, q);
                        assert!(d >= r - 0.003, "{}: Kollision d={} r={} bei {:?}", op.name, d, r, q);
                    }
                    OpKind::KonturAussen => {
                        assert!(!idx.inside(q.xy()));
                        assert!(d >= r - 0.003, "{}: Kollision d={}", op.name, d);
                    }
                    OpKind::GewindeInnen => {
                        // Werkzeugmitte bleibt innerhalb des Nenndurchmessers
                        let c = p.contours[op.contours[0]].center();
                        assert!(q.xy().dist(c) <= op.thread.major / 2.0 - r + 1e-6);
                    }
                    OpKind::GewindeAussen => {
                        let c = p.contours[op.contours[0]].center();
                        let calc = crate::fraes::thread::calc(op, tool, false);
                        assert!(q.xy().dist(c) >= calc.minor / 2.0 + r - 0.021, "Außengewinde zu tief");
                    }
                    _ => {}
                }
            }
        }
        assert!(n > 0, "{}: keine Schnitte", op.name);
    }
}

#[test]
fn thread_geometry() {
    let p = project();
    let op = &p.ops[2];
    let tool = p.tool(op.tool_id).unwrap();
    let c = crate::fraes::thread::calc(op, tool, true);
    assert!((c.r_final - 2.0).abs() < 1e-9); // M10, Fräser 6 -> 5-3
    assert!((c.core_drill - 8.5).abs() < 1e-9);
    let mut em = Em::new(5.0, 1.0);
    crate::fraes::thread::thread_moves(&mut em, op, tool, P::new(0.0, 0.0), true, &c, false);
    // Helix: G3 (Gleichlauf innen, Rechtsgewinde), Z steigt je Umdrehung um 1.5
    let mut zmin = f64::INFINITY;
    let mut last_full: Option<(P3, P3)> = None;
    let mut pos = em.mv.iter().fold(P3::default(), |_, _| P3::default());
    pos.z = 5.0;
    for m in &em.mv {
        match m {
            Mv::Arc { to, c: cc, ccw, .. } => {
                assert!(*ccw);
                if cc.len() < 1e-9 {
                    last_full = Some((pos, *to));
                    assert!(to.z > pos.z);
                    assert!(((to.z - pos.z) - 0.75).abs() < 1e-9);
                }
                zmin = zmin.min(to.z);
                pos = *to;
            }
            Mv::Feed { to, .. } | Mv::Rapid(to) => {
                zmin = zmin.min(to.z);
                pos = *to;
            }
            _ => {}
        }
    }
    assert!(last_full.is_some());
    assert!((zmin + 12.0).abs() < 1e-9, "tiefster Punkt {}", zmin);
    // Linksgewinde -> Z fällt bei G3
    let mut op2 = op.clone();
    op2.thread.right_hand = false;
    let mut em2 = Em::new(5.0, 1.0);
    crate::fraes::thread::thread_moves(&mut em2, &op2, tool, P::new(0.0, 0.0), true, &c, false);
    let mut prevz = 0.0;
    let mut checked = false;
    for m in &em2.mv {
        if let Mv::Arc { to, c: cc, ccw, .. } = m {
            if cc.len() < 1e-9 {
                assert!(*ccw && to.z < prevz);
                checked = true;
            }
            prevz = to.z;
        } else if let Mv::Feed { to, .. } = m {
            prevz = to.z;
        }
    }
    assert!(checked);
}

#[test]
fn dxf_roundtrip() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n0\nLINE\n8\n0\n10\n10\n20\n0\n11\n10\n21\n10\n0\nARC\n8\n0\n10\n5\n20\n10\n40\n5\n50\n0\n51\n180\n0\nLINE\n10\n0\n20\n10\n11\n0\n21\n0\n0\nCIRCLE\n10\n5\n20\n5\n40\n2\n0\nLWPOLYLINE\n90\n2\n70\n1\n10\n20\n20\n0\n42\n1\n10\n30\n20\n0\n42\n1\n0\nENDSEC\n0\nEOF\n";
    let raw = dxf::parse_dxf(dxf, 0.005).unwrap();
    let cs = build_contours(raw, 0.02);
    assert_eq!(cs.len(), 3, "{:?}", cs.iter().map(|c| c.describe()).collect::<Vec<_>>());
    let closed = cs.iter().filter(|c| c.closed).count();
    assert_eq!(closed, 3);
    let circles: Vec<_> = cs.iter().filter_map(|c| c.circle).collect();
    assert_eq!(circles.len(), 2, "Kreis + Bulge-Kreis");
    let hole = cs.iter().find(|c| c.circle.map_or(false, |(_, r)| (r - 2.0).abs() < 1e-6)).unwrap();
    assert_eq!(hole.depth, 1);
    let bulge = cs.iter().find(|c| c.circle.map_or(false, |(_, r)| (r - 5.0).abs() < 0.01)).unwrap();
    assert!((bulge.circle.unwrap().0.x - 25.0).abs() < 0.01);
}

#[test]
fn separate_files_per_tool() {
    let mut p = project();
    p.settings.tool_change = ToolChangeMode::Dateien;
    let out = gcode::write(&generate(&p).moves, &p.settings, "Test");
    assert!(out.files.len() >= 4);
    for (_, f) in &out.files {
        assert!(f.contains("M3") && f.trim_end().ends_with("M30"));
        assert!(!f.contains("M6"));
    }
}

#[test]
fn speed_big_pocket() {
    // Viele Punkte: Kreis mit 2000 Segmenten, Tasche mit kleinem Fräser
    let mut p = project();
    p.contours = vec![circ(0.0, 0.0, 200.0), star(0.0, 0.0, 40.0, 20.0, 12)];
    analyze_nesting(&mut p.contours);
    p.ops = vec![Operation::new(OpKind::Tasche, 1, vec![0])];
    let t = std::time::Instant::now();
    let prog = generate(&p);
    println!("große Tasche: {:?}, {} Bewegungen", t.elapsed(), prog.moves.len());
    assert!(prog.errors.is_empty());
}

#[test]
fn demo_project_from_dxf() {
    let Ok(text) = std::fs::read_to_string("/home/claude/demo/halteplatte.dxf") else { return };
    let raw = dxf::parse_dxf(&text, 0.002).unwrap();
    let cs = build_contours(raw, 0.02);
    for (i, c) in cs.iter().enumerate() {
        println!("{} {} depth {} parent {:?}", i, c.describe(), c.depth, c.parent);
    }
    assert_eq!(cs.len(), 9);
    let find = |pred: &dyn Fn(&Contour) -> bool| -> Vec<usize> { cs.iter().enumerate().filter(|(_, c)| pred(c)).map(|(i, _)| i).collect() };
    let outer = find(&|c| c.closed && c.depth == 0);
    let holes = find(&|c| c.circle.map_or(false, |(_, r)| (r - 4.25).abs() < 1e-6));
    let pocket = find(&|c| c.closed && c.circle.is_none() && c.depth == 1);
    let bore = find(&|c| c.circle.map_or(false, |(_, r)| (r - 11.0).abs() < 1e-6));
    let engrave = find(&|c| !c.closed);
    assert_eq!((outer.len(), holes.len(), pocket.len(), bore.len(), engrave.len()), (1, 4, 1, 1, 1));
    let mut tools = default_tools();
    tools[2].diameter = 8.5;
    tools[2].name = "HSS-Bohrer".into();
    let mut ops = vec![
        Operation::new(OpKind::Bohren, 3, holes.clone()),
        Operation::new(OpKind::GewindeInnen, 5, holes),
        Operation::new(OpKind::Tasche, 2, pocket),
        Operation::new(OpKind::KonturInnen, 2, bore),
        Operation::new(OpKind::AufLinie, 4, engrave),
        Operation::new(OpKind::KonturAussen, 2, outer),
    ];
    ops[0].depth = 12.0;
    ops[0].peck = 3.0;
    ops[1].depth = 10.0;
    ops[1].name = "Gewinde innen M10".into();
    ops[2].depth = 4.0;
    ops[3].depth = 10.0;
    ops[4].depth = 0.3;
    ops[5].depth = 10.0;
    ops[5].tabs = true;
    let p = Project { contours: cs, ops, tools, settings: Settings::default(), source_name: "halteplatte".into(), sketch: None, ..Default::default() };
    let prog = generate(&p);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    println!("Warnungen {:?}", prog.warnings);
    std::fs::write("/home/claude/demo/halteplatte.fcam", serde_json::to_string(&p).unwrap()).unwrap();
    let out = gcode::write(&prog.moves, &p.settings, "halteplatte");
    let parsed = gcode::parse(&out.files[0].1);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    std::fs::write("/home/claude/demo/halteplatte.nc", &out.files[0].1).unwrap();
}

/// Streaming gegen einen simulierten grbl-Controller (Python, pty)
#[test]
fn sender_streams_against_fake_grbl() {
    use crate::fraes::sender::{clean_line, is_tool_change, Cmd, Sender};
    use std::io::BufRead;
    if !std::path::Path::new("/home/claude/tools/fakegrbl.py").exists() {
        return;
    }
    let p = project();
    let code = gcode::write(&generate(&p).moves, &p.settings, "Sendertest").files[0].1.clone();
    let log = "/tmp/fakegrbl.log";
    let mut child = std::process::Command::new("python3")
        .args(["/home/claude/tools/fakegrbl.py", log])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut port = String::new();
    out.read_line(&mut port).unwrap();
    let port = port.trim().to_string();
    let s = Sender::new();
    s.send(Cmd::SetRxBuffer(1000));
    s.send(Cmd::Connect { port: port.clone(), baud: 115200 });
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(s.snapshot().connected, "nicht verbunden: {:?}", s.snapshot().console);
    let lines: Vec<(usize, String)> = code.lines().enumerate().map(|(i, l)| (i, clean_line(l))).filter(|(_, l)| !l.is_empty()).collect();
    let expected: Vec<String> = lines.iter().map(|x| x.1.clone()).filter(|l| !is_tool_change(l)).collect();
    s.send(Cmd::Start(lines.clone()));
    let t0 = std::time::Instant::now();
    let mut tc = 0;
    loop {
        let sh = s.snapshot();
        if sh.stream.tool_change.is_some() {
            tc += 1;
            s.send(Cmd::ToolChangeDone);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if sh.stream.done || sh.stream.error.is_some() {
            assert!(sh.stream.error.is_none(), "{:?}", sh.stream.error);
            break;
        }
        assert!(t0.elapsed().as_secs() < 60, "Timeout, acked {}/{}", sh.stream.acked, sh.stream.total);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let sh = s.snapshot();
    println!("Werkzeugwechsel: {}, Zeit {:?}, wpos {:?}", tc, t0.elapsed(), sh.wpos());
    child.kill().ok();
    let got: Vec<String> = std::fs::read_to_string(log).unwrap().lines().filter(|l| !l.starts_with("RT") && *l != "$I" && !l.is_empty()).map(|s| s.to_string()).collect();
    assert_eq!(got.len(), expected.len());
    assert_eq!(got, expected);
    let mut maxout: usize = 0;
    for _ in 0..50 {
        // die Simulation schreibt die Datei laufend neu – kurz leer möglich
        if let Ok(v) = std::fs::read_to_string(format!("{}.max", log)).unwrap_or_default().trim().parse() {
            maxout = v;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    println!("max. Pufferbelegung {} Byte", maxout);
    assert!(maxout <= 1000);
    assert!(tc >= 3);
}


/// G-Code für das Estlcam-Steuerprogramm: nur G00–G03, M-Wörter einzeln, Vollkreise geteilt
#[test]
fn estlcam_output() {
    let src = "(Test)\nG90 G94 G17 G21\nT2 M6\nS12000 M3\nG4 P3\nG0 Z5\nG0 X10 Y0\nG1 Z-1 F300\nG2 X10 Y0 I-10 J0 F800\nG1 X20\nM5\nM30\n";
    let out = crate::fraes::gcode::to_estlcam(src);
    println!("{}", out);
    for l in out.lines() {
        if l.starts_with('(') {
            continue;
        }
        let gs = l.split_whitespace().filter(|w| w.starts_with('G')).count();
        let ms = l.split_whitespace().filter(|w| w.starts_with('M')).count();
        assert!(gs <= 1 && ms <= 1, "{}", l);
        for w in l.split_whitespace().filter(|w| w.starts_with('G') || w.starts_with('M')) {
            assert!(["G00", "G01", "G02", "G03", "M00", "M03", "M05", "M06"].contains(&w), "{} in {}", w, l);
        }
    }
    // Vollkreis -> zwei Halbkreise über X-10
    assert!(out.contains("G02 X-10 Y0 Z-1 I-10 J0 F800"));
    assert!(out.contains("G02 X10 Y0 Z-1 I10 J0"));
    assert!(out.contains("M06") && out.contains("M03 S12000"));
}

/// Beispiel „Frästeil komplett“: Platte 120×80×10 mit allen Fräs-Bearbeitungen.
/// Schreibt eine DXF und das Projekt; mit DREHCAM_WRITE_EXAMPLES=1 in den Ordner Testdateien/.
#[test]
fn example_complex_mill_part() {
    use std::fmt::Write as _;
    // --- Geometrie
    let rounded = |x0: f64, y0: f64, x1: f64, y1: f64, r: f64| -> Vec<P> {
        let mut v = Vec::new();
        let corners = [(x1 - r, y0 + r, -90.0), (x1 - r, y1 - r, 0.0), (x0 + r, y1 - r, 90.0), (x0 + r, y0 + r, 180.0)];
        for (cx, cy, a0) in corners {
            for k in 0..=8 {
                let a = (a0 + 90.0 * k as f64 / 8.0f64).to_radians();
                v.push(P::new(cx + r * a.cos(), cy + r * a.sin()));
            }
        }
        v
    };
    let slot = |x0: f64, x1: f64, y: f64, w: f64| -> Vec<P> {
        let r = w / 2.0;
        let mut v = Vec::new();
        for k in 0..=12 {
            let a = (-90.0 + 180.0 * k as f64 / 12.0f64).to_radians();
            v.push(P::new(x1 + r * a.cos(), y + r * a.sin()));
        }
        for k in 0..=12 {
            let a = (90.0 + 180.0 * k as f64 / 12.0f64).to_radians();
            v.push(P::new(x0 + r * a.cos(), y + r * a.sin()));
        }
        v
    };
    let star = |cx: f64, cy: f64, r1: f64, r2: f64, n: usize| -> Vec<P> {
        (0..2 * n)
            .map(|i| {
                let r = if i % 2 == 0 { r1 } else { r2 };
                let a = std::f64::consts::PI * (0.5 + i as f64 / n as f64);
                P::new(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    };
    let wave: Vec<P> = (0..=40).map(|k| P::new(30.0 + k as f64, 76.0 + (k as f64 * 0.5).sin())).collect();
    let polys: Vec<(Vec<P>, bool)> = vec![
        (rounded(0.0, 0.0, 120.0, 80.0, 8.0), true), // Außenkontur
        (rounded(30.0, 6.0, 70.0, 30.0, 5.0), true), // Tasche
        (slot(90.0, 102.0, 62.0, 8.0), true),        // Langloch
        (star(22.0, 58.0, 8.0, 4.0, 5), true),       // Stern (Gravur)
        (wave, false),                               // Schwung (Gravur)
    ];
    let circles: Vec<(f64, f64, f64)> = vec![
        (8.0, 8.0, 6.6), (112.0, 8.0, 6.6), (8.0, 72.0, 6.6), (112.0, 72.0, 6.6), // Durchgangsbohrungen M6
        (20.0, 38.0, 6.8), (82.0, 40.0, 6.8),                                     // Kernlöcher M8
        (50.0, 18.0, 10.0),                                                       // Insel in der Tasche
        (50.0, 56.0, 30.0), (50.0, 56.0, 16.0),                                   // Ringnut mit Zapfen M16
        (97.0, 22.0, 20.0),                                                       // Bohrung Ø20 (Helix)
    ];
    // --- DXF schreiben
    let mut dxf = String::from("0\nSECTION\n2\nENTITIES\n");
    for (pts, closed) in &polys {
        let _ = write!(dxf, "0\nLWPOLYLINE\n8\n0\n90\n{}\n70\n{}\n", pts.len(), if *closed { 1 } else { 0 });
        for q in pts {
            let _ = write!(dxf, "10\n{:.4}\n20\n{:.4}\n", q.x, q.y);
        }
    }
    for (x, y, d) in &circles {
        let _ = write!(dxf, "0\nCIRCLE\n8\n0\n10\n{:.4}\n20\n{:.4}\n30\n0\n40\n{:.4}\n", x, y, d / 2.0);
    }
    dxf += "0\nENDSEC\n0\nEOF\n";
    // --- wie beim Öffnen einlesen
    let raw = dxf::parse_dxf(&dxf, 0.002).unwrap();
    let cs = build_contours(raw, 0.02);
    let find = |pred: &dyn Fn(&Contour) -> bool| -> Vec<usize> { cs.iter().enumerate().filter(|(_, c)| pred(c)).map(|(i, _)| i).collect() };
    let circ_d = |d: f64| move |c: &Contour| c.circle.map_or(false, |(_, r)| (2.0 * r - d).abs() < 1e-3);
    let outer = find(&|c| c.closed && c.depth == 0);
    let holes = find(&circ_d(6.6));
    let cores = find(&circ_d(6.8));
    let bore = find(&circ_d(20.0));
    let ring = find(&circ_d(30.0));
    let boss = find(&circ_d(16.0));
    let island = find(&circ_d(10.0));
    let pocket = find(&|c| c.closed && c.circle.is_none() && c.depth == 1 && c.pts.iter().any(|q| (q.y - 6.0).abs() < 0.01));
    let slot_c = find(&|c| c.closed && c.circle.is_none() && c.pts.iter().any(|q| (q.x - 106.0).abs() < 0.01));
    let engr = find(&|c| !c.closed || (c.circle.is_none() && c.pts.len() == 10));
    println!("Konturen {}: außen {:?} Bohr {:?} Kern {:?} Tasche {:?} Langloch {:?} Gravur {:?}", cs.len(), outer, holes, cores, pocket, slot_c, engr);
    assert_eq!((outer.len(), holes.len(), cores.len(), bore.len(), ring.len(), boss.len(), island.len(), pocket.len(), slot_c.len(), engr.len()), (1, 4, 2, 1, 1, 1, 1, 1, 1, 2));
    // --- Werkzeuge
    let mut tools = default_tools();
    tools[2].diameter = 6.6;
    tools[2].name = "HSS-Bohrer Ø6,6".into();
    let mut b68 = tools[2].clone();
    b68.id = 6;
    b68.diameter = 6.8;
    b68.name = "HSS-Bohrer Ø6,8 (M8)".into();
    tools.push(b68);
    let mut thr = tools.iter().find(|t| t.kind == ToolKind::Gewindefraeser).unwrap().clone();
    thr.id = 7;
    thr.diameter = 5.0;
    thr.name = "Gewindefräser Ø5 Einzahn".into();
    tools.push(thr);
    // --- Bearbeitungen
    let thread_for = |op: &mut Operation, d: f64, inner: bool| {
        if let Some(t) = crate::fraes::thread::guess(d, inner) {
            op.thread.standard = t.name.to_string();
            op.thread.major = t.major;
            op.thread.pitch = t.pitch;
            op.thread.angle = t.angle;
            op.name = format!("{} {}", op.kind.label(), t.name);
        }
    };
    let mut ops = Vec::new();
    let mut o = Operation::new(OpKind::Bohren, 3, holes);
    o.name = "Durchgangsbohrungen Ø6,6".into();
    o.depth = 11.0;
    o.peck = 3.0;
    ops.push(o);
    let mut o = Operation::new(OpKind::Bohren, 6, cores.clone());
    o.name = "Kernlöcher M8".into();
    o.depth = 11.0;
    o.peck = 3.0;
    ops.push(o);
    let mut o = Operation::new(OpKind::GewindeInnen, 7, cores);
    o.depth = 10.0;
    thread_for(&mut o, 6.8, true);
    ops.push(o);
    let mut pk = pocket.clone();
    pk.extend(island);
    let mut o = Operation::new(OpKind::Tasche, 2, pk);
    o.name = "Tasche mit Insel".into();
    o.insel = Some(true);
    o.depth = 5.0;
    ops.push(o);
    let mut rg = ring.clone();
    rg.extend(boss.clone());
    let mut o = Operation::new(OpKind::Tasche, 2, rg);
    o.name = "Ringnut um den Zapfen".into();
    o.insel = Some(true);
    o.depth = 8.0;
    ops.push(o);
    let mut o = Operation::new(OpKind::GewindeAussen, 7, boss);
    o.depth = 7.0;
    thread_for(&mut o, 16.0, false);
    ops.push(o);
    let mut o = Operation::new(OpKind::KonturInnen, 2, slot_c);
    o.name = "Langloch".into();
    o.depth = 10.5;
    ops.push(o);
    let mut o = Operation::new(OpKind::KonturInnen, 2, bore);
    o.name = "Bohrung Ø20 (Helix)".into();
    o.depth = 10.5;
    ops.push(o);
    let mut o = Operation::new(OpKind::AufLinie, 4, engr);
    o.name = "Gravur Stern + Schwung".into();
    o.depth = 0.3;
    ops.push(o);
    let mut o = Operation::new(OpKind::KonturAussen, 2, outer);
    o.name = "Außenkontur mit Haltestegen".into();
    o.depth = 10.5;
    o.tabs = true;
    ops.push(o);
    let p = Project { contours: cs, ops, tools, settings: Settings::default(), source_name: "fraesteil_komplett".into(), sketch: None, ..Default::default() };
    let prog = generate(&p);
    println!("Fehler {:?}\nHinweise {:?}", prog.errors, prog.warnings);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    for (i, op) in p.ops.iter().enumerate() {
        let n = prog.moves.iter().skip_while(|m| !matches!(m, Mv::OpStart(k) if *k == i)).skip(1).take_while(|m| !matches!(m, Mv::OpStart(_))).filter(|m| matches!(m, Mv::Feed { .. } | Mv::Arc { .. })).count();
        assert!(n > 0, "Bearbeitung „{}“ erzeugt nichts", op.name);
    }
    let out = gcode::write(&prog.moves, &p.settings, "fraesteil_komplett");
    assert!(gcode::parse(&out.files[0].1).errors.is_empty());
    let json = serde_json::to_string_pretty(&p).unwrap();
    let tmp = std::env::temp_dir();
    std::fs::write(tmp.join("fraesteil_komplett.fcam"), &json).unwrap();
    std::fs::write(tmp.join("fraesteil_komplett.dxf"), &dxf).unwrap();
    if std::env::var_os("DREHCAM_WRITE_EXAMPLES").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Testdateien");
        std::fs::write(dir.join("fraesteil_komplett.fcam"), &json).unwrap();
        std::fs::write(dir.join("fraesteil_komplett.dxf"), &dxf).unwrap();
    }
}

// ------------------------------------------------------------------ weitere Beispielteile

/// Erzeugt das Programm, prüft jede Bearbeitung und schreibt Projekt (+ DXF) –
/// mit DREHCAM_WRITE_EXAMPLES=1 in den Ordner Testdateien/
fn check_and_write_mill(p: &Project, name: &str, dxf: Option<&str>) {
    let prog = generate(p);
    println!("{}: {} Konturen, {} Sätze\n  Fehler {:?}\n  Hinweise {:?}", name, p.contours.len(), prog.moves.len(), prog.errors, prog.warnings);
    assert!(prog.errors.is_empty(), "{}: {:?}", name, prog.errors);
    for (i, op) in p.ops.iter().enumerate() {
        assert!(!op.contours.is_empty(), "{}: „{}“ ohne Konturen", name, op.name);
        let n = prog.moves.iter().skip_while(|m| !matches!(m, Mv::OpStart(k) if *k == i)).skip(1).take_while(|m| !matches!(m, Mv::OpStart(_))).filter(|m| matches!(m, Mv::Feed { .. } | Mv::Arc { .. })).count();
        assert!(n > 0, "{}: Bearbeitung „{}“ erzeugt nichts", name, op.name);
    }
    let out = gcode::write(&prog.moves, &p.settings, name);
    assert!(gcode::parse(&out.files[0].1).errors.is_empty());
    let json = serde_json::to_string_pretty(p).unwrap();
    let tmp = std::env::temp_dir();
    std::fs::write(tmp.join(format!("{}.fcam", name)), &json).unwrap();
    if std::env::var_os("DREHCAM_WRITE_EXAMPLES").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Testdateien");
        std::fs::write(dir.join(format!("{}.fcam", name)), &json).unwrap();
        if let Some(d) = dxf {
            std::fs::write(dir.join(format!("{}.dxf", name)), d).unwrap();
        }
    }
}

fn dxf_poly(dxf: &mut String, pts: &[P], closed: bool) {
    use std::fmt::Write as _;
    let _ = write!(dxf, "0\nLWPOLYLINE\n8\n0\n90\n{}\n70\n{}\n", pts.len(), if closed { 1 } else { 0 });
    for q in pts {
        let _ = write!(dxf, "10\n{:.4}\n20\n{:.4}\n", q.x, q.y);
    }
}

fn dxf_circle(dxf: &mut String, x: f64, y: f64, d: f64) {
    use std::fmt::Write as _;
    let _ = write!(dxf, "0\nCIRCLE\n8\n0\n10\n{:.4}\n20\n{:.4}\n30\n0\n40\n{:.4}\n", x, y, d / 2.0);
}

/// Abgerundetes Rechteck als einzelne LINE- und ARC-Elemente (wie aus einem CAD-Programm)
fn dxf_rounded_rect_lines(dxf: &mut String, x0: f64, y0: f64, x1: f64, y1: f64, r: f64) {
    use std::fmt::Write as _;
    let mut line = |a: (f64, f64), b: (f64, f64)| {
        let _ = write!(dxf, "0\nLINE\n8\n0\n10\n{:.4}\n20\n{:.4}\n30\n0\n11\n{:.4}\n21\n{:.4}\n31\n0\n", a.0, a.1, b.0, b.1);
    };
    line((x0 + r, y0), (x1 - r, y0));
    line((x1, y0 + r), (x1, y1 - r));
    line((x1 - r, y1), (x0 + r, y1));
    line((x0, y1 - r), (x0, y0 + r));
    for (cx, cy, a0) in [(x1 - r, y0 + r, 270.0), (x1 - r, y1 - r, 0.0), (x0 + r, y1 - r, 90.0), (x0 + r, y0 + r, 180.0)] {
        let _ = write!(dxf, "0\nARC\n8\n0\n10\n{:.4}\n20\n{:.4}\n30\n0\n40\n{:.4}\n50\n{:.4}\n51\n{:.4}\n", cx, cy, r, a0, (a0 + 90.0) % 360.0);
    }
}

/// Einfache Strichschrift (Großbuchstaben S P A N C M), Höhe h, Start links unten
fn stroke_text(text: &str, x: f64, y: f64, h: f64) -> Vec<Vec<P>> {
    let s = h / 6.0;
    let mut out = Vec::new();
    for (i, ch) in text.chars().enumerate() {
        let ox = x + i as f64 * 5.6 * s;
        let strokes: Vec<Vec<(f64, f64)>> = match ch {
            'S' => vec![vec![(4.0, 6.0), (0.0, 6.0), (0.0, 3.0), (4.0, 3.0), (4.0, 0.0), (0.0, 0.0)]],
            'P' => vec![vec![(0.0, 0.0), (0.0, 6.0), (4.0, 6.0), (4.0, 3.0), (0.0, 3.0)]],
            'A' => vec![vec![(0.0, 0.0), (2.0, 6.0), (4.0, 0.0)], vec![(0.8, 2.2), (3.2, 2.2)]],
            'N' => vec![vec![(0.0, 0.0), (0.0, 6.0), (4.0, 0.0), (4.0, 6.0)]],
            'C' => vec![vec![(4.0, 6.0), (0.0, 6.0), (0.0, 0.0), (4.0, 0.0)]],
            'M' => vec![vec![(0.0, 0.0), (0.0, 6.0), (2.0, 3.0), (4.0, 6.0), (4.0, 0.0)]],
            _ => vec![],
        };
        for st in strokes {
            out.push(st.into_iter().map(|(a, b)| P::new(ox + a * s, y + b * s)).collect());
        }
    }
    out
}

fn ids(cs: &[Contour], pred: impl Fn(&Contour) -> bool) -> Vec<usize> {
    cs.iter().enumerate().filter(|(_, c)| pred(c)).map(|(i, _)| i).collect()
}

fn circ_d(c: &Contour, d: f64) -> bool {
    c.circle.map_or(false, |(_, r)| (2.0 * r - d).abs() < 1e-3)
}

fn tools_with(extra: &[(u32, &str, ToolKind, f64)]) -> Vec<Tool> {
    let mut tools = default_tools();
    for (id, name, kind, d) in extra {
        let mut t = tools.iter().find(|t| t.kind == *kind).unwrap().clone();
        t.id = *id;
        t.name = name.to_string();
        t.diameter = *d;
        tools.push(t);
    }
    tools
}

fn set_thread(op: &mut Operation, d: f64, inner: bool) {
    if let Some(t) = crate::fraes::thread::guess(d, inner) {
        op.thread.standard = t.name.to_string();
        op.thread.major = t.major;
        op.thread.pitch = t.pitch;
        op.thread.angle = t.angle;
        op.name = format!("{} {}", op.kind.label(), t.name);
    }
}

fn op(kind: OpKind, tool: u32, cs: Vec<usize>, name: &str, depth: f64) -> Operation {
    let mut o = Operation::new(kind, tool, cs);
    o.name = name.into();
    o.depth = depth;
    o
}

/// Winkelhalter, komplett in der Fräs-Skizze gezeichnet (mit Maßen, Rundungen, Fase, Langloch aus Bögen)
#[test]
fn example_halter_skizze() {
    use crate::profile::Corner;
    use crate::sketch::{Con, SkEdge, SkPt, Sketch};
    let pt = |x: f64, y: f64, c: Corner| SkPt { z: x, r: y, corner: c };
    let n = Corner::None;
    let mut sk = Sketch::default();
    // Außenkontur (L-Form), Punkte 0..5
    sk.pts.extend([
        pt(0.0, 0.0, Corner::Radius(6.0)),
        pt(100.0, 0.0, Corner::Radius(6.0)),
        pt(100.0, 30.0, Corner::Radius(4.0)),
        pt(55.0, 30.0, Corner::Radius(5.0)),
        pt(55.0, 60.0, Corner::Radius(4.0)),
        pt(0.0, 60.0, Corner::Radius(6.0)),
    ]);
    for i in 0..6 {
        sk.edges.push(SkEdge { a: i, b: (i + 1) % 6, radius: 0.0 });
    }
    sk.cons.extend([Con::H(0), Con::V(1), Con::H(2), Con::V(3), Con::H(4), Con::V(5)]);
    sk.cons.extend([Con::Len(0, 100.0), Con::Len(1, 30.0), Con::Len(5, 60.0), Con::Len(4, 55.0), Con::ZPos(0, 0.0), Con::Dia(0, 0.0)]);
    // Langloch 20 lang, 10 breit aus Linien und Viertelbögen, Punkte 6..11
    sk.pts.extend([pt(20.0, 10.0, n), pt(40.0, 10.0, n), pt(45.0, 15.0, n), pt(40.0, 20.0, n), pt(20.0, 20.0, n), pt(15.0, 15.0, n)]);
    for (k, rad) in [(0, 0.0), (1, 5.0), (2, 5.0), (3, 0.0), (4, 5.0), (5, 5.0)] {
        sk.edges.push(SkEdge { a: 6 + k, b: 6 + (k + 1) % 6, radius: rad });
    }
    // Tasche 22 × 16 mit Rundungen R3 und einer Fase, Punkte 12..15
    sk.pts.extend([pt(62.0, 6.0, Corner::Radius(3.0)), pt(84.0, 6.0, Corner::Radius(3.0)), pt(84.0, 22.0, Corner::Fase(3.0)), pt(62.0, 22.0, Corner::Radius(3.0))]);
    for k in 0..4 {
        sk.edges.push(SkEdge { a: 12 + k, b: 12 + (k + 1) % 4, radius: 0.0 });
    }
    // Gravur: offener Linienzug „Zickzack“, Punkte 16..19
    sk.pts.extend([pt(4.0, 34.0, n), pt(7.0, 44.0, n), pt(10.0, 34.0, n), pt(13.0, 44.0, n)]);
    for k in 0..3 {
        sk.edges.push(SkEdge { a: 16 + k, b: 17 + k, radius: 0.0 });
    }
    // Kreise: Bohrungen Ø6,6 und Bohrung Ø22 (Mittelpunkte bemaßt)
    for (x, y, d) in [(8.0, 8.0, 6.6), (92.0, 8.0, 6.6), (92.0, 22.0, 6.6), (8.0, 52.0, 6.6), (47.0, 52.0, 6.6), (30.0, 42.0, 22.0)] {
        let k = sk.pts.len();
        sk.pts.push(pt(x, y, n));
        sk.cons.extend([Con::Circle(k, d), Con::ZPos(k, x), Con::Dia(k, 2.0 * y)]);
    }
    let before: Vec<(f64, f64)> = sk.pts.iter().map(|p| (p.z, p.r)).collect();
    let err = sk.solve(None);
    assert!(err < 1e-6, "Skizze nicht lösbar: {}", err);
    for (a, b) in before.iter().zip(sk.pts.iter()) {
        assert!((a.0 - b.z).abs() < 1e-6 && (a.1 - b.r).abs() < 1e-6, "Löser hat Punkte verschoben");
    }
    let mut cs = contours_from_sketch(&sk);
    analyze_nesting(&mut cs);
    let outer = ids(&cs, |c| c.closed && c.depth == 0);
    let holes = ids(&cs, |c| circ_d(c, 6.6));
    let bore = ids(&cs, |c| circ_d(c, 22.0));
    let slot = ids(&cs, |c| c.closed && c.circle.is_none() && c.pts.iter().any(|q| (q.x - 45.0).abs() < 1e-6));
    let pocket = ids(&cs, |c| c.closed && c.circle.is_none() && c.depth > 0 && c.pts.iter().any(|q| (q.y - 6.0).abs() < 1e-6 && q.x > 60.0));
    let engr = ids(&cs, |c| !c.closed);
    assert_eq!((outer.len(), holes.len(), bore.len(), slot.len(), pocket.len(), engr.len()), (1, 5, 1, 1, 1, 1), "{:?}", cs.iter().map(|c| (c.closed, c.depth, c.pts.len())).collect::<Vec<_>>());
    // Rundungen und Fase sind in den Konturen enthalten
    assert!(!cs[outer[0]].pts.iter().any(|q| q.dist(P::new(0.0, 0.0)) < 1.0));
    assert!(!cs[pocket[0]].pts.iter().any(|q| q.dist(P::new(84.0, 22.0)) < 1.0));
    let tools = tools_with(&[(6, "HSS-Bohrer Ø6,6", ToolKind::Bohrer, 6.6)]);
    let mut o_out = op(OpKind::KonturAussen, 2, outer, "Außenkontur mit Haltestegen", 8.5);
    o_out.tabs = true;
    let mut o_drill = op(OpKind::Bohren, 6, holes, "Bohrungen Ø6,6", 8.5);
    o_drill.peck = 3.0;
    let ops = vec![
        o_drill,
        op(OpKind::Tasche, 1, pocket, "Tasche mit Rundungen und Fase", 4.0),
        op(OpKind::KonturInnen, 1, slot, "Langloch", 8.5),
        op(OpKind::KonturInnen, 2, bore, "Bohrung Ø22 (Helix)", 8.5),
        op(OpKind::AufLinie, 4, engr, "Gravur Zickzack", 0.3),
        o_out,
    ];
    let p = Project { contours: cs, ops, tools, settings: Settings::default(), source_name: "fraesteil_halter_skizze".into(), sketch: Some(sk), ..Default::default() };
    check_and_write_mill(&p, "fraesteil_halter_skizze", None);
}

/// Gehäusedeckel: DXF aus LINE/ARC-Elementen, Tasche mit zwei Inseln, Fenster in der Insel,
/// 6 × M8 (bohren + Gewinde fräsen), Schriftzug als Gravur
#[test]
fn example_gehaeusedeckel() {
    let mut dxf = String::from("0\nSECTION\n2\nENTITIES\n");
    dxf_rounded_rect_lines(&mut dxf, 0.0, 0.0, 160.0, 100.0, 10.0);
    dxf_rounded_rect_lines(&mut dxf, 20.0, 20.0, 140.0, 80.0, 6.0);
    dxf_rounded_rect_lines(&mut dxf, 85.0, 32.0, 125.0, 68.0, 4.0);
    dxf_rounded_rect_lines(&mut dxf, 97.0, 42.0, 113.0, 58.0, 2.0);
    dxf_circle(&mut dxf, 45.0, 50.0, 20.0);
    for (x, y) in [(10.0, 10.0), (80.0, 10.0), (150.0, 10.0), (10.0, 90.0), (80.0, 90.0), (150.0, 90.0)] {
        dxf_circle(&mut dxf, x, y, 6.8);
    }
    for st in stroke_text("SPANCAM", 22.0, 84.0, 8.0) {
        dxf_poly(&mut dxf, &st, false);
    }
    dxf += "0\nENDSEC\n0\nEOF\n";
    let raw = dxf::parse_dxf(&dxf, 0.002).unwrap();
    let cs = build_contours(raw, 0.02);
    let bb = |c: &Contour| c.bbox();
    let near = |a: f64, b: f64| (a - b).abs() < 0.05;
    let outer = ids(&cs, |c| c.closed && c.depth == 0);
    let pocket = ids(&cs, |c| c.closed && near(bb(c).min.x, 20.0) && near(bb(c).max.x, 140.0));
    let island_c = ids(&cs, |c| circ_d(c, 20.0));
    let island_r = ids(&cs, |c| c.closed && near(bb(c).min.x, 85.0) && near(bb(c).max.x, 125.0));
    let window = ids(&cs, |c| c.closed && near(bb(c).min.x, 97.0) && near(bb(c).max.x, 113.0));
    let cores = ids(&cs, |c| circ_d(c, 6.8));
    let text = ids(&cs, |c| !c.closed);
    assert_eq!((outer.len(), pocket.len(), island_c.len(), island_r.len(), window.len(), cores.len(), text.len()), (1, 1, 1, 1, 1, 6, 9));
    let tools = tools_with(&[(6, "HSS-Bohrer Ø6,8 (M8)", ToolKind::Bohrer, 6.8), (7, "Gewindefräser Ø5 Einzahn", ToolKind::Gewindefraeser, 5.0)]);
    let mut pk = pocket.clone();
    pk.extend(island_c);
    pk.extend(island_r);
    let mut o_drill = op(OpKind::Bohren, 6, cores.clone(), "Kernlöcher M8", 12.5);
    o_drill.peck = 3.0;
    let mut o_thr = op(OpKind::GewindeInnen, 7, cores, "", 11.0);
    set_thread(&mut o_thr, 6.8, true);
    let mut o_out = op(OpKind::KonturAussen, 2, outer, "Außenkontur mit Haltestegen", 12.5);
    o_out.tabs = true;
    o_out.tab_count = 6;
    let ops = vec![
        o_drill,
        o_thr,
        Operation { insel: Some(true), ..op(OpKind::Tasche, 2, pk, "Tasche mit zwei Inseln", 3.0) },
        op(OpKind::KonturInnen, 1, window, "Fenster in der Insel (durch)", 12.5),
        op(OpKind::AufLinie, 4, text, "Schriftzug SPANCAM", 0.2),
        o_out,
    ];
    let p = Project { contours: cs, ops, tools, settings: Settings::default(), source_name: "fraesteil_gehaeusedeckel".into(), sketch: None, ..Default::default() };
    // Inseln werden umfahren, nicht ausgeräumt
    let prog = generate(&p);
    let mut cur = None;
    for m in &prog.moves {
        match m {
            Mv::OpStart(k) => cur = Some(*k),
            Mv::Feed { to, .. } | Mv::Arc { to, .. } if cur == Some(2) && to.z < -0.01 => {
                let q = P::new(to.x, to.y);
                assert!(q.dist(P::new(45.0, 50.0)) > 10.0 + 2.9, "Tasche fräst in die runde Insel: {:?}", q);
                assert!(!(q.x > 86.0 && q.x < 124.0 && q.y > 33.0 && q.y < 67.0), "Tasche fräst in die eckige Insel: {:?}", q);
            }
            _ => {}
        }
    }
    check_and_write_mill(&p, "fraesteil_gehaeusedeckel", Some(&dxf));
}

/// Zahnscheibe: Zahnkontur außen, Mittelbohrung mit Passfedernut, Ringnut, Lochkreise Ø10 (Helix) und Ø5 (Bohren)
#[test]
fn example_zahnscheibe() {
    use std::f64::consts::PI;
    let (cx, cy) = (65.0, 65.0);
    let at = |r: f64, a: f64| P::new(cx + r * a.cos(), cy + r * a.sin());
    let mut gear = Vec::new();
    let z = 24;
    let pitch = 2.0 * PI / z as f64;
    for k in 0..z {
        let a0 = k as f64 * pitch;
        gear.push(at(52.0, a0));
        gear.push(at(60.0, a0 + 0.15 * pitch));
        gear.push(at(60.0, a0 + 0.45 * pitch));
        gear.push(at(52.0, a0 + 0.6 * pitch));
    }
    // Mittelbohrung Ø25 mit Passfedernut 8 breit, Nutgrund 15,8 über Mitte
    let rb = 12.5f64;
    let ak = (4.0f64).atan2((rb * rb - 16.0).sqrt()); // halber Winkel der Nutöffnung (von oben gemessen)
    let mut key = vec![P::new(cx + 4.0, cy + (rb * rb - 16.0).sqrt())];
    let n = 72;
    for k in 1..n {
        let a = PI / 2.0 - ak - (2.0 * PI - 2.0 * ak) * k as f64 / n as f64;
        key.push(at(rb, a));
    }
    key.push(P::new(cx - 4.0, cy + (rb * rb - 16.0).sqrt()));
    key.push(P::new(cx - 4.0, cy + 15.8));
    key.push(P::new(cx + 4.0, cy + 15.8));
    let mut dxf = String::from("0\nSECTION\n2\nENTITIES\n");
    dxf_poly(&mut dxf, &gear, true);
    dxf_poly(&mut dxf, &key, true);
    dxf_circle(&mut dxf, cx, cy, 50.0);
    dxf_circle(&mut dxf, cx, cy, 38.0);
    for k in 0..6 {
        let a = k as f64 * PI / 3.0;
        let q = at(33.0, a);
        dxf_circle(&mut dxf, q.x, q.y, 10.0);
        let q = at(45.0, a + PI / 6.0);
        dxf_circle(&mut dxf, q.x, q.y, 5.0);
    }
    dxf += "0\nENDSEC\n0\nEOF\n";
    let raw = dxf::parse_dxf(&dxf, 0.002).unwrap();
    let cs = build_contours(raw, 0.02);
    let outer = ids(&cs, |c| c.closed && c.depth == 0);
    let keyway = ids(&cs, |c| c.closed && c.circle.is_none() && c.depth > 0);
    let ring_o = ids(&cs, |c| circ_d(c, 50.0));
    let ring_i = ids(&cs, |c| circ_d(c, 38.0));
    let h10 = ids(&cs, |c| circ_d(c, 10.0));
    let h5 = ids(&cs, |c| circ_d(c, 5.0));
    assert_eq!((outer.len(), keyway.len(), ring_o.len(), ring_i.len(), h10.len(), h5.len()), (1, 1, 1, 1, 6, 6));
    let mut ring = ring_o.clone();
    ring.extend(ring_i);
    let mut o_out = op(OpKind::KonturAussen, 1, outer, "Zahnkontur mit Haltestegen", 10.5);
    o_out.tabs = true;
    o_out.tab_count = 6;
    o_out.tab_width = 3.0;
    let mut o_drill = op(OpKind::Bohren, 3, h5, "Lochkreis Ø5 bohren", 10.5);
    o_drill.peck = 2.5;
    let ops = vec![
        o_drill,
        op(OpKind::KonturInnen, 1, h10, "Lochkreis Ø10 (Helix)", 10.5),
        Operation { insel: Some(true), ..op(OpKind::Tasche, 1, ring, "Ringnut 6 breit", 2.0) },
        op(OpKind::KonturInnen, 1, keyway, "Mittelbohrung mit Passfedernut", 10.5),
        o_out,
    ];
    let p = Project { contours: cs, ops, tools: default_tools(), settings: Settings::default(), source_name: "fraesteil_zahnscheibe".into(), sketch: None, ..Default::default() };
    check_and_write_mill(&p, "fraesteil_zahnscheibe", Some(&dxf));
}

// ---------------------------------------------------------------------------
// Estlcam-Optionen: Räumstrategie, Eintauchen, Schlichtbahn, Ecken, Wirbelfräsen, Startpunkt, Stege
// ---------------------------------------------------------------------------

fn simulate_all(p: &Project, prog: &Program, bb: BBox, bottom: f64) -> HeightMap {
    let (segs, total) = timed(&prog.moves, P3::new(0.0, 0.0, p.settings.safe_z), p.settings.rapid_feed);
    let mut hm = HeightMap::with_res(bb, 0.0, bottom, 500.0);
    hm.advance(&segs, total + 1.0);
    hm
}

fn hm_cells(hm: &HeightMap) -> impl Iterator<Item = (P, f64)> + '_ {
    (0..hm.ny).flat_map(move |j| (0..hm.nx).map(move |i| (P::new(hm.x0 + (i as f64 + 0.5) * hm.cell, hm.y0 + (j as f64 + 0.5) * hm.cell), hm.h[j * hm.nx + i] as f64)))
}

fn op_segs(prog: &Program, oi: usize) -> Vec<PreviewSeg> {
    let (segs, _, _) = preview(&prog.moves, P3::new(0.0, 0.0, 5.0));
    segs.into_iter().filter(|s| s.op == Some(oi) && !s.rapid).collect()
}

fn pocket_project(strategy: PocketStrategy, entry: Entry, corners: bool, finish: bool) -> Project {
    let mut contours = vec![rect(0.0, 0.0, 40.0, 30.0), circ(26.0, 15.0, 8.0)];
    analyze_nesting(&mut contours);
    let mut o = Operation::new(OpKind::Tasche, 2, vec![0, 1]);
    o.insel = Some(true);
    o.depth = 4.0;
    o.stepdown = 2.0;
    o.strategy = strategy;
    o.line_angle = 30.0;
    o.entry = entry;
    o.corners = corners;
    o.finish_pass = finish;
    o.finish_allow = 0.3;
    Project { contours, ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() }
}

#[test]
fn pocket_strategies_clear_everything() {
    for strategy in [PocketStrategy::Konturparallel, PocketStrategy::Zeilen] {
        for entry in [Entry::Helix, Entry::Rampe, Entry::Senkrecht] {
            for (corners, finish) in [(false, false), (true, true)] {
                let p = pocket_project(strategy, entry, corners, finish);
                let prog = generate(&p);
                let tag = format!("{:?}/{:?}/Ecken {}/Schlichten {}", strategy, entry, corners, finish);
                assert!(prog.errors.is_empty(), "{}: {:?}", tag, prog.errors);
                let r = p.tools.iter().find(|t| t.id == 2).unwrap().diameter / 2.0;
                let region = vec![p.contours[0].pts.clone(), p.contours[1].pts.clone()];
                let idx = EdgeIndex::new(&region, 1.0);
                let corner_pts = &p.contours[0].pts;
                // keine Verletzung der Wände (außer gewollt an den freigestellten Ecken)
                for s in op_segs(&prog, 0) {
                    for k in 0..=4 {
                        let q = s.a.xy().lerp(s.b.xy(), k as f64 / 4.0);
                        let z = s.a.z + (s.b.z - s.a.z) * k as f64 / 4.0;
                        assert!(z >= -4.0 - 1e-6, "{}: zu tief", tag);
                        if z >= 0.0 {
                            continue;
                        }
                        let near_corner = corners && corner_pts.iter().any(|c| c.dist(q) < r * 1.5);
                        assert!(idx.inside(q), "{}: außerhalb {:?}", tag, q);
                        assert!(near_corner || idx.min_dist(q) >= r - 0.003, "{}: Kollision {:?} d={}", tag, q, idx.min_dist(q));
                    }
                }
                // Helix wirklich verwendet
                if entry == Entry::Helix {
                    assert!(prog.moves.iter().any(|m| matches!(m, Mv::Arc { .. })), "{}: keine Helix", tag);
                }
                // alles ausgeräumt, Insel steht noch
                let bb = BBox { min: P::new(-2.0, -2.0), max: P::new(42.0, 32.0) };
                let hm = simulate_all(&p, &prog, bb, -5.0);
                let island_c = P::new(26.0, 15.0);
                let mut bad = 0;
                let mut n = 0;
                for (q, h) in hm_cells(&hm) {
                    let in_island = q.dist(island_c) < 4.0;
                    if in_island {
                        if q.dist(island_c) < 3.8 {
                            assert!(h > -0.01, "{}: Insel angefräst bei {:?} h={}", tag, q, h);
                        }
                        continue;
                    }
                    if !idx.inside(q) || idx.min_dist(q) < 0.15 {
                        continue;
                    }
                    // Ecken ohne Freistellung bleiben rund (Radius r)
                    let in_corner = corner_pts.iter().any(|c| c.dist(q) < r * 1.5);
                    if in_corner && !corners {
                        continue;
                    }
                    n += 1;
                    if h > -4.0 + 0.02 {
                        bad += 1;
                    }
                }
                assert!(n > 1000);
                assert!(bad == 0, "{}: {} von {} Zellen nicht ausgeräumt", tag, bad, n);
            }
        }
    }
}

#[test]
fn zigzag_is_one_chain_in_rectangle() {
    let p = pocket_project(PocketStrategy::Zeilen, Entry::Rampe, false, false);
    let mut p = p;
    p.contours.truncate(1);
    p.contours[0].parent = None;
    p.ops[0].contours = vec![0];
    p.ops[0].line_angle = 0.0;
    p.ops[0].stepdown = 4.0;
    let prog = generate(&p);
    // eine Ebene: genau ein Eintauchen (Rampe) und kein Abheben zwischen den Zeilen
    let rapids_in = prog.moves.iter().skip_while(|m| !matches!(m, Mv::OpStart(_))).filter(|m| matches!(m, Mv::Rapid(q) if q.z < 1.0)).count();
    assert!(rapids_in <= 1, "Zick-Zack sollte zusammenhängend sein ({} Eilgänge unten)", rapids_in);
}

#[test]
fn contour_trochoidal_finish_tabs_start() {
    let contours = vec![rect(0.0, 0.0, 50.0, 30.0)];
    let mut o = Operation::new(OpKind::KonturAussen, 2, vec![0]);
    o.depth = 6.0;
    o.troch = true;
    o.troch_width = 10.0;
    o.troch_step = 12.0;
    o.finish_pass = true;
    o.finish_allow = 0.2;
    o.tabs = true;
    o.tab_tri = true;
    o.tab_count = 4;
    o.tab_width = 6.0;
    o.tab_height = 2.0;
    o.corners = true;
    o.start_pt = Some(P::new(52.0, 15.0));
    let p = Project { contours, ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
    let prog = generate(&p);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    let r = 3.0;
    let region = vec![p.contours[0].pts.clone()];
    let idx = EdgeIndex::new(&region, 1.0);
    let segs = op_segs(&prog, 0);
    // erster Schnitt in der Nähe des Startpunkts
    let first = segs.iter().find(|s| s.b.z < 0.0).unwrap();
    assert!(first.a.xy().dist(P::new(52.0, 15.0)) < 12.0, "Startpunkt nicht beachtet: {:?}", first.a);
    for s in &segs {
        let q = s.b.xy();
        if s.b.z < 0.0 {
            assert!(!idx.inside(q), "innen {:?}", q);
            assert!(idx.min_dist(q) >= r - 0.003, "Kollision {:?}", q);
        }
    }
    // Nut ausgeräumt (außerhalb der Stege), Stege stehen
    let bb = BBox { min: P::new(-15.0, -15.0), max: P::new(65.0, 45.0) };
    let hm = simulate_all(&p, &prog, bb, -7.0);
    let mut cut = 0;
    let mut tab = 0;
    for (q, h) in hm_cells(&hm) {
        if idx.inside(q) {
            assert!(h > -0.01, "Teil angefräst {:?}", q);
            continue;
        }
        let d = idx.min_dist(q);
        if d > 0.15 && d < 3.5 {
            if h < -6.0 + 0.02 {
                cut += 1;
            } else if h > -6.0 + 0.5 {
                tab += 1;
            }
        }
    }
    println!("Nut {} Zellen, Steg {} Zellen", cut, tab);
    assert!(cut > 5000);
    assert!(tab > 100, "keine Haltestege");
}

#[test]
fn trochoidal_slot_on_line() {
    let line = Contour { pts: vec![P::new(0.0, 0.0), P::new(40.0, 0.0), P::new(40.0, 20.0)], closed: false, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let mut o = Operation::new(OpKind::AufLinie, 2, vec![0]);
    o.depth = 5.0;
    o.troch = true;
    o.troch_width = 9.0;
    let p = Project { contours: vec![line], ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
    let prog = generate(&p);
    assert!(prog.errors.is_empty());
    let bb = BBox { min: P::new(-8.0, -8.0), max: P::new(48.0, 28.0) };
    let hm = simulate_all(&p, &prog, bb, -6.0);
    for (q, h) in hm_cells(&hm) {
        let d = dist_point_seg(q, P::new(0.0, 0.0), P::new(40.0, 0.0)).min(dist_point_seg(q, P::new(40.0, 0.0), P::new(40.0, 20.0)));
        if d < 4.3 {
            assert!(h < -5.0 + 0.02, "Nut nicht ausgeräumt bei {:?} (h={})", q, h);
        }
        if d > 4.7 {
            assert!(h > -0.01, "Nut zu breit bei {:?}", q);
        }
    }
}

/// Alle Fräs-Beispiele im Ordner Testdateien/ laden und ohne Fehler berechnen
#[test]
fn all_mill_examples_load() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Testdateien");
    let mut n = 0;
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    if let Ok(x) = std::env::var("EXTRA_FCAM") {
        paths.push(x.into());
        n -= 1;
    }
    for path in paths {
        if path.extension().and_then(|x| x.to_str()) != Some("fcam") {
            continue;
        }
        let txt = std::fs::read_to_string(&path).unwrap();
        let p: Project = serde_json::from_str(&txt).unwrap_or_else(|err| panic!("{}: {}", path.display(), err));
        let prog = generate(&p);
        assert!(prog.errors.is_empty(), "{}: {:?}", path.display(), prog.errors);
        let out = gcode::write(&prog.moves, &p.settings, "x");
        assert!(gcode::parse(&out.files[0].1).errors.is_empty());
        println!("{}: {} Sätze, Hinweise {:?}", path.display(), prog.moves.len(), prog.warnings);
        n += 1;
    }
    assert!(n >= 5);
}

#[test]
fn pocket_new_strategies_clear_everything() {
    for strategy in [PocketStrategy::ZeilenEinseitig, PocketStrategy::Wirbel, PocketStrategy::Spirale, PocketStrategy::Adaptiv, PocketStrategy::AdaptivSpeed] {
        for (corners, finish) in [(false, false), (true, true)] {
            let mut p = pocket_project(strategy, Entry::Helix, corners, finish);
            if strategy == PocketStrategy::Wirbel {
                p.ops[0].troch_width = 9.0;
            }
            let prog = generate(&p);
            let tag = format!("{:?}/Ecken {}/Schlichten {}", strategy, corners, finish);
            assert!(prog.errors.is_empty(), "{}: {:?}", tag, prog.errors);
            assert!(prog.warnings.is_empty(), "{}: {:?}", tag, prog.warnings);
            let r = 3.0;
            let region = vec![p.contours[0].pts.clone(), p.contours[1].pts.clone()];
            let idx = EdgeIndex::new(&region, 1.0);
            let corner_pts = &p.contours[0].pts;
            for s in op_segs(&prog, 0) {
                for k in 0..=4 {
                    let q = s.a.xy().lerp(s.b.xy(), k as f64 / 4.0);
                    let z = s.a.z + (s.b.z - s.a.z) * k as f64 / 4.0;
                    if z >= 0.0 {
                        continue;
                    }
                    let near_corner = corners && corner_pts.iter().any(|c| c.dist(q) < r * 1.5);
                    assert!(idx.inside(q), "{}: außerhalb {:?}", tag, q);
                    assert!(near_corner || idx.min_dist(q) >= r - 0.003, "{}: Kollision {:?}", tag, q);
                }
            }
            let bb = BBox { min: P::new(-2.0, -2.0), max: P::new(42.0, 32.0) };
            let hm = simulate_all(&p, &prog, bb, -5.0);
            let mut bad = 0;
            for (q, h) in hm_cells(&hm) {
                if q.dist(P::new(26.0, 15.0)) < 4.0 {
                    if q.dist(P::new(26.0, 15.0)) < 3.8 {
                        assert!(h > -0.01, "{}: Insel angefräst", tag);
                    }
                    continue;
                }
                if !idx.inside(q) || idx.min_dist(q) < 0.15 || (!corners && corner_pts.iter().any(|c| c.dist(q) < r * 1.5)) {
                    continue;
                }
                if h > -4.0 + 0.02 {
                    bad += 1;
                }
            }
            assert!(bad == 0, "{}: {} Zellen nicht ausgeräumt", tag, bad);
        }
    }
}

/// Restmaterial: große Tasche mit Ø6, danach Ø3 nur in den Ecken und engen Stellen
#[test]
fn pocket_rest_material() {
    // Tasche mit schmalem Schlitz (4 mm – passt für Ø6 nicht) und Ecken
    let mut contours = vec![Contour { pts: vec![P::new(0.0, 0.0), P::new(40.0, 0.0), P::new(40.0, 30.0), P::new(24.0, 30.0), P::new(24.0, 45.0), P::new(20.0, 45.0), P::new(20.0, 30.0), P::new(0.0, 30.0)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None }];
    analyze_nesting(&mut contours);
    let mut big = Operation::new(OpKind::Tasche, 2, vec![0]);
    big.depth = 4.0;
    big.stepdown = 2.0;
    let mut small = Operation::new(OpKind::Tasche, 1, vec![0]);
    small.depth = 4.0;
    small.stepdown = 1.0;
    small.rest_tool = 2;
    let p = Project { contours, ops: vec![big, small], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
    let prog = generate(&p);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    assert!(prog.warnings.is_empty(), "{:?}", prog.warnings);
    let region = vec![p.contours[0].pts.clone()];
    let idx = EdgeIndex::new(&region, 1.0);
    // kleiner Fräser fräst nur wenig (Ecken + Schlitz), nie in der Mitte der großen Fläche
    let len_small: f64 = op_segs(&prog, 1).iter().filter(|s| s.b.z < 0.0).map(|s| s.a.xy().dist(s.b.xy())).sum();
    let len_big: f64 = op_segs(&prog, 0).iter().filter(|s| s.b.z < 0.0).map(|s| s.a.xy().dist(s.b.xy())).sum();
    println!("Weg groß {:.0} mm, Restmaterial {:.0} mm", len_big, len_small);
    for s in op_segs(&prog, 1).iter().filter(|s| s.b.z < 0.0) {
        let q = s.b.xy();
        assert!(idx.min_dist(q) >= 1.5 - 0.003, "Rest-Fräser verletzt die Wand {:?}", q);
        assert!(!(q.x > 8.0 && q.x < 32.0 && q.y > 6.0 && q.y < 24.0), "Rest-Fräser mitten in der Fläche {:?}", q);
    }
    let bb = BBox { min: P::new(-2.0, -2.0), max: P::new(42.0, 47.0) };
    let hm = simulate_all(&p, &prog, bb, -5.0);
    let corners = [P::new(0.0, 0.0), P::new(40.0, 0.0), P::new(40.0, 30.0), P::new(0.0, 30.0), P::new(24.0, 45.0), P::new(20.0, 45.0)];
    let mut bad = 0;
    for (q, h) in hm_cells(&hm) {
        if !idx.inside(q) || idx.min_dist(q) < 0.15 || corners.iter().any(|c| c.dist(q) < 1.5 * 1.5) {
            continue;
        }
        if h > -4.0 + 0.02 {
            bad += 1;
        }
    }
    assert!(bad == 0, "{} Zellen Restmaterial geblieben", bad);
}

#[test]
fn circle_pocket_like_estlcam() {
    let contours = vec![circ(0.0, 0.0, 20.0), circ(40.0, 0.0, 8.0)];
    for finish in [false, true] {
        let mut o = Operation::new(OpKind::Kreistasche, 2, vec![0, 1]);
        o.depth = 6.0;
        o.finish_pass = finish;
        let p = Project { contours: contours.clone(), ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
        let prog = generate(&p);
        assert!(prog.errors.is_empty() && prog.warnings.is_empty(), "{:?} {:?}", prog.errors, prog.warnings);
        assert!(prog.moves.iter().filter(|m| matches!(m, Mv::Arc { .. })).count() > 10, "keine Kreisbahnen");
        let bb = BBox { min: P::new(-12.0, -12.0), max: P::new(46.0, 12.0) };
        let hm = simulate_all(&p, &prog, bb, -7.0);
        for (q, h) in hm_cells(&hm) {
            let (d1, d2) = (q.dist(P::new(0.0, 0.0)), q.dist(P::new(40.0, 0.0)));
            if d1 < 9.85 || d2 < 3.85 {
                assert!(h < -6.0 + 0.02, "Schlichten {}: nicht ausgeräumt bei {:?} h={}", finish, q, h);
            }
            if d1 > 10.1 && d2 > 4.1 {
                assert!(h > -0.01, "zu groß bei {:?}", q);
            }
        }
    }
}

#[test]
fn chamfer_outside_and_inside() {
    let mut contours = vec![rect(0.0, 0.0, 40.0, 30.0), circ(20.0, 15.0, 12.0)];
    analyze_nesting(&mut contours);
    let mut o = Operation::new(OpKind::Fase, 10, vec![0, 1]);
    o.chamfer = 1.0;
    let p = Project { contours, ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
    let prog = generate(&p);
    assert!(prog.errors.is_empty() && prog.warnings.is_empty(), "{:?} {:?}", prog.errors, prog.warnings);
    let bb = BBox { min: P::new(-8.0, -8.0), max: P::new(48.0, 38.0) };
    let hm = simulate_all(&p, &prog, bb, -3.0);
    let region = vec![p.contours[0].pts.clone()];
    let idx = EdgeIndex::new(&region, 1.0);
    let mut checked = 0;
    for (q, h) in hm_cells(&hm) {
        // Abstand in das Material hinein: außen am Rechteck bzw. am Loch
        let u = if q.dist(P::new(20.0, 15.0)) < 12.0 { q.dist(P::new(20.0, 15.0)) - 6.0 } else if idx.inside(q) { idx.min_dist(q) } else { continue };
        if u < 0.0 {
            continue;
        }
        // 90°-Fase 1 mm: Höhe = −(1 − u) im Bereich der Fase, außerhalb unberührt
        if u > 1.1 {
            assert!(h > -0.01, "Material zu weit weg angefast bei {:?} (u={:.2}, h={:.2})", q, u, h);
        } else if u > 0.1 && u < 0.9 && corner_free(q) {
            assert!((h + (1.0 - u)).abs() < 0.12, "Fase falsch bei {:?}: u={:.2} h={:.2}", q, u, h);
            checked += 1;
        }
    }
    assert!(checked > 100);
}

fn corner_free(q: P) -> bool {
    [P::new(0.0, 0.0), P::new(40.0, 0.0), P::new(40.0, 30.0), P::new(0.0, 30.0)].iter().all(|c| c.dist(q) > 2.0)
}

/// Ecken räumen seitlich (T-Bone): Ausbuchtung nur in einer Richtung
#[test]
fn corners_tbone_direction() {
    for style in [CornerStyle::X, CornerStyle::Y, CornerStyle::Diagonal] {
        let contours = vec![rect(0.0, 0.0, 30.0, 20.0)];
        let mut o = Operation::new(OpKind::Tasche, 2, vec![0]);
        o.depth = 3.0;
        o.stepdown = 3.0;
        o.corners = true;
        o.corner_style = style;
        let p = Project { contours, ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
        let prog = generate(&p);
        assert!(prog.errors.is_empty() && prog.warnings.is_empty(), "{:?} {:?}", prog.errors, prog.warnings);
        let bb = BBox { min: P::new(-5.0, -5.0), max: P::new(35.0, 25.0) };
        let hm = simulate_all(&p, &prog, bb, -4.0);
        let at = |x: f64, y: f64| -> f64 {
            let i = ((x - hm.x0) / hm.cell) as usize;
            let j = ((y - hm.y0) / hm.cell) as usize;
            hm.h[j * hm.nx + i] as f64
        };
        // Ecke selbst ist bei allen Arten ausgeräumt
        for (cx, cy, sx, sy) in [(0.0, 0.0, 1.0, 1.0), (30.0, 0.0, -1.0, 1.0), (30.0, 20.0, -1.0, -1.0), (0.0, 20.0, 1.0, -1.0)] {
            assert!(at(cx + sx * 0.15, cy + sy * 0.15) < -2.98, "{:?}: Ecke ({},{}) nicht geräumt", style, cx, cy);
            // Ausbuchtung außerhalb der Tasche: X-Art in X-Richtung (neben der Ecke in der Seitenwand), Y-Art in Y-Richtung
            let in_x = at(cx - sx * 1.5, cy + sy * 3.0) < -2.98;
            let in_y = at(cx + sx * 3.0, cy - sy * 1.5) < -2.98;
            match style {
                CornerStyle::X => assert!(in_x && !in_y, "X: Ausbuchtung falsch an ({},{}) x={} y={}", cx, cy, in_x, in_y),
                CornerStyle::Y => assert!(in_y && !in_x, "Y: Ausbuchtung falsch an ({},{}) x={} y={}", cx, cy, in_x, in_y),
                _ => assert!(!in_x && !in_y, "diagonal: zu weit ausgebuchtet an ({},{})", cx, cy),
            }
        }
    }
}

/// Grenzwerte des Werkzeugs: Zustellung, Eintauchwinkel, Vorschub und Drehzahl werden begrenzt (mit Hinweis)
#[test]
fn tool_limits_are_enforced() {
    let contours = vec![rect(0.0, 0.0, 30.0, 20.0)];
    let mut tools = default_tools();
    {
        let t = tools.iter_mut().find(|t| t.id == 2).unwrap();
        t.max_stepdown = 2.0;
        t.max_ramp = 10.0;
        t.max_feed = 800.0;
        t.max_rpm = 12000.0;
    }
    let mut o = Operation::new(OpKind::Tasche, 2, vec![0]);
    o.depth = 6.0;
    o.stepdown = 30.0; // Tippfehler
    o.entry = Entry::Senkrecht;
    o.ramp_angle = 45.0;
    let p = Project { contours, ops: vec![o], tools, settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
    let prog = generate(&p);
    assert!(prog.errors.is_empty(), "{:?}", prog.errors);
    let w = prog.warnings.join(" | ");
    assert!(w.contains("Zustellung 30 mm") && w.contains("senkrecht") && w.contains("Vorschub") && w.contains("Drehzahl"), "{}", w);
    // Tiefenstufen höchstens 2 mm, Vorschub höchstens 800, Drehzahl höchstens 12000
    let mut levels: Vec<f64> = Vec::new();
    for m in &prog.moves {
        match m {
            Mv::Feed { to, f } | Mv::Arc { to, f, .. } => {
                assert!(*f <= 800.0 + 1e-9, "Vorschub {}", f);
                if to.z < -1e-6 && !levels.iter().any(|l| (l - to.z).abs() < 1e-6) && (to.z * 1e6).round() % 1.0 == 0.0 {
                    levels.push(to.z);
                }
            }
            Mv::Spindle { rpm, .. } => assert!(*rpm <= 12000.0 + 1e-9),
            _ => {}
        }
    }
    let segs = op_segs(&prog, 0);
    let mut prev_floor = 0.0f64;
    let mut floors: Vec<f64> = segs.iter().filter(|s| (s.a.z - s.b.z).abs() < 1e-9 && s.a.xy().dist(s.b.xy()) > 1.0).map(|s| s.a.z).collect();
    floors.sort_by(|a, b| b.partial_cmp(a).unwrap());
    floors.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    for f in floors {
        assert!(prev_floor - f <= 2.0 + 1e-6, "Zustellung zu groß: {} → {}", prev_floor, f);
        prev_floor = f;
    }
    assert!((prev_floor + 6.0).abs() < 1e-6);
    // Eintauchen: nie steiler als 10°
    for s in &segs {
        let dz = s.a.z - s.b.z;
        let dxy = s.a.xy().dist(s.b.xy());
        // (Absenken um 0,5 mm über der schon geräumten Ebene ist Luft)
        if dz > 0.5 + 1e-6 && s.b.z < -1e-6 && s.a.z < -1e-6 {
            assert!(dz / dxy.max(1e-9) <= (10.0f64).to_radians().tan() + 1e-3, "zu steil eingetaucht: {} mm auf {} mm", dz, dxy);
        }
    }
}

/// Arbeitsbereich: Hinweis wenn zu groß bzw. außerhalb – nichts wird blockiert
#[test]
fn work_area_check() {
    let contours = vec![rect(0.0, 0.0, 100.0, 60.0)];
    let mut o = Operation::new(OpKind::KonturAussen, 2, vec![0]);
    o.depth = 5.0;
    let p = Project { contours, ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
    let prog = generate(&p);
    let (segs, _, _) = preview(&prog.moves, P3::new(0.0, 0.0, p.settings.safe_z));
    let ok = WorkArea { enabled: true, x: 300.0, y: 200.0, z: 80.0, zero: None, ..WorkArea::default() };
    assert!(check_area(&segs, &p, &ok).is_empty());
    let small = WorkArea { enabled: true, x: 90.0, y: 200.0, z: 80.0, zero: None, ..WorkArea::default() };
    let w = check_area(&segs, &p, &small);
    assert!(w.len() == 1 && w[0].contains("in X"), "{:?}", w);
    // Nullpunkt 20 mm vom linken Rand, Teil reicht mit Werkzeug bis X 103+ → bei 120 mm Weg rechts 3+ mm drüber
    let placed = WorkArea { enabled: true, x: 120.0, y: 200.0, z: 80.0, zero: Some(P::new(20.0, 50.0)), ..WorkArea::default() };
    let w = check_area(&segs, &p, &placed);
    assert!(w.iter().any(|x| x.contains("rechts (X+)")), "{:?}", w);
    assert!(!w.iter().any(|x| x.contains("links (X−)")), "{:?}", w);
    let off = WorkArea { enabled: false, ..small };
    assert!(check_area(&segs, &p, &off).is_empty());
}

/// Werkstück-Nullpunkt: Standard links vorne am Teil, umstellbar, Z0 oben oder unten
#[test]
fn zero_point_in_gcode() {
    let contours = vec![rect(10.0, 20.0, 40.0, 30.0)];
    let mut o = Operation::new(OpKind::KonturAussen, 2, vec![0]);
    o.depth = 5.0;
    let mut p = Project { contours, ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
    let range = |p: &Project| {
        let prog = generate(p);
        let (zp, dz) = p.zero_xyz();
        let out = gcode::write(&shift_moves(&prog.moves, zp, dz), &p.settings, "t");
        let parsed = gcode::parse(&out.files[0].1);
        let mut r = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY);
        for s in parsed.segs.iter().filter(|s| !s.rapid) {
            for q in [s.a, s.b] {
                r = (r.0.min(q.x), r.1.max(q.x), r.2.min(q.y), r.3.max(q.y), r.4.min(q.z));
            }
        }
        r
    };
    // Standard: links vorne → Bahn außen herum von −3 bis 43 bzw. −3 bis 33
    let r = range(&p);
    assert!((r.0 + 3.0).abs() < 0.01 && (r.1 - 43.0).abs() < 0.01 && (r.2 + 3.0).abs() < 0.01 && (r.3 - 33.0).abs() < 0.01, "{:?}", r);
    assert!((r.4 + 5.0).abs() < 1e-6);
    // rechts hinten
    p.zero.pos = ZeroPos::RechtsHinten;
    let r = range(&p);
    assert!((r.0 + 43.0).abs() < 0.01 && (r.1 - 3.0).abs() < 0.01 && (r.3 - 3.0).abs() < 0.01, "{:?}", r);
    // wie Zeichnung
    p.zero.pos = ZeroPos::Zeichnung;
    let r = range(&p);
    assert!((r.0 - 7.0).abs() < 0.01 && (r.2 - 17.0).abs() < 0.01, "{:?}", r);
    // Z0 unten: tiefster Punkt = 0
    p.zero.bottom = true;
    let r = range(&p);
    assert!(r.4.abs() < 1e-6, "{:?}", r);
    p.zero.thickness = 8.0;
    let r = range(&p);
    assert!((r.4 - 3.0).abs() < 1e-6, "{:?}", r);
}

/// Alle Frästeile als Estlcam-Programm: Vorgaben des Herstellers eingehalten und gleicher Fräsweg wie für grblHAL
#[test]
fn estlcam_output_valid_and_same_path() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Testdateien");
    let mut n = 0;
    for path in std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "fcam")) {
        let p: Project = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let prog = generate(&p);
        let mut s = p.settings.clone();
        s.tool_change = ToolChangeMode::M6;
        s.target = Target::GrblHal;
        let a = gcode::write(&prog.moves, &s, "x");
        s.target = Target::Estlcam;
        let b = gcode::write(&prog.moves, &s, "x");
        assert_eq!(b.files.len(), 1);
        let bad = super::estlcam::check(&b.files[0].1);
        assert!(bad.is_empty(), "{}: {:?}", path.display(), &bad[..bad.len().min(5)]);
        let (pa, pb) = (gcode::parse(&a.files[0].1), gcode::parse(&b.files[0].1));
        // gleiche Länge von Eilgang und Fräsweg, gleicher Endpunkt
        let len = |segs: &Vec<PreviewSeg>, rapid: bool| segs.iter().filter(|q| q.rapid == rapid).map(|q| q.a.dist(q.b)).sum::<f64>();
        for r in [false, true] {
            let (la, lb) = (len(&pa.segs, r), len(&pb.segs, r));
            assert!((la - lb).abs() < 0.002 * la.max(10.0), "{}: Eilgang {}: {} / {}", path.display(), r, la, lb);
        }
        let zmin = |segs: &Vec<PreviewSeg>| segs.iter().map(|q| q.b.z).fold(f64::INFINITY, f64::min);
        assert!((zmin(&pa.segs) - zmin(&pb.segs)).abs() < 1e-3);
        let (ea, eb) = (pa.segs.last().unwrap().b, pb.segs.last().unwrap().b);
        assert!(ea.dist(eb) < 1e-3);
        n += 1;
    }
    assert!(n >= 4);
    // Lufttest-Datei ebenfalls
    let t = std::fs::read_to_string(dir.join("estlcam_lufttest.nc")).unwrap();
    assert!(super::estlcam::check(&t).is_empty(), "{:?}", super::estlcam::check(&t));
    // Fehler werden erkannt
    for bad in ["G4 P2", "G00 X1 G01 Y2", "X5 Y5", "M30", "G00 X0 Y0\nG02 X0 Y0 I5 J0", "G02 X1 Y1 R5"] {
        assert!(!super::estlcam::check(bad).is_empty(), "{}", bad);
    }
}

#[test]
fn estlcam_find_and_numbering() {
    let t = std::env::temp_dir().join(format!("chiply_est_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    for d in ["Estlcam11", "Estlcam12", "Anderes"] {
        std::fs::create_dir_all(t.join(d)).unwrap();
    }
    for f in ["Estlcam11/Estlcam11_CNC.exe", "Estlcam12/Estlcam12_CAM.exe", "Estlcam12/Estlcam12_CNC.exe", "Estlcam12/Uninstall.exe"] {
        std::fs::write(t.join(f), "").unwrap();
    }
    assert!(super::estlcam::find_exe(&[t.clone()]).unwrap().ends_with("Estlcam12_CNC.exe"));
    let a = super::estlcam::write_numbered(&t, "Teil: 1/2", "a").unwrap();
    let b = super::estlcam::write_numbered(&t, "Teil: 1/2", "b").unwrap();
    assert_ne!(a, b);
    assert_eq!(std::fs::read_to_string(a).unwrap(), "a");
    let _ = std::fs::remove_dir_all(&t);
}

// ---------------------------------------------------------------------------
// Räumen ohne Umwege, Eintauchen, Laufweg
// ---------------------------------------------------------------------------

/// Eilgänge dürfen nie durch stehendes Material führen; liefert (Abheben, größter Eingriff in Grad beim adaptiven Räumen)
fn check_rapids(p: &Project, prog: &Program, bb: BBox, tag: &str) -> u32 {
    let (segs, _) = timed(&prog.moves, P3::new(0.0, 0.0, p.settings.safe_z), p.settings.rapid_feed);
    let mut hm = HeightMap::with_res(bb, 0.0, -30.0, 400.0);
    let mut lifts = 0;
    for s in &segs {
        if s.rapid {
            if s.b.z > s.a.z + 1e-6 {
                lifts += 1;
            }
            let r = s.tool.as_ref().map_or(1.0, |t| t.diameter / 2.0) - 2.0 * hm.cell;
            let n = (s.a.dist(s.b) / 0.5).ceil().max(1.0) as usize;
            for k in 0..=n {
                let t = k as f64 / n as f64;
                let q = P3::new(s.a.x + (s.b.x - s.a.x) * t, s.a.y + (s.b.y - s.a.y) * t, s.a.z + (s.b.z - s.a.z) * t);
                if q.z >= 0.0 {
                    continue;
                }
                for a in 0..16 {
                    for f in [0.5, 1.0] {
                        let c = P::polar(q.xy(), r * f, a as f64 * std::f64::consts::PI / 8.0);
                        let (i, j) = (((c.x - hm.x0) / hm.cell) as usize, ((c.y - hm.y0) / hm.cell) as usize);
                        if i < hm.nx && j < hm.ny {
                            assert!(hm.h[j * hm.nx + i] as f64 <= q.z + 0.05, "{}: Eilgang durch Material bei {:?} (Höhe {})", tag, q, hm.h[j * hm.nx + i]);
                        }
                    }
                }
            }
        }
        hm.done_until = s.t0;
        hm.advance(std::slice::from_ref(s), s.t0 + s.dur);
    }
    lifts
}

/// Form mit Armen, Schlitz und zwei Inseln
fn hard_pocket(strategy: PocketStrategy, entry: Entry) -> Project {
    let l = vec![P::new(0.0, 0.0), P::new(80.0, 0.0), P::new(80.0, 25.0), P::new(45.0, 25.0), P::new(45.0, 34.0), P::new(80.0, 34.0), P::new(80.0, 60.0), P::new(0.0, 60.0), P::new(0.0, 40.0), P::new(20.0, 38.0), P::new(20.0, 22.0), P::new(0.0, 20.0)];
    let mut contours = vec![Contour { pts: l, closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None }, circ(64.0, 12.0, 9.0), rect(56.0, 42.0, 10.0, 9.0)];
    analyze_nesting(&mut contours);
    let mut o = Operation::new(OpKind::Tasche, 2, vec![0]);
    o.insel = Some(true);
    o.islands = vec![1, 2];
    o.depth = 4.0;
    o.stepdown = 2.0;
    o.strategy = strategy;
    o.entry = entry;
    if strategy == PocketStrategy::Wirbel {
        o.troch_width = 8.0;
    }
    Project { contours, ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() }
}

#[test]
fn pockets_stay_down_and_never_rapid_into_material() {
    let bb = BBox { min: P::new(-2.0, -2.0), max: P::new(82.0, 62.0) };
    for st in PocketStrategy::ALL {
        for en in [Entry::Senkrecht, Entry::Rampe, Entry::Helix] {
            let p = hard_pocket(st, en);
            let prog = generate(&p);
            let tag = format!("{:?}/{:?}", st, en);
            assert!(prog.errors.is_empty(), "{} {:?}", tag, prog.errors);
            let lifts = check_rapids(&p, &prog, bb, &tag);
            println!("{}: {}x abheben", tag, lifts);
            // Wände, Inseln und vollständig geräumt
            let region: Vec<Vec<P>> = p.contours.iter().map(|c| c.pts.clone()).collect();
            let idx = EdgeIndex::new(&region, 1.0);
            for s in op_segs(&prog, 0) {
                for k in 0..=4 {
                    let q = s.a.xy().lerp(s.b.xy(), k as f64 / 4.0);
                    if s.a.z + (s.b.z - s.a.z) * k as f64 / 4.0 < 0.0 {
                        assert!(idx.inside(q) && idx.min_dist(q) >= 3.0 - 0.005, "{}: Wand verletzt bei {:?} ({})", tag, q, idx.min_dist(q));
                    }
                }
            }
            let hm = simulate_all(&p, &prog, bb, -5.0);
            let reach = offset_region(&region, 3.0, 0.005);
            let ridx = EdgeIndex::new(&reach, 1.0);
            let bad = hm_cells(&hm).filter(|(q, h)| (ridx.inside(*q) || ridx.min_dist(*q) < 2.8) && idx.inside(*q) && *h > -3.98).count();
            assert!(bad == 0, "{}: {} Zellen stehen geblieben", tag, bad);
        }
    }
}

/// hinter einem Haltesteg nicht mehr senkrecht mit vollem Vorschub eintauchen
#[test]
fn no_fast_vertical_plunge() {
    for tri in [false, true] {
        for en in [Entry::Rampe, Entry::Senkrecht] {
            let mut p = project();
            p.ops = vec![Operation::new(OpKind::KonturAussen, 2, vec![0])];
            p.ops[0].depth = 6.0;
            p.ops[0].tabs = true;
            p.ops[0].tab_tri = tri;
            p.ops[0].entry = en;
            let t = p.tool(2).unwrap().clone();
            let prog = generate(&p);
            let mut pos = P3::new(0.0, 0.0, 5.0);
            for m in &prog.moves {
                match m {
                    Mv::Rapid(q) => pos = *q,
                    Mv::Feed { to, f } => {
                        let d = pos.dist(*to);
                        let vz = (pos.z - to.z) / d.max(1e-9) * f;
                        assert!(vz <= t.plunge + 1.0, "Eintauchen mit {:.0} mm/min bei {:?}", vz, to);
                        if en == Entry::Rampe && !tri && pos.z < -0.01 && pos.z - to.z > 0.01 {
                            assert!(pos.xy().dist(to.xy()) > (pos.z - to.z) * 5.0, "steil hinter dem Steg bei {:?}", to);
                        }
                        pos = *to;
                    }
                    _ => {}
                }
            }
            // Stege stehen noch, sonst durchgeschnitten
            let bb = BBox { min: P::new(-8.0, -8.0), max: P::new(108.0, 68.0) };
            let hm = simulate_all(&p, &prog, bb, -7.0);
            let ring: Vec<f64> = hm_cells(&hm).filter(|(q, _)| (q.y + 3.0).abs() < 0.3 && q.x > 0.0 && q.x < 100.0).map(|c| c.1).collect();
            let high = ring.iter().filter(|h| **h > -5.5).count() as f64 / ring.len() as f64;
            assert!(high > 0.005 && high < 0.25, "Anteil Steg {}", high);
        }
    }
}

#[test]
fn pocket_uses_predrilled_hole() {
    let mut p = hard_pocket(PocketStrategy::Konturparallel, Entry::Vorgebohrt);
    p.contours.push(circ(30.0, 30.0, 6.0));
    let mut d = Operation::new(OpKind::Bohren, 20, vec![3]);
    d.depth = 5.0;
    p.tools.push(Tool { id: 20, kind: ToolKind::Bohrer, diameter: 6.5, angle: 118.0, ..Tool::default() });
    p.ops.insert(0, d);
    let prog = generate(&p);
    assert!(prog.warnings.iter().all(|w| !w.contains("vorgebohrt")), "{:?}", prog.warnings);
    let first = op_segs(&prog, 1).into_iter().find(|s| s.b.z < -0.1).unwrap();
    assert!(first.b.xy().dist(P::new(30.0, 30.0)) < 0.01, "{:?}", first.b);
}

#[test]
fn hole_order_is_short_and_grouped() {
    // 3 Lochkreise, auf zwei Bohr-Schritte mit demselben Bohrer verteilt
    let mut cs = Vec::new();
    for (x, y) in [(80.0, 80.0), (300.0, 90.0), (180.0, 230.0)] {
        for i in 0..12 {
            let q = P::polar(P::new(x, y), 45.0, 2.0 * std::f64::consts::PI * i as f64 / 12.0);
            cs.push(circ(q.x, q.y, 6.0));
        }
    }
    let way = |p: &Project| -> f64 {
        let (segs, _, _) = preview(&generate(p).moves, P3::new(0.0, 0.0, 5.0));
        segs.iter().filter(|s| s.rapid).map(|s| s.a.xy().dist(s.b.xy())).sum()
    };
    let mut a = Operation::new(OpKind::Bohren, 3, (0..36).filter(|i| i % 2 == 0).collect());
    let mut b = Operation::new(OpKind::Bohren, 3, (0..36).filter(|i| i % 2 == 1).collect());
    a.depth = 4.0;
    b.depth = 9.0;
    let mut p = Project { contours: cs, ops: vec![a, b], ..project() };
    let short = way(&p);
    p.ops[0].keep_order = true;
    p.ops[1].keep_order = true;
    let sel = way(&p);
    println!("Laufweg optimiert {:.0} mm, Auswahlreihenfolge {:.0} mm", short, sel);
    assert!(short < 0.75 * sel);
    p.ops[0].keep_order = false;
    p.ops[1].keep_order = false;
    // jedes Loch in der eigenen Tiefe
    let prog = generate(&p);
    for (oi, z) in [(0, -4.0), (1, -9.0)] {
        assert_eq!(op_segs(&prog, oi).iter().filter(|s| (s.b.z - z).abs() < 1e-9).count(), 18);
    }
}

#[test]
fn ops_order_saves_tool_changes() {
    let mut p = project();
    // abwechselnd Werkzeug 1 und 3, Außenkontur zuerst
    let mk = |k, t, c: usize| Operation::new(k, t, vec![c]);
    p.ops = vec![mk(OpKind::KonturAussen, 2, 0), mk(OpKind::GewindeInnen, 5, 1), mk(OpKind::Tasche, 1, 2), mk(OpKind::Bohren, 3, 1), mk(OpKind::Tasche, 1, 5), mk(OpKind::Bohren, 3, 3)];
    let o = crate::fraes::laufweg::order_ops(&p);
    let at = |i: usize| o.iter().position(|x| *x == i).unwrap();
    assert_eq!(at(0), 5, "Außenkontur zuletzt: {:?}", o);
    assert!(at(3) < at(1), "Bohren vor Gewinde: {:?}", o);
    let ops: Vec<Operation> = o.iter().map(|&i| p.ops[i].clone()).collect();
    assert_eq!(crate::fraes::laufweg::tool_changes(&ops), 4, "{:?}", o);
}

/// adaptives Räumen: Umschlingung bleibt klein
#[test]
fn adaptive_keeps_engagement_low() {
    let mut p = hard_pocket(PocketStrategy::Adaptiv, Entry::Helix);
    p.ops[0].stepdown = 4.0;
    let t0 = std::time::Instant::now();
    let prog = generate(&p);
    println!("adaptiv gerechnet in {:?}", t0.elapsed());
    let mut fr = crate::fraes::raeumen::Frei::new(BBox { min: P::new(0.0, 0.0), max: P::new(80.0, 60.0) }, 3.0, 0.1, 1e7);
    let (mut big, mut all) = (0.0, 0.0);
    for s in op_segs(&prog, 0) {
        if s.a.z > -3.99 || s.b.z > -3.99 {
            fr.stamp(s.b.xy());
            continue;
        }
        let d = s.a.xy().dist(s.b.xy());
        let n = (d / 0.5).ceil().max(1.0) as usize;
        for k in 1..=n {
            let q = s.a.xy().lerp(s.b.xy(), k as f64 / n as f64);
            let l = d / n as f64;
            // neu zerspante Fläche je Weg = seitlicher Eingriff
            let ae = fr.new_cells(q) as f64 * fr.h * fr.h / l.max(0.25);
            all += l;
            if ae > 2.0 * 0.2 * 6.0 {
                big += l;
            }
            fr.stamp(q);
        }
    }
    println!("adaptiv: {:.1} von {:.0} mm über doppeltem Eingriff", big, all);
    assert!(big / all < 0.05, "{}", big / all);
}

// ---------------------------------------------------------------------------
// Text, V-Carving, Anordnen, Anfahrweg
// ---------------------------------------------------------------------------

fn closed(pts: Vec<P>) -> Contour {
    Contour { pts, closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None }
}

/// Nach dem V-Carving liegt jede Stelle so tief wie ihr Abstand zum Rand – Ränder und Ecken scharf
#[test]
fn vcarve_depth_follows_width() {
    let shapes = vec![rect(0.0, 0.0, 30.0, 6.0), star(50.0, 10.0, 12.0, 5.0, 5), closed(vec![P::new(0.0, 15.0), P::new(20.0, 15.0), P::new(20.0, 19.0), P::new(5.0, 19.0), P::new(5.0, 30.0), P::new(0.0, 30.0)]), circ(30.0, 25.0, 10.0), circ(30.0, 25.0, 5.0)];
    for (flat, depth) in [(false, 20.0), (true, 1.5)] {
        let mut p = Project { contours: shapes.clone(), ..project() };
        analyze_nesting(&mut p.contours);
        p.tools.push(Tool { id: 30, kind: ToolKind::Gravierstichel, diameter: 16.0, angle: 90.0, tip_d: if flat { 0.4 } else { 0.0 }, stepdown: 2.0, flute_len: 9.0, ..Tool::default() });
        let mut o = Operation::new(OpKind::VCarve, 30, (0..5).collect());
        o.depth = depth;
        o.flat = flat;
        p.ops = vec![o];
        let t0 = std::time::Instant::now();
        let prog = generate(&p);
        println!("V-Carving in {:?}, {} Bewegungen, {:?}", t0.elapsed(), prog.moves.len(), prog.warnings);
        assert!(prog.errors.is_empty() && prog.warnings.is_empty(), "{:?} {:?}", prog.errors, prog.warnings);
        let region: Vec<Vec<P>> = p.contours.iter().map(|c| c.pts.clone()).collect();
        let idx = EdgeIndex::new(&region, 1.0);
        let (segs, total) = timed(&prog.moves, P3::new(0.0, 0.0, 5.0), 3000.0);
        let mut hm = HeightMap::with_res(BBox { min: P::new(-3.0, -3.0), max: P::new(65.0, 33.0) }, 0.0, -10.0, 900.0);
        hm.advance(&segs, total + 1.0);
        let (mut worst_deep, mut worst_high) = (0.0f64, 0.0f64);
        for (q, h) in hm_cells(&hm) {
            let d = idx.min_dist(q);
            let want = if idx.inside(q) { if flat { -(d.min(1.7) - 0.2).max(0.0).min(1.5) } else { -d } } else { 0.0 };
            worst_deep = worst_deep.max(want - h);
            worst_high = worst_high.max(h - want);
        }
        println!("Boden räumen {}: zu tief höchstens {:.3}, zu hoch höchstens {:.3}", flat, worst_deep, worst_high);
        assert!(worst_deep < if flat { 0.28 } else { 0.1 }, "zu tief {}", worst_deep);
        assert!(worst_high < 0.16, "zu hoch {}", worst_high);
    }
}

#[test]
fn text_vcarve_is_fast_enough() {
    let t = crate::fraes::schrift::TextObj { text: "Chiply 2026\nDrehen & Fräsen".into(), height: 12.0, ..Default::default() };
    let mut p = Project { contours: vec![], ..project() };
    let ids = crate::fraes::anordnen::ersetzen(&mut p, 1, crate::fraes::schrift::outline(&t).unwrap());
    let mut o = Operation::new(OpKind::VCarve, 4, ids.into_iter().collect());
    o.depth = 3.0;
    p.ops = vec![o];
    let t0 = std::time::Instant::now();
    let prog = generate(&p);
    println!("Text: {} Konturen, {:?}, {} Bewegungen, {:?}", p.contours.len(), t0.elapsed(), prog.moves.len(), prog.warnings);
    assert!(prog.errors.is_empty());
    assert!(t0.elapsed().as_secs_f64() < 20.0);
}

#[test]
fn arrange_copies_keep_operations() {
    use crate::fraes::anordnen::*;
    use std::collections::BTreeSet;
    let mut p = Project { contours: vec![rect(0.0, 0.0, 20.0, 10.0), circ(5.0, 5.0, 4.0)], ops: vec![Operation::new(OpKind::Bohren, 3, vec![1]), Operation::new(OpKind::KonturAussen, 2, vec![0])], ..project() };
    analyze_nesting(&mut p.contours);
    let ids: BTreeSet<usize> = [0, 1].into();
    let lagen: Vec<Abb> = (1..4).map(|i| Abb::schieben(P::new(25.0 * i as f64, 0.0))).collect();
    let neu = kopieren(&mut p, &ids, &lagen);
    assert_eq!(neu.len(), 6);
    assert_eq!(p.ops[0].contours, vec![1, 3, 5, 7]);
    assert_eq!(p.contours[7].parent, Some(6));
    assert!(p.contours[7].circle.unwrap().0.dist(P::new(80.0, 5.0)) < 1e-9);
    anwenden(&mut p, &ids, Abb::drehen(90.0, P::new(0.0, 0.0)));
    assert!(p.contours[1].circle.unwrap().0.dist(P::new(-5.0, 5.0)) < 1e-9);
    anwenden(&mut p, &ids, Abb::spiegeln(true, P::new(0.0, 0.0)));
    assert!(p.contours[1].circle.unwrap().0.dist(P::new(5.0, 5.0)) < 1e-9);
    anwenden(&mut p, &ids, Abb::skalieren(2.0, 1.0, P::new(0.0, 0.0)));
    assert!(p.contours[1].circle.is_none());
    loeschen(&mut p, &[0usize, 1].into());
    assert_eq!(p.ops[0].contours, vec![1, 3, 5]);
    assert!(p.contours[1].circle.is_some());
    // drei Seiten eines Rechtecks mit Lücken verbinden
    let l = |a: P, b: P| Contour { closed: false, ..closed(vec![a, b]) };
    p.contours = vec![l(P::new(0.0, 0.0), P::new(10.0, 0.0)), l(P::new(10.0, 5.0), P::new(0.0, 5.0)), l(P::new(10.1, 0.1), P::new(10.0, 4.8))];
    p.ops.clear();
    let k = verbinden(&mut p, &[0usize, 1, 2].into(), true).unwrap();
    assert_eq!((k, p.contours.len(), p.contours[0].closed), (0, 1, true));
    assert!((area(&p.contours[0].pts).abs() - 50.0).abs() < 1.0, "{}", area(&p.contours[0].pts));
}

/// Anfahrweg: Schlichtbahn taucht neben der Wand ein und verletzt nichts
#[test]
fn finish_swings_in_beside_the_wall() {
    for (kind, climb) in [(OpKind::KonturAussen, true), (OpKind::KonturAussen, false), (OpKind::KonturInnen, true), (OpKind::Tasche, true), (OpKind::Tasche, false)] {
        let mut p = Project { contours: vec![rect(0.0, 0.0, 50.0, 40.0)], ..project() };
        p.tools.iter_mut().for_each(|t| {
            t.fin_feed = 333.0;
            t.fin_rpm = 9000.0;
        });
        let mut o = Operation::new(kind, 2, vec![0]);
        o.finish_pass = true;
        o.finish_allow = 0.4;
        o.lead = 6.0;
        o.climb = climb;
        o.tabs = kind == OpKind::KonturAussen;
        p.ops = vec![o];
        let prog = generate(&p);
        assert!(prog.moves.iter().any(|m| matches!(m, Mv::Spindle { rpm, .. } if *rpm == 9000.0)));
        let start = prog.moves.iter().position(|m| matches!(m, Mv::Comment(c) if c == "Schlichtbahn")).unwrap();
        let idx = EdgeIndex::new(&[p.contours[0].pts.clone()], 1.0);
        let mut plunges = 0;
        let mut pos = P3::default();
        let mut at_wall = 0;
        for m in &prog.moves[start..] {
            match m {
                Mv::Rapid(q) => pos = *q,
                Mv::Feed { to, f } => {
                    let d = idx.min_dist(to.xy());
                    assert!(d > 3.0 - 0.01, "{:?}: Wand verletzt {}", kind, d);
                    assert!(d < 3.45, "{:?}: zu weit weg {}", kind, d);
                    if to.z < pos.z - 1.0 && pos.xy().dist(to.xy()) < 1e-9 && pos.z >= 0.0 {
                        plunges += 1;
                        assert!(d > 3.3, "{:?}: taucht an der Wand ein ({})", kind, d);
                    } else if to.z < 0.0 {
                        assert!(*f <= 333.0 + 1e-9);
                    }
                    if d < 3.01 {
                        at_wall += 1;
                    }
                    pos = *to;
                }
                _ => {}
            }
        }
        assert!(plunges == 1 && at_wall >= 4, "{:?} {} {}", kind, plunges, at_wall);
    }
}

/// Inseln wie in Estlcam: von selbst bleibt nichts stehen
#[test]
fn islands_only_when_chosen() {
    let base = |ops: Vec<Operation>| {
        let mut p = Project { contours: vec![rect(0.0, 0.0, 60.0, 40.0), circ(20.0, 20.0, 12.0), rect(38.0, 12.0, 12.0, 12.0), circ(44.0, 18.0, 5.0)], ops, ..project() };
        analyze_nesting(&mut p.contours);
        p
    };
    let mk = |insel: bool, islands: Vec<usize>, cs: Vec<usize>| {
        let mut o = Operation::new(OpKind::Tasche, 1, cs);
        o.insel = Some(insel);
        o.islands = islands;
        o
    };
    // steht an der Stelle noch Material?
    let stands = |p: &Project| -> Vec<bool> {
        let prog = generate(p);
        assert!(prog.errors.is_empty(), "{:?}", prog.errors);
        let hm = simulate_all(p, &prog, BBox { min: P::new(-5.0, -5.0), max: P::new(65.0, 45.0) }, -5.0);
        let at = |q: P| hm.h[((q.y - hm.y0) / hm.cell) as usize * hm.nx + ((q.x - hm.x0) / hm.cell) as usize] > -0.01;
        [P::new(20.0, 20.0), P::new(40.0, 14.0), P::new(44.0, 18.0), P::new(30.0, 5.0)].map(at).to_vec()
    };
    let p = base(vec![mk(false, vec![], vec![0])]);
    assert_eq!(stands(&p), [false; 4], "ohne Insel alles räumen");
    let p = base(vec![mk(false, vec![], vec![0, 1, 2, 3])]);
    assert_eq!(stands(&p), [false; 4], "alles aufgezogen, ohne Insel");
    let p = base(vec![mk(true, vec![1], vec![0])]);
    assert_eq!(stands(&p), [true, false, false, false], "angeklickte Insel");
    // innere Kontur mit „Außen“ belegt
    let mut aussen = Operation::new(OpKind::KonturAussen, 1, vec![2]);
    aussen.depth = 3.0;
    let p = base(vec![aussen.clone(), mk(true, vec![], vec![0])]);
    assert_eq!(stands(&p), [false, true, true, false], "Insel über Außen");
    aussen.enabled = false;
    let p = base(vec![aussen, mk(true, vec![], vec![0])]);
    assert!(generate(&p).warnings.iter().any(|w| w.contains("keine gewählt")));
    // Ring: beide Kreise gewählt, Insel an
    let p = base(vec![mk(true, vec![], vec![2, 3])]);
    assert_eq!(pocket_areas(&p, &p.ops[0]), vec![(2, vec![3])]);
}

/// alte Projekte (alles Innenliegende blieb stehen) fräsen nach dem Laden dasselbe
#[test]
fn old_projects_keep_their_islands() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/Testdateien");
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().extension().map_or(false, |x| x == "fcam")) {
        let mut p: Project = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
        analyze_nesting(&mut p.contours);
        let a = format!("{:?}", generate(&p).moves);
        n += p.ops.iter().filter(|o| o.insel.is_none()).count();
        fix_islands(&mut p);
        assert!(p.ops.iter().all(|o| o.insel.is_some()));
        assert!(a == format!("{:?}", generate(&p).moves), "{:?}", e.path());
    }
    assert!(n > 5);
}

#[test]
fn start_depth_warns_without_pocket() {
    let mut p = Project { contours: vec![rect(0.0, 0.0, 60.0, 40.0), circ(20.0, 20.0, 6.0)], ..project() };
    analyze_nesting(&mut p.contours);
    let mut t = Operation::new(OpKind::Tasche, 2, vec![0]);
    t.depth = 5.0;
    let mut b = Operation::new(OpKind::Bohren, 3, vec![1]);
    b.z_top = -5.0;
    p.ops = vec![b.clone()];
    assert!(generate(&p).warnings.iter().any(|w| w.contains("Starttiefe")));
    p.ops = vec![t, b];
    assert!(!generate(&p).warnings.iter().any(|w| w.contains("Starttiefe")));
}

#[test]
fn stock_zero_and_margin() {
    let mut p = Project { contours: vec![rect(10.0, 10.0, 60.0, 40.0), circ(40.0, 30.0, 6.0)], ops: vec![], ..project() };
    p.stock = Some(p.stock_around(false));
    let b = p.stock.as_ref().unwrap().bbox();
    assert_eq!((b.min, b.max), (P::new(5.0, 5.0), P::new(75.0, 55.0)));
    assert!((p.stock_margin().unwrap() - 5.0).abs() < 1e-9);
    p.zero = Zero::default();
    assert_eq!(p.zero_xyz().0, P::new(10.0, 10.0));
    p.zero.rohteil = true;
    assert_eq!(p.zero_xyz().0, P::new(5.0, 5.0));
    // Kreis um die Ecken, verschoben ragt das Teil hinaus
    let mut s = p.stock_around(true);
    assert!(s.w / 2.0 > 30f64.hypot(20.0));
    s.c.x += 20.0;
    s.z = 8.0;
    p.stock = Some(s);
    p.zero.pos = ZeroPos::Mitte;
    p.zero.bottom = true;
    assert!(p.stock_margin().unwrap() < 0.0);
    assert_eq!(p.zero_xyz(), (P::new(60.0, 30.0), 8.0));
    // aufziehen in beliebiger Richtung
    let r = Rohteil::aus(false, P::new(50.2, 40.0), P::new(-9.9, 10.1), 3.0);
    assert_eq!((r.c, r.w, r.h, r.z), (P::new(20.0, 25.0), 60.0, 30.0, 3.0));
    // ohne Rohteil gilt wieder das Teil
    p.stock = None;
    p.zero = Zero { rohteil: true, ..Zero::default() };
    assert_eq!(p.zero_xyz().0, P::new(10.0, 10.0));
}

// ---------------------------------------------------------------------------
// Belastungstests: Testdateien/Belastung
// ---------------------------------------------------------------------------

fn free_form(pts: Vec<P>) -> Contour {
    Contour { pts, closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None }
}

/// Projekt durchrechnen, Zeit messen, Wege prüfen und in Testdateien/Belastung ablegen
fn stress(mut p: Project, name: &str, limit_s: f64, gouge: bool) {
    p.source_name = name.into();
    analyze_nesting(&mut p.contours);
    let t0 = std::time::Instant::now();
    let prog = generate(&p);
    let t_gen = t0.elapsed().as_secs_f64();
    assert!(prog.moves.iter().all(|m| match m {
        Mv::Rapid(to) => to.x.is_finite() && to.y.is_finite() && to.z.is_finite(),
        Mv::Feed { to, f } => to.x.is_finite() && to.y.is_finite() && to.z.is_finite() && *f > 0.0,
        Mv::Arc { to, c, f, .. } => to.x.is_finite() && to.y.is_finite() && to.z.is_finite() && c.x.is_finite() && c.y.is_finite() && *f > 0.0,
        _ => true,
    }), "{}: ungültige Zahl im Programm", name);
    let t1 = std::time::Instant::now();
    let (segs, _, _) = preview(&prog.moves, P3::new(0.0, 0.0, p.settings.safe_z));
    let _ = crate::fraes::bahn::Bahn::new(&p, &segs);
    let t_draw = t1.elapsed().as_secs_f64();
    let out = gcode::write(&prog.moves, &p.settings, name);
    let bad = gcode::parse(&out.files[0].1).errors;
    assert!(bad.is_empty(), "{}: {:?}", name, bad.first());
    println!("{:<28} {:>5} Konturen {:>7} Sätze  rechnen {:>6.2} s  zeichnen {:>5.2} s  Fehler {} Hinweise {}", name, p.contours.len(), prog.moves.len(), t_gen, t_draw, prog.errors.len(), prog.warnings.len());
    for w in prog.errors.iter().chain(prog.warnings.iter()).take(4) {
        println!("    {}", w);
    }
    if gouge {
        // Taschen und Innenkonturen: Fräser bleibt in der Fläche und hält Abstand
        for (oi, op) in p.ops.iter().enumerate().filter(|(_, o)| o.enabled && o.kind == OpKind::Tasche && !o.corners) {
            let r = p.tool(op.tool_id).unwrap().diameter / 2.0;
            let region: Vec<Vec<P>> = pocket_areas(&p, op).into_iter().flat_map(|(c, i)| std::iter::once(c).chain(i)).map(|c| p.contours[c].pts.clone()).collect();
            let idx = EdgeIndex::new(&region, 2.0);
            for s in segs.iter().filter(|s| s.op == Some(oi) && !s.rapid) {
                for k in 0..=2 {
                    let z = s.a.z + (s.b.z - s.a.z) * k as f64 / 2.0;
                    let q = s.a.xy().lerp(s.b.xy(), k as f64 / 2.0);
                    if z < op.z_top - 1e-6 {
                        assert!(idx.inside(q) && idx.min_dist(q) >= r - 0.02, "{} „{}“: Fräser außerhalb bei {:?} (Abstand {:.3}, Radius {}), Strecke {:?} → {:?}", name, op.name, q, idx.min_dist(q), r, s.a, s.b);
                    }
                }
            }
        }
    }
    assert!(t_gen + t_draw < limit_s, "{}: zu langsam ({:.1} s)", name, t_gen + t_draw);
    if std::env::var_os("DREHCAM_WRITE_EXAMPLES").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Testdateien/Belastung");
        std::fs::write(dir.join(format!("{}.fcam", name)), serde_json::to_string(&p).unwrap()).unwrap();
    }
}

fn stress_project(contours: Vec<Contour>, ops: Vec<Operation>) -> Project {
    let mut contours = contours;
    analyze_nesting(&mut contours);
    Project { contours, ops, tools: tools_with(&[(6, "HSS-Bohrer Ø6,8 (M8)", ToolKind::Bohrer, 6.8), (7, "Gewindefräser Ø5 Einzahn", ToolKind::Gewindefraeser, 5.0), (8, "VHM Ø1", ToolKind::Schaftfraeser, 1.0)]), settings: Settings::default(), ..Default::default() }
}

/// Labyrinth: Schlitze, die für den Fräser gerade noch oder nicht mehr passen, spitze Winkel, schräge Arme
fn nasty_shape(ox: f64, oy: f64) -> Vec<Contour> {
    let p = |x: f64, y: f64| P::new(ox + x, oy + y);
    let mut v = vec![p(0.0, 0.0), p(90.0, 0.0), p(90.0, 20.0), p(60.0, 20.0), p(60.0, 26.1), p(90.0, 26.1), p(90.0, 40.0)];
    // Kamm mit Schlitzen 2 … 8 mm
    let mut x = 88.0;
    for k in 0..6 {
        let w = 2.0 + 1.2 * k as f64;
        v.extend([p(x, 40.0), p(x - 0.3, 62.0), p(x - w, 62.0), p(x - w, 40.0)]);
        x -= w + 2.5;
    }
    v.extend([p(30.0, 40.0), p(30.0, 70.0), p(16.0, 70.0), p(14.0, 44.0), p(12.0, 70.0), p(0.0, 70.0), p(0.0, 30.0), p(22.0, 24.0), p(0.0, 21.0)]);
    let mut out = vec![free_form(v)];
    for (i, (x, y)) in [(38.0, 10.0), (52.0, 9.0), (46.0, 31.0), (66.0, 9.5), (6.0, 60.0)].iter().enumerate() {
        out.push(if i % 2 == 0 { circ(ox + x, oy + y, 2.5 + i as f64) } else { star(ox + x, oy + y, 4.0, 1.6, 5) });
    }
    out
}

#[test]
fn stress_pockets() {
    for (k, st) in PocketStrategy::ALL.into_iter().enumerate() {
        let mut o = Operation::new(OpKind::Tasche, 2, vec![0]);
        o.name = st.label().into();
        o.strategy = st;
        o.insel = Some(true);
        o.islands = (1..6).collect();
        o.depth = 6.0;
        o.entry = [Entry::Helix, Entry::Rampe, Entry::Senkrecht][k % 3];
        let mut rest = o.clone();
        rest.name = "Restmaterial Ø3".into();
        rest.strategy = PocketStrategy::Konturparallel;
        rest.tool_id = 1;
        rest.rest_tool = 2;
        let mut p = stress_project(nasty_shape(0.0, 0.0), vec![o, rest]);
        p.stock = Some(p.stock_around(false));
        stress(p, &format!("quaeltasche_{}_{:?}", k + 1, st).to_lowercase(), 12.0, true);
    }
}

#[test]
fn stress_many_holes() {
    let mut cs = Vec::new();
    for j in 0..30 {
        for i in 0..40 {
            cs.push(circ(8.0 + i as f64 * 12.0 + if j % 2 == 0 { 6.0 } else { 0.0 }, 8.0 + j as f64 * 11.0, [5.0, 6.8, 8.0, 10.0][(i * 7 + j * 3) % 4]));
        }
    }
    let of = |d: f64| cs.iter().enumerate().filter(|(_, c)| circ_d(c, d)).map(|x| x.0).collect::<Vec<_>>();
    let mut dr = Operation::new(OpKind::Bohren, 3, of(5.0));
    dr.depth = 12.0;
    dr.peck = 4.0;
    let mut m8 = Operation::new(OpKind::Bohren, 6, of(6.8));
    m8.depth = 12.0;
    let mut th = Operation::new(OpKind::GewindeInnen, 7, of(6.8));
    set_thread(&mut th, 6.8, true);
    th.depth = 10.0;
    let mut kr = Operation::new(OpKind::Kreistasche, 2, of(8.0));
    kr.depth = 6.0;
    let mut inn = Operation::new(OpKind::KonturInnen, 2, of(10.0));
    inn.depth = 12.0;
    let mut p = stress_project(cs, vec![dr, m8, th, kr, inn]);
    p.stock = Some(p.stock_around(false));
    stress(p, "quaellochplatte_1200", 20.0, false);
}

#[test]
fn stress_nested_islands() {
    // 14 Ringe ineinander, versetzt, dazu 60 kleine Inseln
    let mut cs: Vec<Contour> = (0..14).map(|k| { let r = 100.0 - 7.0 * k as f64; circ(0.5 * (k % 3) as f64, 0.4 * (k % 2) as f64, 2.0 * r) }).collect();
    for k in 0..60 {
        let a = k as f64 * std::f64::consts::TAU / 60.0;
        cs.push(circ(96.5 * a.cos(), 96.5 * a.sin(), 0.8 + 0.01 * k as f64));
    }
    let mut o = Operation::new(OpKind::Tasche, 1, (0..14).collect());
    o.insel = Some(true);
    o.islands = (14..74).collect();
    o.depth = 2.0;
    stress(stress_project(cs, vec![o]), "quaelringe_verschachtelt", 20.0, true);
}

#[test]
fn stress_degenerate_shapes() {
    // doppelte Punkte, Nadelspitzen, winzige und sehr große Formen, weit weg vom Nullpunkt
    let (ox, oy) = (12000.0, -8500.0);
    let at = |x: f64, y: f64| P::new(ox + x, oy + y);
    let mut cs = vec![
        free_form(vec![at(0.0, 0.0), at(0.0, 0.0), at(40.0, 0.0), at(40.0, 0.0), at(40.0, 20.0), at(20.0, 20.0), at(20.0, 60.0), at(19.999, 20.0), at(0.0, 20.0)]),
        free_form(vec![at(60.0, 0.0), at(61.0, 80.0), at(62.0, 0.0)]),
        circ(ox + 80.0, oy + 10.0, 0.05),
        circ(ox + 80.0, oy + 20.0, 5.999),
        circ(ox + 80.0, oy + 30.0, 6.0),
        circ(ox + 80.0, oy + 40.0, 6.001),
        free_form(vec![at(100.0, 0.0), at(140.0, 0.0), at(140.0, 0.01), at(100.0, 0.01)]),
        // Sanduhr: berührt sich fast in der Mitte
        free_form(vec![at(100.0, 10.0), at(140.0, 10.0), at(120.02, 30.0), at(140.0, 50.0), at(100.0, 50.0), at(119.98, 30.0)]),
    ];
    // Zahnrad mit 6000 Punkten und Rauschen
    cs.push(free_form((0..6000).map(|k| { let a = k as f64 * std::f64::consts::TAU / 6000.0; let r = 40.0 + 5.0 * (a * 24.0).sin() + 0.02 * ((k * 7919 % 101) as f64 / 101.0); at(200.0 + r * a.cos(), 30.0 + r * a.sin()) }).collect()));
    let n = cs.len();
    let all: Vec<usize> = (0..n).collect();
    let mut t = Operation::new(OpKind::Tasche, 2, all.clone());
    t.depth = 3.0;
    let mut i = Operation::new(OpKind::KonturInnen, 1, all.clone());
    i.depth = 3.0;
    i.corners = true;
    let mut k = Operation::new(OpKind::Kreistasche, 2, vec![2, 3, 4, 5]);
    k.depth = 3.0;
    let mut a = Operation::new(OpKind::KonturAussen, 2, all.clone());
    a.depth = 4.0;
    a.tabs = true;
    a.finish_pass = true;
    let mut l = Operation::new(OpKind::AufLinie, 4, all);
    l.depth = 0.2;
    let mut tr = Operation::new(OpKind::KonturAussen, 1, vec![8]);
    tr.troch = true;
    tr.depth = 3.0;
    stress(stress_project(cs, vec![t, i, k, l, tr, a]), "quaelformen_entartet", 25.0, true);
}

#[test]
fn stress_vcarve_flower() {
    let mut cs = Vec::new();
    for (j, n) in [(0, 5usize), (1, 9), (2, 16)] {
        let c = P::new(45.0 + 80.0 * j as f64, 45.0);
        cs.push(free_form((0..720).map(|k| { let a = k as f64 * std::f64::consts::TAU / 720.0; P::polar(c, 22.0 + 17.0 * (a * n as f64).cos(), a) }).collect()));
        cs.push(star(c.x, c.y, 4.0, 1.5, 7));
    }
    let v = Operation::new(OpKind::VCarve, 4, (0..6).collect());
    stress(stress_project(cs, vec![v]), "quaelblumen_vcarve", 25.0, false);
}

/// Alles falsch eingestellt: es muss Hinweise geben, aber keinen Absturz
#[test]
fn stress_wrong_settings() {
    let cs = vec![rect(0.0, 0.0, 80.0, 50.0), rect(10.0, 10.0, 30.0, 30.0), circ(60.0, 25.0, 4.0)];
    let mk = |k: OpKind, t: u32, c: Vec<usize>, d: f64| { let mut o = Operation::new(k, t, c); o.depth = d; o };
    let mut deep = mk(OpKind::Tasche, 2, vec![1], 60.0);
    deep.z_top = -10.0;
    deep.stepdown = 0.01;
    let mut isl = mk(OpKind::Tasche, 2, vec![1], 3.0);
    isl.insel = Some(true);
    let ops = vec![deep, isl, mk(OpKind::Tasche, 3, vec![1], 3.0), mk(OpKind::Kreistasche, 2, vec![2], 3.0), mk(OpKind::GewindeInnen, 5, vec![2], 3.0), mk(OpKind::VCarve, 2, vec![1], 3.0), mk(OpKind::Bohren, 4, vec![2], 0.0), mk(OpKind::KonturAussen, 99, vec![0], 5.0), mk(OpKind::KonturInnen, 2, vec![], 5.0)];
    let mut p = stress_project(cs, ops);
    p.stock = Some(Rohteil { rund: true, c: P::new(20.0, 20.0), w: 40.0, h: 40.0, z: 5.0 });
    analyze_nesting(&mut p.contours);
    let prog = generate(&p);
    assert!(prog.errors.len() + prog.warnings.len() >= 6, "{:?} {:?}", prog.errors, prog.warnings);
    assert!(p.stock_margin().unwrap() < -30.0);
    stress(p, "quaeleinstellungen_falsch", 15.0, false);
}

/// Kaputte DXF: Lücken, doppelte und leere Linien, unbekannte Elemente, abgeschnittenes Ende
#[test]
fn stress_broken_dxf() {
    use std::fmt::Write as _;
    let mut d = String::from("999\nabsichtlich kaputt\n0\nSECTION\n2\nENTITIES\n");
    let mut line = |a: (f64, f64), b: (f64, f64)| { let _ = write!(d, "0\nLINE\n8\nEbene Ä\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a.0, a.1, b.0, b.1); };
    // Rechteck mit 0,01 mm Lücken, falschen Richtungen und doppelten Linien
    line((0.0, 0.0), (50.0, 0.0));
    line((50.01, 30.0), (50.0, 0.01));
    line((50.0, 30.0), (0.0, 30.0));
    line((0.0, 0.0), (0.0, 29.99));
    line((0.0, 0.0), (50.0, 0.0));
    line((20.0, 10.0), (20.0, 10.0));
    // offene Kontur mit echter Lücke
    line((60.0, 0.0), (90.0, 0.0));
    line((90.0, 0.0), (90.0, 30.0));
    line((90.0, 30.0), (62.0, 30.0));
    dxf_circle(&mut d, 25.0, 15.0, 0.0);
    dxf_circle(&mut d, 25.0, 15.0, 10.0);
    dxf_circle(&mut d, 25.0, 15.0, 10.0);
    d += "0\nHATCH\n8\n0\n10\nabc\n0\nLWPOLYLINE\n90\n3\n70\n1\n10\n1\n20\n1\n0\nARC\n10\n5\n20\n5\n40\n3\n50\n0\n51\n360\n0\nSPLINE\n70\n8\n71\n3\n0\nCIRCLE\n10\n1e999\n20\n5\n40\n5\n0\nLINE\n10\n1";
    if std::env::var_os("DREHCAM_WRITE_EXAMPLES").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/Testdateien/Belastung/quaelzeichnung_kaputt.dxf"), &d).unwrap();
    }
    let raw = dxf::parse_dxf(&d, 0.002).unwrap();
    let cs = build_contours(raw, 0.02);
    println!("{} Konturen: {:?}", cs.len(), cs.iter().map(|c| (c.closed, c.pts.len())).collect::<Vec<_>>());
    assert!(cs.iter().all(|c| c.pts.iter().all(|p| p.x.is_finite() && p.y.is_finite())), "Unendlich in der Zeichnung");
    assert!(cs.iter().any(|c| c.closed && (area(&c.pts).abs() - 1500.0).abs() < 3.0), "Rechteck nicht geschlossen");
    let n = cs.len();
    let mut p = stress_project(cs, vec![Operation::new(OpKind::Tasche, 1, (0..n).collect()), Operation::new(OpKind::KonturAussen, 1, (0..n).collect())]);
    analyze_nesting(&mut p.contours);
    let prog = generate(&p);
    assert!(gcode::parse(&gcode::write(&prog.moves, &p.settings, "x").files[0].1).errors.is_empty());
}

/// Versatzbahnen dürfen bei keinem Abstand verschwinden: Die Fläche schrumpft stetig.
/// (Vor 0.8.1 fiel in schmalen Bereichen, z. B. bei 2,878 mm, die ganze Hauptbahn weg.)
#[test]
fn offsets_never_lose_a_loop() {
    let ring: Vec<Vec<P>> = [circ(0.0, 0.0, 200.0), circ(0.5, 0.4, 186.0)]
        .into_iter()
        .chain((0..20).map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 20.0;
            circ(96.5 * a.cos(), 96.5 * a.sin(), 0.8 + 0.03 * k as f64)
        }))
        .map(|c| c.pts)
        .collect();
    let nasty: Vec<Vec<P>> = nasty_shape(0.0, 0.0).into_iter().map(|c| c.pts).collect();
    let sum = |r: &[Vec<P>]| r.iter().map(|l| area(l)).sum::<f64>();
    let per = |r: &[Vec<P>]| r.iter().flat_map(|l| (0..l.len()).map(move |i| l[i].dist(l[(i + 1) % l.len()]))).sum::<f64>();
    for (name, region, n) in [("nasty", nasty, 1500), ("ring", ring, 300)] {
        for sgn in [1.0, -1.0] {
            let step = 6.0 / n as f64;
            let mut last = offset_region(&region, sgn * 0.2, 0.005);
            for i in 1..n {
                let d = 0.2 + i as f64 * step;
                let r = offset_region(&region, sgn * d, 0.005);
                // dA/dd = Umfang
                let (da, want) = ((sum(&last) - sum(&r)) * sgn, step * per(&last).max(per(&r)));
                assert!(da > -0.3 && da < want * 1.3 + 0.8, "{name} Abstand {}: Fläche springt um {da:.2} (höchstens {want:.2})", sgn * d);
                last = r;
            }
        }
    }
}
/// Auf mehrere Kerne verteilt kommt dasselbe Werkstück heraus wie in kleinen Schritten
#[test]
fn heightmap_parallel_is_identical() {
    let p = hard_pocket(PocketStrategy::Wirbel, Entry::Helix);
    let (ts, tot) = timed(&generate(&p).moves, P3::new(0.0, 0.0, 5.0), 3000.0);
    assert!(ts.len() > 6000, "{}", ts.len());
    let bb = BBox { min: P::new(-2.0, -2.0), max: P::new(82.0, 62.0) };
    let mut a = HeightMap::with_res(bb, 0.0, -6.0, 300.0);
    a.advance(&ts, tot + 1.0);
    let mut b = HeightMap::with_res(bb, 0.0, -6.0, 300.0);
    for q in ts.chunks(1000) {
        b.advance(&ts, q.last().unwrap().t0 + q.last().unwrap().dur);
    }
    b.advance(&ts, tot + 1.0);
    let d = a.h.iter().zip(&b.h).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
    assert!(d < 0.02, "Unterschied {d}");
    a.reset();
    assert!(a.h.iter().all(|h| *h == 0.0));
}

/// Unter der Sicherheitshöhe bleibt der Fräser seitlich immer in der Tasche: auf Inseln und außen sitzen Schrauben und Spannpratzen
#[test]
fn low_travel_never_leaves_the_pocket() {
    let mut kurz = 0;
    for st in PocketStrategy::ALL {
        let p = hard_pocket(st, Entry::Helix);
        let region: Vec<Vec<P>> = p.contours.iter().map(|c| c.pts.clone()).collect();
        let idx = EdgeIndex::new(&region, 1.0);
        let (alle, _) = timed(&generate(&p).moves, P3::new(0.0, 0.0, p.settings.safe_z), 3000.0);
        for s in alle.iter().filter(|s| s.a.xy().dist(s.b.xy()) > 1e-6 && s.a.z.min(s.b.z) < p.settings.safe_z - 1e-6) {
            let n = (s.a.dist(s.b) / 0.5).ceil() as usize;
            for k in 0..=n {
                let q = s.a.xy().lerp(s.b.xy(), k as f64 / n as f64);
                assert!(idx.inside(q) && idx.min_dist(q) >= 3.0 - 0.005, "{:?}: {:?} auf Z {} verlässt die Tasche", st, q, s.a.z);
            }
            kurz += s.rapid as usize;
        }
    }
    assert!(kurz > 0, "keine kurzen Wege");
}

/// Jede Änderung am Werkstück muss ihre Kachel melden, sonst bleibt in der Anzeige altes Material stehen
#[test]
fn changed_cells_are_always_reported() {
    let mut p = hard_pocket(PocketStrategy::Adaptiv, Entry::Helix);
    let v = p.tools.iter().find(|t| t.kind.is_vbit()).unwrap().id;
    let mut o = Operation::new(OpKind::VCarve, v, vec![2]);
    o.depth = 1.5;
    p.ops.push(o);
    let (ts, tot) = timed(&generate(&p).moves, P3::new(0.0, 0.0, 5.0), 3000.0);
    let bb = BBox { min: P::new(-2.0, -2.0), max: P::new(82.0, 62.0) };
    let mut hm = HeightMap::with_res(bb, 0.0, -6.0, 400.0);
    let (tx, _) = hm.kacheln();
    let mut wenig = 0;
    for k in 1..=60 {
        let (h, stand) = (hm.h.clone(), hm.stand.clone());
        hm.advance(&ts, tot * k as f64 / 60.0);
        for (c, (a, b)) in h.iter().zip(&hm.h).enumerate() {
            if a != b {
                let t = c / hm.nx / KACHEL * tx + c % hm.nx / KACHEL;
                assert!(stand[t] != hm.stand[t], "Zelle {} geändert, Kachel {} nicht gemeldet", c, t);
            }
        }
        wenig += (stand.iter().zip(&hm.stand).filter(|(a, b)| a != b).count() * 2 < stand.len()) as usize;
    }
    assert!(wenig > 30, "meist soll nur ein kleiner Teil neu gezeichnet werden: {}", wenig);
}

/// Adaptiv Speed: in einer eckigen Tasche hin und her fräsen, kaum Leerwege, trotzdem gleichmäßiger Eingriff
#[test]
fn adaptive_speed_has_hardly_any_idle_travel() {
    let mut werte = Vec::new();
    for st in [PocketStrategy::Adaptiv, PocketStrategy::AdaptivSpeed] {
        let mut o = Operation::new(OpKind::Tasche, 2, vec![0]);
        o.depth = 4.0;
        o.stepdown = 4.0;
        o.strategy = st;
        o.entry = Entry::Helix;
        let p = Project { contours: vec![rect(0.0, 0.0, 80.0, 50.0)], ops: vec![o], tools: default_tools(), settings: Settings::default(), source_name: "t".into(), sketch: None, ..Default::default() };
        let prog = generate(&p);
        let (segs, tot) = timed(&prog.moves, P3::new(0.0, 0.0, p.settings.safe_z), p.settings.rapid_feed);
        let mut fr = crate::fraes::raeumen::Frei::new(BBox { min: P::new(0.0, 0.0), max: P::new(80.0, 50.0) }, 3.0, 0.1, 1e7);
        let (mut leer, mut schnitt, mut viel) = (0.0, 0.0, 0.0);
        for s in &segs {
            let d = s.a.xy().dist(s.b.xy());
            let tief = s.a.z < -3.99 && s.b.z < -3.99;
            let n = (d / 0.5).ceil().max(1.0) as usize;
            for k in 1..=n {
                let q = s.a.xy().lerp(s.b.xy(), k as f64 / n as f64);
                let l = d / n as f64;
                let ae = fr.new_cells(q) as f64 * fr.h * fr.h / l.max(0.25);
                if !tief || ae < 0.02 {
                    leer += l;
                } else {
                    schnitt += l;
                    if ae > 2.0 * 0.2 * 6.0 {
                        viel += l;
                    }
                }
                if s.b.z < -3.99 {
                    fr.stamp(q);
                }
            }
        }
        println!("{:?}: {:.0} s, Schnitt {:.0} mm, leer {:.0} mm, über doppeltem Eingriff {:.0} mm", st, tot, schnitt, leer, viel);
        werte.push((tot, leer, schnitt, viel));
    }
    assert!(werte[1].0 < 0.9 * werte[0].0, "nicht schneller: {:?}", werte);
    assert!(werte[1].1 < 0.4 * werte[0].1, "zu viele Leerwege: {:?}", werte);
    assert!(werte[1].3 < 0.08 * werte[1].2, "zu viel Eingriff: {:?}", werte);
}

/// „Mit der Kontur“: eine durchgehende Schräge ohne Halt, kein Haltesteg zerstört, Grund überall erreicht
#[test]
fn contour_ramp_runs_without_stopping() {
    let zeit = |entry: Entry, tabs: bool| {
        let mut o = Operation::new(OpKind::KonturAussen, 2, vec![0]);
        o.depth = 12.0;
        o.stepdown = 2.0;
        o.entry = entry;
        o.tabs = tabs;
        let p = Project { contours: vec![rect(0.0, 0.0, 60.0, 40.0)], ops: vec![o], ..project() };
        let prog = generate(&p);
        assert!(prog.errors.is_empty());
        let (segs, tot) = timed(&prog.moves, P3::new(0.0, 0.0, p.settings.safe_z), p.settings.rapid_feed);
        (segs, tot)
    };
    let (s, t) = zeit(Entry::Kontur, false);
    let (_, t0) = zeit(Entry::Rampe, false);
    println!("mit der Kontur {:.0} s, Rampe je Ebene {:.0} s", t, t0);
    assert!(t < t0, "{} {}", t, t0);
    // Schräge fällt gleichmäßig, je Runde (212 mm Bahn) höchstens 2 mm; zum Schluss eine ganze ebene Runde
    let feed: Vec<_> = s.iter().filter(|s| !s.rapid && s.a.xy().dist(s.b.xy()) > 1e-6).collect();
    assert!(feed.iter().all(|s| s.b.z <= s.a.z + 1e-9));
    assert!(feed.iter().all(|s| (s.a.z - s.b.z) / s.a.xy().dist(s.b.xy()) < 2.0 / 200.0 + 1e-3));
    let eben: f64 = feed.iter().filter(|s| s.a.z < -12.0 + 1e-6).map(|s| s.a.dist(s.b)).sum();
    assert!(eben > 215.0, "{}", eben);
    // mit Stegen bleibt an vier Stellen Material stehen
    let (s, _) = zeit(Entry::Kontur, true);
    let tief: f64 = s.iter().filter(|s| !s.rapid && s.a.z < -12.0 + 1e-6 && s.b.z < -12.0 + 1e-6).map(|s| s.a.dist(s.b)).sum();
    assert!(tief < 215.0, "{}", tief);
}

/// Rohteil auffüllen und ausrichten: nichts überlappt, Abstand und Rand stimmen, gute Ausbeute
#[test]
fn plate_filling_respects_gaps() {
    use crate::fraes::platte::*;
    let stern: Vec<P> = (0..10).map(|k| P::polar(P::new(0.0, 0.0), if k % 2 == 0 { 20.0 } else { 9.0 }, k as f64 * std::f64::consts::PI / 5.0)).collect();
    let ell = vec![P::new(0.0, 0.0), P::new(50.0, 0.0), P::new(50.0, 15.0), P::new(15.0, 15.0), P::new(15.0, 50.0), P::new(0.0, 50.0)];
    let recht = vec![P::new(0.0, 0.0), P::new(47.0, 0.0), P::new(47.0, 22.0), P::new(0.0, 22.0)];
    let platte = |rund: bool, w: f64, h: f64| Rohteil { rund, c: P::new(100.0, 50.0), w, h, z: 5.0 };
    let pruef = |a: &Auftrag, plan: &Plan| {
        let lage: Vec<Vec<P>> = plan.lagen.iter().map(|(t, m)| a.teile[*t][0].iter().map(|q| m.p(*q)).collect()).collect();
        for (i, l) in lage.iter().enumerate() {
            for q in l {
                assert!(a.rohteil.margin(*q) >= a.rand - 1e-6, "Rand: {}", a.rohteil.margin(*q));
            }
            for k in lage.iter().skip(i + 1).chain(&a.fest) {
                let d = (0..l.len()).flat_map(|x| (0..k.len()).map(move |y| (x, y))).map(|(x, y)| {
                    let (p, q, r, s) = (l[x], l[(x + 1) % l.len()], k[y], k[(y + 1) % k.len()]);
                    dist_point_seg(p, r, s).min(dist_point_seg(q, r, s)).min(dist_point_seg(r, p, q)).min(dist_point_seg(s, p, q))
                }).fold(f64::INFINITY, f64::min);
                assert!(d >= a.abstand - 1e-6, "Abstand {}", d);
                assert!(!point_in_poly(l[0], k) && !point_in_poly(k[0], l));
            }
        }
    };
    let a = Auftrag { rohteil: platte(false, 300.0, 200.0), teile: vec![vec![recht.clone()]], fest: vec![], abstand: 3.0, rand: 0.0, dreh: Dreh::Viertel, fuellen: true, hoechstens: 0, zeit: 3.0 };
    let t0 = std::time::Instant::now();
    let p = planen(&a);
    println!("Rechtecke: {} Stück, {:.0} %, {:?}", p.lagen.len(), p.nutzung, t0.elapsed());
    pruef(&a, &p);
    assert!(p.lagen.len() >= 48, "{}", p.lagen.len());
    for (n, t, min) in [("Stern", stern.clone(), 34), ("L", ell.clone(), 26)] {
        for rund in [false, true] {
            let a = Auftrag { rohteil: platte(rund, 300.0, if rund { 300.0 } else { 200.0 }), teile: vec![vec![t.clone()]], fest: vec![], abstand: 4.0, rand: 5.0, dreh: Dreh::Frei, fuellen: true, hoechstens: 0, zeit: 3.0 };
            let t0 = std::time::Instant::now();
            let p = planen(&a);
            println!("{} {}: {} Stück, {:.0} %, {:?}", n, if rund { "rund" } else { "eckig" }, p.lagen.len(), p.nutzung, t0.elapsed());
            pruef(&a, &p);
            assert!(rund || p.lagen.len() >= min, "{}", p.lagen.len());
        }
    }
    // verschiedene Teile ausrichten, eines liegt fest
    let fest: Vec<P> = recht.iter().map(|q| P::new(q.x + 100.0, q.y + 20.0)).collect();
    let teile: Vec<Vec<Vec<P>>> = [&stern, &ell, &recht, &ell, &stern, &recht, &recht].iter().map(|t| vec![(*t).clone()]).collect();
    let a = Auftrag { rohteil: platte(false, 300.0, 200.0), teile, fest: vec![fest], abstand: 6.0, rand: 3.0, dreh: Dreh::Frei, fuellen: false, hoechstens: 0, zeit: 2.0 };
    let p = planen(&a);
    println!("Ausrichten: {} Teile auf {:.0} mm Breite", p.lagen.len(), p.breite);
    pruef(&a, &p);
    assert_eq!((p.fehlt, p.lagen.len()), (0, 7));
}

fn auto_teil(name: &str) -> crate::step::koerper::Koerper {
    crate::step::koerper::Koerper::aus_datei(std::path::Path::new(&format!("{}/Testdateien/{name}", env!("CARGO_MANIFEST_DIR")))).unwrap()
}

/// G-Code automatisch: Teil und Rohteil rein, fertige Bearbeitungen raus – nichts zu tief, nichts vergessen, keine Eilgänge im Material
#[test]
fn auto_program_matches_the_model() {
    use crate::fraes::auto::*;
    let roh = |w: f64, h: f64, z: f64| Rohteil { rund: false, c: P::new(w / 2.0, h / 2.0), w, h, z };
    for (datei, r, planen_oben) in [("test_auto_grosse_kreise.step", roh(230.0, 150.0, 0.0), true), ("test_auto_lagerplatte.step", roh(200.0, 160.0, 0.0), true), ("auto_platte.step", roh(140.0, 100.0, 12.0), true), ("auto_platte.step", roh(120.0, 160.0, 15.0), true), ("auto_platte.step", roh(140.0, 100.0, 20.0), false), ("fraesteil_halterung.step", roh(140.0, 110.0, 0.0), true), ("fraesteil_halterung.stl", roh(140.0, 110.0, 16.0), true), ("auto_stufen.step", roh(100.0, 80.0, 20.0), true)] {
        let k = auto_teil(datei);
        let i = k.beste_oberseite().unwrap();
        let ab = k.ablage(i, 0).unwrap();
        let w = Wunsch { rohteil: r, durch: 0.3, planen: planen_oben, stege: true, fasen: true, gewinde: vec![6.8], lage_fest: false, ohne_aussen: false, flaechen: true };
        let mut tools = default_tools();
        tools.push(Tool { id: 11, name: "Fräser 12".into(), kind: ToolKind::Schaftfraeser, diameter: 12.0, feed: 1500.0, plunge: 300.0, stepdown: 3.0, flute_len: 26.0, ..Tool::default() });
        let t0 = std::time::Instant::now();
        let e = planen(&k, &ab, &tools, &Settings::default(), &w).unwrap();
        println!("== {datei} {:.1} min, {} Wechsel, gerechnet in {:?}", e.minuten, e.werkzeuge, t0.elapsed());
        for o in &e.ops {
            println!("   T{:<2} {:<28} {:?} Z {:.2} tief {:.2} Konturen {} Inseln {}", o.tool_id, o.name, o.kind, o.z_top, o.depth, o.contours.len(), o.islands.len());
        }
        for h in &e.hinweise {
            println!("   ! {h}");
        }
        if std::env::var_os("AUTO_AUS").is_some() {
            let p = Project { contours: e.contours.clone(), ops: e.ops.clone(), tools, stock: Some(w.rohteil.clone()), ..Default::default() };
            std::fs::write(format!("/tmp/{}_{}.fcam", datei, w.rohteil.z), serde_json::to_string(&p).unwrap()).unwrap();
        }
        assert!(!e.ops.is_empty());
        assert!(!e.hinweise.iter().any(|h| h.starts_with("Achtung") || h.starts_with("Fehler") || h.starts_with("Nicht fertig") || h.contains("ausgelassen")), "{datei}: {:?}", e.hinweise);
    }
}

/// Aus einer flachen Zeichnung mit eigenen Tiefen: gleiche Prüfung wie beim 3D-Teil, Teile bleiben liegen
#[test]
fn auto_from_a_drawing_with_depths() {
    use crate::fraes::auto::*;
    let kreis = |x: f64, y: f64, r: f64| Contour { pts: circle_points(P::new(x, y), r, 0.002), closed: true, circle: Some((P::new(x, y), r)), depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let recht = |x: f64, y: f64, w: f64, h: f64| Contour { pts: vec![P::new(x, y), P::new(x + w, y), P::new(x + w, y + h), P::new(x, y + h)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let mut cs = Vec::new();
    let mut art = Vec::new();
    for x in [10.0, 110.0] {
        for (c, b) in [
            (recht(x, 10.0, 80.0, 60.0), Boden::Steht),
            (kreis(x + 10.0, 20.0, 3.3), Boden::Durch),
            (kreis(x + 70.0, 60.0, 6.0), Boden::Tief(4.0)),
            (kreis(x + 70.0, 60.0, 3.3), Boden::Durch),
            (recht(x + 25.0, 20.0, 34.0, 30.0), Boden::Tief(5.0)),
            (kreis(x + 42.0, 35.0, 5.0), Boden::Steht),
        ] {
            cs.push(c);
            art.push(b);
        }
    }
    let r = Rohteil { rund: false, c: P::new(100.0, 40.0), w: 200.0, h: 80.0, z: 10.0 };
    let w = Wunsch { rohteil: r, durch: 0.3, planen: false, stege: true, fasen: false, gewinde: vec![], lage_fest: true, ohne_aussen: false, flaechen: true };
    let (l, lose) = aus_zeichnung(&cs, &art, 10.0, None);
    assert_eq!(lose, 0);
    let e = planen_liegend(&l, &default_tools(), &Settings::default(), &w).unwrap();
    for o in &e.ops {
        println!("   T{:<2} {:<28} {:?} Z {:.2} tief {:.2} Konturen {} Inseln {}", o.tool_id, o.name, o.kind, o.z_top, o.depth, o.contours.len(), o.islands.len());
    }
    println!("{:?}", e.hinweise);
    assert!(!e.hinweise.iter().any(|h| h.starts_with("Achtung") || h.starts_with("Fehler") || h.starts_with("Nicht fertig") || h.contains("ausgelassen")), "{:?}", e.hinweise);
    let a: Vec<&Operation> = e.ops.iter().filter(|o| o.kind == OpKind::KonturAussen).collect();
    assert!(a.len() == 1 && a[0].contours.len() == 2, "beide Teile in einer Bearbeitung");
    // liegt noch, wo es war
    let b = e.contours[a[0].contours[0]].bbox();
    assert!((b.min.y - 10.0).abs() < 1e-3 && ((b.min.x - 10.0).abs() < 1e-3 || (b.min.x - 110.0).abs() < 1e-3));
    // 4 mm Abstand: der Ø6 passt nicht dazwischen, die Automatik nimmt den Ø3
    let eng = vec![recht(10.0, 10.0, 40.0, 40.0), recht(54.0, 10.0, 40.0, 40.0)];
    let (l, _) = aus_zeichnung(&eng, &[Boden::Steht, Boden::Steht], 4.0, None);
    let r = Rohteil { rund: false, c: P::new(52.0, 30.0), w: 104.0, h: 60.0, z: 4.0 };
    let e = planen_liegend(&l, &default_tools(), &Settings::default(), &Wunsch { rohteil: r, ..w.clone() }).unwrap();
    assert!(e.ops.len() == 1 && e.ops[0].tool_id == 1 && !e.hinweise.iter().any(|h| h.contains("Nachbarteil")), "{:?}", e.hinweise);
    // zu nah nebeneinander: Warnung
    let mut p = Project { contours: vec![recht(0.0, 0.0, 40.0, 40.0), recht(45.0, 0.0, 40.0, 40.0)], tools: default_tools(), ..Default::default() };
    let mut o = Operation::new(OpKind::KonturAussen, 2, vec![0, 1]);
    o.depth = 3.0;
    p.ops = vec![o];
    analyze_nesting(&mut p.contours);
    assert!(generate(&p).warnings.iter().any(|w| w.contains("Nachbarteil")), "Ø6 bei 5 mm Abstand");
    p.contours[1] = recht(47.0, 0.0, 40.0, 40.0);
    analyze_nesting(&mut p.contours);
    assert!(!generate(&p).warnings.iter().any(|w| w.contains("Nachbarteil")), "Ø6 bei 7 mm Abstand");
    // nur Löcher, kein Umriss: die Platte selbst ist das Teil
    let r = Rohteil { rund: false, c: P::new(50.0, 40.0), w: 100.0, h: 80.0, z: 6.0 };
    let cs = vec![kreis(20.0, 20.0, 4.0), kreis(60.0, 50.0, 10.0)];
    let rand = vec![P::new(0.0, 0.0), P::new(100.0, 0.0), P::new(100.0, 80.0), P::new(0.0, 80.0)];
    let (l, _) = aus_zeichnung(&cs, &[Boden::Durch, Boden::Tief(3.0)], 6.0, Some(rand));
    let w = Wunsch { rohteil: r, durch: 0.3, planen: false, stege: true, fasen: false, gewinde: vec![], lage_fest: true, ohne_aussen: true, flaechen: true };
    let e = planen_liegend(&l, &default_tools(), &Settings::default(), &w).unwrap();
    println!("{:?} {:?}", e.ops.iter().map(|o| o.name.clone()).collect::<Vec<_>>(), e.hinweise);
    assert!(e.ops.len() == 2 && e.ops.iter().all(|o| o.kind != OpKind::KonturAussen) && e.hinweise.is_empty(), "{:?}", e.hinweise);
}

/// Schälen in einer runden Tasche: eine Spirale bis zum Vollkreis, kein Abheben zwischendurch, alles geräumt
#[test]
fn peeling_a_round_pocket_never_lifts() {
    let c = P::new(50.0, 40.0);
    for st in [PocketStrategy::Adaptiv, PocketStrategy::AdaptivSpeed] {
        let mut p = Project { contours: vec![Contour { pts: circle_points(c, 35.0, 0.002), closed: true, circle: Some((c, 35.0)), depth: 0, parent: None, from_sketch: false, group: 0, relief: None }], tools: default_tools(), ..Default::default() };
        let mut o = Operation::new(OpKind::Tasche, 2, vec![0]);
        o.strategy = st;
        o.entry = Entry::Helix;
        o.depth = 4.0;
        o.stepdown = 4.0;
        p.ops = vec![o];
        let prog = generate(&p);
        assert!(prog.errors.is_empty() && prog.warnings.is_empty(), "{:?}", prog.warnings);
        // Eilgänge unter der Oberfläche: keiner
        let (segs, total) = timed(&prog.moves, P3::new(0.0, 0.0, 5.0), 3000.0);
        let tief = segs.iter().filter(|s| s.rapid && s.a.z.min(s.b.z) < -1e-6 && s.a.xy().dist(s.b.xy()) > 1e-6).count();
        let ab = segs.windows(2).filter(|w| w[0].a.z < -3.9 && w[1].b.z > w[0].b.z + 0.1).count();
        println!("{:?}: {:.0} s, Eilgänge am Grund {tief}, Abheben {ab}", st, total);
        assert!(tief == 0 && ab <= 1);
        let mut hm = HeightMap::with_res(BBox { min: P::new(10.0, 0.0), max: P::new(90.0, 80.0) }, 0.0, -5.0, 800.0);
        hm.advance(&segs, total + 1.0);
        for (q, h) in hm_cells(&hm) {
            let d = q.dist(c);
            if d < 34.85 {
                assert!(h < -3.99, "{q:?} steht noch ({h})");
            } else if d > 35.15 {
                assert!(h > -1e-6, "{q:?} zu weit");
            }
        }
    }
}

/// Haltestege von Hand: sitzen, wo man sie hinschiebt, und wandern mit den Kopien
#[test]
fn hand_placed_tabs_stay_and_follow_copies() {
    use crate::fraes::anordnen;
    let recht = Contour { pts: vec![P::new(0.0, 0.0), P::new(60.0, 0.0), P::new(60.0, 40.0), P::new(0.0, 40.0)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let loch = |x: f64| Contour { pts: circle_points(P::new(x, 20.0), 4.0, 0.002), closed: true, circle: Some((P::new(x, 20.0), 4.0)), depth: 1, parent: Some(0), from_sketch: false, group: 0, relief: None };
    let mut p = Project { contours: vec![recht, loch(12.0)], tools: default_tools(), ..Default::default() };
    let mut o = Operation::new(OpKind::KonturAussen, 2, vec![0]);
    o.depth = 5.0;
    o.tabs = true;
    let mut b = Operation::new(OpKind::Kreistasche, 2, vec![1]);
    b.depth = 5.0;
    p.ops = vec![b, o];
    assert_eq!(generate(&p).stege.len(), 4, "gleichmäßig verteilt");
    p.ops[1].tab_at = vec![P::new(20.0, 0.0), P::new(45.0, 40.0)];
    let s = generate(&p).stege;
    assert!(s.len() == 2 && s.iter().any(|s| s.p.dist(P::new(20.0, 0.0)) < 0.05) && s.iter().any(|s| s.p.dist(P::new(45.0, 40.0)) < 0.05), "{s:?}");
    // Kopie, um 90° gedreht
    let mut a = anordnen::Abb::drehen(90.0, P::new(0.0, 0.0));
    a.t = P::new(200.0, 0.0);
    let alle: std::collections::BTreeSet<usize> = [0, 1].into();
    anordnen::kopieren(&mut p, &alle, &[a]);
    let s = generate(&p).stege;
    assert!(s.len() == 4 && s.iter().any(|s| s.p.dist(P::new(200.0, 20.0)) < 0.05), "{s:?}");
    // nur die Zeichnung kopiert, Bearbeitungen danach übertragen
    let mut q = p.clone();
    q.ops.iter_mut().for_each(|o| o.contours.truncate(1));
    analyze_nesting(&mut q.contours);
    let teile = crate::fraes::platte::teile(&q, &(0..4).collect());
    assert_eq!(teile.len(), 2);
    let v = teile.iter().find(|t| t.contains(&0)).unwrap().clone();
    assert_eq!(anordnen::uebertragen(&mut q, &v, &teile), (1, 2));
    assert!(q.ops.iter().all(|o| o.contours.len() == 2));
}

/// Teil für Teil: jedes Teil wird fertig, bevor das nächste kommt – ohne zusätzlichen Werkzeugwechsel und mit gleichem Ergebnis
#[test]
fn part_by_part_finishes_each_part_first() {
    let mut cs = Vec::new();
    for k in 0..4 {
        let x = 70.0 * k as f64;
        cs.push(Contour { pts: vec![P::new(x, 0.0), P::new(x + 50.0, 0.0), P::new(x + 50.0, 40.0), P::new(x, 40.0)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
        for y in [12.0, 28.0] {
            cs.push(Contour { pts: circle_points(P::new(x + 25.0, y), 5.0, 0.002), closed: true, circle: Some((P::new(x + 25.0, y), 5.0)), depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
        }
    }
    analyze_nesting(&mut cs);
    let mut p = Project { contours: cs, tools: default_tools(), ..Default::default() };
    let mut b = Operation::new(OpKind::Kreistasche, 2, (0..12).filter(|i| i % 3 != 0).collect());
    b.depth = 4.0;
    let mut a = Operation::new(OpKind::KonturAussen, 2, (0..12).step_by(3).collect());
    a.depth = 4.0;
    p.ops = vec![b, a];
    // (Bearbeitung, Teil) in der Folge, in der geschnitten wird
    let folge = |p: &Project| {
        let prog = generate(p);
        assert!(prog.errors.is_empty() && prog.warnings.is_empty(), "{:?}", prog.warnings);
        assert_eq!(prog.teile, 4);
        let (segs, _) = timed(&prog.moves, P3::new(0.0, 0.0, 5.0), 3000.0);
        let mut v: Vec<(usize, i64)> = segs.iter().filter(|s| !s.rapid && s.b.z < -0.01).map(|s| (s.op.unwrap(), ((s.b.x + 10.0) / 70.0).floor() as i64)).collect();
        v.dedup();
        let wechsel = prog.moves.iter().filter(|m| matches!(m, Mv::ToolChange(_))).count();
        let weg: f64 = segs.iter().filter(|s| !s.rapid).map(|s| s.a.dist(s.b)).sum();
        (v, wechsel, weg)
    };
    let (v, w, l) = folge(&p);
    assert_eq!((v, w), (vec![(0, 0), (0, 1), (0, 2), (0, 3), (1, 3), (1, 2), (1, 1), (1, 0)], 1));
    p.teilweise = true;
    let (v, w, l2) = folge(&p);
    assert_eq!((v, w), (vec![(0, 0), (1, 0), (0, 1), (1, 1), (0, 2), (1, 2), (0, 3), (1, 3)], 1));
    assert!((l - l2).abs() < 0.02 * l, "gleich viel Fräsweg: {l} / {l2}");
    // zwei Werkzeuge: Wechsel bleiben bei zwei, erst alle Löcher
    p.ops[0].tool_id = 1;
    let (v, w, _) = folge(&p);
    assert_eq!(w, 2);
    assert!(v[..4].iter().all(|x| x.0 == 0) && v[4..].iter().all(|x| x.0 == 1), "{v:?}");
}

/// Übereinander liegende Umrisse (gerade eingefügte Kopien) sind einzelne Teile und liegen nach dem Ausrichten getrennt
#[test]
fn overlapping_outlines_are_separate_parts() {
    use crate::fraes::anordnen;
    use crate::fraes::platte::{self, Auftrag, Dreh};
    let k = |l: &[(f64, f64)], dx: f64, dy: f64| Contour { pts: l.iter().map(|q| P::new(q.0 * 2.0 + dx, -q.1 * 2.0 + dy)).collect(), closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let loch = |x: f64, y: f64| Contour { pts: circle_points(P::new(x, y), 10.0, 0.01), closed: true, circle: Some((P::new(x, y), 10.0)), depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    // Formen aus dem Bild des Fehlers
    let a = [(508.0, 626.0), (508.0, 998.0), (452.0, 1031.0), (130.0, 845.0)];
    let b = [(130.0, 69.0), (395.0, 329.0), (395.0, 395.0), (130.0, 655.0)];
    // A dreimal mit je einem Loch, ineinander verschoben, dazu B
    let mut cs = Vec::new();
    for (dx, dy) in [(0.0, 0.0), (6.0, 374.0), (12.0, 200.0)] {
        cs.push(k(&a, dx, dy));
        cs.push(loch(900.0 + dx, -1700.0 + dy));
    }
    cs.push(k(&b, 0.0, 0.0));
    analyze_nesting(&mut cs);
    let mut p = Project { contours: cs, tools: default_tools(), ..Default::default() };
    p.stock = Some(Rohteil { rund: false, c: P::new(625.0, 1000.0), w: 1250.0, h: 2000.0, z: 3.0 });
    let teile = platte::teile(&p, &(0..7).collect());
    let mut t: Vec<Vec<usize>> = teile.iter().map(|t| t.iter().copied().collect()).collect();
    t.sort();
    assert_eq!(t, vec![vec![0, 1], vec![2, 3], vec![4, 5], vec![6]]);
    let au = Auftrag { rohteil: p.stock.clone().unwrap(), teile: teile.iter().map(|t| platte::umriss(&p, t)).collect(), fest: vec![], abstand: 7.0, rand: 5.0, dreh: Dreh::Frei, fuellen: false, hoechstens: 0, zeit: 7.0 };
    let pl = platte::planen(&au);
    assert_eq!((pl.fehlt, pl.lagen.len()), (0, 4));
    for (t, l) in &pl.lagen {
        anordnen::anwenden(&mut p, &teile[*t], *l);
    }
    if std::env::var_os("AUTO_AUS").is_some() {
        std::fs::write("/tmp/nest.fcam", serde_json::to_string(&p).unwrap()).unwrap();
    }
    println!("belegt {:.0} mm {}", pl.breite, if pl.quer { "in Y" } else { "in X" });
    let u: Vec<Vec<P>> = [0, 2, 4, 6].iter().map(|&i| p.contours[i].pts.clone()).collect();
    for (i, l) in u.iter().enumerate() {
        assert!(l.iter().all(|q| p.stock.as_ref().unwrap().margin(*q) > 4.99));
        for m in &u[i + 1..] {
            let d = (0..l.len()).flat_map(|x| (0..m.len()).map(move |y| (x, y))).map(|(x, y)| {
                let (a, b, c, d) = (l[x], l[(x + 1) % l.len()], m[y], m[(y + 1) % m.len()]);
                dist_point_seg(a, c, d).min(dist_point_seg(b, c, d)).min(dist_point_seg(c, a, b)).min(dist_point_seg(d, a, b))
            }).fold(f64::INFINITY, f64::min);
            assert!(d > 6.99 && !point_in_poly(l[0], m) && !point_in_poly(m[0], l), "Abstand {d}");
        }
    }
    // das Loch ist bei seinem Teil geblieben
    for i in [0, 2, 4] {
        assert!(point_in_poly(p.contours[i + 1].center(), &p.contours[i].pts));
    }
}

/// Große Kreise sind Taschen bzw. Durchbrüche, kleine bleiben Löcher
#[test]
fn auto_big_circles_are_pockets() {
    use crate::fraes::auto::*;
    let kreis = |x: f64, y: f64, r: f64| Contour { pts: circle_points(P::new(x, y), r, 0.002), closed: true, circle: Some((P::new(x, y), r)), depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let platte = Contour { pts: vec![P::new(10.0, 10.0), P::new(210.0, 10.0), P::new(210.0, 130.0), P::new(10.0, 130.0)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let r = Rohteil { rund: false, c: P::new(110.0, 70.0), w: 220.0, h: 140.0, z: 12.0 };
    let w = Wunsch { rohteil: r, durch: 0.3, planen: false, stege: true, fasen: false, gewinde: vec![], lage_fest: true, ohne_aussen: false, flaechen: true };
    // Kreise: Mitte, Radius, Boden → erwartete Bearbeitungen
    let faelle: Vec<(&str, Vec<(f64, f64, f64, Boden)>, Vec<(OpKind, &str)>)> = vec![
        ("Tasche", vec![(60.0, 70.0, 30.0, Boden::Tief(5.0))], vec![(OpKind::Tasche, "Tasche Ø60 · 5 tief")]),
        ("drei gleiche", vec![(40.0, 70.0, 15.0, Boden::Tief(5.0)), (100.0, 70.0, 15.0, Boden::Tief(5.0)), (160.0, 70.0, 15.0, Boden::Tief(5.0))], vec![(OpKind::Tasche, "3 × Tasche Ø30 · 5 tief")]),
        ("Lagersitz", vec![(110.0, 70.0, 26.0, Boden::Tief(7.0)), (110.0, 70.0, 20.0, Boden::Durch)], vec![(OpKind::Tasche, "Tasche Ø52 · 7 tief"), (OpKind::KonturInnen, "Durchbruch Ø40")]),
        ("Durchbruch weit", vec![(110.0, 70.0, 45.0, Boden::Durch)], vec![(OpKind::KonturInnen, "Durchbruch Ø90")]),
        ("Senkung klein", vec![(110.0, 70.0, 7.0, Boden::Tief(4.0)), (110.0, 70.0, 4.0, Boden::Durch)], vec![(OpKind::Kreistasche, "Loch Ø14"), (OpKind::Kreistasche, "Loch durch Ø8")]),
        ("Zapfen in der Mitte", vec![(110.0, 70.0, 30.0, Boden::Tief(6.0)), (110.0, 70.0, 10.0, Boden::Steht)], vec![(OpKind::Tasche, "Tasche 6 tief")]),
        ("außer der Mitte", vec![(110.0, 70.0, 30.0, Boden::Tief(6.0)), (120.0, 75.0, 3.0, Boden::Durch), (95.0, 70.0, 11.0, Boden::Tief(9.0))], vec![(OpKind::Tasche, "Tasche Ø60 · 6 tief"), (OpKind::Tasche, "Tasche Ø22 · 3 tief")]),
    ];
    for (n, ks, soll) in faelle {
        let mut cs = vec![platte.clone()];
        let mut art = vec![Boden::Steht];
        for (x, y, r, b) in ks {
            cs.push(kreis(x, y, r));
            art.push(b);
        }
        let (l, _) = aus_zeichnung(&cs, &art, 12.0, None);
        let e = planen_liegend(&l, &default_tools(), &Settings::default(), &w).unwrap();
        println!("== {n} {:.1} min", e.minuten);
        for o in &e.ops {
            println!("   T{:<2} {:<28} {:?} Z {:.2} tief {:.2} Stege {}", o.tool_id, o.name, o.kind, o.z_top, o.depth, o.tabs);
        }
        println!("   {:?}", e.hinweise);
        for (k, name) in soll {
            assert!(e.ops.iter().any(|o| o.kind == k && o.name == name), "{n}: {name} fehlt");
        }
        assert!(!e.hinweise.iter().any(|h| h.starts_with("Achtung") || h.starts_with("Fehler") || h.starts_with("Nicht fertig") || h.contains("ausgelassen")), "{n}: {:?}", e.hinweise);
        assert!(e.ops.iter().filter(|o| o.kind == OpKind::KonturInnen).all(|o| o.tabs));
    }
}

/// Ausrichten: Abstand überall eingehalten (auch bei schrägen Lagen), dicht genug, viele Teile bleiben in der Zeit
#[test]
fn aligning_is_tight_and_keeps_the_gap() {
    use crate::fraes::platte::{self, Auftrag, Dreh};
    let t = std::fs::read_to_string("Testdateien/test_ausrichten_10_teile.dxf").unwrap();
    let p = Project { contours: build_contours(crate::fraes::dxf::parse_dxf(&t, 0.002).unwrap(), 0.05), ..Default::default() };
    let zehn: Vec<Vec<Vec<P>>> = platte::teile(&p, &(0..p.contours.len()).collect()).iter().map(|t| platte::umriss(&p, t)).collect();
    assert_eq!(zehn.len(), 10);
    let viele: Vec<Vec<Vec<P>>> = (0..150).map(|k| zehn[k % 10].clone()).collect();
    for (teile, b, h, dicht) in [(zehn.clone(), 300.0, 200.0, 0.62), (viele, 1200.0, 600.0, 0.55)] {
        let r = Rohteil { rund: false, c: P::new(b / 2.0, h / 2.0), w: b, h, z: 5.0 };
        let t0 = std::time::Instant::now();
        let pl = platte::planen(&Auftrag { rohteil: r, teile: teile.clone(), fest: vec![], abstand: 4.0, rand: 0.0, dreh: Dreh::Frei, fuellen: false, hoechstens: 0, zeit: 4.0 });
        let fl: f64 = teile.iter().map(|t| area(&t[0]).abs()).sum();
        let d = fl / (pl.breite * if pl.quer { b } else { h });
        println!("{} Teile: {:.1} mm, Dichte {:.3}, {:?}", teile.len(), pl.breite, d, t0.elapsed());
        assert!(pl.fehlt == 0 && pl.lagen.len() == teile.len() && d > dicht, "Dichte {d}");
        assert!(t0.elapsed().as_secs_f64() < 25.0);
        let mut da: Vec<usize> = pl.lagen.iter().map(|l| l.0).collect();
        da.sort_unstable();
        da.dedup();
        assert_eq!(da.len(), teile.len(), "jedes Teil genau einmal");
        let l: Vec<Vec<P>> = pl.lagen.iter().map(|(t, m)| teile[*t][0].iter().map(|q| m.p(*q)).collect()).collect();
        let bb: Vec<BBox> = l.iter().map(|l| BBox::of(l)).collect();
        for (i, a) in l.iter().enumerate() {
            assert!(bb[i].min.x > -0.01 && bb[i].min.y > -0.01 && bb[i].max.x < b + 0.01 && bb[i].max.y < h + 0.01, "ragt hinaus");
            for (j, c) in l.iter().enumerate() {
                if i == j || bb[i].min.x > bb[j].max.x + 4.0 || bb[j].min.x > bb[i].max.x + 4.0 || bb[i].min.y > bb[j].max.y + 4.0 || bb[j].min.y > bb[i].max.y + 4.0 {
                    continue;
                }
                assert!(!point_in_poly(a[0], c), "ineinander");
                let min = a.iter().map(|q| (0..c.len()).map(|k| {
                    let (s, e) = (c[k], c[(k + 1) % c.len()]);
                    let d = e.sub(s);
                    let t = if d.dot(d) > 0.0 { (q.sub(s).dot(d) / d.dot(d)).clamp(0.0, 1.0) } else { 0.0 };
                    q.dist(s.lerp(e, t))
                }).fold(f64::INFINITY, f64::min)).fold(f64::INFINITY, f64::min);
                assert!(min > 3.97, "Abstand nur {min}");
            }
        }
    }
}

/// Die Puzzle-Dateien laden vollständig und passen ausgerichtet auf ihre Platte
#[test]
fn puzzle_files_load_and_fit() {
    use crate::fraes::platte::{self, Auftrag, Dreh};
    for (f, n, b, h, ab) in [("puzzle_8_schraeg", 8, 800.0, 500.0, 6.0), ("puzzle_12_gerade", 12, 1000.0, 500.0, 6.0), ("4_grosse", 4, 1250.0, 2000.0, 7.0)] {
        let t = std::fs::read_to_string(format!("Testdateien/test_ausrichten_{f}.dxf")).unwrap();
        let p = Project { contours: build_contours(crate::fraes::dxf::parse_dxf(&t, 0.002).unwrap(), 0.05), ..Default::default() };
        let teile: Vec<Vec<Vec<P>>> = platte::teile(&p, &(0..p.contours.len()).collect()).iter().map(|t| platte::umriss(&p, t)).collect();
        assert_eq!(teile.len(), n, "{f}");
        let r = Rohteil { rund: false, c: P::new(b / 2.0, h / 2.0), w: b, h, z: 5.0 };
        let pl = platte::planen(&Auftrag { rohteil: r, teile, fest: vec![], abstand: ab, rand: 0.0, dreh: Dreh::Frei, fuellen: false, hoechstens: 0, zeit: 4.0 });
        println!("{f}: {:.0} mm quer {}", pl.breite, pl.quer);
        assert_eq!(pl.fehlt, 0, "{f}");
        assert!(n != 4 || !pl.quer && pl.breite < 960.0, "{f}: {:.0} mm", pl.breite);
    }
}

/// Netz einer Höhenfunktion über einem Rechteck, dazu Seitenwände bis `-dick`
fn hoehennetz(w: f64, h: f64, st: f64, dick: f64, f: &dyn Fn(f64, f64) -> f64) -> Vec<[[f64; 3]; 3]> {
    let (nx, ny) = ((w / st).round() as usize, (h / st).round() as usize);
    let p = |i: usize, j: usize| {
        let (x, y) = (w * i as f64 / nx as f64, h * j as f64 / ny as f64);
        [x, y, f(x, y)]
    };
    let mut t = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            t.push([p(i, j), p(i + 1, j), p(i + 1, j + 1)]);
            t.push([p(i, j), p(i + 1, j + 1), p(i, j + 1)]);
        }
    }
    let mut wand = |a: [f64; 3], b: [f64; 3]| {
        let u = |q: [f64; 3]| [q[0], q[1], -dick];
        t.push([a, u(a), u(b)]);
        t.push([a, u(b), b]);
    };
    for i in 0..nx {
        wand(p(i, 0), p(i + 1, 0));
        wand(p(i + 1, ny), p(i, ny));
    }
    for j in 0..ny {
        wand(p(nx, j), p(nx, j + 1));
        wand(p(0, j + 1), p(0, j));
    }
    let u = |x: f64, y: f64| [x, y, -dick];
    t.push([u(0.0, 0.0), u(w, h), u(w, 0.0)]);
    t.push([u(0.0, 0.0), u(0.0, h), u(w, h)]);
    t
}

fn flaechen_faelle() -> Vec<(&'static str, f64, f64, f64, Box<dyn Fn(f64, f64) -> f64>)> {
    vec![
        ("Welle", 80.0, 60.0, 15.0, Box::new(|x, y| -5.0 + 4.0 * (x / 9.0).sin() * (y / 11.0).cos() - 1.0)),
        ("Halbkugel", 60.0, 60.0, 24.0, Box::new(|x, y| {
            let d = (x - 30.0).hypot(y - 30.0);
            if d < 20.0 { -20.0 + (400.0 - d * d).sqrt() } else { -20.0 }
        })),
        ("Mulde", 60.0, 50.0, 15.0, Box::new(|x, y| {
            let d = (x - 30.0).hypot((y - 25.0) * 1.3);
            if d < 22.0 { -10.0 * (1.0 - (d / 22.0).powi(2)) } else { 0.0 }
        })),
        ("Rampe mit Stufe", 60.0, 40.0, 14.0, Box::new(|x, _| if x < 20.0 { 0.0 } else if x < 21.0 { -8.0 * (x - 20.0) } else { (-8.0 + (x - 21.0) * 0.2).min(0.0) })),
    ]
}

/// 3D schruppen und schlichten, simulieren und mit der Sollfläche vergleichen
#[test]
fn milling_3d_surfaces_matches_the_mesh() {
    use crate::fraes::relief::{self, Relief};
    for (name, w, h, dick, f) in flaechen_faelle() {
        let netz = hoehennetz(w, h, 0.5, dick, &*f);
        let rel = Relief { netz: relief::merken(&netz), lage: crate::fraes::anordnen::Abb::schieben(P::new(20.0, 20.0)), z0: 0.0, grenze: false };
        let mut c = Contour { pts: vec![P::new(20.0, 20.0), P::new(20.0 + w, 20.0), P::new(20.0 + w, 20.0 + h), P::new(20.0, 20.0 + h)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
        c.relief = Some(rel);
        let mut p = Project { contours: vec![c], tools: default_tools(), stock: Some(Rohteil { rund: false, c: P::new(20.0 + w / 2.0, 20.0 + h / 2.0), w: w + 40.0, h: h + 40.0, z: dick }), ..Default::default() };
        let tief = -(0..=600).flat_map(|i| (0..=400).map(move |j| (i, j))).map(|(i, j)| f(w * i as f64 / 600.0, h * j as f64 / 400.0)).fold(0.0, f64::min);
        for (strat, bahn) in [(PocketStrategy::Konturparallel, Bahn3d::Beides), (PocketStrategy::Adaptiv, Bahn3d::Hoehenlinien)] {
            let mut o1 = Operation::new(OpKind::Schruppen3d, 2, vec![0]);
            o1.depth = tief;
            o1.strategy = strat;
            let mut o2 = Operation::new(OpKind::Schlichten3d, 6, vec![0]);
            o2.depth = tief;
            o2.bahn3d = bahn;
            p.ops = vec![o1, o2];
            let t0 = std::time::Instant::now();
            let prog = generate(&p);
            let dt = t0.elapsed();
            assert!(prog.errors.is_empty() && prog.warnings.is_empty(), "{name}: {:?} {:?}", prog.errors, prog.warnings);
            let (segs, zeit) = timed(&prog.moves, P3::new(0.0, 0.0, 5.0), 3000.0);
            let mut bb = BBox::empty();
            bb.add(P::new(10.0, 10.0));
            bb.add(P::new(30.0 + w, 30.0 + h));
            let mut hm = HeightMap::with_res(bb, 0.0, -dick, 900.0);
            // Eilgang nie im Material
            let mut hit = 0;
            for s in segs.iter().filter(|s| s.rapid && s.a.z.min(s.b.z) < -1e-6) {
                hm.advance(&segs, s.t0);
                let r = s.tool.as_ref().map_or(1.0, |t| t.diameter / 2.0) * 0.6;
                let q = if s.a.z < s.b.z { s.a } else { s.b };
                for k in 0..8 {
                    let c = P::polar(q.xy(), r, k as f64 * 0.785);
                    let (i, j) = (((c.x - hm.x0) / hm.cell) as isize, ((c.y - hm.y0) / hm.cell) as isize);
                    if i >= 0 && j >= 0 && (i as usize) < hm.nx && (j as usize) < hm.ny && hm.h[j as usize * hm.nx + i as usize] as f64 > q.z + 1.2 {
                        hit += 1;
                    }
                }
            }
            hm.advance(&segs, zeit + 1.0);
            let (mut zu_tief, mut zu_hoch, mut n, mut mittel, mut grob) = (0.0f64, 0.0f64, 0, 0.0, 0);
            for j in 0..hm.ny {
                for i in 0..hm.nx {
                    let (x, y) = (hm.x0 + (i as f64 + 0.5) * hm.cell - 20.0, hm.y0 + (j as f64 + 0.5) * hm.cell - 20.0);
                    if x < 0.3 || y < 0.3 || x > w - 0.3 || y > h - 0.3 {
                        continue;
                    }
                    let d = hm.h[j * hm.nx + i] as f64 - f(x, y);
                    // an Stufen zählt der tiefste Wert in der Nähe
                    let lo = [(-0.2, 0.0), (0.2, 0.0), (0.0, -0.2), (0.0, 0.2)].iter().map(|q| f(x + q.0, y + q.1)).fold(f(x, y), f64::min);
                    zu_tief = zu_tief.max(lo - hm.h[j * hm.nx + i] as f64);
                    zu_hoch = zu_hoch.max(d);
                    mittel += d;
                    n += 1;
                    grob += (d > 0.1) as usize;
                }
            }
            println!("== {name:<16} {:<16} {:<12} zu tief {zu_tief:.3}  höchster Rest {zu_hoch:.2}  Mittel {:.3}  über 0,1: {:.1} %  {:.1} min  {} Bewegungen, gerechnet {:.1} s  Eilgang {hit}", strat.short(), bahn.label(), mittel / n as f64, grob as f64 * 100.0 / n as f64, zeit / 60.0, prog.moves.len(), dt.as_secs_f64());
            assert!(zu_tief < 0.08 && hit == 0, "{name}: {zu_tief} mm zu tief, Eilgang {hit}");
            // sanfte Flächen werden überall fertig, steile Innenecken behalten den Radius der Kugel
            if bahn == Bahn3d::Beides {
                assert!(zu_hoch < if name == "Welle" || name == "Mulde" { 0.06 } else { 2.3 }, "{name}: {zu_hoch} mm Rest");
            }
        }
    }
}

/// Relief ohne ebene Oberseite: Die Unterseite wird erkannt, und die Automatik fräst es fertig
#[test]
fn relief_from_stl_lies_on_its_flat_side() {
    use crate::fraes::auto::*;
    let k = crate::step::koerper::Koerper::aus_datei(std::path::Path::new("Testdateien/test_3d_relief.stl")).unwrap();
    let (i, unten) = k.beste_lage().unwrap();
    assert!(unten, "die einzige große ebene Fläche ist unten");
    let l = k.liegend(&k.ablage_seite(i, 0, true).unwrap());
    let r = Rohteil { rund: false, c: P::new(60.0, 50.0), w: 120.0, h: 100.0, z: l.dicke };
    let w = Wunsch { rohteil: r, durch: 0.3, planen: true, stege: true, fasen: true, gewinde: vec![], lage_fest: false, ohne_aussen: false, flaechen: true };
    let e = planen_liegend(&l, &default_tools(), &Settings::default(), &w).unwrap();
    println!("== Relief {:.1} min", e.minuten);
    for o in &e.ops {
        println!("== T{:<2} {:<28} {:?} Z {:.2} tief {:.2}", o.tool_id, o.name, o.kind, o.z_top, o.depth);
    }
    println!("== {:?}", e.hinweise);
    assert!(e.ops.iter().any(|o| o.kind == OpKind::Schruppen3d) && e.ops.iter().any(|o| o.kind == OpKind::Schlichten3d));
    assert!(!e.hinweise.iter().any(|h| h.starts_with("Achtung") || h.starts_with("Nicht fertig") || h.starts_with("Fehler")), "{:?}", e.hinweise);
    // Speichern und Laden behält die Fläche; ohne sie steht nur die Nummer im Rückgängig-Text
    let p = Project { contours: e.contours, ops: e.ops, tools: default_tools(), ..Default::default() };
    let t = crate::fraes::relief::projekt_text(&p).unwrap();
    assert!(serde_json::to_string(&p).unwrap().len() < t.len() / 3);
    let mut q: Project = serde_json::from_str(&t).unwrap();
    assert_eq!(q.netze.len(), 1);
    assert_eq!(crate::fraes::relief::netze_laden(&mut q), 0);
    assert!(q.netze.is_empty() && q.contours.iter().any(|c| c.relief.is_some()));
    assert_eq!(generate(&q).moves.len(), generate(&p).moves.len());
}

/// Automatik mit Rundungen und Freiformen: 3D-Bahnen nur dort, nichts zu tief, nichts vergessen
#[test]
fn auto_mills_curved_faces_in_3d() {
    use crate::fraes::auto::*;
    for f in ["test_3d_griffschale.step", "test_3d_kuppel.step"] {
        let k = crate::step::koerper::Koerper::aus_datei(std::path::Path::new(&format!("Testdateien/{f}"))).unwrap();
        let (i, unten) = k.beste_lage().unwrap();
        assert!(!unten, "{f}");
        let l = k.liegend(&k.ablage(i, 0).unwrap());
        let w = Wunsch { rohteil: Rohteil { rund: false, c: P::new(100.0, 80.0), w: 200.0, h: 160.0, z: l.dicke + 1.0 }, durch: 0.3, planen: true, stege: true, fasen: true, gewinde: vec![], lage_fest: false, ohne_aussen: false, flaechen: true };
        let e = planen_liegend(&l, &default_tools(), &Settings::default(), &w).unwrap();
        println!("== {f} {:.1} min {:?} {:?}", e.minuten, e.ops.iter().map(|o| &o.name).collect::<Vec<_>>(), e.hinweise);
        assert!(e.ops.iter().any(|o| o.kind == OpKind::Schruppen3d) && e.ops.iter().any(|o| o.kind == OpKind::Schlichten3d));
        assert!(!e.hinweise.iter().any(|h| h.starts_with("Achtung") || h.starts_with("Fehler") || h.starts_with("Nicht fertig")), "{f}: {:?}", e.hinweise);
        let ohne = planen_liegend(&l, &default_tools(), &Settings::default(), &Wunsch { flaechen: false, ..w }).unwrap();
        assert!(!ohne.ops.iter().any(|o| o.kind.ist_3d()));
    }
}

/// Mehrere Bearbeitungen mit genau demselben Außenrand: jede behält ihre Inseln
#[test]
fn islands_survive_identical_outlines() {
    let r = |a: f64, b: f64| Contour { pts: vec![P::new(a, a), P::new(b, a), P::new(b, b), P::new(a, b)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let mut p = Project { contours: vec![r(0.0, 100.0), r(0.0, 100.0), r(20.0, 80.0), r(20.0, 80.0)], tools: default_tools(), ..Default::default() };
    analyze_nesting(&mut p.contours);
    for (aussen, insel) in [(0, 2), (1, 3), (0, 3), (1, 2)] {
        let mut o = Operation::new(OpKind::Tasche, 2, vec![aussen]);
        (o.islands, o.insel, o.nur_inseln) = (vec![insel], Some(true), true);
        assert_eq!(pocket_areas(&p, &o), vec![(aussen, vec![insel])]);
    }
}

/// Versatz: Das langsame, sichere Verfahren liefert dasselbe wie das schnelle
#[test]
fn safe_offset_agrees_with_the_fast_one() {
    let k = |r: f64| circle_points(P::new(0.0, 0.0), r, 0.005);
    let q = vec![P::new(-30.0, -20.0), P::new(30.0, -20.0), P::new(30.0, 25.0), P::new(-30.0, 25.0)];
    for d in [3.0, -3.0] {
        let summe = |l: &[Vec<P>]| l.iter().map(|l| area(l)).sum::<f64>();
        let (a, b) = (summe(&offset_region(&vec![q.clone(), k(8.0)], d, 0.01)), summe(&offset_sicher(&[q.clone(), k(8.0)], d, 0.01)));
        assert!((a - b).abs() < 4.0, "{d}: {a} gegen {b}");
    }
}

/// Material umstellen: Startwerte sind plausibel, eigene Werte kommen zurück
#[test]
fn material_switch_keeps_own_values() {
    use crate::fraes::material;
    let a = WorkArea { max_rpm: 18000.0, max_feed: 3000.0, ..Default::default() };
    let alt = default_tools();
    let mut t = alt.clone();
    for m in &material::LISTE {
        material::umstellen(&mut t, m.key, &a);
        for w in &t {
            assert!(w.rpm <= 18000.0 && w.rpm > 500.0 && w.feed <= 3000.0 && w.feed >= 5.0 && w.stepdown > 0.0 && w.stepdown <= w.diameter * 1.01, "{} {:?}", m.name, w);
        }
    }
    material::umstellen(&mut t, "alu", &a);
    let alu = t[1].stepdown;
    t[1].stepdown = 0.77;
    material::umstellen(&mut t, "stahl", &a);
    assert!(t[1].stepdown < alu && t[1].rpm < 9000.0);
    material::umstellen(&mut t, "alu", &a);
    assert_eq!(t[1].stepdown, 0.77);
    material::umstellen(&mut t, "", &a);
    for (x, y) in t.iter().zip(&alt) {
        assert_eq!((x.rpm, x.feed, x.plunge, x.stepdown), (y.rpm, y.feed, y.plunge, y.stepdown));
    }
}

/// Größte Tiefe, um die der Fräser irgendwo auf einmal ins volle Material geht, je Bearbeitung (mm): Höhenbild mit Zelle `h`
#[cfg(test)]
fn groesster_eingriff(p: &Project, moves: &[Mv], dicke: f64, h: f64) -> Vec<(f64, P3)> {
    let bb = p.stock.as_ref().map(|s| s.bbox()).unwrap();
    let (nx, ny) = (((bb.max.x - bb.min.x) / h) as usize + 1, ((bb.max.y - bb.min.y) / h) as usize + 1);
    let mut z = vec![0f32; nx * ny];
    let mut out = vec![(0.0f64, P3::new(0.0, 0.0, 0.0)); p.ops.len()];
    let (segs, _, _) = crate::fraes::cam::preview(moves, P3::new(0.0, 0.0, p.settings.safe_z));
    for s in &segs {
        let Some(oi) = s.op else { continue };
        let Some(t) = p.tool(p.ops[oi].tool_id) else { continue };
        let r = t.diameter / 2.0;
        let form = t.corner_r_eff();
        let n = (s.a.dist(s.b) / (h * 0.7)).ceil().max(1.0) as usize;
        for k in 0..=n {
            let f = k as f64 / n as f64;
            let q = P3::new(s.a.x + (s.b.x - s.a.x) * f, s.a.y + (s.b.y - s.a.y) * f, s.a.z + (s.b.z - s.a.z) * f);
            if q.z > 0.0 {
                continue;
            }
            let (i0, i1) = ((((q.x - r - bb.min.x) / h).ceil().max(0.0)) as usize, ((q.x + r - bb.min.x) / h).floor().min(nx as f64 - 1.0));
            let (j0, j1) = ((((q.y - r - bb.min.y) / h).ceil().max(0.0)) as usize, ((q.y + r - bb.min.y) / h).floor().min(ny as f64 - 1.0));
            if i1 < 0.0 || j1 < 0.0 {
                continue;
            }
            let (mut zellen, mut tief) = (0, 0.0f64);
            for j in j0..=j1 as usize {
                for i in i0..=i1 as usize {
                    let d = (bb.min.x + i as f64 * h - q.x).hypot(bb.min.y + j as f64 * h - q.y);
                    if d > r {
                        continue;
                    }
                    let e = (d - (r - form)).max(0.0);
                    let unten = q.z + form - (form * form - e * e).max(0.0).sqrt();
                    let c = &mut z[j * nx + i];
                    let weg = *c as f64 - unten;
                    if weg > 0.0 {
                        if weg > out[oi].0 {
                            zellen += 1;
                            tief = tief.max(weg);
                        }
                        *c = unten as f32;
                    }
                }
            }
            // einzelne Zellen am Rand sind Rundung des Rasters
            if zellen >= 3 {
                out[oi] = (tief.min(dicke), q);
            }
        }
    }
    out
}

/// 3D-Schruppen und Räumen gehen nirgends tiefer auf einmal hinein, als eingestellt ist (auch bei zackigen Umrissen)
#[test]
fn roughing_never_exceeds_the_stepdown() {
    use crate::fraes::{anordnen::Abb, cam, relief};
    let k = crate::step::koerper::Koerper::aus_datei(std::path::Path::new("Testdateien/test_3d_relief.stl")).unwrap();
    let (i, u) = k.beste_lage().unwrap();
    let l = k.liegend(&k.ablage_seite(i, 0, u).unwrap());
    let g = |a: usize| l.tris.iter().flatten().fold([f64::INFINITY, f64::NEG_INFINITY], |m, p| [m[0].min(p[a]), m[1].max(p[a])]);
    let (x, y) = (g(0), g(1));
    let (w, h) = (x[1] - x[0], y[1] - y[0]);
    let mut p = Project { tools: default_tools(), stock: Some(Rohteil { rund: false, c: P::new(w / 2.0, h / 2.0), w: w + 20.0, h: h + 20.0, z: l.dicke }), ..Default::default() };
    let netz = relief::merken(&l.tris);
    p.contours.push(Contour { pts: vec![P::new(0.0, 0.0), P::new(w, 0.0), P::new(w, h), P::new(0.0, h)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: Some(relief::Relief { netz, lage: Abb::schieben(P::new(-x[0], -y[0])), z0: 0.0, grenze: false }) });
    let mut a = Operation::new(OpKind::Schruppen3d, 2, vec![0]);
    a.depth = relief::tiefe(&p, 0).unwrap();
    let zu = p.tool(2).unwrap().stepdown;
    for s in [PocketStrategy::Konturparallel, PocketStrategy::Spirale] {
        a.strategy = s;
        p.ops = vec![a.clone()];
        let e = groesster_eingriff(&p, &cam::generate(&p).moves, l.dicke, 0.3);
        assert!(e[0].0 > 0.2 && e[0].0 < zu + 0.1, "{s:?}: {e:?}, eingestellt {zu}");
    }
}

/// Versatz nach innen: ein schmaler Hals zwischen zwei Kammern darf keine Kammer verschlucken
#[test]
fn offset_keeps_every_chamber() {
    let mut seed = 7u64;
    let mut z = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5 };
    // zackige Hantel: links und rechts eine Kammer, dazwischen 6 mm
    let ecken = [(0.0, 0.0), (40.0, 0.0), (40.0, 17.0), (60.0, 17.0), (60.0, 0.0), (100.0, 0.0), (100.0, 40.0), (60.0, 40.0), (60.0, 23.0), (40.0, 23.0), (40.0, 40.0), (0.0, 40.0)];
    let mut l = Vec::new();
    for i in 0..ecken.len() {
        let (a, b) = (P::new(ecken[i].0, ecken[i].1), P::new(ecken[(i + 1) % ecken.len()].0, ecken[(i + 1) % ecken.len()].1));
        let n = (a.dist(b) / 0.4) as usize;
        l.extend((0..n).map(|k| a.lerp(b, k as f64 / n as f64)).map(|q| P::new(q.x + z() * 0.01, q.y + z() * 0.01)));
    }
    for k in 1..19 {
        let d = k as f64;
        let r = offset_region(&vec![l.clone()], d, 0.01);
        let drin = |q: P| r.iter().filter(|l| point_in_poly(q, l)).count() % 2 == 1;
        assert!(drin(P::new(20.0, 20.3)) && drin(P::new(80.0, 20.3)), "Abstand {d}");
    }
}

/// Inselerkennung: ohne 3D-Teil alles, was direkt in der Tasche liegt; mit 3D-Teil nur, was wirklich stehen bleibt
#[test]
fn islands_are_found() {
    use crate::fraes::{anordnen::Abb, relief};
    let r = |a: f64, b: f64, c: f64, d: f64| Contour { pts: vec![P::new(a, b), P::new(c, b), P::new(c, d), P::new(a, d)], closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    // Tasche 0, Zapfen 1 mit Loch 2, Vertiefung 3
    let mut p = Project { contours: vec![r(0.0, 0.0, 100.0, 60.0), r(10.0, 10.0, 40.0, 40.0), r(20.0, 20.0, 30.0, 30.0), r(60.0, 10.0, 80.0, 40.0)], tools: default_tools(), ..Default::default() };
    analyze_nesting(&mut p.contours);
    p.contours.push(Contour { pts: circle_points(P::new(90.0, 50.0), 3.0, 0.01), circle: Some((P::new(90.0, 50.0), 3.0)), ..r(0.0, 0.0, 1.0, 1.0) });
    assert_eq!(relief::inseln(&p, 0, -5.0), vec![1, 3]);
    let eben = |a: f64, b: f64, c: f64, d: f64, z: f64| [[[a, b, z], [c, b, z], [c, d, z]], [[a, b, z], [c, d, z], [a, d, z]]];
    let mut t = Vec::new();
    t.extend(eben(-10.0, -10.0, 110.0, 70.0, -5.0));
    t.extend(eben(10.0, 10.0, 40.0, 40.0, 0.0));
    p.contours[0].relief = Some(relief::Relief { netz: relief::merken(&t), lage: Abb::schieben(P::new(0.0, 0.0)), z0: 0.0, grenze: false });
    assert_eq!(relief::inseln(&p, 0, -5.0), vec![1]);
    assert!(relief::inseln(&p, 0, 0.0).is_empty());
}

/// Gewicht: ausgeschnittene Platte und Würfel als 3D-Teil
#[test]
fn weights_add_up() {
    use crate::fraes::{cam, gewicht};
    let q = |a: f64, b: f64| vec![P::new(a, a), P::new(b, a), P::new(b, b), P::new(a, b)];
    let roh = Rohteil { rund: false, c: P::new(50.0, 50.0), w: 100.0, h: 100.0, z: 10.0 };
    let mut p = Project { contours: vec![Contour { pts: q(20.0, 80.0), closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None }], tools: default_tools(), stock: Some(roh.clone()), ..Default::default() };
    let mut o = Operation::new(OpKind::KonturAussen, 2, vec![0]);
    (o.depth, o.tabs) = (10.3, false);
    p.ops = vec![o];
    let g = cam::generate(&p);
    let (segs, total) = cam::timed(&g.moves, P3::new(0.0, 0.0, 5.0), 3000.0);
    let v = gewicht::rechnen(&roh, &segs, total, &[q(20.0, 80.0)], &[], 6.0);
    // Nut 6 mm breit um 60 × 60
    let nut = (72.0 * 72.0 - 3600.0 - (4.0 - std::f64::consts::PI) * 36.0) * 10.0;
    assert!((v.roh - 1e5).abs() < 1.0 && (v.teil - 36000.0).abs() < 900.0 && (v.spaene - nut).abs() < 900.0, "{v:?} {nut}");
    assert!((v.teil + v.spaene + v.rest - v.roh).abs() < 1.0);
    assert_eq!((gewicht::text(1e6, 2.7), gewicht::text(1e5, 2.7), gewicht::text(1000.0, 0.5)), ("2,70 kg".into(), "270 g".into(), "0,5 g".into()));
}

/// Geladene Konturen als Skizze: gleiche Form zurück, Rundungen als Rundung, Kreise als Kreis
#[test]
fn loaded_contours_become_a_sketch() {
    use crate::profile::Corner;
    let k = |pts: Vec<P>| Contour { pts, closed: true, circle: None, depth: 0, parent: None, from_sketch: false, group: 0, relief: None };
    let bogen = |c: (f64, f64), r: f64, a: f64, b: f64| arc_points(P::new(c.0, c.1), r, a.to_radians(), b.to_radians(), true, 0.005);
    // Rechteck 60 × 40 mit R5, auch im negativen Bereich; Langloch; Sechskant; Kreis; offene Linie
    let mut re = Vec::new();
    for (c, a) in [((25.0, 15.0), 0.0), ((-25.0, 15.0), 90.0), ((-25.0, -15.0), 180.0), ((25.0, -15.0), 270.0)] {
        re.extend(bogen(c, 5.0, a, a + 90.0));
    }
    let mut lang = bogen((10.0, 0.0), 4.0, -90.0, 90.0);
    lang.extend(bogen((-10.0, 0.0), 4.0, 90.0, 270.0));
    let sechs: Vec<P> = (0..6).map(|i| (i as f64 * 60f64).to_radians()).map(|t| P::new(100.0 + 9.0 * t.cos(), 9.0 * t.sin())).collect();
    let kreis = Contour { circle: Some((P::new(60.0, -10.0), 3.25)), ..k(circle_points(P::new(60.0, -10.0), 3.25, 0.005)) };
    let offen = Contour { closed: false, ..k(vec![P::new(0.0, 50.0), P::new(20.0, 55.0), P::new(40.0, 50.0)]) };
    let p = Project { contours: vec![k(re), k(lang), k(sechs), kreis, offen], ..Default::default() };
    let sk = crate::fraes::umzeichnen::skizze(&p, &[0, 1, 2, 3, 4], None, 0.005);
    let r5 = sk.pts.iter().filter(|p| matches!(p.corner, Corner::Radius(r) if (r - 5.0).abs() < 1e-9)).count();
    assert_eq!((r5, sk.edges.iter().filter(|e| e.radius != 0.0).count()), (4, 4), "{:?}", sk.edges);
    // 4 + (2 + 4) + 6 + 2 Kanten
    assert_eq!(sk.edges.len(), 18);
    let neu = contours_from_sketch(&sk);
    assert_eq!(neu.len(), 5);
    for a in &p.contours {
        let n = neu.iter().filter(|b| b.closed == a.closed && b.bbox().min.dist(a.bbox().min) < 0.01 && b.bbox().max.dist(a.bbox().max) < 0.01).collect::<Vec<_>>();
        assert_eq!(n.len(), 1);
        if a.closed {
            assert!((area(&n[0].pts).abs() - area(&a.pts).abs()).abs() < 0.004 * area(&a.pts).abs());
        }
    }
    // breiter ziehen: die Rundungen bleiben rund
    let mut sk = crate::fraes::umzeichnen::skizze(&p, &[0], None, 0.005);
    let e = (0..4).find(|&i| (sk.pts[sk.edges[i].a].r - sk.pts[sk.edges[i].b].r).abs() < 1e-6).unwrap();
    sk.cons.push(crate::sketch::Con::Len(e, 80.0));
    assert!(sk.solve(None) < 1e-6);
    let c = contours_from_sketch(&sk);
    let (b, a) = (c[0].bbox(), area(&c[0].pts).abs());
    assert!((b.max.x - b.min.x - 80.0).abs() < 1e-3 && (a - (80.0 * 40.0 - (4.0 - std::f64::consts::PI) * 25.0)).abs() < 0.3, "{a}");
}


/// DXF mit altem Mac-Zeilenende (nur CR), auch gemischt mit CR LF, liest sich wie die normale
#[test]
fn dxf_with_cr_line_ends() {
    let t = std::fs::read_to_string("Testdateien/fraesteil_gehaeusedeckel.dxf").unwrap().replace("\r\n", "\n");
    let soll = crate::fraes::dxf::parse_dxf(&t, 0.002).unwrap();
    let gemischt: String = t.lines().enumerate().map(|(i, l)| format!("{l}{}", if i % 30 == 29 { "\r\n" } else { "\r" })).collect();
    for v in [t.replace('\n', "\r"), t.replace('\n', "\r\n"), t.replace('\n', "\r\r\n"), gemischt] {
        let ist = crate::fraes::dxf::parse_dxf(&v, 0.002).unwrap();
        assert_eq!(ist.len(), soll.len());
        assert!(ist.iter().zip(&soll).all(|(a, b)| a.closed == b.closed && a.pts.len() == b.pts.len()));
        assert_eq!(crate::dxf::zeilen(&v).len(), t.lines().count());
    }
}

/// Bild aus Strichen malen (Mittellinie, halbe Breite)
fn malen(w: usize, h: usize, striche: &[Vec<P>], halb: f64, flaechen: &[Vec<P>]) -> crate::fraes::bild::Grau {
    let mut v = vec![255u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let q = P::new(x as f64 + 0.5, y as f64 + 0.5);
            let d = striche.iter().flat_map(|s| s.windows(2)).map(|s| dist_point_seg(q, s[0], s[1])).fold(1e9, f64::min) - halb;
            let innen = flaechen.iter().any(|f| point_in_poly(q, f));
            v[y * w + x] = if innen { 0 } else { ((d + 0.5).clamp(0.0, 1.0) * 255.0) as u8 };
        }
    }
    crate::fraes::bild::Grau { w, h, v, mal: 1.0 }
}

fn kreis_pts(c: P, r: f64) -> Vec<P> {
    (0..=90).map(|i| P::new(c.x + r * (i as f64 * 4.0).to_radians().cos(), c.y + r * (i as f64 * 4.0).to_radians().sin())).collect()
}

#[test]
fn image_strokes_become_single_lines() {
    use crate::fraes::bild::*;
    // Ring mit Querstrich und losem Strich daneben, dazu ein ausgemaltes Auge
    let ring = kreis_pts(P::new(300.0, 300.0), 200.0);
    let quer = vec![P::new(100.0, 300.0), P::new(500.0, 300.0)];
    let lose = vec![P::new(560.0, 100.0), P::new(560.0, 500.0)];
    let auge = kreis_pts(P::new(300.0, 200.0), 30.0);
    let g = malen(640, 600, &[ring, quer, lose], 5.0, &[auge]);
    let w = vorschlag(&g);
    assert_eq!((w.art, w.umkehren, w.foto), (Art::Linien, false, false));
    let b = nachzeichnen(&g, &w);
    println!("{:?} {}", b.linien.iter().map(|l| (l.1, l.0.len())).collect::<Vec<_>>(), b.strich);
    assert!((b.strich - 10.0).abs() < 2.0);
    assert_eq!(b.linien.iter().filter(|l| l.1).count(), 2, "Ring und Auge");
    assert_eq!(b.linien.iter().filter(|l| !l.1).count(), 2, "Querstrich und loser Strich");
    let r = b.linien.iter().filter(|l| l.1).max_by_key(|l| (area(&l.0).abs()) as i64).unwrap();
    let abw = r.0.iter().map(|p| (p.dist(P::new(300.0, 300.0)) - 200.0).abs()).fold(0.0, f64::max);
    assert!(abw < 1.6, "Ring weicht {abw} ab");
    // ohne Außenrand: weiterhin alles da
    let o = nachzeichnen(&g, &Wahl { rand: false, ..w });
    assert!(o.linien.len() >= 4);
    // in mm, y nach oben
    let z = b.zeichnung(0.5, 0.5);
    let c = build_contours(z, 0.05);
    assert_eq!(c.len(), 4);
    assert!(c.iter().flat_map(|c| &c.pts).all(|p| p.x > -1e-6 && p.y > -1e-6));
}

#[test]
fn image_areas_and_gaps() {
    use crate::fraes::bild::*;
    // Fläche mit Loch
    let g0 = malen(600, 500, &[], 0.0, &[vec![P::new(100.0, 100.0), P::new(500.0, 100.0), P::new(500.0, 400.0), P::new(100.0, 400.0)]]);
    let w = vorschlag(&g0);
    assert_eq!(w.art, Art::Flaechen);
    let b = nachzeichnen(&g0, &w);
    assert_eq!(b.linien.len(), 1);
    assert!((area(&b.linien[0].0).abs() - 120000.0).abs() < 700.0, "{}", area(&b.linien[0].0));
    // umgekehrt: weiß auf schwarz
    let n = Grau { v: g0.v.iter().map(|x| 255 - x).collect(), ..g0.clone() };
    let wn = vorschlag(&n);
    assert!(wn.umkehren);
    assert_eq!(nachzeichnen(&n, &wn).linien.len(), 1);
    // Umriss mit kleiner Lücke schließt sich, mit Lücke 0 bleibt er offen
    let mut k = kreis_pts(P::new(300.0, 250.0), 180.0);
    k.truncate(k.len() - 2);
    let g = malen(600, 500, &[k], 4.0, &[]);
    let w = vorschlag(&g);
    let zu = nachzeichnen(&g, &Wahl { luecke: 22.0, ..w });
    assert_eq!(zu.linien.iter().map(|l| l.1).collect::<Vec<_>>(), [true]);
    let auf = nachzeichnen(&g, &Wahl { luecke: 0.0, ..w });
    assert_eq!(auf.linien.iter().map(|l| l.1).collect::<Vec<_>>(), [false]);
    // leeres Bild
    let leer = Grau { w: 50, h: 40, v: vec![255; 2000], mal: 1.0 };
    assert!(nachzeichnen(&leer, &vorschlag(&leer)).linien.is_empty());
    assert!(lesen(b"kein Bild").is_err());
}

/// Freihandkonturen: wenige Bögen, trotzdem nahe an der Vorlage
#[test]
fn freehand_contour_becomes_few_arcs() {
    let p: Vec<P> = (0..900).map(|i| { let t = i as f64 / 900.0 * std::f64::consts::TAU; let r = 60.0 + 14.0 * (3.0 * t).sin() + 5.0 * (7.0 * t + 1.0).cos() + 0.04 * (211.0 * t).sin(); P::new(r * t.cos(), r * t.sin()) }).collect();
    let o: Vec<crate::geom::P> = p.iter().map(|q| crate::geom::P::new(q.x, q.y)).collect();
    let s = crate::bogen::grob(&o, true, 0.12);
    println!("{} Stücke", s.len());
    assert!(s.len() < 60);
    assert!(s.windows(2).all(|w| w[0].b.dist(w[1].a) < 1e-9) && s[0].a.dist(s.last().unwrap().b) < 1e-9);
    let l: Vec<crate::geom::P> = s.iter().flat_map(|s| s.points(0.005)).collect();
    let weit = o.iter().map(|q| l.windows(2).map(|w| crate::geom::dist_point_seg(*q, w[0], w[1])).fold(9.0, f64::min)).fold(0.0, f64::max);
    assert!(weit < 0.14, "{weit}");
}

/// Ganzer Ablauf mit einem Freihandbild: laden, nachzeichnen, jede Bearbeitung mit allen Einstellungen, G-Code für beide Steuerungen
#[test]
fn workflow_from_image_to_gcode() {
    let mut n = 0;
    // alle Bilder dauern Minuten: CHIPLY_ALLES=1
    let alle = ["07_blatt_foto_mit_schatten.jpg", "02_vogel_zittrig.png", "03_pilz_dicker_pinsel.png", "11_fisch_schattenbild.png"];
    for datei in &alle[..if std::env::var_os("CHIPLY_ALLES").is_some() { 4 } else { 1 }] {
        let g = crate::fraes::bild::laden(std::path::Path::new(&format!("Testdateien/Bilder/{datei}"))).unwrap();
        let (_, b) = crate::fraes::bild::vorschlag_zu(&g);
        let (lo, hi) = b.rahmen().unwrap();
        let mm = 150.0 / (hi.x - lo.x).max(hi.y - lo.y);
        let mut contours = build_contours(b.zeichnung(mm, mm), 0.05);
        analyze_nesting(&mut contours);
        // auch als DXF muss dasselbe herauskommen
        let zurueck = build_contours(crate::fraes::dxf::parse_dxf(&crate::fraes::bild::als_dxf(&b.zeichnung(mm, mm)), 0.002).unwrap(), 0.05);
        assert_eq!(zurueck.len(), contours.len(), "{datei}: DXF");
        let gross = (0..contours.len()).filter(|i| contours[*i].closed).max_by(|a, b| area(&contours[*a].pts).abs().total_cmp(&area(&contours[*b].pts).abs())).unwrap();
        let innen: Vec<usize> = (0..contours.len()).filter(|i| contours[*i].closed && *i != gross).collect();
        let offen: Vec<usize> = (0..contours.len()).filter(|i| !contours[*i].closed).collect();
        let mut ops: Vec<Operation> = Vec::new();
        let mut dazu = |k: OpKind, t: u32, c: Vec<usize>, f: &dyn Fn(&mut Operation)| {
            if !c.is_empty() {
                let mut o = Operation::new(k, t, c);
                o.depth = 4.0;
                o.stepdown = 1.5;
                f(&mut o);
                ops.push(o);
            }
        };
        for strat in [PocketStrategy::Konturparallel, PocketStrategy::Zeilen, PocketStrategy::ZeilenEinseitig, PocketStrategy::Wirbel, PocketStrategy::Spirale, PocketStrategy::Adaptiv, PocketStrategy::AdaptivSpeed] {
            for entry in [Entry::Senkrecht, Entry::Rampe, Entry::Helix] {
                dazu(OpKind::Tasche, 2, vec![gross], &|o| {
                    o.strategy = strat;
                    o.entry = entry;
                    o.finish_pass = entry == Entry::Rampe;
                    o.finish_allow = 0.3;
                    o.insel = Some(true);
                    o.islands = innen.clone();
                });
            }
        }
        for k in [OpKind::KonturAussen, OpKind::KonturInnen] {
            for v in 0..6 {
                dazu(k, 1 + v % 2, vec![gross], &|o| {
                    o.tabs = v == 1 || v == 2;
                    o.tab_tri = v == 2;
                    o.troch = v == 3;
                    o.troch_width = 9.0;
                    o.finish_pass = v == 4;
                    o.finish_allow = 0.2;
                    o.lead = if v == 4 { 5.0 } else { 0.0 };
                    o.climb = v != 5;
                    o.entry = if v == 5 { Entry::Kontur } else { Entry::Rampe };
                });
            }
        }
        dazu(OpKind::AufLinie, 1, offen.clone(), &|o| o.depth = 0.5);
        dazu(OpKind::AufLinie, 4, (0..contours.len()).collect(), &|o| o.depth = 0.3);
        dazu(OpKind::VCarve, 4, innen.clone(), &|o| o.depth = 1.5);
        dazu(OpKind::Fase, 4, vec![gross], &|o| {
            o.chamfer = 0.5;
            o.depth = 0.7;
        });
        for op in ops {
            let p = Project { contours: contours.clone(), ops: vec![op.clone()], tools: default_tools(), ..Default::default() };
            let was = format!("{datei} {} {:?} {:?} T{}", op.kind.label(), op.strategy, op.entry, op.tool_id);
            let prog = generate(&p);
            assert!(prog.errors.is_empty(), "{was}: {:?}", prog.errors);
            let r = p.tool(op.tool_id).unwrap().diameter / 2.0;
            let (segs, _, _) = preview(&prog.moves, P3::new(0.0, 0.0, p.settings.safe_z));
            assert!(segs.iter().any(|s| !s.rapid && s.b.z < -0.1), "{was}: fräst nichts");
            let idx = EdgeIndex::new(&[contours[gross].pts.clone()], 2.0);
            for s in &segs {
                let q = s.b;
                assert!(q.x.is_finite() && q.y.is_finite() && q.z >= -op.depth.max(1.5) - 0.3, "{was}: zu tief {q:?}");
                if s.rapid || q.z > -1e-6 {
                    continue;
                }
                let d = idx.min_dist(q.xy());
                match op.kind {
                    OpKind::KonturAussen => assert!(!idx.inside(q.xy()) && d >= r - 0.03, "{was}: schneidet ins Teil bei {q:?}, Abstand {d:.3}"),
                    OpKind::KonturInnen | OpKind::Tasche => assert!(idx.inside(q.xy()) && d >= r - 0.03, "{was}: außerhalb bei {q:?}, Abstand {d:.3}"),
                    _ => {}
                }
            }
            if op.kind == OpKind::Tasche || op.kind == OpKind::KonturAussen {
                let mut bb = contours[gross].bbox();
                bb.min = P::new(bb.min.x - 12.0, bb.min.y - 12.0);
                bb.max = P::new(bb.max.x + 12.0, bb.max.y + 12.0);
                check_rapids(&p, &prog, bb, &was);
            }
            for ziel in [Target::GrblHal, Target::Estlcam] {
                let mut s = p.settings.clone();
                s.target = ziel;
                let code = gcode::write(&prog.moves, &s, "t").files[0].1.clone();
                let bad = if ziel == Target::Estlcam { crate::fraes::estlcam::check(&code) } else { gcode::parse(&code).errors };
                assert!(bad.is_empty(), "{was}: {:?}", bad.first());
            }
            n += 1;
        }
    }
    println!("{n} Programme geprüft");
}
