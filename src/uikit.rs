//! Gemeinsame Bausteine der schwebenden Felder (Drehen und Fräsen gleich).

use crate::icons::Icon;
use crate::theme;
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

pub const CARD: Color32 = Color32::from_rgb(35, 39, 47);
pub const LINE: Color32 = Color32::from_rgb(48, 53, 63);
pub const BTN: Color32 = Color32::from_rgb(27, 30, 36);
pub const HOVER: Color32 = Color32::from_rgb(44, 48, 57);
pub const TXT: Color32 = Color32::from_rgb(226, 230, 238);
pub const MUTED: Color32 = Color32::from_rgb(150, 157, 170);

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0f32, LINE))
        .corner_radius(theme::rounding() + 2.0)
        .inner_margin(egui::Margin::same(8))
        .shadow(egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(70) })
}

/// Knopf mit Symbol und Text darunter
pub fn fbtn(ui: &mut Ui, icon: Icon, label: &str, sel: bool, enabled: bool, size: Vec2) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let (bg, fg, line) = if sel {
        (theme::accent(), theme::ON_ACCENT, theme::accent())
    } else if enabled && resp.hovered() {
        (HOVER, TXT, theme::accent())
    } else {
        (BTN, if enabled { TXT } else { Color32::from_gray(95) }, LINE)
    };
    p.rect(r, theme::rounding(), bg, Stroke::new(1.0f32, line), egui::StrokeKind::Inside);
    if label.is_empty() {
        crate::icons::paint(p, Rect::from_center_size(r.center(), Vec2::new(26.0, 21.0)), icon, fg);
    } else {
        let ih = (size.y - 25.0).clamp(14.0, 25.0);
        crate::icons::paint(p, Rect::from_center_size(Pos2::new(r.center().x, r.top() + 5.0 + ih / 2.0), Vec2::new(ih * 1.25, ih)), icon, fg);
        p.text(Pos2::new(r.center().x, r.bottom() - 4.0), Align2::CENTER_BOTTOM, label, FontId::proportional(11.5), fg);
    }
    resp
}

/// Zahlenfeld fester Breite
pub fn fld(ui: &mut Ui, w: egui::DragValue<'_>, hot: bool, tip: &str) -> egui::Response {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        let line = if hot { Stroke::new(1.5f32, theme::accent()) } else { Stroke::new(1.0f32, LINE) };
        v.widgets.inactive.bg_stroke = line;
        v.widgets.inactive.weak_bg_fill = BTN;
        v.widgets.hovered.weak_bg_fill = BTN;
        v.widgets.hovered.bg_stroke = Stroke::new(1.5f32, theme::accent());
        ui.add_sized([98.0, 25.0], w.update_while_editing(false))
    })
    .inner
    .on_hover_text(tip)
}

pub fn lab(ui: &mut Ui, t: &str, tip: &str) {
    ui.label(RichText::new(t).size(12.5).color(MUTED)).on_hover_text(tip);
}

/// Zahlenfeld, bei dem 0 als Wort erscheint („auto“, „ganz“, „aus“)
pub fn dv0<'a>(v: &'a mut f64, zero: &'static str, unit: &'static str) -> egui::DragValue<'a> {
    egui::DragValue::new(v)
        .custom_formatter(move |n, d| if n <= 0.0 { zero.to_string() } else { format!("{}{}", egui::emath::format_with_decimals_in_range(n, d).replace('.', ","), unit) })
        .custom_parser(|t| {
            let t = t.trim().replace(',', ".");
            let num: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            if num.is_empty() {
                Some(0.0)
            } else {
                num.parse().ok()
            }
        })
        .max_decimals(3)
}

pub fn komma(v: f64, d: usize) -> String {
    format!("{:.*}", d, v).replace('.', ",")
}


