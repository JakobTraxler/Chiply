//! Menüband oben (große Reiter, Knöpfe in Gruppen) und Baum links. Fräsen, Drehen und Laser benutzen dasselbe.

use crate::icons::{self, Icon};
use crate::theme;
use crate::uikit::{BTN, HOVER, LINE, MUTED, TXT};
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use std::cell::RefCell;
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

/// Anordnung der Gruppen, solange der Inhalt gezeichnet wird
struct Reihe {
    schluessel: String,
    /// Gruppen vom letzten Bild in Zeichenreihenfolge mit Breite
    alt: Vec<(String, f32)>,
    neu: Vec<(String, f32)>,
    /// linke Kante jeder Gruppe
    x: Vec<(String, f32)>,
    links: Pos2,
    zieht: Option<String>,
    los: bool,
}

thread_local! {
    static REIHE: RefCell<Option<Reihe>> = const { RefCell::new(None) };
    static BEREICH: RefCell<&'static str> = const { RefCell::new("") };
}

/// Bereich, für den die eigene Reihenfolge gilt
pub fn bereich(b: &'static str) {
    BEREICH.with(|x| *x.borrow_mut() = b);
}

fn reihe_anfang(ui: &Ui, jetzt: Reiter) {
    let schluessel = format!("{} {}", BEREICH.with(|b| *b.borrow()), jetzt.name());
    let alt: Vec<(String, f32)> = ui.data(|d| d.get_temp(egui::Id::new(("band_breiten", &schluessel)))).unwrap_or_default();
    let namen: Vec<String> = alt.iter().map(|a| a.0.clone()).collect();
    let links = ui.cursor().min;
    let mut x = links.x;
    let lage = crate::layout::ordnen(&namen, crate::layout::lesen().gruppen.get(&schluessel).map_or(&[], |v| v)).into_iter().map(|n| {
        let w = alt.iter().find(|a| a.0 == n).map_or(0.0, |a| a.1);
        x += w;
        (n, x - w)
    }).collect();
    REIHE.with(|r| *r.borrow_mut() = Some(Reihe { schluessel, alt, neu: Vec::new(), x: lage, links, zieht: None, los: false }));
}

