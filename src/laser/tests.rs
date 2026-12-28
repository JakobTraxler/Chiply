use super::geraet::*;
use super::job::*;
use super::kamera::*;
use super::material::*;
use super::projekt::*;
use super::raster::*;
use super::{board, test, zeit};
use crate::fraes::dxf::RawPath;
use crate::fraes::geom::*;

fn rechteck(x: f64, y: f64, w: f64, h: f64) -> RawPath {
    RawPath { pts: vec![P::new(x, y), P::new(x + w, y), P::new(x + w, y + h), P::new(x, y + h)], closed: true, circle: None }
}

fn ja() -> bool {
    true
}

fn mat() -> Material {
    vorgaben().remove(0)
}

/// Was der G-Code wirklich lasert, muss im Bauraum liegen, unter der Leistungsgrenze bleiben und im Eilgang aus sein
fn pruefen(j: &Job, g: &Geraet) -> Vec<(P, P, f64, f64, bool)> {
    let code = j.gcode(g, "Test");
    let l = lesen(&code);
    for (a, b, s, f, _) in &l {
        assert!(g.drin(a.x, a.y) && g.drin(b.x, b.y), "außerhalb: {a:?} {b:?}");
        assert!(*s <= g.s(g.grenze) + 0.5, "S {s}");
        assert!(*f == 0.0 || *f >= 1.0 && *f <= g.v_max[0].max(g.v_max[1]) * 60.0 + 1.0, "F {f}");
    }
    let zeilen: Vec<&str> = code.lines().filter(|l| !l.starts_with(';')).collect();
    assert_eq!(zeilen.last(), Some(&"M2"));
    let aus = zeilen.iter().rposition(|l| l.starts_with("M5")).unwrap();
    assert!(zeilen[aus + 1..].iter().all(|l| !l.contains("G1") && !l.contains('S')), "nach M5 wird noch gelasert");
    for z in &zeilen {
        assert!(z.is_ascii() || z.starts_with("M0"), "{z}");
        if z.starts_with("G0") && z.contains('S') {
            assert!(z.ends_with("S0"));
        }
    }
    l
}

#[test]
fn cut_kerf_order_and_code() {
    let g = Geraet::default();
    let mut m = mat();
    m.fuge = 0.2;
    // Platte mit Loch, darin eine Insel
    let raw = vec![rechteck(0.0, 0.0, 60.0, 40.0), rechteck(10.0, 10.0, 30.0, 20.0), rechteck(20.0, 15.0, 8.0, 8.0)];
    let mut p = Projekt::default();
    let mut t = Teil::vektor("Platte", raw, Art::Schneiden).unwrap();
    t.mitte = P::new(100.0, 80.0);
    p.teile.push(t);
    let j = p.job(&m, &g, &ja).unwrap();
    assert!(j.fehler.is_empty(), "{:?}", j.fehler);
    let l = pruefen(&j, &g);
    let r = j.rahmen().unwrap();
    assert!((r.max.x - r.min.x - 60.2).abs() < 0.02 && (r.max.y - r.min.y - 40.2).abs() < 0.02, "{r:?}");
    // Schleifen in der Reihenfolge des G-Codes: Insel, Loch, außen
    let mut br: Vec<f64> = Vec::new();
    let mut b = BBox::empty();
    for (a, q, s, ..) in &l {
        if *s > 0.0 {
            b.add(*a);
            b.add(*q);
        } else if b.is_valid() {
            br.push(b.max.x - b.min.x);
            b = BBox::empty();
        }
    }
    assert_eq!(br.len(), 3, "{br:?}");
    assert!((br[0] - 8.2).abs() < 0.02 && (br[1] - 29.8).abs() < 0.02 && (br[2] - 60.2).abs() < 0.02, "{br:?}");
    // ohne Ausgleich genau wie gezeichnet
    p.fuge_an = false;
    let r = p.job(&m, &g, &ja).unwrap().rahmen().unwrap();
    assert!((r.max.x - r.min.x - 60.0).abs() < 1e-9);
    // gedreht und halb so groß
    p.teile[0].dreh = 90.0;
    p.teile[0].mass = [0.5, -0.5];
    let r = p.job(&m, &g, &ja).unwrap().rahmen().unwrap();
    assert!((r.max.x - r.min.x - 20.0).abs() < 1e-6 && (r.max.y - r.min.y - 30.0).abs() < 1e-6);
    // außerhalb des Bauraums darf es nicht starten
    p.teile[0].mitte = P::new(2.0, 80.0);
    assert!(p.job(&m, &g, &ja).unwrap().fehler[0].contains("links"));
}