/// kleiner Knopf mit Symbol und Namen darunter (untere Leiste)
pub fn sbtn(ui: &mut Ui, icon: Icon, label: &str, sel: bool, enabled: bool) -> egui::Response {
    let w = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(10.5), TXT).size().x + 10.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w.max(42.0), 42.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let (bg, fg, line) = if sel {
        (theme::accent(), theme::ON_ACCENT, theme::accent())
    } else if enabled && resp.hovered() {
        (HOVER, TXT, theme::accent())
    } else {
        (BTN, if enabled { TXT } else { Color32::from_gray(95) }, LINE)
    };
    p.rect(r, theme::rounding(), bg, Stroke::new(1.0f32, line), egui::StrokeKind::Inside);
    crate::icons::paint(p, Rect::from_center_size(Pos2::new(r.center().x, r.top() + 14.0), Vec2::new(22.0, 18.0)), icon, fg);
    p.text(Pos2::new(r.center().x, r.bottom() - 4.0), Align2::CENTER_BOTTOM, label, FontId::proportional(10.5), fg);
    resp
}

/// Zahlenfeld mit deutschem Komma
pub fn dvk<'a>(v: &'a mut f64) -> egui::DragValue<'a> {
    egui::DragValue::new(v)
        .custom_formatter(|n, d| egui::emath::format_with_decimals_in_range(n, d).replace('.', ","))
        .custom_parser(|t| {
            let t = t.trim().replace(',', ".").replace('−', "-");
            let num: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
            num.parse().ok()
        })
}

/// Knopf mit Symbol links und Text (Kopfzeile, Abspielen)
pub fn tbtn(ui: &mut Ui, icon: Icon, label: &str, sel: bool, enabled: bool) -> egui::Response {
    let col = if !enabled { Color32::from_gray(95) } else if sel { theme::ON_ACCENT } else { TXT };
    let g = (!label.is_empty()).then(|| ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.5), col));
    let w = 26.0 + g.as_ref().map_or(0.0, |g| g.size().x + 10.0);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if sel {
        p.rect_filled(r, theme::rounding(), theme::accent());
    } else if enabled && resp.hovered() {
        p.rect_filled(r, theme::rounding(), HOVER);
    }
    crate::icons::paint(p, Rect::from_center_size(Pos2::new(r.left() + 13.0, r.center().y), Vec2::splat(15.0)), icon, col);
    if let Some(g) = g {
        p.galley(Pos2::new(r.left() + 25.0, r.center().y - g.size().y / 2.0), g, col);
    }
    resp
}

/// Bericht nach „G-Code automatisch“: Ergebnis, Hinweise, weiter zur Simulation. Gibt (Simulation, schließen) zurück
pub fn auto_bericht(ctx: &egui::Context, id: &str, kopf: &str, zeile: &str, hin: &[String], fuss: &str) -> (bool, bool) {
    let (mut offen, mut sim, mut zu) = (true, false, false);
    egui::Window::new("G-Code automatisch").id(egui::Id::new(id)).open(&mut offen).collapsible(false).resizable(false).default_width(460.0).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
        ui.label(egui::RichText::new(kopf).strong().size(15.0).color(crate::theme::accent()));
        ui.label(zeile);
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            if hin.is_empty() {
                ui.label("Keine Auffälligkeiten.");
            }
            for h in hin {
                let schlimm = h.starts_with("Achtung") || h.starts_with("Fehler") || h.starts_with("Nicht fertig") || h.starts_with("Abstechen") || h.contains("ausgelassen") || h.contains("fehlt");
                ui.horizontal_top(|ui| {
                    ui.label(egui::RichText::new(if schlimm { "⚠" } else { "•" }).color(if schlimm { egui::Color32::from_rgb(240, 200, 80) } else { egui::Color32::GRAY }));
                    ui.label(h);
                });
                ui.add_space(3.0);
            }
        });
        ui.add_space(6.0);
        ui.label(egui::RichText::new(fuss).size(12.0).color(egui::Color32::GRAY));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            sim = ui.add(egui::Button::new(egui::RichText::new("Simulation ansehen").color(crate::theme::ON_ACCENT)).fill(crate::theme::accent())).clicked();
            zu = ui.button("Schließen").clicked();
        });
    });
    (sim, sim || zu || !offen)
}

/// Knopfhöhe der linken Leiste: `n` Knöpfe und `t` Trennlinien müssen in die Höhe passen
pub fn spalte_hoehe(h: f32, n: usize, t: usize) -> f32 {
    ((h - 36.0 - t as f32 * 8.0) / n as f32 - 5.0).clamp(33.0, 54.0)
}

pub fn trenner(ui: &mut Ui, w: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 3.0), Sense::hover());
    ui.painter().hline(r.x_range().shrink(8.0), r.center().y, Stroke::new(1.0f32, LINE));
}