fn reihe_ende(ui: &mut Ui) {
    let Some(r) = REIHE.with(|r| r.borrow_mut().take()) else { return };
    let ganz: f32 = r.neu.iter().map(|n| n.1).sum();
    ui.allocate_rect(Rect::from_min_size(r.links, Vec2::new(ganz, 84.0)), Sense::hover());
    if r.neu != r.alt {
        // andere Knöpfe als im letzten Bild: gleich noch einmal, jetzt mit den richtigen Breiten
        ui.data_mut(|d| d.insert_temp(egui::Id::new(("band_breiten", &r.schluessel)), r.neu.clone()));
        ui.ctx().request_discard("Menüband");
        ui.ctx().request_repaint();
        return;
    }
    let (Some(n), Some(m)) = (r.zieht, ui.input(|i| i.pointer.interact_pos())) else { return };
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    let breite = |n: &str| r.alt.iter().find(|a| a.0 == n).map_or(0.0, |a| a.1);
    let ziel = r.x.iter().filter(|(k, x)| m.x > x + breite(k) / 2.0).count();
    let strich = r.x.get(ziel).map_or(r.links.x + ganz, |g| g.1) - 5.0;
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("band_zug")));
    p.vline(strich.max(r.links.x), r.links.y..=r.links.y + 84.0, Stroke::new(3.0f32, theme::accent()));
    let g = p.layout_no_wrap(n.clone(), FontId::proportional(13.0), theme::ON_ACCENT);
    let q = Rect::from_min_size(m + Vec2::new(12.0, 10.0), g.size() + Vec2::new(16.0, 8.0));
    p.rect_filled(q, 6.0, theme::accent());
    p.galley(q.min + Vec2::new(8.0, 4.0), g, theme::ON_ACCENT);
    if r.los {
        let namen: Vec<String> = r.x.iter().map(|x| x.0.clone()).collect();
        crate::layout::aendern(|l| {
            let v = l.gruppen.entry(r.schluessel.clone()).or_default();
            *v = crate::layout::verschieben(&namen, v, &n, ziel);
        });
        ui.ctx().request_repaint();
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
                    reihe_anfang(ui, jetzt);
                    inhalt(ui);
                    reihe_ende(ui);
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

/// Gruppe mit Namen darunter und Trennstrich rechts. Lässt sich im Menüband mit der Maus verschieben.
pub fn gruppe(ui: &mut Ui, name: &str, f: impl FnOnce(&mut Ui)) {
    let lage = REIHE.with(|r| r.borrow().as_ref().map(|r| {
        let neu: f32 = r.alt.iter().map(|a| a.1).sum();
        (r.x.iter().find(|x| x.0 == name).map_or(r.links.x + neu, |x| x.1), r.links.y, r.alt.iter().find(|a| a.0 == name).map_or(0.0, |a| a.1))
    }));
    let Some((x, y, w)) = lage else {
        gruppe_malen(ui, name, f);
        return;
    };
    let platz = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, 84.0));
    // liegt unter den Knöpfen: Klicks gehen an sie, Ziehen verschiebt die ganze Gruppe
    let zug = ui.interact(platz, ui.id().with(("gruppe", name)), Sense::drag());
    if zug.dragged() || zug.drag_stopped() {
        ui.painter().rect_filled(platz.shrink2(Vec2::new(3.0, 0.0)), theme::rounding(), HOVER);
    } else if zug.hovered() && ui.input(|i| i.pointer.hover_pos()).map_or(false, |m| m.y > y + 68.0) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        zug.clone().on_hover_text("Ziehen verschiebt die Gruppe");
    }
    let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("gruppe_ui", name)).max_rect(Rect::from_min_size(platz.min, Vec2::new(4000.0, 84.0))).layout(egui::Layout::left_to_right(egui::Align::Min)));
    c.spacing_mut().item_spacing.x = 3.0;
    gruppe_malen(&mut c, name, f);
    let w = c.min_rect().width();
    REIHE.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            r.neu.push((name.into(), w));
            if zug.dragged() || zug.drag_stopped() {
                r.zieht = Some(name.into());
                r.los = zug.drag_stopped();
            }
        }
    });
}

