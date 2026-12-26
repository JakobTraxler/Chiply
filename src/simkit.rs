//! Simulation: gemeinsame Bausteine für Drehen und Fräsen (Schrittkarten, Anzeige, Schild, Legende, G-Code)
//! und die gemeinsamen Farben für Rohteil und bearbeitete Flächen.

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

/// 2D: Rohmaterial, bearbeitet, Schraffur der bearbeiteten Fläche
pub const ROH: Color32 = Color32::from_rgb(158, 92, 58);
pub const FERTIG: Color32 = Color32::from_rgb(222, 178, 84);
pub const SCHRAFFUR: Color32 = Color32::from_rgb(178, 136, 52);
/// 3D: Rohmaterial, bearbeitet
pub const ROH3: Color32 = Color32::from_rgb(222, 156, 100);
pub const FERTIG3: Color32 = Color32::from_rgb(214, 221, 232);

/// Arbeitsschritt in der Simulation
pub struct SimStep {
    /// Index der Bearbeitung
    pub op: usize,
    /// erste G-Code-Zeile
    pub line: usize,
    pub name: String,
    pub color: Color32,
    /// Werkzeug in der Karte, z. B. „T1 · CNMG 120408“
    pub tool: String,
    /// Werkzeug unter dem Schild
    pub code: String,
    pub t0: f64,
    pub t1: f64,
}

pub fn min_sec(t: f64) -> String {
    format!("{}:{:02}", (t / 60.0) as i64, (t % 60.0) as i64)
}

/// Liste der Arbeitsschritte links; Klick = Zeit, zu der gesprungen wird. `below` = Platz für Anzeigen darunter
pub fn step_list(ui: &mut egui::Ui, sub: &str, steps: &[SimStep], cur: Option<usize>, t: f64, below: f32) -> Option<f64> {
    let mut jump = None;
    ui.add_space(4.0);
    ui.label(RichText::new("Arbeitsschritte").strong().size(15.0));
    ui.label(RichText::new(sub).small().color(Color32::GRAY));
    ui.add_space(6.0);
    let avail = ui.available_height() - below;
    egui::ScrollArea::vertical().id_salt("simsteps").max_height(avail.max(120.0)).show(ui, |ui| {
        for (k, st) in steps.iter().enumerate() {
            if step_card(ui, k + 1, st, cur == Some(k), cur.map_or(false, |c| k < c), t).on_hover_text("Anklicken: Simulation springt an den Anfang dieses Schritts").clicked() {
                jump = Some(st.t0 + 1e-6);
            }
            ui.add_space(5.0);
        }
        if steps.is_empty() {
            ui.label(RichText::new("Noch keine Schritte").color(Color32::GRAY));
        }
    });
    jump
}

/// G-Code-Liste rechts; Klick = Nummer der Zeile
pub fn code_list(ui: &mut egui::Ui, lines: &[String], line: usize, playing: bool) -> Option<usize> {
    let mut hit = None;
    ui.add_space(4.0);
    ui.label(RichText::new("G-Code").strong().size(15.0)).on_hover_text("Zeile anklicken: Simulation springt an diese Stelle");
    ui.add_space(4.0);
    let row_h = 17.0;
    let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if playing {
        sa = sa.vertical_scroll_offset(((line as f32) * (row_h + ui.spacing().item_spacing.y) - 200.0).max(0.0));
    }
    sa.show_rows(ui, row_h, lines.len(), |ui, range| {
        for i in range {
            let job = gcode_job(i + 1, &lines[i], i == line);
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
            if i == line {
                ui.painter().rect_filled(r, 4.0, Color32::from_rgb(92, 80, 20));
                ui.painter().text(r.left_center() + Vec2::new(3.0, 0.0), egui::Align2::LEFT_CENTER, "▶", egui::FontId::proportional(10.0), Color32::from_rgb(255, 214, 70));
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 4.0, Color32::from_rgb(40, 44, 52));
            }
            let g = ui.fonts_mut(|f| f.layout_job(job));
            ui.painter().with_clip_rect(r).galley(r.left_top() + Vec2::new(14.0, 1.0), g, Color32::WHITE);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}

/// Karte eines Arbeitsschritts: Nummer, Name, Werkzeug und Zeit; aktiv = gefüllt, sonst blass
fn step_card(ui: &mut egui::Ui, n: usize, st: &SimStep, active: bool, done: bool, t: f64) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 4.0, 58.0), Sense::click());
    let c = st.color;
    let p = ui.painter();
    let rr = crate::theme::rounding() + 4.0;
    let soft = |c: Color32, f: f32| Color32::from_rgb((c.r() as f32 * f + 30.0 * (1.0 - f)) as u8, (c.g() as f32 * f + 33.0 * (1.0 - f)) as u8, (c.b() as f32 * f + 40.0 * (1.0 - f)) as u8);
    let (fill, txt, sub) = if active {
        (c, crate::theme::ON_ACCENT, crate::theme::ON_ACCENT)
    } else {
        (soft(c, if resp.hovered() { 0.32 } else { 0.22 }), soft(c, 1.0).gamma_multiply(1.0), Color32::from_gray(170))
    };
    p.rect_filled(r, rr, fill);
    // Kennzeichen links: Nummer
    let badge = Rect::from_min_size(r.left_top() + Vec2::new(10.0, 12.0), Vec2::new(34.0, 34.0));
    p.rect_filled(badge, rr - 2.0, if active { Color32::from_rgba_unmultiplied(0, 0, 0, 60) } else { soft(c, 0.45) });
    p.text(badge.center(), egui::Align2::CENTER_CENTER, if done { "✔".to_string() } else { format!("{:02}", n) }, egui::FontId::monospace(13.0), if active { crate::theme::ON_ACCENT } else { soft(c, 1.0) });
    let name = if st.name.chars().count() > 22 { format!("{}…", st.name.chars().take(21).collect::<String>()) } else { st.name.clone() };
    p.text(r.left_top() + Vec2::new(54.0, 19.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.5), if active { crate::theme::ON_ACCENT } else { txt });
    let dur = (st.t1 - st.t0).max(0.0);
    p.text(r.left_top() + Vec2::new(54.0, 39.0), egui::Align2::LEFT_CENTER, format!("{}  ·  {}", st.tool, min_sec(dur)), egui::FontId::proportional(11.5), sub);
    if active && dur > 0.0 {
        let f = ((t - st.t0) / dur).clamp(0.0, 1.0) as f32;
        let bar = Rect::from_min_size(r.left_bottom() + Vec2::new(10.0, -5.0), Vec2::new((r.width() - 20.0) * f, 2.5));
        p.rect_filled(bar, 1.5, crate::theme::ON_ACCENT);
    }
    resp
}