/// Tabs für mehrere Projekte nebeneinander
pub enum BlattAkt {
    Wahl(usize),
    Zu(usize),
    /// 0 Frästeil, 1 Drehteil, 2 Laserauftrag, 3 bis 5 Skizze dafür
    Neu(u8),
}

/// ein offenes Projekt aus einem der Bereiche
pub struct BlattInfo {
    pub nr: u64,
    pub name: String,
    pub leer: bool,
    /// in seinem Bereich das sichtbare
    pub aktiv: bool,
}

pub fn neue_nummer() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Tabs mit Symbol für die Art; `aktiv` = keiner, wenn gerade eine andere Seite offen ist
pub fn blatt_leiste(ctx: &egui::Context, tabs: &[(crate::icons::Icon, &'static str, String)], aktiv: Option<usize>, links: impl FnOnce(&mut Ui), rechts: impl FnOnce(&mut Ui)) -> Option<BlattAkt> {
    use crate::icons::{self, Icon};
    let mut akt = None;
    egui::TopBottomPanel::top("tabs_gemeinsam").frame(egui::Frame::new().fill(Color32::from_rgb(22, 24, 30)).inner_margin(egui::Margin { left: 8, right: 8, top: 5, bottom: 4 })).show(ctx, |ui| ui.horizontal(|ui| {
        links(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        rechts(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
        egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, (icon, art, n)) in tabs.iter().enumerate() {
                    let an = Some(i) == aktiv;
                    let col = if an { theme::ON_ACCENT } else { TXT };
                    let kurz: String = if n.chars().count() > 26 { n.chars().take(25).chain(['…']).collect() } else { n.clone() };
                    let g = ui.painter().layout_no_wrap(kurz, FontId::proportional(13.0), col);
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 66.0, 27.0), Sense::click());
                    let p = ui.painter();
                    p.rect(r, theme::rounding(), if an { theme::accent() } else if resp.hovered() { HOVER } else { BTN }, Stroke::new(1.0f32, if an { theme::accent() } else { LINE }), egui::StrokeKind::Inside);
                    icons::paint(p, Rect::from_center_size(Pos2::new(r.left() + 19.0, r.center().y), Vec2::new(20.0, 16.0)), *icon, col);
                    p.galley(Pos2::new(r.left() + 35.0, r.center().y - g.size().y / 2.0), g, col);
                    let x = Rect::from_center_size(Pos2::new(r.right() - 14.0, r.center().y), Vec2::splat(19.0));
                    let auf_x = resp.hovered() && ui.input(|i| i.pointer.hover_pos()).map_or(false, |q| x.contains(q));
                    p.text(x.center(), Align2::CENTER_CENTER, "×", FontId::proportional(if auf_x { 18.0 } else { 15.0 }), col);
                    if resp.middle_clicked() || resp.clicked() && auf_x {
                        akt = Some(BlattAkt::Zu(i));
                    } else if resp.clicked() && !an {
                        akt = Some(BlattAkt::Wahl(i));
                    }
                    if an && ui.input(|i| i.pointer.any_released()) {
                        ui.scroll_to_rect(r, None);
                    }
                    resp.on_hover_text(format!("{art}: {n}"));
                }
                ui.scope(|ui| {
                    let v = ui.visuals_mut();
                    v.widgets.inactive.weak_bg_fill = BTN;
                    v.widgets.hovered.weak_bg_fill = HOVER;
                    ui.menu_button(RichText::new(" + ").size(15.0).color(TXT), |ui| {
                        ui.set_min_width(190.0);
                        for (k, (icon, t)) in [(Icon::Pocket, "Neues Frästeil"), (Icon::Rough, "Neues Drehteil"), (Icon::Laser, "Neuer Laserauftrag"), (Icon::Sketch, "Skizze zum Fräsen"), (Icon::Sketch, "Skizze zum Drehen"), (Icon::Sketch, "Skizze zum Lasern")].into_iter().enumerate() {
                            if k == 3 {
                                ui.separator();
                            }
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(190.0, 28.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, theme::rounding(), HOVER);
                            }
                            icons::paint(ui.painter(), Rect::from_center_size(Pos2::new(r.left() + 18.0, r.center().y), Vec2::new(20.0, 16.0)), icon, TXT);
                            ui.painter().text(Pos2::new(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(13.5), TXT);
                            if resp.clicked() {
                                akt = Some(BlattAkt::Neu(k as u8));
                                ui.close();
                            }
                        }
                    }).response.on_hover_text("Neuer Tab: Frästeil, Drehteil, Laserauftrag oder Skizze");
                });
            });
        });
        });
        });
    }));
    akt
}