fn gruppe_malen(ui: &mut Ui, name: &str, f: impl FnOnce(&mut Ui)) {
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

/// Knöpfe zum Anordnen im Reiter „Ansicht“
pub fn layout_gruppe(ui: &mut Ui) {
    gruppe(ui, "Layout", |ui| {
        let l = crate::layout::lesen();
        if gross(ui, Icon::Flip, "Seiten\ntauschen", "Baum und Einstellungen tauschen die Seite. Einzeln geht es mit Ziehen am Griff über dem Feld.", l.baum_rechts && l.feld_links, true) {
            crate::layout::aendern(|l| {
                let r = !l.baum_rechts;
                (l.baum_rechts, l.feld_links) = (r, r);
            });
        }
        if gross(ui, Icon::Undo, "Layout\nzurücksetzen", "Alles wieder anordnen wie am Anfang", false, l != crate::layout::Layout { menue: l.menue, ..Default::default() }) {
            crate::layout::aendern(|l| *l = crate::layout::Layout { menue: l.menue, ..Default::default() });
            zuruecksetzen(ui.ctx());
        }
    });
}

/// gezogene Breiten vergessen
fn zuruecksetzen(ctx: &egui::Context) {
    for i in ["baum", "feld"] {
        for id in ["mill_baum", "cam_baum", "laser_baum", "mill_rechts", "cam_rechts", "laser_rechts"] {
            ctx.data_mut(|d| d.remove::<egui::containers::panel::PanelState>(egui::Id::new((i, id))));
        }
    }
    ctx.request_repaint();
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

/// Rahmen für den Baum
pub fn baum(ctx: &egui::Context, id: &str, f: impl FnOnce(&mut Ui)) {
    let w = if ctx.viewport_rect().width() < 1250.0 { 190.0 } else { 250.0 };
    feld(ctx, "baum", id, crate::layout::lesen().baum_rechts, w, 160.0..=420.0, FELD, 1.0, f);
}

/// Feld für die Einstellungen
pub fn rechts(ctx: &egui::Context, id: &str, w: f32, f: impl FnOnce(&mut Ui)) {
    feld(ctx, "feld", id, !crate::layout::lesen().feld_links, w, (w - 40.0)..=(w + 220.0), ZEILE, 6.0, f);
}

/// Feld am Rand: die Kante zieht die Breite, der Griff oben zieht es auf die andere Seite
fn feld(ctx: &egui::Context, was: &'static str, id: &str, rechts: bool, w: f32, von_bis: std::ops::RangeInclusive<f32>, farbe: Color32, abstand: f32, f: impl FnOnce(&mut Ui)) {
    let pid = egui::Id::new((was, id));
    let eigen = crate::layout::lesen().breiten.get(id).copied();
    let start = eigen.unwrap_or(w).clamp(*von_bis.start(), *von_bis.end());
    let zieht = ctx.read_response(pid.with("__resize")).map_or((false, false), |r| (r.dragged(), r.drag_stopped()));
    // ohne eigene Breite folgt das Feld der Fenstergröße
    if eigen.is_none() && !zieht.0 && !zieht.1 && egui::containers::panel::PanelState::load(ctx, pid).map_or(false, |s| (s.rect.width() - start).abs() > 1.0) {
        ctx.data_mut(|d| d.remove::<egui::containers::panel::PanelState>(pid));
    }
    let p = if rechts { egui::SidePanel::right(pid) } else { egui::SidePanel::left(pid) };
    let out = p.resizable(true).default_width(start).width_range(von_bis).frame(egui::Frame::new().fill(farbe).inner_margin(egui::Margin { left: 8, right: 6, top: 0, bottom: 6 })).show(ctx, |ui| {
        let (r, zug) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 13.0), Sense::drag());
        let zug = zug.on_hover_text("Ziehen setzt das Feld auf die andere Seite");
        let c = if zug.hovered() || zug.dragged() { TXT } else { LINE };
        for i in -3..=3 {
            for j in [-1.5f32, 2.5] {
                ui.painter().circle_filled(r.center() + Vec2::new(i as f32 * 5.0, j), 1.2, c);
            }
        }
        if zug.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if let (true, Some(m)) = (zug.dragged() || zug.drag_stopped(), ui.input(|i| i.pointer.interact_pos())) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let s = ui.ctx().viewport_rect();
            let nach = m.x > s.center().x;
            let b = ui.max_rect().width() + 14.0;
            let z = Rect::from_min_max(Pos2::new(if nach { s.right() - b } else { s.left() }, r.top()), Pos2::new(if nach { s.right() } else { s.left() + b }, s.bottom()));
            let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("feld_zug")));
            p.rect(z, 8.0, theme::accent().gamma_multiply(0.18), Stroke::new(2.0f32, theme::accent()), StrokeKind::Inside);
            if zug.drag_stopped() {
                crate::layout::aendern(|l| if was == "baum" { l.baum_rechts = nach } else { l.feld_links = !nach });
            }
        }
        egui::ScrollArea::vertical().id_salt(id.to_string()).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = abstand;
            f(ui);
        });
    });
    // gezogene Breite merken
    let b = out.response.rect.width();
    if zieht.1 {
        crate::layout::aendern(|l| {
            l.breiten.insert(id.to_string(), b.round());
        });
    }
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