#[test]
fn tiny_contours_survive_kerf() {
    let zu = vec![vec![P::new(0.0, 0.0), P::new(20.0, 0.0), P::new(20.0, 20.0), P::new(0.0, 20.0)], vec![P::new(5.0, 5.0), P::new(5.1, 5.0), P::new(5.1, 5.1), P::new(5.0, 5.1)]];
    let (l, n) = mit_fuge(&zu, 0.1);
    assert_eq!((l.len(), n), (2, 1));
    // doppelt gezeichnete Kontur wird einmal geschnitten
    let (l, n) = mit_fuge(&[zu[0].clone(), zu[0].clone()], 0.1);
    assert_eq!((l.len(), n), (1, 0));
}

#[test]
fn image_engraving_matches_picture() {
    let g = Geraet::default();
    let m = mat();
    // links schwarz, Mitte grau, rechts weiß
    let (w, h) = (90, 30);
    let v: Vec<u8> = (0..w * h).map(|i| [0u8, 128, 255][i % w / 30]).collect();
    let mut p = Projekt::default();
    let mut t = Teil::bild("Bild", Pixel { w, h, v }, 45.0);
    t.mitte = P::new(150.0, 100.0);
    p.teile.push(t);
    let mut brenn = |art: BildArt| -> [f64; 3] {
        if let Inhalt::Bild { ein, .. } = &mut p.teile[0].inhalt {
            ein.art = art;
        }
        let j = p.job(&m, &g, &ja).unwrap();
        let mut a = [0.0; 3];
        for (x, y, s, ..) in pruefen(&j, &g) {
            if s > 0.0 {
                assert!((x.y - y.y).abs() < 1e-9);
                // Mitte des Stücks entscheidet über das Drittel, lange Stücke werden geteilt
                let n = (x.dist(y) / 0.05).ceil().max(1.0) as usize;
                for k in 0..n {
                    let q = x.lerp(y, (k as f64 + 0.5) / n as f64);
                    let d = ((q.x - 127.5) / 15.0).floor().clamp(0.0, 2.0) as usize;
                    a[d] += x.dist(y) / n as f64 * m.zeile * s / g.s(m.bild.leistung) / 225.0;
                }
            }
        }
        a
    };
    let a = brenn(BildArt::Punkte);
    assert!((a[0] - 1.0).abs() < 0.02 && (a[1] - 0.5).abs() < 0.03 && a[2] < 0.01, "{a:?}");
    let a = brenn(BildArt::PunkteFein);
    assert!((a[0] - 1.0).abs() < 0.02 && (a[1] - 0.5).abs() < 0.03 && a[2] < 0.01, "{a:?}");
    let a = brenn(BildArt::SchwarzWeiss);
    assert!((a[0] - 1.0).abs() < 0.02 && a[1] < 0.02 && a[2] < 0.01, "{a:?}");
    let a = brenn(BildArt::Grau);
    // zwischen Zündschwelle und voller Leistung
    assert!((a[0] - 1.0).abs() < 0.02 && a[1] > 0.6 && a[1] < 0.85 && a[2] < 0.01, "{a:?}");
}