/// Rückfrage beim Schließen eines Tabs: Some(true) = schließen, Some(false) = abbrechen
pub fn blatt_schliessen(ctx: &egui::Context, id: &str, name: &str) -> Option<bool> {
    let mut a = None;
    egui::Window::new("Tab schließen").id(egui::Id::new(id)).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
        ui.set_width(360.0);
        ui.label(RichText::new(name).strong().size(15.0));
        ui.label("Alles, was du in diesem Tab nicht gespeichert hast, geht dabei verloren.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(RichText::new("Schließen").strong().color(theme::ON_ACCENT)).fill(theme::accent())).clicked() {
                a = Some(true);
            }
            if ui.button("Abbrechen").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                a = Some(false);
            }
        });
    });
    a
}

/// kleiner Umschalter (2D/3D), gewählt = gefüllt
pub fn umschalter(ui: &mut Ui, t: &str, an: bool) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(t).strong().color(if an { theme::ON_ACCENT } else { TXT })).fill(if an { theme::accent() } else { Color32::TRANSPARENT }).stroke(Stroke::NONE))
}

/// Fenster unten rechts: Höhe mit der Maus verstellbar, einklappbar. Gilt für Fräsen und Drehen gemeinsam und wird gemerkt.
#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Klapp {
    zu: bool,
    /// Höhe in Punkten, 0 = so hoch wie nötig
    h: f32,
}

fn klapp_datei() -> Option<std::path::PathBuf> {
    crate::app::config_path().map(|p| p.join("fenster.json"))
}