/// Positionsanzeige wie an der Maschine (oben links in der Simulation): Achsen und drei kleine Werte
pub fn dro_tile(p: &egui::Painter, rect: Rect, axes: &[(&str, f64)], low: [(&str, String); 3]) {
    let h = 26.0 + axes.len() as f32 * 34.0;
    let r = Rect::from_min_size(rect.left_top() + Vec2::new(14.0, 14.0), Vec2::new(236.0, h + 38.0));
    p.rect(r, 12.0, Color32::from_rgba_unmultiplied(12, 14, 18, 238), Stroke::new(1.0f32, Color32::from_rgb(40, 44, 52)), egui::StrokeKind::Inside);
    let green = Color32::from_rgb(70, 230, 120);
    let lab = Color32::from_rgb(130, 138, 150);
    for (k, (l, v)) in axes.iter().enumerate() {
        let y = r.top() + 26.0 + k as f32 * 34.0;
        p.text(Pos2::new(r.left() + 16.0, y), egui::Align2::LEFT_CENTER, *l, egui::FontId::proportional(15.0), lab);
        p.text(Pos2::new(r.right() - 16.0, y), egui::Align2::RIGHT_CENTER, format!("{:+.3}", v), egui::FontId::monospace(25.0), green);
    }
    let y = r.top() + h - 2.0;
    p.line_segment([Pos2::new(r.left() + 12.0, y), Pos2::new(r.right() - 12.0, y)], Stroke::new(1.0f32, Color32::from_rgb(40, 44, 52)));
    let w = (r.width() - 24.0) / 3.0;
    for (k, (l, v)) in low.iter().enumerate() {
        let x = r.left() + 12.0 + w * k as f32;
        p.text(Pos2::new(x, y + 12.0), egui::Align2::LEFT_CENTER, *l, egui::FontId::proportional(10.5), lab);
        p.text(Pos2::new(x, y + 27.0), egui::Align2::LEFT_CENTER, v, egui::FontId::monospace(11.5), Color32::from_rgb(220, 224, 232));
    }
}

/// Farbiges Schild mit dem aktuellen Schritt (oben rechts)
pub fn step_pill(p: &egui::Painter, rect: Rect, name: &str, col: Color32, code: &str) {
    let font = egui::FontId::proportional(14.0);
    let g = p.layout_no_wrap(name.to_string(), font, crate::theme::ON_ACCENT);
    let w = g.size().x + 32.0;
    let r = Rect::from_min_size(Pos2::new(rect.right() - 16.0 - w, rect.top() + 16.0), Vec2::new(w, 32.0));
    p.rect_filled(r, 16.0, col);
    p.galley(r.center() - g.size() / 2.0, g, crate::theme::ON_ACCENT);
    if !code.is_empty() {
        p.text(Pos2::new(r.right() - 4.0, r.bottom() + 14.0), egui::Align2::RIGHT_CENTER, code, egui::FontId::monospace(12.0), Color32::from_rgb(170, 178, 190));
    }
}