#[test]
fn image_orientation_and_overscan() {
    let g = Geraet::default();
    let m = mat();
    // nur links oben schwarz
    let (w, h) = (20, 20);
    let v: Vec<u8> = (0..w * h).map(|i| if i % w < 10 && i / w < 10 { 0 } else { 255 }).collect();
    let mut p = Projekt::default();
    let mut t = Teil::bild("Ecke", Pixel { w, h, v }, 40.0);
    t.mitte = P::new(100.0, 100.0);
    p.teile.push(t);
    let r = p.job(&m, &g, &ja).unwrap().rahmen().unwrap();
    assert!((r.min.x - 80.0).abs() < 0.2 && (r.max.x - 100.0).abs() < 0.2 && (r.min.y - 100.0).abs() < 0.2 && (r.max.y - 120.0).abs() < 0.2, "{r:?}");
    // 90° gegen den Uhrzeigersinn: links oben wandert nach links unten
    p.teile[0].dreh = 90.0;
    let j = p.job(&m, &g, &ja).unwrap();
    let r = j.rahmen().unwrap();
    assert!((r.min.x - 80.0).abs() < 0.2 && (r.max.y - 100.0).abs() < 0.2, "{r:?}");
    // Anlauf: mit voller Geschwindigkeit in die schwarze Fläche
    let os = anlauf(m.bild.tempo, &g);
    let weg = j.wege().unwrap();
    assert!(r.min.x - weg.min.x >= os - 0.01 && weg.max.x - r.max.x >= os - 0.01);
    let t = zeit::zeiten(&j.saetze, &g, P::new(0.0, 0.0));
    let mut pos = P::new(0.0, 0.0);
    for (i, s) in j.saetze.iter().enumerate() {
        match s {
            Satz::Fahr(q) => pos = *q,
            Satz::Linie { nach, s, v } => {
                if *s > 0.0 {
                    let ist = nach.dist(pos) as f32 / (t[i] - t[i - 1]);
                    assert!((ist / v - 1.0).abs() < 0.02, "{ist} statt {v}");
                }
                pos = *nach;
            }
            _ => {}
        }
    }
    // am Rand des Bauraums bleibt der Anlauf drinnen und es gibt einen Hinweis
    p.teile[0].mitte = P::new(20.0, 100.0);
    let j = p.job(&m, &g, &ja).unwrap();
    assert!(j.fehler.is_empty() && j.hinweise.iter().any(|h| h.contains("Überfahren")), "{:?}", j.hinweise);
    pruefen(&j, &g);
}

#[test]
fn fill_with_hole() {
    let g = Geraet::default();
    let m = mat();
    let mut p = Projekt::default();
    let mut t = Teil::vektor("Ring", vec![rechteck(0.0, 0.0, 30.0, 30.0), rechteck(10.0, 10.0, 10.0, 10.0)], Art::Flaeche).unwrap();
    t.mitte = P::new(150.0, 100.0);
    p.teile.push(t);
    let j = p.job(&m, &g, &ja).unwrap();
    let a: f64 = pruefen(&j, &g).iter().filter(|l| l.2 > 0.0).map(|l| l.0.dist(l.1) * m.zeile).sum();
    assert!((a - 800.0).abs() < 12.0, "{a}");
}

#[test]
fn power_limit_and_table() {
    let mut g = Geraet { grenze: 60.0, tisch: true, fokus: 25.0, fokus_da: true, ..Default::default() };
    assert_eq!(g.s(90.0), 600.0);
    assert_eq!(g.tisch_fuer(4.0, false), Some(21.0));
    g.fokus_mitte = true;
    assert_eq!(g.tisch_fuer(4.0, true), Some(23.0));
    g.z_unten = true;
    assert_eq!(g.tisch_fuer(4.0, false), Some(29.0));
    let mut p = Projekt::default();
    p.staerke = 4.0;
    p.eigen[0] = Some(wert(95.0, 5.0, 2));
    let mut t = Teil::vektor("A", vec![rechteck(0.0, 0.0, 10.0, 10.0)], Art::Schneiden).unwrap();
    t.mitte = P::new(50.0, 50.0);
    p.teile.push(t);
    let j = p.job(&mat(), &g, &ja).unwrap();
    assert!(j.hinweise.iter().any(|h| h.contains("Leistungsgrenze")));
    pruefen(&j, &g);
    assert!(j.gcode(&g, "x").contains("G0Z27"));
    // zwei Durchgänge
    let w: f64 = lesen(&j.gcode(&g, "x")).iter().filter(|l| l.2 > 0.0).map(|l| l.0.dist(l.1)).sum();
    assert!((w - 2.0 * 40.6).abs() < 0.3, "{w}");
}