pub fn klapp_fenster(ctx: &egui::Context, id: &str, oben: &str, rect: Rect, titel: &str, inhalt: impl FnOnce(&mut Ui)) {
    use egui::{Area, Id, Order};
    use std::sync::Mutex;
    static STAND: Mutex<Option<Klapp>> = Mutex::new(None);
    let alt = *STAND.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| klapp_datei().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
    let mut k = alt;
    let mut sichern = false;
    // Platz bis zur Werkzeugtabelle darüber
    let frei = ctx.memory(|m| m.area_rect(Id::new(oben.to_string()))).map_or(rect.top() + 10.0, |r| r.bottom() + 8.0);
    let max = (rect.bottom() - 10.0 - 24.0 - frei).max(140.0);
    let merk = Id::new((id.to_string(), "hoehe"));
    Area::new(Id::new(id.to_string())).order(Order::Middle).pivot(Align2::RIGHT_BOTTOM).fixed_pos(rect.right_bottom() - Vec2::new(10.0, 10.0)).constrain(false).show(ctx, |ui| {
        ui.set_width(416.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        let (r, resp) = ui.allocate_exact_size(Vec2::new(416.0, if k.zu { 30.0 } else { 18.0 }), Sense::click_and_drag());
        let p = ui.painter();
        p.rect(r, theme::rounding(), if resp.hovered() { HOVER } else { BTN }, Stroke::new(1.0f32, LINE), egui::StrokeKind::Inside);
        let knopf = Rect::from_center_size(Pos2::new(r.right() - 16.0, r.center().y), Vec2::new(30.0, r.height()));
        let (c, d) = (knopf.center(), if k.zu { -1.0 } else { 1.0 });
        p.add(egui::Shape::line(vec![c + Vec2::new(-5.0, -2.5 * d), c + Vec2::new(0.0, 2.5 * d), c + Vec2::new(5.0, -2.5 * d)], Stroke::new(1.8f32, TXT)));
        if k.zu {
            let t: String = titel.chars().take(46).collect();
            p.text(Pos2::new(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(13.5), TXT);
        } else {
            for y in [-2.0, 2.0] {
                p.hline(r.center().x - 16.0..=r.center().x + 16.0, r.center().y + y, Stroke::new(1.5f32, MUTED));
            }
        }
        let auf_knopf = resp.interact_pointer_pos().or(ui.input(|i| i.pointer.hover_pos())).map_or(false, |q| knopf.contains(q));
        if resp.double_clicked() && !auf_knopf && !k.zu {
            k.h = 0.0;
            sichern = true;
        } else if resp.clicked() && (k.zu || auf_knopf) {
            k.zu = !k.zu;
            sichern = true;
        }
        if !k.zu {
            let jetzt = ui.data(|d| d.get_temp::<f32>(merk)).unwrap_or(max);
            // vom Anfang des Ziehens aus gerechnet, damit keine Bewegung verloren geht
            let start = Id::new((id.to_string(), "zug"));
            if resp.drag_started() {
                let y = ui.input(|i| i.pointer.press_origin()).map_or(r.center().y, |q| q.y);
                ui.data_mut(|d| d.insert_temp(start, (jetzt, y)));
            }
            if resp.dragged() || resp.drag_stopped() {
                if let (Some((h, y)), Some(q)) = (ui.data(|d| d.get_temp::<(f32, f32)>(start)), ui.input(|i| i.pointer.latest_pos())) {
                    k.h = (h + y - q.y).clamp(90.0, max);
                }
            }
            sichern |= resp.drag_stopped();
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(if auf_knopf && !resp.dragged() { egui::CursorIcon::PointingHand } else { egui::CursorIcon::ResizeVertical });
            }
            let grenze = if k.h > 0.0 { k.h.min(max) } else { max };
            let o = egui::ScrollArea::vertical().id_salt(id).max_height(grenze).min_scrolled_height(grenze).auto_shrink([false, true]).show(ui, |ui| inhalt(ui));
            // höher als der Inhalt bringt nichts: wieder „so hoch wie nötig“
            if k.h >= o.content_size.y && !resp.dragged() {
                k.h = 0.0;
            }
            ui.data_mut(|d| d.insert_temp(merk, o.inner_rect.height().min(o.content_size.y)));
        }
        resp.on_hover_text(if k.zu { "Ausklappen" } else { "Ziehen ändert die Höhe, Doppelklick zeigt wieder alles, der Pfeil klappt ein" });
    });
    if k != alt {
        *STAND.lock().unwrap_or_else(|e| e.into_inner()) = Some(k);
    }
    if sichern {
        if let Some(p) = klapp_datei() {
            let _ = std::fs::write(p, serde_json::to_string(&k).unwrap_or_default());
        }
    }
}

/// Dateien, die sich beim Drehen öffnen lassen
pub const DREH_TEIL: &[&str] = &["step", "stp", "p21", "dxf"];
pub const DREH_ALLES: &[&str] = &["step", "stp", "p21", "dxf", "dcam", "nc", "gcode", "ngc", "tap", "txt"];
/// Bilder zum Nachzeichnen
pub const BILDER: &[&str] = &["png", "jpg", "jpeg", "bmp", "gif", "webp"];
/// … und beim Fräsen
pub const FRAES_TEIL: &[&str] = &["dxf", "svg", "step", "stp", "stl", "png", "jpg", "jpeg", "bmp", "gif", "webp"];
pub const FRAES_ALLES: &[&str] = &["dxf", "svg", "step", "stp", "stl", "png", "jpg", "jpeg", "bmp", "gif", "webp", "fcam", "nc", "gcode", "ngc", "tap", "txt"];

/// Dateien, mit denen nur das Fräsen etwas anfängt (Projekte, SVG, Bilder)
/// Datei, mit der das Programm gestartet wurde, falls sie sicher in diesen Bereich gehört. Die anderen verteilt der Rahmen.
pub fn start_datei(projekt: &str, seite: &str) -> Option<std::path::PathBuf> {
    let a = std::env::args().nth(1)?;
    (a.to_lowercase().ends_with(projekt) || std::env::var("SPANCAM_SEITE").map_or(false, |s| s == seite)).then(|| a.into())
}

pub fn nur_fraesen(name: &str) -> bool {
    let e = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    e == "fcam" || e == "svg" || BILDER.contains(&e.as_str())
}

/// Dateifilter; außerhalb von Windows zählt Groß und Klein, darum beides
pub fn endungen(e: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = e.iter().map(|s| s.to_string()).collect();
    if !cfg!(windows) {
        v.extend(e.iter().map(|s| s.to_uppercase()));
    }
    v
}
