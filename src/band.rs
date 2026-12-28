//! Menüband oben (große Reiter, Knöpfe in Gruppen) und Baum links. Fräsen, Drehen und Laser benutzen dasselbe.

use crate::icons::{self, Icon};
use crate::theme;
use crate::uikit::{BTN, HOVER, LINE, MUTED, TXT};
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reiter {
    Datei,
    Skizze,
    Cam,
    Simulation,
    Maschine,
    Ansicht,
}

impl Reiter {
    pub const ALLE: [Reiter; 6] = [Reiter::Datei, Reiter::Skizze, Reiter::Cam, Reiter::Simulation, Reiter::Maschine, Reiter::Ansicht];
    fn name(self) -> &'static str {
        match self {
            Reiter::Datei => "Datei",
            Reiter::Skizze => "Skizze",
            Reiter::Cam => "CAM",
            Reiter::Simulation => "Simulation",
            Reiter::Maschine => "Maschine",
            Reiter::Ansicht => "Ansicht",
        }
    }
    /// zeigt nur andere Knöpfe, die Seite darunter bleibt
    pub fn nur_band(self) -> bool {
        matches!(self, Reiter::Datei | Reiter::Skizze | Reiter::Ansicht)
    }
}

const ZEILE: Color32 = Color32::from_rgb(27, 30, 36);
const FELD: Color32 = Color32::from_rgb(35, 39, 47);

static ZU: AtomicBool = AtomicBool::new(false);
static GELESEN: AtomicBool = AtomicBool::new(false);

fn datei() -> Option<std::path::PathBuf> {
    crate::app::config_path().map(|p| p.join("band.txt"))
}

fn eingeklappt() -> bool {
    if !GELESEN.swap(true, Ordering::Relaxed) {
        ZU.store(datei().and_then(|p| std::fs::read_to_string(p).ok()).map_or(false, |s| s.trim() == "zu"), Ordering::Relaxed);
    }
    ZU.load(Ordering::Relaxed)
}

fn einklappen(zu: bool) {
    ZU.store(zu, Ordering::Relaxed);
    if let Some(p) = datei() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, if zu { "zu" } else { "auf" });
    }
}

/// Reiterzeile und darunter die Knöpfe. Gibt den angeklickten Reiter zurück.
pub fn leiste(ctx: &egui::Context, jetzt: Reiter, rechts: impl FnOnce(&mut Ui), inhalt: impl FnOnce(&mut Ui)) -> Option<Reiter> {
    let mut neu = None;
    let zu = eingeklappt();
    egui::TopBottomPanel::top("band_reiter").exact_height(38.0).show_separator_line(false).frame(egui::Frame::new().fill(ZEILE).inner_margin(egui::Margin::symmetric(8, 0))).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for r in Reiter::ALLE {
                let an = r == jetzt;
                let f = FontId::proportional(16.0);
                let g = ui.painter().layout_no_wrap(r.name().into(), f, if an { theme::accent() } else { TXT });
                let (q, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 30.0, 38.0), Sense::click());
                if an {
                    ui.painter().rect_filled(q, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, FELD);
                    ui.painter().hline(q.x_range().shrink(8.0), q.bottom() - 1.5, Stroke::new(3.0f32, theme::accent()));
                } else if resp.hovered() {
                    ui.painter().rect_filled(q.shrink2(Vec2::new(0.0, 4.0)), theme::rounding(), HOVER);
                }
                ui.painter().galley(q.center() - g.size() / 2.0, g, TXT);
                if resp.double_clicked() {
                    einklappen(!zu);
                } else if resp.clicked() {
                    neu = Some(r);
                }
                resp.on_hover_text(if zu { "Doppelklick zeigt die Knöpfe wieder" } else { "Doppelklick klappt die Knöpfe ein" });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (q, resp) = ui.allocate_exact_size(Vec2::new(26.0, 26.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(q, theme::rounding(), HOVER);
                }
                let (c, d) = (q.center(), if zu { 2.5 } else { -2.5 });
                ui.painter().add(Shape::line(vec![c + Vec2::new(-5.0, -d), c + Vec2::new(0.0, d), c + Vec2::new(5.0, -d)], Stroke::new(1.8f32, MUTED)));
                if resp.on_hover_text(if zu { "Knöpfe zeigen" } else { "Knöpfe einklappen" }).clicked() {
                    einklappen(!zu);
                }
                rechts(ui);
            });
        });
    });
    if !zu {
        egui::TopBottomPanel::top("band_inhalt").exact_height(94.0).frame(egui::Frame::new().fill(FELD).inner_margin(egui::Margin { left: 8, right: 8, top: 5, bottom: 3 })).show(ctx, |ui| {
            let out = egui::ScrollArea::horizontal().id_salt(("band", jetzt as u8)).auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                // Mausrad blättert, wenn das Fenster schmal ist
                if ui.rect_contains_pointer(ui.clip_rect()) {
                    let d = ui.input(|i| i.smooth_scroll_delta.y);
                    if d != 0.0 {
                        ui.scroll_with_delta(Vec2::new(d, 0.0));
                    }
                }
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    inhalt(ui);
                });
            });
            // schmales Fenster: Pfeile zu den Knöpfen, die keinen Platz haben
            let (r, max) = (out.inner_rect, out.content_size.x - out.inner_rect.width());
            let mut st = out.state;
            for links in [true, false] {
                if if links { st.offset.x < 2.0 } else { st.offset.x > max - 2.0 } {
                    continue;
                }
                let q = Rect::from_min_size(if links { r.left_top() } else { r.right_top() - Vec2::new(24.0, 0.0) }, Vec2::new(24.0, r.height()));
                let resp = ui.interact(q, ui.id().with(("band_pfeil", links)), Sense::click());
                ui.painter().rect(q, theme::rounding().min(6.0), if resp.hovered() { HOVER } else { FELD }, Stroke::new(1.0f32, LINE), StrokeKind::Inside);
                let (c, d) = (q.center(), if links { -3.0 } else { 3.0 });
                ui.painter().add(Shape::line(vec![c + Vec2::new(-d, -6.0), c + Vec2::new(d, 0.0), c + Vec2::new(-d, 6.0)], Stroke::new(2.0f32, TXT)));
                if resp.on_hover_text("Weitere Knöpfe").clicked() {
                    st.offset.x = (st.offset.x + if links { -r.width() * 0.6 } else { r.width() * 0.6 }).clamp(0.0, max.max(0.0));
                    st.store(ctx, out.id);
                    ctx.request_repaint();
                }
            }
        });
    }
    neu
}