/// Unten: Kennzeichen, Teilename, Beschreibung und Legende Rohteil/Fertigteil
pub fn footer(p: &egui::Painter, rect: Rect, badge_txt: &str, name: &str, desc: &str, d3: bool) {
    let x = rect.left() + 16.0;
    let y = rect.bottom() - 18.0;
    // Legende
    let mut lx = x;
    let alles = p.clone();
    for (col, txt, hatch) in [(if d3 { ROH3 } else { ROH }, "ROHTEIL", false), (if d3 { FERTIG3 } else { FERTIG }, "BEARBEITET", !d3)] {
        let sw = Rect::from_min_size(Pos2::new(lx, y - 6.0), Vec2::new(14.0, 12.0));
        // Farben wie am Werkstück, auch in der hellen Ansicht
        crate::theme::protect_clip(sw);
        let p = &p.with_clip_rect(sw);
        p.rect_filled(sw, 3.0, col);
        if hatch {
            for k in 0..3 {
                let o = k as f32 * 5.0;
                p.line_segment([Pos2::new(sw.left() + o, sw.bottom()), Pos2::new((sw.left() + o + 6.0).min(sw.right()), sw.top().max(sw.bottom() - 6.0 - (sw.right() - sw.left() - o - 6.0).min(0.0)))], Stroke::new(1.0f32, SCHRAFFUR));
            }
        }
        let p = &alles;
        let g = p.layout_no_wrap(txt.to_string(), egui::FontId::proportional(11.0), Color32::from_rgb(170, 178, 190));
        let gw = g.size().x;
        p.galley(Pos2::new(lx + 20.0, y - g.size().y / 2.0), g, Color32::WHITE);
        lx += 20.0 + gw + 18.0;
    }
    // Kennzeichen + Name + Beschreibung
    let g = p.layout_no_wrap(badge_txt.to_string(), egui::FontId::proportional(10.5), crate::theme::ON_ACCENT);
    let br = Rect::from_min_size(Pos2::new(x, y - 58.0), Vec2::new(g.size().x + 16.0, 20.0));
    p.rect_filled(br, 10.0, crate::theme::accent());
    p.galley(br.center() - g.size() / 2.0, g, crate::theme::ON_ACCENT);
    p.text(Pos2::new(br.right() + 10.0, br.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(17.0), Color32::WHITE);
    p.text(Pos2::new(x, y - 26.0), egui::Align2::LEFT_CENTER, desc, egui::FontId::proportional(11.5), Color32::from_rgb(140, 148, 160));
}

/// G-Code-Zeile mit Farben: N/T blau, G0 rot, G1–G3 orange, G96/G97 grün, M violett, Kommentare grau
fn gcode_job(no: usize, line: &str, current: bool) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    // mehrfarbiger Text wird vom hellen Modus nicht umgerechnet → eigene Farben je Modus
    let lt = crate::theme::is_light();
    let c = |d: (u8, u8, u8), l: (u8, u8, u8)| if lt { Color32::from_rgb(l.0, l.1, l.2) } else { Color32::from_rgb(d.0, d.1, d.2) };
    let mono = egui::FontId::monospace(11.5);
    let mut job = LayoutJob::default();
    let fmt = |c: Color32| TextFormat { font_id: mono.clone(), color: c, ..Default::default() };
    let comment = c((110, 118, 130), (130, 138, 150));
    job.append(&format!("{:>5}  ", no), 0.0, fmt(if current { c((255, 214, 70), (150, 100, 0)) } else { c((90, 96, 108), (160, 166, 178)) }));
    let base = if current { c((255, 240, 190), (60, 45, 0)) } else { c((205, 210, 218), (45, 50, 60)) };
    let t = line.trim_end();
    if t.trim_start().starts_with('(') || t.trim_start().starts_with(';') {
        job.append(t, 0.0, fmt(comment));
        return job;
    }
    let mut rest = t;
    while !rest.is_empty() {
        if rest.starts_with('(') {
            job.append(rest, 0.0, fmt(comment));
            break;
        }
        // ein Wort (Buchstabe + Zahl) oder Leerzeichen
        let end = rest[1..].find(|ch: char| ch.is_ascii_alphabetic() || ch == ' ' || ch == '(').map(|k| k + 1).unwrap_or(rest.len());
        let w = &rest[..end];
        let up = w.to_ascii_uppercase();
        let col = match up.chars().next().unwrap_or(' ') {
            'N' | 'T' => c((96, 165, 250), (37, 99, 235)),
            'G' => {
                let n: f64 = up[1..].trim().parse().unwrap_or(-1.0);
                if n == 0.0 {
                    c((248, 113, 113), (220, 38, 38))
                } else if (1.0..=3.0).contains(&n) || n == 33.0 {
                    c((251, 146, 60), (234, 88, 12))
                } else if n == 96.0 || n == 97.0 {
                    c((74, 222, 128), (22, 163, 74))
                } else {
                    c((250, 204, 21), (180, 120, 0))
                }
            }
            'M' => c((192, 132, 252), (147, 51, 234)),
            'S' | 'F' => c((45, 212, 191), (13, 148, 136)),
            _ => base,
        };
        job.append(w, 0.0, fmt(col));
        rest = &rest[end..];
    }
    job
}