#[test]
fn material_interpolation() {
    let mut m = mat();
    assert_eq!(m.schnitt(3.0), (wert(50.0, 12.0, 1), Quelle::Liste));
    let e = |w: Wert| w.leistung * w.n as f64 / w.tempo;
    let (a, q) = m.schnitt(3.5);
    assert_eq!(q, Quelle::Zwischen);
    assert!(e(a) > e(m.schnitt(3.0).0) && e(a) < e(m.schnitt(4.0).0));
    let (b, q) = m.schnitt(8.0);
    assert!(q == Quelle::Geschaetzt && e(b) > e(m.schnitt(6.0).0) * 1.3);
    assert!(m.schnitt(1.0).0.tempo > 12.0);
    m.eintragen(3.0, wert(40.0, 10.0, 1));
    assert_eq!(m.schnitt(3.0).0.leistung, 40.0);
    m.schneiden.clear();
    assert_eq!(m.schnitt(3.0).1, Quelle::Keine);
    assert!(Material { name: "PVC-Platte".into(), ..mat() }.gefahr().is_some());
    assert!(Material { name: "Absperrholz".into(), ..mat() }.gefahr().is_none());
    assert!(vorgaben().iter().all(|m| m.gefahr().is_none()));
}

#[test]
fn test_programs() {
    let g = Geraet::default();
    for m in vorgaben() {
        for art in [test::TestArt::Schneiden, test::TestArt::Linie, test::TestArt::Flaeche] {
            let r = test::Raster::neu(art, &m, 3.0, &g);
            let j = r.job(&g, None);
            assert!(j.fehler.is_empty(), "{:?}", j.fehler);
            pruefen(&j, &g);
            let w = r.wert(r.n[0] - 1, r.n[1] - 1);
            assert!(w.leistung <= g.grenze && w.leistung >= r.wert(0, 0).leistung && w.tempo > r.wert(0, 0).tempo, "{} {art:?} {w:?}", m.name);
        }
    }
    let f = test::fuge(P::new(10.0, 10.0), 20.0, &wert(50.0, 10.0, 1), &g, None);
    let r = f.rahmen().unwrap();
    assert!((r.max.x - r.min.x - 20.0).abs() < 1e-9);
    // Brennpunkt mit Motor: 20 Linien, jede bei eigener Höhe
    let gz = Geraet { tisch: true, ..Default::default() };
    let mut t = test::Fokus { n: 20, von: 5.0, schritt: 1.0, ort: P::new(10.0, 10.0), laenge: 30.0, w: wert(20.0, 40.0, 1) };
    let c = t.job(&gz).gcode(&gz, "f");
    pruefen(&t.job(&gz), &gz);
    for i in 0..20 {
        assert!(c.contains(&format!("G0Z{}\n", 5 + i)));
    }
    let fein = t.fein(8);
    assert!((fein.hoehe(11) - 12.0).abs() < 1e-9 && (fein.schritt - 0.1).abs() < 1e-9);
    // ohne Motor: Pause zwischen den Linien
    assert_eq!(t.job(&g).gcode(&g, "f").matches("M0 ;").count(), 19);
    t.schritt = 5.0;
    assert!(!t.job(&gz).fehler.is_empty());
    pruefen(&test::kreuze_job(&g, &wert(20.0, 40.0, 1), None), &g);
    let p = test::puls(&g, 95.0, 99999.0);
    assert!(p.contains(&"M3S800".to_string()) && p.contains(&"G4P5.000".to_string()) && p.contains(&"M5S0".to_string()));
}

