//! Selbst gezeichnete Symbole für die großen Knöpfe (keine Emoji-Schrift nötig).

use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Step,
    Sketch,
    Dxf,
    Flip,
    Plan,
    Rough,
    Finish,
    RoughIn,
    FinishIn,
    Groove,
    PartOff,
    Drill,
    ThreadOut,
    ThreadIn,
    Relief,
    GCode,
    Machine,
    // Skizze
    Select,
    Line,
    Arc,
    Corner,
    Dimension,
    Done,
    Trash,
    Perp,
    Parallel,
    Equal,
    Pause,
    Measure,
    Tangent,
    // Fräsen
    MillOut,
    MillIn,
    Engrave,
    Pocket,
    DrillTop,
    ThreadMillIn,
    ThreadMillOut,
    Circle,
    Rect,
    Tools,
    Gear,
    Cube,
    Width,
    SelAll,
    SameCircles,
    CirclePocket,
    Chamfer,
    Zero,
    Play,
    Copy,
    Paste,
    Fit,
    Drop,
    Wrench,
    Text,
    Arrange,
    VCarve,
    Stock,
}

/// Zeichnet ein Symbol in `r` (etwa 30×24 px)
pub fn paint(p: &egui::Painter, r: Rect, icon: Icon, col: Color32) {
    let at = |x: f32, y: f32| Pos2::new(r.left() + x * r.width(), r.top() + y * r.height());
    let s = Stroke::new(1.6f32, col);
    let thin = Stroke::new(1.0f32, col);
    let part = Color32::from_rgb(120, 128, 142);
    let part_fill = Color32::from_rgb(70, 76, 88);
    let line = |a: (f32, f32), b: (f32, f32), st: Stroke| p.line_segment([at(a.0, a.1), at(b.0, b.1)], st);
    let poly = |pts: &[(f32, f32)], fill: Color32, st: Stroke| {
        p.add(Shape::convex_polygon(pts.iter().map(|q| at(q.0, q.1)).collect(), fill, st));
    };
    let path = |pts: &[(f32, f32)], st: Stroke| {
        p.add(Shape::line(pts.iter().map(|q| at(q.0, q.1)).collect(), st));
    };
    let arrow = |a: (f32, f32), b: (f32, f32)| {
        let pa = at(a.0, a.1);
        let pb = at(b.0, b.1);
        p.line_segment([pa, pb], s);
        let d = (pb - pa).normalized() * 5.0;
        let n = Vec2::new(-d.y, d.x) * 0.6;
        p.add(Shape::convex_polygon(vec![pb, pb - d + n, pb - d - n], col, Stroke::NONE));
    };
    // Welle (Block) mit Achse unten
    let shaft = |x0: f32, x1: f32, y0: f32| {
        poly(&[(x0, y0), (x1, y0), (x1, 0.92), (x0, 0.92)], part_fill, Stroke::new(1.0f32, part));
    };
    match icon {
        Icon::Step => {
            poly(&[(0.25, 0.35), (0.6, 0.35), (0.6, 0.9), (0.25, 0.9)], part_fill, thin);
            poly(&[(0.25, 0.35), (0.42, 0.12), (0.77, 0.12), (0.6, 0.35)], part_fill, thin);
            poly(&[(0.6, 0.35), (0.77, 0.12), (0.77, 0.67), (0.6, 0.9)], part_fill, thin);
        }
        Icon::Sketch => {
            path(&[(0.1, 0.85), (0.1, 0.45), (0.45, 0.45), (0.6, 0.2)], Stroke::new(1.4f32, part));
            poly(&[(0.55, 0.85), (0.88, 0.3), (0.96, 0.38), (0.63, 0.92)], col, Stroke::NONE);
            poly(&[(0.55, 0.85), (0.63, 0.92), (0.5, 0.97)], Color32::from_gray(220), Stroke::NONE);
        }
        Icon::Dxf => {
            poly(&[(0.22, 0.05), (0.68, 0.05), (0.8, 0.2), (0.8, 0.95), (0.22, 0.95)], part_fill, thin);
            path(&[(0.32, 0.8), (0.32, 0.55), (0.5, 0.55), (0.62, 0.35), (0.7, 0.35)], s);
        }
        Icon::Flip => {
            let c = at(0.5, 0.52);
            let rad = r.height() * 0.36;
            let pts: Vec<Pos2> = (0..=20).map(|k| {
                let a = std::f32::consts::PI * (0.15 + 1.35 * k as f32 / 20.0);
                c + Vec2::new(a.cos() * rad, -a.sin() * rad)
            }).collect();
            let end = *pts.last().unwrap();
            p.add(Shape::line(pts, s));
            p.add(Shape::convex_polygon(vec![end + Vec2::new(-5.0, -2.0), end + Vec2::new(4.0, -4.0), end + Vec2::new(1.0, 4.0)], col, Stroke::NONE));
        }
        Icon::Plan => {
            shaft(0.08, 0.62, 0.25);
            poly(&[(0.62, 0.25), (0.72, 0.25), (0.72, 0.92), (0.62, 0.92)], Color32::from_rgb(150, 110, 60), Stroke::NONE);
            arrow((0.86, 0.12), (0.86, 0.85));
        }
        Icon::Rough => {
            shaft(0.08, 0.92, 0.45);
            for k in 0..3 {
                let y = 0.12 + k as f32 * 0.11;
                line((0.92, y), (0.25 + k as f32 * 0.03, y), Stroke::new(1.3f32, col));
            }
            arrow((0.5, 0.38), (0.12, 0.38));
        }
        Icon::Finish => {
            poly(&[(0.08, 0.3), (0.45, 0.3), (0.62, 0.55), (0.92, 0.55), (0.92, 0.92), (0.08, 0.92)], part_fill, Stroke::new(1.0f32, part));
            path(&[(0.95, 0.47), (0.64, 0.47), (0.47, 0.22), (0.05, 0.22)], Stroke::new(2.0f32, col));
        }
        Icon::RoughIn | Icon::FinishIn | Icon::ThreadIn => {
            poly(&[(0.08, 0.08), (0.92, 0.08), (0.92, 0.32), (0.08, 0.32)], part_fill, Stroke::new(1.0f32, part));
            poly(&[(0.08, 0.68), (0.92, 0.68), (0.92, 0.92), (0.08, 0.92)], part_fill, Stroke::new(1.0f32, part));
            match icon {
                Icon::RoughIn => {
                    for k in 0..3 {
                        let y = 0.4 + k as f32 * 0.1;
                        line((0.95, y), (0.3, y), Stroke::new(1.3f32, col));
                    }
                }
                Icon::FinishIn => path(&[(0.95, 0.38), (0.25, 0.38), (0.25, 0.5)], Stroke::new(2.0f32, col)),
                _ => {
                    let mut pts = vec![];
                    for k in 0..7 {
                        pts.push((0.15 + k as f32 * 0.11, if k % 2 == 0 { 0.32 } else { 0.44 }));
                    }
                    path(&pts, Stroke::new(1.8f32, col));
                }
            }
        }
        Icon::Groove => {
            shaft(0.08, 0.92, 0.3);
            poly(&[(0.4, 0.3), (0.6, 0.3), (0.6, 0.62), (0.4, 0.62)], Color32::from_rgb(24, 26, 30), Stroke::NONE);
            poly(&[(0.42, 0.0), (0.58, 0.0), (0.58, 0.55), (0.42, 0.55)], col, Stroke::NONE);
        }
        Icon::PartOff => {
            shaft(0.08, 0.92, 0.3);
            poly(&[(0.44, 0.3), (0.56, 0.3), (0.56, 0.92), (0.44, 0.92)], Color32::from_rgb(24, 26, 30), Stroke::NONE);
            poly(&[(0.45, 0.0), (0.55, 0.0), (0.55, 0.85), (0.45, 0.85)], col, Stroke::NONE);
        }
        Icon::Drill => {
            shaft(0.05, 0.6, 0.2);
            poly(&[(0.05, 0.55), (0.4, 0.55), (0.4, 0.92), (0.05, 0.92)], Color32::from_rgb(24, 26, 30), Stroke::NONE);
            poly(&[(0.28, 0.62), (0.4, 0.55), (0.98, 0.55), (0.98, 0.92), (0.4, 0.92), (0.28, 0.85)], col, Stroke::NONE);
        }
        Icon::ThreadOut => {
            shaft(0.08, 0.92, 0.42);
            let mut pts = vec![];
            for k in 0..8 {
                pts.push((0.12 + k as f32 * 0.11, if k % 2 == 0 { 0.42 } else { 0.25 }));
            }
            path(&pts, Stroke::new(1.8f32, col));
        }
        Icon::Relief => {
            poly(&[(0.05, 0.15), (0.3, 0.15), (0.3, 0.92), (0.05, 0.92)], part_fill, Stroke::new(1.0f32, part));
            poly(&[(0.3, 0.6), (0.52, 0.6), (0.65, 0.4), (0.95, 0.4), (0.95, 0.92), (0.3, 0.92)], part_fill, Stroke::new(1.0f32, part));
            path(&[(0.3, 0.4), (0.3, 0.6), (0.52, 0.6), (0.65, 0.4)], Stroke::new(2.0f32, col));
            let mut pts = vec![];
            for k in 0..3 {
                pts.push((0.68 + k as f32 * 0.1, if k % 2 == 0 { 0.4 } else { 0.28 }));
            }
            path(&pts, Stroke::new(1.0f32, part));
        }
        Icon::GCode => {
            poly(&[(0.22, 0.05), (0.68, 0.05), (0.8, 0.2), (0.8, 0.95), (0.22, 0.95)], part_fill, thin);
            for k in 0..4 {
                let y = 0.3 + k as f32 * 0.16;
                line((0.32, y), (0.7 - (k % 2) as f32 * 0.12, y), Stroke::new(1.5f32, col));
            }
        }
        Icon::Machine => {
            poly(&[(0.05, 0.2), (0.3, 0.2), (0.3, 0.85), (0.05, 0.85)], part_fill, Stroke::new(1.0f32, part));
            poly(&[(0.3, 0.38), (0.62, 0.38), (0.62, 0.67), (0.3, 0.67)], Color32::from_rgb(140, 148, 160), Stroke::NONE);
            arrow((0.98, 0.52), (0.7, 0.52));
        }
        Icon::Select => {
            poly(&[(0.3, 0.05), (0.3, 0.8), (0.47, 0.64), (0.75, 0.66)], col, Stroke::NONE);
            line((0.47, 0.64), (0.62, 0.95), Stroke::new(2.5f32, col));
        }
        Icon::Line => {
            path(&[(0.1, 0.85), (0.45, 0.25), (0.9, 0.55)], s);
            for q in [(0.1, 0.85), (0.45, 0.25), (0.9, 0.55)] {
                p.circle_filled(at(q.0, q.1), 2.6, Color32::WHITE);
            }
        }
        Icon::Arc => {
            let c = at(0.5, 0.95);
            let rad = r.width() * 0.4;
            let pts: Vec<Pos2> = (0..=20).map(|k| {
                let a = std::f32::consts::PI * (0.1 + 0.8 * k as f32 / 20.0);
                c + Vec2::new(a.cos() * rad, -a.sin() * rad)
            }).collect();
            let (a, b) = (pts[0], *pts.last().unwrap());
            p.add(Shape::line(pts, s));
            p.circle_filled(a, 2.6, Color32::WHITE);
            p.circle_filled(b, 2.6, Color32::WHITE);
        }
        Icon::Corner => {
            path(&[(0.1, 0.15), (0.1, 0.55)], Stroke::new(1.6f32, part));
            path(&[(0.5, 0.9), (0.92, 0.9)], Stroke::new(1.6f32, part));
            let c = at(0.5, 0.55);
            let rad = (at(0.5, 0.9).y - c.y).abs();
            let pts: Vec<Pos2> = (0..=12).map(|k| {
                let a = std::f32::consts::FRAC_PI_2 * k as f32 / 12.0;
                Pos2::new(c.x - a.cos() * (c.x - at(0.1, 0.0).x), c.y + a.sin() * rad)
            }).collect();
            p.add(Shape::line(pts, s));
        }
        Icon::Dimension => {
            line((0.1, 0.25), (0.1, 0.95), thin);
            line((0.9, 0.25), (0.9, 0.95), thin);
            arrow((0.5, 0.75), (0.12, 0.75));
            arrow((0.5, 0.75), (0.88, 0.75));
            p.text(at(0.5, 0.32), egui::Align2::CENTER_CENTER, "25", egui::FontId::proportional(10.5), col);
        }
        Icon::Perp => {
            line((0.15, 0.85), (0.85, 0.85), s);
            line((0.5, 0.85), (0.5, 0.12), s);
            poly(&[(0.5, 0.85), (0.5, 0.7), (0.65, 0.7), (0.65, 0.85)], Color32::TRANSPARENT, Stroke::new(1.0f32, col));
        }
        Icon::Parallel => {
            line((0.15, 0.85), (0.6, 0.12), s);
            line((0.4, 0.88), (0.85, 0.15), s);
        }
        Icon::Equal => {
            line((0.12, 0.3), (0.88, 0.3), s);
            line((0.12, 0.7), (0.88, 0.7), s);
            line((0.5, 0.2), (0.5, 0.4), thin);
            line((0.5, 0.6), (0.5, 0.8), thin);
        }
        Icon::Tangent => {
            p.circle_stroke(at(0.5, 0.62), r.height() * 0.3, s);
            line((0.05, 0.27), (0.95, 0.27), s);
        }
        Icon::Pause => {
            p.circle_stroke(at(0.5, 0.5), r.height() * 0.42, s);
            poly(&[(0.38, 0.3), (0.46, 0.3), (0.46, 0.7), (0.38, 0.7)], col, Stroke::NONE);
            poly(&[(0.54, 0.3), (0.62, 0.3), (0.62, 0.7), (0.54, 0.7)], col, Stroke::NONE);
        }
        Icon::Measure => {
            // Messschieber
            poly(&[(0.05, 0.3), (0.95, 0.3), (0.95, 0.45), (0.05, 0.45)], part_fill, Stroke::new(1.0f32, col));
            poly(&[(0.12, 0.45), (0.22, 0.45), (0.22, 0.9), (0.12, 0.9)], col, Stroke::NONE);
            poly(&[(0.55, 0.45), (0.65, 0.45), (0.65, 0.9), (0.55, 0.9)], col, Stroke::NONE);
            for k in 0..6 {
                let x = 0.3 + k as f32 * 0.1;
                line((x, 0.3), (x, 0.37), thin);
            }
        }
        Icon::MillOut | Icon::MillIn => {
            // Teil von oben, Fräsbahn außen bzw. innen
            poly(&[(0.2, 0.22), (0.8, 0.22), (0.8, 0.78), (0.2, 0.78)], part_fill, Stroke::new(1.0f32, part));
            if icon == Icon::MillIn {
                poly(&[(0.36, 0.38), (0.64, 0.38), (0.64, 0.62), (0.36, 0.62)], Color32::from_rgb(24, 26, 30), Stroke::NONE);
                p.rect_stroke(Rect::from_min_max(at(0.42, 0.44), at(0.58, 0.56)), 1.0, s, egui::StrokeKind::Middle);
                p.circle_filled(at(0.58, 0.44), r.height() * 0.07, col);
            } else {
                p.rect_stroke(Rect::from_min_max(at(0.1, 0.08), at(0.9, 0.92)), 3.0, s, egui::StrokeKind::Middle);
                p.circle_filled(at(0.9, 0.08), r.height() * 0.09, col);
            }
        }
        Icon::Pocket => {
            poly(&[(0.12, 0.15), (0.88, 0.15), (0.88, 0.85), (0.12, 0.85)], part_fill, Stroke::new(1.0f32, part));
            poly(&[(0.24, 0.3), (0.76, 0.3), (0.76, 0.7), (0.24, 0.7)], Color32::from_rgb(30, 34, 40), Stroke::NONE);
            let mut pts = vec![];
            for k in 0..6 {
                let x = 0.3 + k as f32 * 0.08;
                pts.push((x, if k % 2 == 0 { 0.36 } else { 0.64 }));
            }
            path(&pts, Stroke::new(1.4f32, col));
        }
        Icon::Engrave => {
            poly(&[(0.05, 0.55), (0.95, 0.55), (0.95, 0.92), (0.05, 0.92)], part_fill, Stroke::new(1.0f32, part));
            let pts: Vec<(f32, f32)> = (0..=16).map(|k| {
                let t = k as f32 / 16.0;
                (0.08 + 0.84 * t, 0.62 + 0.08 * (t * 12.0).sin())
            }).collect();
            path(&pts, Stroke::new(1.6f32, col));
            poly(&[(0.42, 0.05), (0.58, 0.05), (0.5, 0.45)], Color32::from_gray(200), Stroke::NONE);
        }
        Icon::Text => {
            line((0.2, 0.15), (0.8, 0.15), s);
            line((0.2, 0.15), (0.2, 0.32), s);
            line((0.8, 0.15), (0.8, 0.32), s);
            line((0.5, 0.15), (0.5, 0.88), s);
            line((0.36, 0.88), (0.64, 0.88), s);
        }
        Icon::Arrange => {
            line((0.5, 0.06), (0.5, 0.94), s);
            line((0.14, 0.5), (0.86, 0.5), s);
            for (x, y, dx, dy) in [(0.5, 0.06, 0.09, 0.14), (0.5, 0.94, 0.09, -0.14)] {
                line((x, y), (x - dx, y + dy), s);
                line((x, y), (x + dx, y + dy), s);
            }
            for (x, dx) in [(0.14, 0.11), (0.86, -0.11)] {
                line((x, 0.5), (x + dx, 0.38), s);
                line((x, 0.5), (x + dx, 0.62), s);
            }
        }
        Icon::VCarve => {
            poly(&[(0.02, 0.5), (0.3, 0.5), (0.5, 0.92), (0.02, 0.92)], part_fill, Stroke::NONE);
            poly(&[(0.98, 0.5), (0.7, 0.5), (0.5, 0.92), (0.98, 0.92)], part_fill, Stroke::NONE);
            line((0.02, 0.5), (0.3, 0.5), thin);
            line((0.7, 0.5), (0.98, 0.5), thin);
            line((0.3, 0.5), (0.5, 0.92), s);
            line((0.7, 0.5), (0.5, 0.92), s);
            line((0.34, 0.06), (0.34, 0.34), thin);
            line((0.66, 0.06), (0.66, 0.34), thin);
            line((0.34, 0.34), (0.5, 0.66), thin);
            line((0.66, 0.34), (0.5, 0.66), thin);
        }
        Icon::Zero => {
            // Werkstück mit Nullpunkt-Symbol (Kreis mit zwei gefüllten Vierteln) an der Ecke
            p.rect_filled(Rect::from_min_max(at(0.3, 0.12), at(0.92, 0.72)), 2.0, part_fill);
            let c = at(0.3, 0.72);
            let rr = r.height() * 0.2;
            p.circle_filled(c, rr, Color32::from_gray(235));
            let q = |a0: f32| -> Vec<Pos2> {
                let mut v = vec![c];
                for k in 0..=8 {
                    let a = a0 + k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                    v.push(Pos2::new(c.x + rr * a.cos(), c.y + rr * a.sin()));
                }
                v
            };
            p.add(Shape::convex_polygon(q(0.0), col, Stroke::NONE));
            p.add(Shape::convex_polygon(q(std::f32::consts::PI), col, Stroke::NONE));
            p.circle_stroke(c, rr, Stroke::new(1.2f32, col));
        }
        Icon::CirclePocket => {
            // Platte mit großem Loch und Helix/Spirale
            p.rect_filled(Rect::from_min_max(at(0.08, 0.08), at(0.92, 0.92)), 2.0, part_fill);
            let c = at(0.5, 0.5);
            p.circle_filled(c, r.height() * 0.36, Color32::from_rgb(24, 26, 30));
            let pts: Vec<Pos2> = (0..=40)
                .map(|k| {
                    let t = k as f32 / 40.0;
                    let a = t * std::f32::consts::TAU * 2.0;
                    let rr = r.height() * (0.06 + 0.26 * t);
                    Pos2::new(c.x + rr * a.cos(), c.y + rr * a.sin())
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(1.4f32, col)));
        }
        Icon::Chamfer => {
            // Teil im Schnitt mit Fase an der Kante, darüber der Fasenfräser
            poly(&[(0.1, 0.5), (0.62, 0.5), (0.9, 0.78), (0.9, 0.95), (0.1, 0.95)], part_fill, Stroke::new(1.0f32, part));
            line((0.62, 0.5), (0.9, 0.78), Stroke::new(2.2f32, col));
            poly(&[(0.6, 0.08), (0.96, 0.08), (0.96, 0.3), (0.78, 0.55), (0.6, 0.3)], Color32::from_gray(190), Stroke::NONE);
        }
        Icon::DrillTop => {
            for (x, y) in [(0.28, 0.3), (0.72, 0.3), (0.28, 0.72), (0.72, 0.72)] {
                p.circle_filled(at(x, y), r.height() * 0.13, part_fill);
                p.circle_stroke(at(x, y), r.height() * 0.13, s);
            }
            line((0.5, 0.15), (0.5, 0.85), thin);
            line((0.15, 0.51), (0.85, 0.51), thin);
        }
        Icon::ThreadMillIn | Icon::ThreadMillOut => {
            let c = at(0.5, 0.5);
            let rad = r.height() * if icon == Icon::ThreadMillIn { 0.3 } else { 0.22 };
            if icon == Icon::ThreadMillIn {
                p.rect_filled(Rect::from_min_max(at(0.08, 0.08), at(0.92, 0.92)), 2.0, part_fill);
                p.circle_filled(c, rad, Color32::from_rgb(24, 26, 30));
            } else {
                p.circle_filled(c, rad, part_fill);
            }
            for k in 0..3 {
                let rr = rad + if icon == Icon::ThreadMillIn { -2.0 - 2.5 * k as f32 } else { 2.5 + 2.5 * k as f32 };
                p.circle_stroke(c, rr.max(1.0), Stroke::new(1.0f32, col));
            }
        }
        Icon::Circle => {
            p.circle_stroke(at(0.5, 0.52), r.height() * 0.38, s);
            p.circle_filled(at(0.5, 0.52), 1.8, col);
            line((0.5, 0.52), (0.82, 0.35), thin);
        }
        Icon::Rect => {
            p.rect_stroke(Rect::from_min_max(at(0.12, 0.2), at(0.88, 0.82)), 1.0, s, egui::StrokeKind::Middle);
            for (x, y) in [(0.12, 0.2), (0.88, 0.2), (0.12, 0.82), (0.88, 0.82)] {
                p.circle_filled(at(x, y), 2.2, col);
            }
        }
        Icon::Tools => {
            // Schaftfräser
            poly(&[(0.38, 0.05), (0.62, 0.05), (0.62, 0.45), (0.38, 0.45)], part, Stroke::NONE);
            poly(&[(0.38, 0.45), (0.62, 0.45), (0.62, 0.92), (0.38, 0.92)], col, Stroke::NONE);
            for k in 0..3 {
                let y = 0.52 + k as f32 * 0.13;
                line((0.38, y + 0.08), (0.62, y), Stroke::new(1.2f32, Color32::from_rgb(40, 40, 40)));
            }
        }
        Icon::Gear => {
            let c = at(0.5, 0.5);
            let rad = r.height() * 0.3;
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::PI / 4.0;
                let d = Vec2::new(a.cos(), a.sin());
                p.line_segment([c + d * rad, c + d * (rad + 4.0)], Stroke::new(3.0f32, col));
            }
            p.circle_stroke(c, rad, s);
            p.circle_stroke(c, rad * 0.4, s);
        }
        Icon::Cube => {
            poly(&[(0.25, 0.35), (0.6, 0.35), (0.6, 0.9), (0.25, 0.9)], part_fill, s);
            poly(&[(0.25, 0.35), (0.42, 0.12), (0.77, 0.12), (0.6, 0.35)], part_fill, s);
            poly(&[(0.6, 0.35), (0.77, 0.12), (0.77, 0.67), (0.6, 0.9)], part_fill, s);
        }
        Icon::Stock => {
            // Rohteil mit Teil darin
            p.rect(Rect::from_min_max(at(0.04, 0.08), at(0.96, 0.92)), 2.0, col.gamma_multiply(0.22), s, egui::StrokeKind::Middle);
            p.circle_stroke(at(0.5, 0.5), r.height() * 0.24, s);
        }
        Icon::Width => {
            path(&[(0.08, 0.5), (0.92, 0.5)], Stroke::new(r.height() * 0.32, col.gamma_multiply(0.35)));
            path(&[(0.08, 0.5), (0.92, 0.5)], s);
        }
        Icon::SelAll => {
            for (x, y) in [(0.3, 0.32), (0.7, 0.32), (0.3, 0.7), (0.7, 0.7)] {
                p.rect_stroke(Rect::from_center_size(at(x, y), Vec2::new(7.0, 6.0)), 1.0, s, egui::StrokeKind::Middle);
            }
            p.rect_stroke(Rect::from_min_max(at(0.06, 0.08), at(0.94, 0.94)), 0.0, Stroke::new(1.0f32, col), egui::StrokeKind::Middle);
        }
        Icon::SameCircles => {
            for (x, y) in [(0.25, 0.3), (0.75, 0.3), (0.5, 0.75)] {
                p.circle_stroke(at(x, y), r.height() * 0.17, s);
            }
        }
        Icon::Done => {
            path(&[(0.15, 0.55), (0.4, 0.82), (0.88, 0.18)], Stroke::new(3.0f32, col));
        }
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![at(0.3, 0.1), at(0.8, 0.5), at(0.3, 0.9)], Color32::TRANSPARENT, s));
        }
        Icon::Copy => {
            poly(&[(0.2, 0.32), (0.62, 0.32), (0.62, 0.95), (0.2, 0.95)], Color32::TRANSPARENT, s);
            line((0.36, 0.2), (0.36, 0.08), s);
            line((0.36, 0.08), (0.8, 0.08), s);
            line((0.8, 0.08), (0.8, 0.72), s);
            line((0.8, 0.72), (0.72, 0.72), s);
        }
        Icon::Paste => {
            poly(&[(0.22, 0.18), (0.78, 0.18), (0.78, 0.96), (0.22, 0.96)], Color32::TRANSPARENT, s);
            poly(&[(0.38, 0.06), (0.62, 0.06), (0.62, 0.3), (0.38, 0.3)], Color32::TRANSPARENT, s);
            line((0.36, 0.55), (0.64, 0.55), thin);
            line((0.36, 0.75), (0.64, 0.75), thin);
        }
        Icon::Fit => {
            for (x, y, dx, dy) in [(0.12f32, 0.1f32, 1.0f32, 1.0f32), (0.88, 0.1, -1.0, 1.0), (0.12, 0.9, 1.0, -1.0), (0.88, 0.9, -1.0, -1.0)] {
                line((x, y), (x + dx * 0.2, y), s);
                line((x, y), (x, y + dy * 0.25), s);
            }
            poly(&[(0.34, 0.36), (0.66, 0.36), (0.66, 0.64), (0.34, 0.64)], Color32::TRANSPARENT, thin);
        }
        Icon::Drop => {
            let c = at(0.5, 0.62);
            let rr = r.height() * 0.3;
            let mut v = vec![at(0.5, 0.02)];
            for k in 0..=12 {
                let a = -0.5f32 + k as f32 / 12.0 * (std::f32::consts::PI + 1.0);
                v.push(c + Vec2::new(rr * a.cos(), rr * a.sin()));
            }
            p.add(Shape::closed_line(v, s));
        }
        Icon::Wrench => {
            // Gabelschlüssel, schräg
            let (c, u) = (at(0.68, 0.3), r.height() * 0.24);
            let d = Vec2::new(0.7, -0.7);
            let n = Vec2::new(0.7, 0.7);
            let v: Vec<Pos2> = (0..=14)
                .map(|k| {
                    let a = 0.55f32 + k as f32 / 14.0 * (std::f32::consts::TAU - 1.1);
                    c + d * (u * a.cos()) + n * (u * a.sin())
                })
                .collect();
            p.add(Shape::line(v, Stroke::new(2.2f32, col)));
            p.line_segment([c - d * u, at(0.22, 0.9)], Stroke::new(3.0f32, col));
        }
        Icon::Trash => {
            poly(&[(0.25, 0.3), (0.75, 0.3), (0.7, 0.95), (0.3, 0.95)], Color32::TRANSPARENT, s);
            line((0.15, 0.22), (0.85, 0.22), s);
            line((0.4, 0.1), (0.6, 0.1), s);
        }
    }
}

/// Großer Knopf: Symbol oben, Text darunter
pub fn big_button(ui: &mut Ui, icon: Icon, label: &str, col: Color32, enabled: bool, selected: bool) -> Response {
    let size = Vec2::new(66.0, 60.0);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let v = ui.visuals();
        let bg = if selected {
            v.selection.bg_fill
        } else if enabled && resp.is_pointer_button_down_on() {
            v.widgets.active.weak_bg_fill
        } else if enabled && resp.hovered() {
            v.widgets.hovered.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        p.rect_filled(rect, 5.0, bg);
        let ir = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 17.0), Vec2::new(30.0, 24.0));
        let c = if enabled { col } else { Color32::from_gray(90) };
        if enabled {
            paint(p, ir, icon, c);
        } else {
            paint(&p.with_clip_rect(rect).clone(), ir, icon, c);
        }
        let tc = if enabled { v.text_color() } else { Color32::from_gray(100) };
        let galley = p.layout(label.to_string(), egui::FontId::proportional(11.0), tc, size.x - 4.0);
        let gp = Pos2::new(rect.center().x - galley.size().x / 2.0, rect.top() + 32.0);
        p.galley(gp, galley, tc);
    }
    resp
}