/// Gruppe mit Namen darunter und Trennstrich rechts
pub fn gruppe(ui: &mut Ui, name: &str, f: impl FnOnce(&mut Ui)) {
    let oben = ui.cursor().min;
    let r = ui.allocate_ui_with_layout(Vec2::new(0.0, 68.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        f(ui);
    }).response.rect;
    let g = ui.painter().layout_no_wrap(name.into(), FontId::proportional(11.5), MUTED);
    let w = r.width().max(g.size().x + 8.0);
    if w > r.width() {
        ui.add_space(w - r.width() - 3.0);
    }
    ui.painter().galley(Pos2::new(oben.x + (w - g.size().x) / 2.0, oben.y + 70.0), g, MUTED);
    let (q, _) = ui.allocate_exact_size(Vec2::new(9.0, 84.0), Sense::hover());
    ui.painter().vline(q.center().x, q.y_range().shrink(4.0), Stroke::new(1.0f32, LINE));
}

/// großer Knopf: Symbol oben, Name darunter (höchstens zwei Zeilen)
pub fn gross(ui: &mut Ui, icon: Icon, name: &str, tip: &str, an: bool, geht: bool) -> bool {
    gross_resp(ui, icon, name, an, geht).on_hover_text(tip).clicked()
}

pub fn gross_resp(ui: &mut Ui, icon: Icon, name: &str, an: bool, geht: bool) -> Response {
    let col = if !geht { Color32::from_gray(95) } else if an { theme::ON_ACCENT } else { TXT };
    let mut job = egui::text::LayoutJob::simple(name.into(), FontId::proportional(12.0), col, 84.0);
    job.halign = egui::Align::Center;
    let g = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(if ui.ctx().viewport_rect().width() < 1500.0 { Vec2::new((g.size().x + 6.0).max(44.0), 66.0) } else { Vec2::new((g.size().x + 12.0).max(54.0), 66.0) }, if geht { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if an {
        p.rect_filled(r, theme::rounding(), theme::accent());
    } else if geht && resp.hovered() {
        p.rect(r, theme::rounding(), HOVER, Stroke::new(1.0f32, theme::accent()), StrokeKind::Inside);
    }
    let zwei = g.size().y > 20.0;
    icons::paint(p, Rect::from_center_size(Pos2::new(r.center().x, r.top() + if zwei { 17.0 } else { 23.0 }), if zwei { Vec2::new(30.0, 24.0) } else { Vec2::new(34.0, 28.0) }), icon, col);
    p.galley(Pos2::new(r.center().x, r.bottom() - 4.0 - g.size().y), g, col);
    resp
}

/// kleiner Knopf, drei passen übereinander
pub fn klein(ui: &mut Ui, icon: Icon, name: &str, tip: &str, an: bool, geht: bool) -> bool {
    let col = if !geht { Color32::from_gray(95) } else if an { theme::ON_ACCENT } else { TXT };
    let g = ui.painter().layout_no_wrap(name.into(), FontId::proportional(12.5), col);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 34.0, 21.0), if geht { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if an {
        p.rect_filled(r, theme::rounding().min(6.0), theme::accent());
    } else if geht && resp.hovered() {
        p.rect_filled(r, theme::rounding().min(6.0), HOVER);
    }
    icons::paint(p, Rect::from_center_size(Pos2::new(r.left() + 14.0, r.center().y), Vec2::new(18.0, 15.0)), icon, col);
    p.galley(Pos2::new(r.left() + 27.0, r.center().y - g.size().y / 2.0), g, col);
    resp.on_hover_text(tip).clicked()
}

/// Spalte für kleine Knöpfe, Häkchen und Auswahlfelder
pub fn stapel(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(Vec2::new(0.0, 66.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 1.5;
        f(ui);
    });
}

/// Verbindung zur Maschine rechts in der Reiterzeile
pub fn verbindung(ui: &mut Ui, c: Color32, t: &str) {
    ui.label(RichText::new(t).size(13.0).color(MUTED));
    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, c);
}

// ------------------------------------------------------------------ Baum

/// Rahmen für den Baum links
pub fn baum(ctx: &egui::Context, id: &str, f: impl FnOnce(&mut Ui)) {
    let w = ctx.viewport_rect().width();
    egui::SidePanel::left(id.to_string()).resizable(true).default_width(if w < 1250.0 { 190.0 } else { 250.0 }).width_range(150.0..=420.0).frame(egui::Frame::new().fill(FELD).inner_margin(egui::Margin { left: 6, right: 6, top: 8, bottom: 6 })).show(ctx, |ui| {
        egui::ScrollArea::vertical().id_salt(id.to_string()).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            f(ui);
        });
    });
}