#[test]
fn frame_runs_without_laser() {
    let g = Geraet::default();
    let j = test::fuge(P::new(10.0, 20.0), 20.0, &wert(50.0, 10.0, 1), &g, None).rahmen_fahren(100.0, g.feld).unwrap();
    let c = j.gcode(&g, "Rahmen");
    assert!(!c.contains("M3") && !c.contains("M4"));
    assert!(lesen(&c).iter().all(|l| l.2 == 0.0));
    assert_eq!(j.wege().unwrap().max.y, 40.0);
}

#[test]
fn run_time_is_plausible() {
    let g = Geraet::default();
    // 100 mm mit 10 mm/s
    let s = vec![Satz::An { konstant: false }, Satz::Fahr(P::new(0.0, 0.0)), Satz::Linie { nach: P::new(100.0, 0.0), s: 10.0, v: 10.0 }];
    let t = *zeit::zeiten(&s, &g, P::new(0.0, 0.0)).last().unwrap() as f64;
    assert!((t - 10.0).abs() < 0.05, "{t}");
    // in 1000 Stücken auf einer Geraden genauso schnell
    let mut s = vec![Satz::An { konstant: false }];
    s.extend((1..=1000).map(|i| Satz::Linie { nach: P::new(i as f64 * 0.1, 0.0), s: 10.0, v: 10.0 }));
    let t = *zeit::zeiten(&s, &g, P::new(0.0, 0.0)).last().unwrap() as f64;
    assert!((t - 10.0).abs() < 0.05, "{t}");
    // Zickzack muss an jeder Umkehr halten
    let z: Vec<Satz> = (1..=100).map(|i| Satz::Linie { nach: P::new((i % 2) as f64 * 10.0, 0.0), s: 10.0, v: 200.0 }).collect();
    let t = *zeit::zeiten(&z, &g, P::new(0.0, 0.0)).last().unwrap() as f64;
    let soll = 100.0 * 2.0 * (10.0f64 / 1500.0).sqrt();
    assert!((t / soll - 1.0).abs() < 0.03, "{t} statt {soll}");
}

#[test]
fn project_roundtrip() {
    let mut p = Projekt::default();
    p.teile.push(Teil::bild("Foto", Pixel { w: 7, h: 5, v: (0..35).map(|i| i as u8 * 7).collect() }, 70.0));
    p.teile.push(Teil::vektor("A", vec![rechteck(0.0, 0.0, 10.0, 10.0)], Art::Linie).unwrap());
    p.eigen[1] = Some(wert(12.0, 34.0, 2));
    let t = serde_json::to_string(&p).unwrap();
    assert!(serde_json::from_str::<Projekt>(&t).unwrap() == p);
    for n in 0..9 {
        let d: Vec<u8> = (0..n).map(|i| (i * 37 + 200) as u8).collect();
        assert_eq!(b64_lesen(&b64(&d)).unwrap(), d);
    }
}

#[test]
fn board_values() {
    let t = "$22=1\n$23=1\n$27=2.000\n$30=1000\n$32=0\n$100=80.000\n$110=30000.000\n$111=24000\n$120=2000\n$121=1500\n$130=320.000\n$131=220.000\nmurks\n$5=abc\n";
    let w = board::lesen(t);
    assert_eq!(w.len(), 12);
    assert_eq!(board::lesen(&board::sichern(&w)), w);
    let mut g = Geraet::default();
    board::ins_profil(&w, &mut g);
    assert_eq!((g.feld, g.v_max[0], g.ecke, g.rueckzug), ([320.0, 220.0], 500.0, Ecke::HintenLinks, 2.0));
    assert_eq!(g.ref_punkt(), [2.0, 218.0]);
    assert_eq!(board::lasermodus(&w), Some(false));
    // jetzt fehlt nur noch der Lasermodus
    let a = board::abweichung(&w, &g);
    assert_eq!(a, vec![(32, "0".to_string(), "1".to_string())]);
    g.ecke = Ecke::VorneRechts;
    assert!(board::abweichung(&w, &g).iter().any(|a| a.0 == 23 && a.2 == "2"));
    assert_eq!(board::kalibriert(80.0, 100.0, 98.0), Some(81.633));
    assert_eq!(board::kalibriert(80.0, 100.0, 9.8), None);
}

#[test]
fn camera_calibration() {
    let g = Geraet::default();
    // schräg blickende Kamera mit Wölbung
    let echt = Kalib { w: 1280.0, h: 720.0, m: [3.2, 0.35, 130.0, 0.1, -2.9, 660.0, 0.0002, 0.0007, 1.0], k: 0.18, fehler: 0.0 };
    let feld = test::kreuze(&g);
    let bild: Vec<P> = feld.iter().enumerate().map(|(i, q)| {
        // auf einen halben Bildpunkt genau angeklickt
        let b = echt.ins_bild(*q);
        P::new(b.x + 0.5 * (i as f64 * 2.4).sin(), b.y + 0.5 * (i as f64 * 1.7).cos())
    }).collect();
    for q in &feld {
        assert!(echt.ins_feld(echt.ins_bild(*q)).unwrap().dist(*q) < 1e-6);
    }
    let k = Kalib::neu(&feld, &bild, 1280.0, 720.0).unwrap();
    for (x, y) in [(20.0, 30.0), (150.0, 100.0), (280.0, 180.0), (60.0, 150.0), (220.0, 40.0)] {
        let q = P::new(x, y);
        let d = k.ins_feld(echt.ins_bild(q)).unwrap().dist(q);
        assert!(d < 0.5, "{x}/{y}: {d}");
    }
    // vertauschte Punkte fallen auf
    let mut falsch = bild.clone();
    falsch.swap(0, 8);
    assert!(Kalib::neu(&feld, &falsch, 1280.0, 720.0).is_err());
    assert!(Kalib::neu(&feld[..3], &bild[..3], 1280.0, 720.0).is_err());
    // Draufsicht: ein heller Fleck bei (200, 50) muss dort landen, auch bei halber Auflösung
    let z = echt.fuer(640.0, 360.0).unwrap().ins_bild(P::new(200.0, 50.0));
    let mut b = Farbbild { w: 640, h: 360, rgb: vec![0; 640 * 360 * 3] };
    for y in 0..360usize {
        for x in 0..640usize {
            if P::new(x as f64 + 0.5, y as f64 + 0.5).dist(z) < 4.0 {
                b.rgb[(y * 640 + x) * 3..][..3].fill(255);
            }
        }
    }
    let d = Draufsicht::neu(&k, g.feld, [640, 360]).unwrap();
    let o = d.rechnen(&b);
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for i in 0..d.w * d.h {
        if o[i * 3] > 128 {
            sx += (i % d.w) as f64 + 0.5;
            sy += (i / d.w) as f64 + 0.5;
            n += 1.0;
        }
    }
    let q = P::new(sx / n / d.w as f64 * g.feld[0], (1.0 - sy / n / d.h as f64) * g.feld[1]);
    assert!(q.dist(P::new(200.0, 50.0)) < 1.0, "{q:?}");
}

#[test]
fn camera_formats() {
    use super::aufnahme::umrechnen;
    // weiß, schwarz und ein kräftiges Rot
    let f = umrechnen("YUYV", 2, 1, &[235, 128, 16, 128]).unwrap();
    assert_eq!(f.rgb, [255, 255, 255, 0, 0, 0]);
    let f = umrechnen("NV12", 2, 2, &[81, 81, 81, 81, 90, 240]).unwrap();
    assert!(f.rgb[0] > 250 && f.rgb[1] < 5 && f.rgb[2] < 5, "{:?}", f.rgb);
    assert_eq!(umrechnen("BGR3", 1, 1, &[1, 2, 3]).unwrap().rgb, [3, 2, 1]);
    assert!(umrechnen("NV12", 4, 4, &[0; 10]).is_none() && umrechnen("XXXX", 1, 1, &[0; 10]).is_none());
    // JPEG ohne Huffman-Tabellen, wie es viele Webcams schicken
    let mut b = Vec::new();
    image::RgbImage::from_pixel(16, 16, image::Rgb([200, 60, 60])).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Jpeg).unwrap();
    let mut o = b[..2].to_vec();
    let mut i = 2;
    while b[i + 1] != 0xDA {
        let n = 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if b[i + 1] != 0xC4 {
            o.extend(&b[i..i + n]);
        }
        i += n;
    }
    o.extend(&b[i..]);
    let f = umrechnen("MJPG", 16, 16, &o).expect("JPEG ohne Tabellen");
    assert!((f.rgb[0] as i32 - 200).abs() < 8 && (f.rgb[1] as i32 - 60).abs() < 8);
}