/// Feld rechts für die Einstellungen
pub fn rechts(ctx: &egui::Context, id: &str, w: f32, f: impl FnOnce(&mut Ui)) {
    egui::SidePanel::right(id.to_string()).resizable(false).exact_width(w).frame(egui::Frame::new().fill(ZEILE).inner_margin(egui::Margin { left: 8, right: 6, top: 8, bottom: 6 })).show(ctx, |ui| {
        egui::ScrollArea::vertical().id_salt(id.to_string()).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            f(ui);
        });
    });
}

/// Breite des Felds rechts
pub fn breite(ctx: &egui::Context) -> f32 {
    if ctx.viewport_rect().width() >= 1600.0 { 480.0 } else { 440.0 }
}

/// eine Zeile im Baum
#[derive(Default)]
pub struct Zeile<'a> {
    pub tiefe: usize,
    pub icon: Option<Icon>,
    /// Farbe des Symbols
    pub farbe: Option<Color32>,
    pub text: &'a str,
    /// rechts, blass
    pub neben: &'a str,
    pub gewaehlt: bool,
    /// ausgeblendet oder übersprungen
    pub aus: bool,
    pub fett: bool,
    /// Pfeil zum Auf- und Zuklappen
    pub offen: Option<bool>,
    /// Auge zeigen: an oder aus
    pub auge: Option<bool>,
    pub ziehbar: bool,
}

pub struct Klick {
    pub resp: Response,
    pub klappen: bool,
    pub auge: bool,
}

pub fn zeile(ui: &mut Ui, id: impl std::hash::Hash, z: Zeile<'_>) -> Klick {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 27.0), Sense::hover());
    let resp = ui.interact(r, ui.id().with(id), if z.ziehbar { Sense::click_and_drag() } else { Sense::click() });
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    if z.gewaehlt {
        p.rect_filled(r, theme::rounding().min(7.0), theme::accent());
    } else if resp.hovered() {
        p.rect_filled(r, theme::rounding().min(7.0), HOVER);
    }
    let col = if z.gewaehlt { theme::ON_ACCENT } else if z.aus { Color32::from_gray(110) } else { TXT };
    let mut x = r.left() + 6.0 + z.tiefe as f32 * 16.0;
    let maus = resp.hover_pos();
    let mut klappen = false;
    let pfeil = Rect::from_min_size(Pos2::new(x - 4.0, r.top()), Vec2::new(18.0, r.height()));
    if let Some(o) = z.offen {
        let c = pfeil.center();
        let l = if o { vec![c + Vec2::new(-4.0, -2.0), c + Vec2::new(0.0, 2.5), c + Vec2::new(4.0, -2.0)] } else { vec![c + Vec2::new(-2.0, -4.0), c + Vec2::new(2.5, 0.0), c + Vec2::new(-2.0, 4.0)] };
        p.add(Shape::line(l, Stroke::new(1.6f32, if z.gewaehlt { col } else { MUTED })));
        klappen = resp.clicked() && resp.interact_pointer_pos().map_or(false, |m| pfeil.contains(m));
    }
    x += 14.0;
    if let Some(i) = z.icon {
        icons::paint(&p, Rect::from_center_size(Pos2::new(x + 10.0, r.center().y), Vec2::new(20.0, 16.0)), i, if z.gewaehlt || z.aus { col } else { z.farbe.unwrap_or(col) });
        x += 25.0;
    }
    // Auge rechts, nur wenn die Maus darüber ist oder es ausgeschaltet ist
    let mut ende = r.right() - 6.0;
    let mut auge = false;
    if let Some(an) = z.auge {
        let a = Rect::from_center_size(Pos2::new(r.right() - 14.0, r.center().y), Vec2::new(24.0, r.height()));
        if resp.hovered() || !an {
            let c = a.center();
            let s = Stroke::new(1.4f32, if z.gewaehlt { col } else if maus.map_or(false, |m| a.contains(m)) { TXT } else { MUTED });
            let bogen = |k: f32| (0..=12).map(|i| { let t = i as f32 / 12.0; c + Vec2::new(-7.0 + 14.0 * t, k * 4.6 * (std::f32::consts::PI * t).sin()) }).collect::<Vec<_>>();
            p.add(Shape::line(bogen(-1.0), s));
            p.add(Shape::line(bogen(1.0), s));
            p.circle_filled(c, 2.1, s.color);
            if !an {
                p.line_segment([c + Vec2::new(-6.0, 5.0), c + Vec2::new(6.0, -5.0)], s);
            }
        }
        auge = resp.clicked() && resp.interact_pointer_pos().map_or(false, |m| a.contains(m));
        ende -= 24.0;
    }
    if !z.neben.is_empty() {
        let g = p.layout_no_wrap(z.neben.into(), FontId::proportional(11.5), if z.gewaehlt { col } else { MUTED });
        if ende - g.size().x > x + 60.0 {
            ende -= g.size().x;
            p.galley(Pos2::new(ende, r.center().y - g.size().y / 2.0), g, col);
            ende -= 6.0;
        }
    }
    let q = Rect::from_min_max(Pos2::new(x, r.top()), Pos2::new(ende.max(x), r.bottom()));
    let g = p.layout_no_wrap(z.text.into(), if z.fett { FontId::proportional(14.0) } else { FontId::proportional(13.0) }, col);
    let gw = g.size().x.min(q.width());
    let lang = g.size().x > q.width();
    p.with_clip_rect(q.intersect(p.clip_rect())).galley(Pos2::new(x, r.center().y - g.size().y / 2.0), g, col);
    if z.aus {
        p.hline(x..=x + gw, r.center().y, Stroke::new(1.0f32, col));
    }
    let resp = if lang { resp.on_hover_text(z.text) } else { resp };
    Klick { resp, klappen, auge }
}

/// Ziehen im Baum: Strich zeigen und beim Loslassen (von, vor welche Zeile) melden
pub fn ziehen(ui: &Ui, k: &Klick, i: usize) -> Option<(usize, usize)> {
    let r = k.resp.rect;
    k.resp.dnd_set_drag_payload(i);
    if k.resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let oben = ui.input(|x| x.pointer.hover_pos().or(x.pointer.interact_pos()).map_or(true, |q| q.y < r.center().y));
    if k.resp.dnd_hover_payload::<usize>().map_or(false, |s| *s != i) {
        ui.painter().hline(r.x_range(), if oben { r.top() - 0.5 } else { r.bottom() + 0.5 }, Stroke::new(3.0f32, theme::accent()));
    }
    k.resp.dnd_release_payload::<usize>().map(|s| (*s, if oben { i } else { i + 1 }))
}

/// Überschrift über einem Abschnitt im Baum
pub fn abschnitt(ui: &mut Ui, t: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(t).size(11.5).color(MUTED));
}

/// Knopf im Baum, z. B. „Laufweg optimieren“
pub fn textknopf(ui: &mut Ui, t: &str, tip: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(t).size(12.5).color(theme::accent())).fill(BTN).stroke(Stroke::new(1.0f32, LINE)).min_size(Vec2::new(ui.available_width(), 26.0))).on_hover_text(tip).clicked()
}

/// Hinweis über der Zeichenfläche
pub fn hinweis(ctx: &egui::Context, id: &str, rect: Rect, f: impl FnOnce(&mut Ui)) {
    egui::Area::new(egui::Id::new(id.to_string())).order(egui::Order::Middle).pivot(Align2::CENTER_TOP).fixed_pos(Pos2::new(rect.center().x, rect.top() + 10.0)).constrain(false).show(ctx, |ui| {
        egui::Frame::new().fill(theme::accent()).corner_radius(theme::rounding()).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
            ui.set_max_width((rect.width() - 40.0).max(200.0));
            f(ui);
        });
    });
}