#[test]
fn skewed_workpiece() {
    let (g, m) = (Geraet::default(), Material::default());
    // Kante 7° schräg, in beide Richtungen und auch senkrecht angeklickt
    let (s, c) = 7f64.to_radians().sin_cos();
    let o = P::new(100.0, 60.0);
    for d in [P::new(c, s), P::new(-c, -s), P::new(-s, c), P::new(s, -c)] {
        assert!((Lage::aus_kante(o, o.add(d.mul(80.0))).unwrap().w - 7.0).abs() < 1e-9);
    }
    assert!(Lage::aus_kante(o, o).is_none());
    let recht = |x: f64, y: f64| Teil::vektor("r", vec![crate::fraes::dxf::RawPath { pts: vec![P::new(x, y), P::new(x + 40.0, y), P::new(x + 40.0, y + 20.0), P::new(x, y + 20.0)], closed: true, circle: None }], Art::Linie).unwrap();
    let mut p = Projekt { teile: vec![recht(10.0, 10.0), recht(60.0, 10.0)], ..Default::default() };
    p.umlegen(Lage { p: o, w: 7.0, abstand: 5.0 });
    // vordere linke Ecke 5 mm von beiden Kanten, zweites Teil 50 mm weiter entlang der Kante
    let e = p.teile[0].ecken()[0];
    assert!(e.dist(P::new(100.0 + 5.0 * c - 5.0 * s, 60.0 + 5.0 * s + 5.0 * c)) < 1e-9);
    assert!(p.teile[1].ecken()[0].dist(e.add(P::new(50.0 * c, 50.0 * s))) < 1e-9);
    // der G-Code liegt genauso schräg
    let j = p.job(&m, &g, &|| true).unwrap();
    let w = lesen(&j.gcode(&g, "x"));
    assert!(w.iter().filter(|l| l.2 > 0.0 && l.0.dist(l.1) > 30.0).all(|l| { let a = l.1.sub(l.0).angle().to_degrees().rem_euclid(180.0); (a - 7.0).abs() < 0.05 }));
    assert!(w.iter().any(|l| l.2 > 0.0 && l.0.dist(l.1) > 30.0));
    // der Rahmen auch
    let q = j.rahmen_ecken(g.feld).unwrap();
    assert!(q[0].dist(e) < 0.01 && (q[0].dist(q[1]) - 90.0).abs() < 0.01 && (q[1].dist(q[2]) - 20.0).abs() < 0.01);
    // am Rand gerade, damit nichts aus dem Bauraum fährt
    p.umlegen(Lage { p: P::new(3.0, 1.0), w: 7.0, abstand: 0.0 });
    let q = p.job(&m, &g, &|| true).unwrap().rahmen_ecken(g.feld).unwrap();
    assert!(q.iter().all(|q| q.x >= 0.0 && q.y >= 0.0));
    // und wieder zurück
    p.umlegen(Lage { p: P::new(10.0, 10.0), w: 0.0, abstand: 0.0 });
    assert!(p.teile[0].ecken()[0].dist(P::new(10.0, 10.0)) < 1e-9 && p.teile[1].ecken()[0].dist(P::new(60.0, 10.0)) < 1e-9);
}
