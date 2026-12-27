//! Programmrahmen: linke Leiste mit den großen Bereichen (wie in Quittly)
//!
//!   Skizze · Drehen CAM · Fräsen CAM · Werkzeugliste · Einstellungen
//!
//! Drehen und Fräsen sind eigene Apps (crate::app / crate::fraes::app); der Skizzen-Editor gehört
//! zum Drehen und wird auch für Fräs-Skizzen und Werkzeugformen benutzt.

use crate::icons::{self, Icon};
use crate::theme::{self, ThemeMode};
use egui::{Color32, CornerRadius, RichText, Sense, Stroke, Vec2};
use std::path::PathBuf;

pub const NAME: &str = "Chiply";
/// Blau aus dem Logo („ly“)
pub const LOGO_BLUE: Color32 = Color32::from_rgb(52, 92, 255);

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Page {
    Skizze,
    Drehen,
    Fraesen,
    Werkzeuge,
    Einstellungen,
}

#[derive(PartialEq, Clone, Copy)]
enum ToolTab {
    Drehen,
    Fraesen,
    Erstellen,
}

#[derive(PartialEq, Clone, Copy)]
enum SetTab {
    Aussehen,
    Bedienung,
    Updates,
    Drehmaschine,
    Fraese,
    Sicherung,
}

// Grundfarben (dunkel; im hellen Modus rechnet theme.rs sie um)
pub const NAV_BG: Color32 = Color32::from_rgb(19, 21, 26);
pub const PAGE_BG: Color32 = Color32::from_rgb(27, 30, 36);
pub const CARD: Color32 = Color32::from_rgb(35, 39, 47);
pub const CARD_LINE: Color32 = Color32::from_rgb(48, 53, 63);
pub const TEXT: Color32 = Color32::from_rgb(232, 235, 240);
pub const MUTED: Color32 = Color32::from_rgb(140, 147, 160);

/// Tab in der gemeinsamen Leiste
struct Tab {
    dreh: bool,
    nr: u64,
    /// mit „+“ angelegt: bleibt auch leer stehen
    fest: bool,
    /// Skizze war offen, als der Tab verlassen wurde (beim Fräsen mit Inhalt)
    skizze: Option<Option<crate::sketch::Sketch>>,
}

pub struct Shell {
    tabs: Vec<Tab>,
    tab_zu: Option<(bool, u64)>,
    page: Page,
    tool_tab: ToolTab,
    set_tab: SetTab,
    dreh: crate::app::App,
    fraes: crate::fraes::app::App,
    was_sketch: bool,
    // Sicherung
    bk_dir: Option<PathBuf>,
    bk_msg: Option<(bool, String)>,
    bk_inspect: Option<(PathBuf, crate::backup::Inspect)>,
    bk_to_orig: bool,
    bk_restart: bool,
    frames: u32,
    ui_ms: f64,
    logo: Option<egui::TextureHandle>,
    gfx_restart: bool,
}

impl Shell {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Fräsen zuerst anlegen, damit die Darstellungs-Einstellungen vom Drehen gelten
        theme::load();
        crate::bedienung::load();
        // immer der dunkle egui-Grundstil (der helle Modus wird von theme.rs umgerechnet);
        // sonst nimmt egui bei hellem Windows seinen eigenen weißen Stil
        cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
        let fraes = crate::fraes::app::App::new(cc);
        let dreh = crate::app::App::new(cc);
        let (mut fraes, mut dreh) = (fraes, dreh);
        // nach einem Update: Projekte von vorher wieder öffnen
        let mut mill_open = false;
        for (copy, orig) in crate::app::config_path().map(|d| crate::update::take_open(&d)).unwrap_or_default() {
            if copy.extension().map_or(false, |e| e == "fcam") {
                fraes.load_project(copy);
                mill_open = true;
            } else {
                dreh.reopen(copy, orig);
                mill_open = false;
            }
        }
        let arg_fcam = mill_open || std::env::args().nth(1).map_or(false, |a| a.to_lowercase().ends_with(".fcam") || a.to_lowercase().ends_with(".svg") || a.to_lowercase().ends_with(".stl"));
        let page = match std::env::var("SPANCAM_SEITE").or_else(|_| std::env::var("SPANCAM_WS")).unwrap_or_default().as_str() {
            "fraesen" => Page::Fraesen,
            "skizze" => Page::Skizze,
            "werkzeuge" | "werkzeuge-fraesen" | "werkzeug-erstellen" => Page::Werkzeuge,
            s if s.starts_with("einstellungen") => Page::Einstellungen,
            _ if arg_fcam => Page::Fraesen,
            _ => Page::Drehen,
        };
        let sel = std::env::var("SPANCAM_SEITE").unwrap_or_default();
        let tool_tab = match sel.as_str() {
            "werkzeuge-fraesen" => ToolTab::Fraesen,
            "werkzeug-erstellen" => ToolTab::Erstellen,
            _ => ToolTab::Drehen,
        };
        let set_tab = match sel.as_str() {
            "einstellungen-bedienung" => SetTab::Bedienung,
            "einstellungen-dreh" => SetTab::Drehmaschine,
            "einstellungen-fraese" => SetTab::Fraese,
            "einstellungen-sicherung" => SetTab::Sicherung,
            "einstellungen-updates" => SetTab::Updates,
            _ => SetTab::Aussehen,
        };
        let bk_dir = crate::backup::config_dirs()
            .into_iter()
            .find(|(n, _)| *n == "SpanCAM")
            .and_then(|(_, p)| std::fs::read_to_string(p.join("sicherung.txt")).ok())
            .and_then(|s| s.lines().find_map(|l| l.strip_prefix("projektordner=").map(|v| PathBuf::from(v.trim()))))
            .filter(|p| !p.as_os_str().is_empty());
        Shell { tabs: Vec::new(), tab_zu: None, page, tool_tab, set_tab, dreh, fraes, was_sketch: false, bk_dir, bk_msg: None, bk_inspect: None, bk_to_orig: false, bk_restart: false, frames: 0, ui_ms: 0.0, logo: None, gfx_restart: false }
    }

    fn save_bk_dir(&self) {
        if let Some((_, p)) = crate::backup::config_dirs().into_iter().find(|(n, _)| *n == "SpanCAM") {
            let _ = std::fs::create_dir_all(&p);
            let _ = std::fs::write(p.join("sicherung.txt"), format!("projektordner={}\n", self.bk_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default()));
        }
    }

    /// Bereich wechseln. Eine offene Skizze wird dabei übernommen.
    fn goto(&mut self, p: Page) {
        if p == self.page {
            return;
        }
        // liegt im sichtbaren Projekt dieses Bereichs noch eine offene Skizze, geht es dort weiter
        if let Page::Drehen | Page::Fraesen = p {
            let dreh = p == Page::Drehen;
            let nr = if dreh { self.dreh.blatt_liste() } else { self.fraes.blatt_liste() }.into_iter().find(|b| b.aktiv).map(|b| b.nr);
            if let Some(i) = self.tabs.iter().position(|t| t.dreh == dreh && Some(t.nr) == nr && t.skizze.is_some()) {
                self.tab_zeigen(i);
                return;
            }
        }
        if self.dreh.in_sketch() && p != Page::Skizze {
            self.dreh.finish_any_sketch();
            if self.dreh.in_sketch() {
                // Skizze nicht übernehmbar (Fehler steht in der Statuszeile) → bleiben
                return;
            }
            if let Some(r) = self.dreh.mill_result.take() {
                if let Some(sk) = r {
                    self.fraes.apply_sketch(sk);
                }
            }
        }
        self.page = p;
    }

    // -------------------------------------------------------------- Tabs

    /// Welcher Tab ist gerade zu sehen?
    fn tab_jetzt(&mut self) -> Option<(bool, u64)> {
        let dreh = match self.page {
            Page::Drehen => true,
            Page::Fraesen => false,
            Page::Skizze if self.dreh.in_sketch() => !self.dreh.ist_fraes_skizze(),
            _ => return None,
        };
        let l = if dreh { self.dreh.blatt_liste() } else { self.fraes.blatt_liste() };
        l.into_iter().find(|b| b.aktiv).map(|b| (dreh, b.nr))
    }

    /// Offene Skizze beim Tab ablegen; false, wenn sie sich nicht verlassen lässt
    fn skizze_weg(&mut self) -> bool {
        if !self.dreh.in_sketch() {
            return true;
        }
        let werkzeug = self.dreh.ist_werkzeug_skizze();
        let jetzt = self.tab_jetzt();
        let Ok(sk) = self.dreh.skizze_parken() else { return false };
        self.was_sketch = false;
        if !werkzeug {
            if let Some(t) = jetzt.and_then(|j| self.tabs.iter_mut().find(|t| (t.dreh, t.nr) == j)) {
                t.skizze = Some(sk);
            }
        }
        true
    }

    fn tab_zeigen(&mut self, i: usize) {
        let Some((dreh, nr)) = self.tabs.get(i).map(|t| (t.dreh, t.nr)) else { return };
        if self.tab_jetzt() == Some((dreh, nr)) || !self.skizze_weg() {
            return;
        }
        self.page = if dreh { Page::Drehen } else { Page::Fraesen };
        if !(if dreh { self.dreh.blatt_zeigen(nr) } else { self.fraes.blatt_zeigen(nr) }) {
            return;
        }
        // war dort eine Skizze offen, geht es mit ihr weiter
        if let Some(sk) = self.tabs.iter_mut().find(|t| (t.dreh, t.nr) == (dreh, nr)).and_then(|t| t.skizze.take()) {
            if !dreh {
                self.dreh.begin_mill_sketch(sk);
            } else {
                self.dreh.edit_lathe_sketch();
            }
        }
    }

    fn tab_neu(&mut self, art: u8) {
        if !self.skizze_weg() {
            return;
        }
        let dreh = art % 2 == 1;
        self.page = if dreh { Page::Drehen } else { Page::Fraesen };
        // ein leeres Projekt, das noch keinen Tab hat, zuerst nehmen
        let l = if dreh { self.dreh.blatt_liste() } else { self.fraes.blatt_liste() };
        let frei = l.iter().find(|b| b.leer && !self.tabs.iter().any(|t| (t.dreh, t.nr) == (dreh, b.nr))).map(|b| b.nr);
        let ok = match (frei, dreh) {
            (Some(nr), true) => self.dreh.blatt_zeigen(nr),
            (Some(nr), false) => self.fraes.blatt_zeigen(nr),
            // aus der Maschinenansicht kommt man nur getrennt heraus
            (None, true) => self.dreh.blatt_frei() && { self.dreh.blatt_neu(); true },
            (None, false) => self.fraes.blatt_frei() && { self.fraes.blatt_neu(); true },
        };
        if !ok {
            return;
        }
        if let Some((d, nr)) = self.tab_jetzt() {
            self.tabs.push(Tab { dreh: d, nr, fest: true, skizze: None });
        }
        match art {
            2 => self.dreh.begin_mill_sketch(None),
            3 => self.dreh.new_lathe_sketch(),
            _ => {}
        }
    }

    fn tab_schliessen(&mut self, dreh: bool, nr: u64) {
        let jetzt = self.tab_jetzt() == Some((dreh, nr));
        if jetzt && !self.skizze_weg() {
            return;
        }
        if !(if dreh { self.dreh.blatt_schliessen(nr) } else { self.fraes.blatt_schliessen(nr) }) {
            return;
        }
        let i = self.tabs.iter().position(|t| (t.dreh, t.nr) == (dreh, nr));
        if let Some(i) = i {
            self.tabs.remove(i);
            if jetzt && !self.tabs.is_empty() {
                // der Nachbar rückt nach, egal welcher Art
                self.page = Page::Einstellungen;
                self.tab_zeigen(i.saturating_sub(1).min(self.tabs.len() - 1));
            }
        }
    }

    /// Eine Leiste für alles: Frästeile, Drehteile und Skizzen
    fn tab_leiste(&mut self, ctx: &egui::Context) {
        let jetzt = self.tab_jetzt();
        let (d, f) = (self.dreh.blatt_liste(), self.fraes.blatt_liste());
        let alle: Vec<(bool, &crate::uikit::BlattInfo)> = d.iter().map(|b| (true, b)).chain(f.iter().map(|b| (false, b))).collect();
        // geschlossene und verlassene leere weg, neu geöffnete dazu
        self.tabs.retain(|t| alle.iter().any(|(dr, b)| (*dr, b.nr) == (t.dreh, t.nr) && (!b.leer || t.fest || t.skizze.is_some() || jetzt == Some((t.dreh, t.nr)))));
        for (dr, b) in &alle {
            if (!b.leer || jetzt == Some((*dr, b.nr))) && !self.tabs.iter().any(|t| (t.dreh, t.nr) == (*dr, b.nr)) {
                self.tabs.push(Tab { dreh: *dr, nr: b.nr, fest: false, skizze: None });
            }
        }
        let offen = self.dreh.in_sketch() && !self.dreh.ist_werkzeug_skizze();
        let zeilen: Vec<(Icon, &'static str, String)> = self.tabs.iter().map(|t| {
            let n = alle.iter().find(|(dr, b)| (*dr, b.nr) == (t.dreh, t.nr)).map(|x| x.1);
            let skizze = t.skizze.is_some() || offen && jetzt == Some((t.dreh, t.nr));
            let name = n.map_or(String::new(), |n| if skizze && (n.leer || n.name == "Drehteil") { "Skizze".into() } else { n.name.clone() });
            match (skizze, t.dreh) {
                (true, true) => (Icon::Sketch, "Skizze für ein Drehteil", name),
                (true, false) => (Icon::Sketch, "Skizze für ein Frästeil", name),
                (false, true) => (Icon::Rough, "Drehteil", name),
                (false, false) => (Icon::Pocket, "Frästeil", name),
            }
        }).collect();
        let aktiv = jetzt.and_then(|j| self.tabs.iter().position(|t| (t.dreh, t.nr) == j));
        let leer: Vec<bool> = self.tabs.iter().map(|t| t.skizze.is_none() && !(offen && jetzt == Some((t.dreh, t.nr))) && alle.iter().any(|(dr, b)| (*dr, b.nr) == (t.dreh, t.nr) && b.leer)).collect();
        use crate::uikit::{blatt_leiste, blatt_schliessen, BlattAkt};
        match blatt_leiste(ctx, &zeilen, aktiv) {
            Some(BlattAkt::Wahl(i)) => self.tab_zeigen(i),
            Some(BlattAkt::Neu(a)) => self.tab_neu(a),
            Some(BlattAkt::Zu(i)) => {
                let t = (self.tabs[i].dreh, self.tabs[i].nr);
                if leer[i] {
                    self.tab_schliessen(t.0, t.1);
                } else {
                    self.tab_zu = Some(t);
                }
            }
            None => {}
        }
        if let Some((dreh, nr)) = self.tab_zu {
            let n = self.tabs.iter().position(|t| (t.dreh, t.nr) == (dreh, nr)).and_then(|i| zeilen.get(i)).map_or(String::new(), |z| z.2.clone());
            match blatt_schliessen(ctx, "tab_zu", &n) {
                Some(true) => {
                    self.tab_zu = None;
                    self.tab_schliessen(dreh, nr);
                }
                Some(false) => self.tab_zu = None,
                None => {}
            }
        }
    }

    // -------------------------------------------------------------- linke Leiste

    fn nav(&mut self, ctx: &egui::Context) {
        let w = 96.0;
        egui::SidePanel::left("nav").exact_width(w).resizable(false).frame(egui::Frame::new().fill(NAV_BG).inner_margin(egui::Margin::symmetric(6, 12))).show(ctx, |ui| {
            let acc = theme::accent();
            // Logo: Maulwurf + „Chip“ und blaues „ly“
            let tex = self.logo.get_or_insert_with(|| {
                let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], include_bytes!("../assets/icon_64.rgba"));
                ctx.load_texture("chiply_logo", img, egui::TextureOptions::LINEAR)
            });
            let tid = tex.id();
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(40.0, 40.0), Sense::hover());
                theme::protect(r);
                ui.painter_at(r).image(tid, r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                let f = egui::FontId::proportional(15.0);
                let w = |t: &str| ui.painter().layout_no_wrap(t.to_string(), f.clone(), TEXT).size().x;
                let (a, b) = (w("Chip"), w("ly"));
                let (r, _) = ui.allocate_exact_size(Vec2::new(a + b, 20.0), Sense::hover());
                ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, "Chip", f.clone(), TEXT);
                ui.painter().text(r.left_center() + Vec2::new(a, 0.0), egui::Align2::LEFT_CENTER, "ly", f, LOGO_BLUE);
            });
            ui.add_space(10.0);
            let sketch_kind = if self.dreh.in_sketch() { Some(self.dreh.sketch_kind()) } else { None };
            let items: [(bool, Page, Icon, &str, &str); 5] = [
                (false, Page::Skizze, Icon::Sketch, "Skizze", "Profil, Frästeil oder Werkzeugform zeichnen – danach „In CAM übernehmen“ oder als DXF speichern"),
                (false, Page::Drehen, Icon::Rough, "Drehen", "Drehteile: Aufspannungen, Drehen, Stechen, Gewinde, Simulation, G-Code für grblHAL"),
                (false, Page::Fraesen, Icon::Pocket, "Fräsen", "Frästeile: Konturen, Taschen, Bohrungen, Gravur – G-Code für grblHAL oder Estlcam"),
                (true, Page::Werkzeuge, Icon::Tools, "Werkzeuge", "Drehwerkzeuge mit Wendeschneidplatten (ISO) und Fräswerkzeuge"),
                (false, Page::Einstellungen, Icon::Gear, "Einstellungen", "Aussehen, Drehmaschine, Fräse, Sicherung, Updates"),
            ];
            for (group, page, icon, label, tip) in items {
                if group {
                    ui.add_space(12.0);
                }
                let sel = self.page == page;
                let sub = if page == Page::Skizze { sketch_kind } else { None };
                if nav_item(ui, icon, label, sub, sel, acc).on_hover_text(tip).clicked() {
                    self.goto(page);
                }
                ui.add_space(3.0);
            }
            // unten: Hell/Dunkel und Leiste einklappen
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).size(10.5).color(MUTED));
                    let light = theme::is_light();
                    if sun_moon(ui, light).on_hover_text(if light { "Zur dunklen Ansicht wechseln" } else { "Zur hellen Ansicht wechseln" }).clicked() {
                        theme::set_light(!light);
                    }
                    if let Some(v) = self.dreh.update_version() {
                        ui.add_space(6.0);
                        if ui.add(egui::Button::new(RichText::new(format!("Update\n{}", v)).size(12.0).strong().color(theme::ON_ACCENT)).fill(acc).min_size(Vec2::new(66.0, 40.0))).on_hover_text("Neue Version ansehen und installieren").clicked() {
                            self.dreh.upd_open = !self.dreh.upd_open;
                        }
                    }
                });
            });
        });
    }

    // -------------------------------------------------------------- Seite Skizze (keine offen)

    fn sketch_home(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                page_head(ui, "Skizze", "Zeichnen mit Linien, Bögen, Maßen und Beziehungen. Fertig? „In CAM übernehmen“ bringt dich mit der Skizze zurück ins CAM – oder als DXF speichern.");
                let acc = theme::accent();
                let has = self.dreh.has_part();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                    if big_card(ui, Icon::Sketch, "Neue Drehteil-Skizze", "Halbprofil über der Drehachse zeichnen", acc, true).clicked() {
                        self.tab_neu(3);
                    }
                    if big_card(ui, Icon::Rough, "Drehprofil bearbeiten", if has { "Aktuelles Teil als Skizze öffnen" } else { "Noch kein Drehteil geladen" }, acc, has).clicked() {
                        self.dreh.edit_lathe_sketch();
                    }
                    if big_card(ui, Icon::Dxf, "STEP oder DXF als Skizze öffnen", "Drehprofil laden und weiterzeichnen", acc, true).clicked() {
                        self.dreh.open_dxf_as_sketch();
                    }
                    if big_card(ui, Icon::Pocket, "Fräs-Skizze", "Konturen für ein Frästeil zeichnen (X/Y)", acc, true).clicked() {
                        self.dreh.begin_mill_sketch(self.fraes.project_sketch());
                    }
                    let da = self.fraes.hat_geladene();
                    if big_card(ui, Icon::Pen, "Frästeil umzeichnen", if da { "Geladene Konturen als Skizze ändern" } else { "Noch kein Frästeil geladen" }, acc, da).clicked() {
                        self.fraes.umzeichnen_start();
                    }
                    if big_card(ui, Icon::Tools, "Werkzeugform zeichnen", "Eigene Form für ein Drehwerkzeug", acc, true).clicked() {
                        self.dreh.new_tool_by_sketch(None);
                    }
                });
                ui.add_space(18.0);
                card(ui, |ui| {
                    ui.label(RichText::new("So geht's").strong().color(TEXT));
                    ui.add_space(4.0);
                    for t in [
                        "1.  Linie wählen und Punkte setzen – die Skizze schließt sich am Startpunkt.",
                        "2.  Maße mit dem Bemaßungs-Werkzeug vergeben, Beziehungen (waagrecht, parallel …) setzen.",
                        "3.  „In CAM übernehmen“ – du landest wieder im Drehen bzw. Fräsen, die Skizze ist das Teil.",
                        "     „Als DXF exportieren“ speichert die Skizze als Zeichnung.",
                    ] {
                        ui.label(RichText::new(t).color(MUTED));
                    }
                });
            });
        });
    }

    // -------------------------------------------------------------- Seite Werkzeugliste

    fn tools_page(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            page_head(ui, "Werkzeugliste", "Werkzeug anklicken – rechts siehst du die bemaßte Wendeschneidplatte und kannst alle Werte ändern. Alles wird automatisch gespeichert.");
            let acc = theme::accent();
            ui.horizontal(|ui| {
                for (t, lbl) in [(ToolTab::Drehen, "Drehwerkzeuge"), (ToolTab::Fraesen, "Fräswerkzeuge"), (ToolTab::Erstellen, "Werkzeug erstellen")] {
                    if pill_button(ui, lbl, self.tool_tab == t, acc).clicked() {
                        self.tool_tab = t;
                    }
                }
            });
            ui.add_space(10.0);
            match self.tool_tab {
                ToolTab::Drehen => {
                    card_full(ui, |ui| self.dreh.tool_library_ui(ui));
                }
                ToolTab::Fraesen => {
                    card_full(ui, |ui| self.fraes.tool_library(ui));
                }
                ToolTab::Erstellen => {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                            if big_card(ui, Icon::Sketch, "Neue Form zeichnen", "Leere Werkzeugform in der Skizze – Spitze im Nullpunkt", acc, true).clicked() {
                                self.dreh.new_tool_by_sketch(None);
                            }
                            if big_card(ui, Icon::Tools, "Gewähltes Werkzeug ändern", "Form des in der Liste gewählten Drehwerkzeugs bearbeiten", acc, true).clicked() {
                                let i = self.dreh.lib_selected();
                                self.dreh.new_tool_by_sketch(Some(i));
                            }
                        });
                        ui.add_space(14.0);
                        card(ui, |ui| {
                            ui.label(RichText::new("Werkzeug aus der Skizze").strong().color(TEXT));
                            ui.label(RichText::new("Die Skizze öffnet sich mit der Werkzeugform. Der rote Punkt ist die Schneidenspitze (Bezugspunkt). Mit „Form übernehmen“ kommst du zurück in die Werkzeugliste. Für Standard-Wendeschneidplatten reicht der ISO-Code (z. B. CNMG 120408) im Reiter „Drehwerkzeuge“.").color(MUTED));
                        });
                    });
                }
            }
        });
    }

    // -------------------------------------------------------------- Seite Einstellungen

    fn settings_page(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            page_head(ui, "Einstellungen", "Gilt für alle Projekte und wird sofort gespeichert.");
            let acc = theme::accent();
            ui.horizontal(|ui| {
                for (t, lbl) in [(SetTab::Aussehen, "Aussehen"), (SetTab::Bedienung, "Bedienung"), (SetTab::Drehmaschine, "Drehmaschine"), (SetTab::Fraese, "Fräse"), (SetTab::Sicherung, "Sicherung"), (SetTab::Updates, "Updates")] {
                    if pill_button(ui, lbl, self.set_tab == t, acc).clicked() {
                        self.set_tab = t;
                    }
                }
            });
            ui.add_space(10.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.set_tab {
                SetTab::Aussehen => self.appearance(ui),
                SetTab::Bedienung => {
                    card(ui, |ui| {
                        section(ui, "Maus in der 3D-Ansicht", "Gilt überall, wo ein Teil räumlich gezeigt wird: Drehen, Fräsen, Simulation und 3D-Teile. In der 2D-Zeichnung wählt links aus, rechts und das gedrückte Mausrad verschieben.");
                        crate::bedienung::ui(ui);
                    });
                }
                SetTab::Updates => {
                    card(ui, |ui| {
                        section(ui, "Updates", "Neue Versionen kommen von GitHub. Installiert wird erst, wenn du zustimmst. Übertragen wird nichts über dich oder deine Projekte.");
                        self.dreh.update_settings_ui(ui);
                    });
                    ui.add_space(12.0);
                    card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.dreh.versionsverlauf(ui);
                    });
                }
                SetTab::Drehmaschine => {
                    card(ui, |ui| {
                        section(ui, "Drehmaschine", "Arbeitsbereich, Spindelleistung und Drehzahlen. Das Programm gibt nie mehr aus, als die Maschine kann, und warnt bei zu großen Teilen oder Schnitten.");
                        self.dreh.machine_ui(ui);
                    });
                }
                SetTab::Fraese => {
                    card(ui, |ui| {
                        section(ui, "Fräse", "Spindel, Vorschub und Arbeitsbereich. Passt ein Programm nicht, gibt es einen Hinweis – es wird nichts blockiert.");
                        self.fraes.machine_ui(ui);
                    });
                    ui.add_space(12.0);
                    card(ui, |ui| {
                        section(ui, "G-Code (aktuelles Fräsprojekt)", "Steuerprogramm, Sicherheitshöhe, Werkzeugwechsel, Bögen – wird mit dem Projekt gespeichert.");
                        self.fraes.settings_editor(ui);
                    });
                }
                SetTab::Sicherung => self.backup_ui(ui, ctx),
            });
        });
    }

    fn appearance(&mut self, ui: &mut egui::Ui) {
        let acc = theme::accent();
        card(ui, |ui| {
            section(ui, "Darstellung", "Gilt für das ganze Programm, auch für Simulation und 3D-Ansicht.");
            ui.horizontal(|ui| {
                for (m, lbl) in [(ThemeMode::Dunkel, "Dunkel"), (ThemeMode::Hell, "Hell"), (ThemeMode::System, "Wie System")] {
                    if mode_card(ui, m, lbl, theme::mode() == m, acc).clicked() {
                        theme::set_mode(m);
                    }
                }
            });
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section(ui, "Farbschema", "Akzentfarbe für Leiste, Auswahl und Knöpfe.");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                for (name, v) in theme::SCHEMES {
                    let c = Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(64.0, 58.0), Sense::click());
                    let sel = acc == c;
                    let cen = r.center_top() + Vec2::new(0.0, 18.0);
                    if sel {
                        ui.painter().circle_stroke(cen, 17.0, Stroke::new(2.0f32, TEXT));
                    }
                    ui.painter().circle_filled(cen, if resp.hovered() { 14.5 } else { 13.5 }, c);
                    if sel {
                        ui.painter().text(cen, egui::Align2::CENTER_CENTER, "✔", egui::FontId::proportional(13.0), theme::ON_ACCENT);
                    }
                    ui.painter().text(r.center_bottom() - Vec2::new(0.0, 8.0), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(11.5), if sel { TEXT } else { MUTED });
                    if resp.clicked() {
                        theme::set_accent(c);
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Eigene Farbe").color(MUTED));
                let mut c = acc;
                if egui::widgets::color_picker::color_edit_button_srgba(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque).changed() {
                    theme::set_accent(c);
                }
            });
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section(ui, "Grafik", "Wie das Fenster gezeichnet wird. Bleibt das Fenster weiß oder flackert es, den anderen Weg wählen. Gilt nach einem Neustart.");
            let mut gl = crate::gl3d::want_opengl();
            let before = gl;
            ui.radio_value(&mut gl, false, "DirectX 12 / Vulkan (empfohlen)");
            ui.radio_value(&mut gl, true, "OpenGL");
            ui.label(RichText::new(format!("Jetzt aktiv: {}", if crate::gl3d::uses_wgpu() { "DirectX / Vulkan" } else { "OpenGL" })).size(12.5).color(MUTED));
            if gl != before {
                crate::gl3d::save_want_opengl(gl);
                self.bk_msg = None;
                self.gfx_restart = true;
            }
            if self.gfx_restart {
                if accent_button(ui, "Chiply neu starten", acc).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).spawn();
                    }
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section(ui, "Form & Schrift", "");
            egui::Grid::new("look").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label("Abrundung");
                let mut r = theme::rounding();
                if ui.add(egui::Slider::new(&mut r, 0.0..=16.0).suffix(" px").step_by(1.0)).changed() {
                    theme::set_rounding(r);
                }
                ui.end_row();
                ui.label("Schriftgröße");
                let mut f = theme::font_scale() * 100.0;
                if ui.add(egui::Slider::new(&mut f, 80.0..=140.0).suffix(" %").step_by(5.0)).changed() {
                    theme::set_font_scale(f / 100.0);
                }
                ui.end_row();
            });
            ui.add_space(4.0);
            if ui.button("Auf Standard zurücksetzen").clicked() {
                theme::set_accent(Color32::from_rgb(0x0A, 0x84, 0xFF));
                theme::set_rounding(8.0);
                theme::set_font_scale(1.0);
                theme::set_mode(ThemeMode::Dunkel);
            }
        });
    }

    fn backup_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let acc = theme::accent();
        card(ui, |ui| {
            section(ui, "Sicherung erstellen", "Eine ZIP-Datei mit allen Einstellungen (Maschinen, Werkzeuge, Werkstoffe, Aussehen), den offenen Projekten und – wenn gewählt – deinem Projektordner.");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Projektordner").color(MUTED));
                let txt = self.bk_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "– keiner –".into());
                ui.label(RichText::new(txt).monospace());
                if ui.button("Wählen…").on_hover_text("Alle .dcam, .fcam, .dxf, .step und G-Code-Dateien darin werden mitgesichert").clicked() {
                    if let Some(d) = rfd::FileDialog::new().pick_folder() {
                        self.bk_dir = Some(d);
                        self.save_bk_dir();
                    }
                }
                if self.bk_dir.is_some() && ui.button("Entfernen").clicked() {
                    self.bk_dir = None;
                    self.save_bk_dir();
                }
            });
            let n = crate::backup::collect(self.bk_dir.as_deref()).len();
            ui.label(RichText::new(format!("{} Dateien werden gesichert (plus offene Projekte).", n)).small().color(MUTED));
            ui.add_space(6.0);
            if accent_button(ui, "⬇  Sicherung erstellen…", acc).clicked() {
                let (y, mo, d, _, _, _) = crate::backup::civil(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
                if let Some(p) = rfd::FileDialog::new().add_filter("Chiply-Sicherung", &["zip"]).set_file_name(format!("Chiply-Sicherung_{:04}-{:02}-{:02}.zip", y, mo, d)).save_file() {
                    let open: Vec<_> = [self.dreh.backup_entry(), self.fraes.backup_entry()].into_iter().flatten().collect();
                    self.bk_msg = Some(match crate::backup::create(&p, &open, self.bk_dir.as_deref()) {
                        Ok(s) => (true, format!("Gesichert: {} Dateien ({} Projekte, {:.0} kB) → {}", s.files, s.projects, s.bytes as f64 / 1024.0, p.display())),
                        Err(e) => (false, format!("Sicherung fehlgeschlagen: {}", e)),
                    });
                }
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section(ui, "Aus Sicherung wiederherstellen", "Stellt Einstellungen und Werkzeuge wieder her. Der aktuelle Stand wird vorher automatisch gesichert (Ordner „Sicherungen“).");
            if ui.button("📂  Sicherung auswählen…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Chiply-Sicherung", &["zip"]).pick_file() {
                    match crate::backup::inspect(&p) {
                        Ok(i) => {
                            self.bk_inspect = Some((p, i));
                            self.bk_msg = None;
                        }
                        Err(e) => self.bk_msg = Some((false, e)),
                    }
                }
            }
            let mut do_restore = false;
            if let Some((p, ins)) = &self.bk_inspect {
                ui.add_space(6.0);
                egui::Frame::new().fill(PAGE_BG).corner_radius(CornerRadius::same(theme::rounding() as u8)).inner_margin(10).show(ui, |ui| {
                    ui.label(RichText::new(p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).strong().color(TEXT));
                    ui.label(RichText::new(format!("erstellt {} · {} Einstellungsdateien · {} Projektdateien", ins.created, ins.config, ins.projects.len())).color(MUTED));
                    for (k, _) in ins.projects.iter().take(8) {
                        ui.label(RichText::new(format!("   {}", k.trim_start_matches("projekte/"))).small().color(MUTED));
                    }
                    if ins.projects.len() > 8 {
                        ui.label(RichText::new(format!("   … und {} weitere", ins.projects.len() - 8)).small().color(MUTED));
                    }
                });
                ui.checkbox(&mut self.bk_to_orig, "Projektdateien an den ursprünglichen Ort zurückschreiben").on_hover_text("Vorhandene Dateien dort werden überschrieben. Ohne Haken landen die Projekte im Ordner „Chiply wiederhergestellt“ in deinen Dokumenten – nichts wird überschrieben.");
                if accent_button(ui, "↺  Jetzt wiederherstellen", acc).clicked() {
                    do_restore = true;
                }
            }
            if do_restore {
                if let Some((_, ins)) = self.bk_inspect.take() {
                    let docs = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default().join("Documents").join("Chiply wiederhergestellt");
                    self.bk_msg = Some(match crate::backup::restore(&ins, self.bk_to_orig, &docs) {
                        Ok(m) => {
                            self.bk_restart = true;
                            (true, m)
                        }
                        Err(e) => (false, format!("Wiederherstellen fehlgeschlagen: {}", e)),
                    });
                }
            }
            if self.bk_restart {
                ui.add_space(6.0);
                ui.label(RichText::new("Damit alle Einstellungen gelten, Chiply neu starten.").color(TEXT));
                if accent_button(ui, "Chiply neu starten", acc).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).spawn();
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });
        if let Some((ok, m)) = &self.bk_msg {
            ui.add_space(10.0);
            let c = if *ok { Color32::from_rgb(70, 200, 120) } else { Color32::from_rgb(240, 100, 90) };
            egui::Frame::new().fill(c.gamma_multiply(0.15)).stroke(Stroke::new(1.0f32, c)).corner_radius(CornerRadius::same(theme::rounding() as u8)).inner_margin(10).show(ui, |ui| {
                ui.label(RichText::new(m).color(TEXT));
            });
        }
        ui.add_space(8.0);
        if let Some(d) = crate::backup::auto_dir() {
            ui.label(RichText::new(format!("Automatische Sicherungen: {}", d.display())).small().color(MUTED));
        }
    }
}

impl eframe::App for Shell {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let t0 = std::time::Instant::now();
        if self.frames < 3 {
            crate::log(&format!("erstes Bild: Seite {:?}, {:.2} px/pt", self.page, ctx.pixels_per_point()));
        }
        theme::begin_frame(ctx);
        crate::gl3d::next_frame();
        if std::env::var_os("CHIPLY_ZEIT").is_some() {
            // Messung: dauernd neu zeichnen und die Rechenzeit je Bild ausgeben
            ctx.request_repaint();
            if let Some(t) = frame.info().cpu_usage {
                eprintln!("Bild {} {:.1} ms, davon Oberfläche {:.1} ms", self.frames, t * 1000.0, self.ui_ms);
            }
        }
        if let Some(n) = std::env::var("CHIPLY_PRUEFBLATT").ok().and_then(|v| v.parse::<usize>().ok()) {
            if n == 0 {
                icons::sheet(ctx);
            } else {
                crate::app::tool_sheet(ctx, n);
            }
            return;
        }
        // Anfragen aus den Apps (z. B. „Werkzeug bearbeiten“ im Schritt-Dialog)
        if self.dreh.lib_page_req {
            self.dreh.lib_page_req = false;
            self.page = Page::Werkzeuge;
            self.tool_tab = ToolTab::Drehen;
        }
        if self.dreh.settings_page_req {
            self.dreh.settings_page_req = false;
            self.page = Page::Einstellungen;
            self.set_tab = SetTab::Drehmaschine;
        }
        if self.fraes.tools_open {
            self.fraes.tools_open = false;
            self.page = Page::Werkzeuge;
            self.tool_tab = ToolTab::Fraesen;
        }
        if self.fraes.settings_open {
            self.fraes.settings_open = false;
            self.page = Page::Einstellungen;
            self.set_tab = SetTab::Fraese;
        }
        if std::mem::take(&mut self.fraes.update_req) {
            self.dreh.search_updates();
        }
        // Fräs-Skizze aus dem Fräsen angefordert
        if self.fraes.sketch_req {
            self.fraes.sketch_req = false;
            self.dreh.begin_mill_sketch(self.fraes.skizze_oeffnen());
        }
        if let Some(r) = self.dreh.mill_result.take() {
            if let Some(sk) = r {
                self.fraes.apply_sketch(sk);
            }
            self.page = Page::Fraesen;
        }
        // Skizze offen → Seite Skizze; Skizze fertig → zurück ins CAM
        let sk = self.dreh.in_sketch();
        if sk {
            self.page = Page::Skizze;
        } else if self.was_sketch && self.page == Page::Skizze {
            self.page = Page::Drehen;
        }
        self.was_sketch = sk;

        ctx.style_mut(|s| s.visuals.panel_fill = PAGE_BG);
        self.nav(ctx);
        self.tab_leiste(ctx);
        let sk = self.dreh.in_sketch();
        if sk {
            self.page = Page::Skizze;
        }
        self.was_sketch = sk;
        match self.page {
            Page::Skizze if sk => eframe::App::update(&mut self.dreh, ctx, frame),
            Page::Skizze => self.sketch_home(ctx),
            Page::Drehen => eframe::App::update(&mut self.dreh, ctx, frame),
            Page::Fraesen => eframe::App::update(&mut self.fraes, ctx, frame),
            Page::Werkzeuge => self.tools_page(ctx),
            Page::Einstellungen => self.settings_page(ctx),
        }
        let machine = self.dreh.machine_connected() || self.fraes.machine_connected();
        let open: Vec<_> = if self.dreh.update_ready() { [self.dreh.backup_entry(), self.fraes.backup_entry()].into_iter().flatten().collect() } else { Vec::new() };
        self.dreh.update_card(ctx, machine, &open);
        // heller Modus: alle Farben dieses Bildes umrechnen
        theme::apply(ctx);
        self.ui_ms = t0.elapsed().as_secs_f64() * 1000.0;
        if self.frames < 3 {
            crate::log(&format!("Bild {} fertig", self.frames + 1));
            self.frames += 1;
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        eframe::App::on_exit(&mut self.dreh, gl);
        eframe::App::on_exit(&mut self.fraes, gl);
    }
}

// ------------------------------------------------------------------ Bausteine

fn page_frame() -> egui::Frame {
    egui::Frame::new().fill(PAGE_BG).inner_margin(egui::Margin { left: 28, right: 28, top: 22, bottom: 16 })
}

fn page_head(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.label(RichText::new(title).size(26.0).strong().color(TEXT));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).color(MUTED));
    }
    ui.add_space(14.0);
}

fn section(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.label(RichText::new(title).size(16.0).strong().color(TEXT));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).size(12.5).color(MUTED));
    }
    ui.add_space(8.0);
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0f32, CARD_LINE))
        .corner_radius(CornerRadius::same((theme::rounding() + 6.0) as u8))
        .inner_margin(18)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn card_full(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0f32, CARD_LINE))
        .corner_radius(CornerRadius::same((theme::rounding() + 6.0) as u8))
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(ui.available_height());
            add(ui)
        });
}

fn nav_item(ui: &mut egui::Ui, icon: Icon, label: &str, sub: Option<&str>, sel: bool, acc: Color32) -> egui::Response {
    let h = 58.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    let rr = theme::rounding() + 2.0;
    if sel {
        ui.painter().rect_filled(r, rr, acc);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, rr, Color32::from_rgb(32, 35, 42));
    }
    let col = if sel { theme::ON_ACCENT } else if resp.hovered() { TEXT } else { Color32::from_rgb(175, 181, 192) };
    let ir = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 21.0), Vec2::new(30.0, 23.0));
    icons::paint(ui.painter(), ir, icon, col);
    ui.painter().text(egui::pos2(r.center().x, r.bottom() - 7.0), egui::Align2::CENTER_BOTTOM, label, egui::FontId::proportional(12.0), col);
    if sub.is_some() {
        // offene Skizze
        ui.painter().circle_filled(r.right_top() + Vec2::new(-12.0, 11.0), 4.0, if sel { theme::ON_ACCENT } else { acc });
    }
    resp
}

/// Abgerundeter Knopf; aktiv mit Akzentfarbe gefüllt
pub fn pill_button(ui: &mut egui::Ui, txt: &str, active: bool, acc: Color32) -> egui::Response {
    let font = egui::FontId::proportional(13.5);
    let w = ui.fonts_mut(|f| f.layout_no_wrap(txt.to_string(), font.clone(), TEXT).size().x) + 26.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w.max(36.0), 32.0), Sense::click());
    let rr = theme::rounding() + 4.0;
    let (fill, col) = if active {
        (acc, theme::ON_ACCENT)
    } else if resp.hovered() {
        (Color32::from_rgb(44, 48, 57), TEXT)
    } else {
        (CARD, Color32::from_rgb(190, 196, 206))
    };
    ui.painter().rect(r, rr, fill, if active { Stroke::NONE } else { Stroke::new(1.0f32, CARD_LINE) }, egui::StrokeKind::Inside);
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, txt, font, col);
    resp
}

pub fn accent_button(ui: &mut egui::Ui, txt: &str, acc: Color32) -> egui::Response {
    let font = egui::FontId::proportional(14.0);
    let w = ui.fonts_mut(|f| f.layout_no_wrap(txt.to_string(), font.clone(), TEXT).size().x) + 34.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    let fill = if resp.hovered() { acc.gamma_multiply(0.85) } else { acc };
    ui.painter().rect_filled(r, theme::rounding() + 4.0, fill);
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, txt, font, theme::ON_ACCENT);
    resp
}

fn big_card(ui: &mut egui::Ui, icon: Icon, title: &str, sub: &str, acc: Color32, enabled: bool) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (r, resp) = ui.allocate_exact_size(Vec2::new(236.0, 128.0), sense);
    let hov = enabled && resp.hovered();
    let rr = theme::rounding() + 6.0;
    ui.painter().rect(r, rr, if hov { Color32::from_rgb(40, 45, 54) } else { CARD }, Stroke::new(1.0f32, if hov { acc } else { CARD_LINE }), egui::StrokeKind::Inside);
    let badge = egui::Rect::from_min_size(r.left_top() + Vec2::new(16.0, 16.0), Vec2::new(44.0, 40.0));
    ui.painter().rect_filled(badge, theme::rounding() + 2.0, if enabled { theme::accent_soft() } else { Color32::from_rgb(45, 49, 58) });
    icons::paint(ui.painter(), badge.shrink2(Vec2::new(8.0, 9.0)), icon, if enabled { acc } else { MUTED });
    let tc = if enabled { TEXT } else { MUTED };
    ui.painter().text(r.left_top() + Vec2::new(16.0, 74.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(15.0), tc);
    let g = ui.fonts_mut(|f| f.layout(sub.to_string(), egui::FontId::proportional(12.0), MUTED, 204.0));
    ui.painter().galley(r.left_top() + Vec2::new(16.0, 88.0), g, MUTED);
    resp
}

fn mode_card(ui: &mut egui::Ui, m: ThemeMode, lbl: &str, sel: bool, acc: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(150.0, 118.0), Sense::click());
    let rr = theme::rounding() + 4.0;
    ui.painter().rect(r, rr, CARD, Stroke::new(if sel { 2.0f32 } else { 1.0 }, if sel { acc } else { CARD_LINE }), egui::StrokeKind::Inside);
    // kleine Vorschau – fest gemalt, wird im hellen Modus nicht umgerechnet
    let pv = egui::Rect::from_min_size(r.left_top() + Vec2::new(12.0, 12.0), Vec2::new(126.0, 70.0));
    theme::protect(pv);
    let pp = ui.painter_at(pv);
    let (bg, side, line) = match m {
        ThemeMode::Dunkel => (Color32::from_rgb(30, 33, 40), Color32::from_rgb(19, 21, 26), Color32::from_rgb(70, 76, 88)),
        ThemeMode::Hell => (Color32::from_rgb(246, 247, 250), Color32::from_rgb(228, 231, 237), Color32::from_rgb(190, 196, 206)),
        ThemeMode::System => (Color32::from_rgb(246, 247, 250), Color32::from_rgb(19, 21, 26), Color32::from_rgb(150, 156, 166)),
    };
    pp.rect_filled(pv, 6.0, bg);
    if m == ThemeMode::System {
        // halb hell, halb dunkel
        pp.add(egui::Shape::convex_polygon(vec![pv.right_top(), pv.right_bottom(), pv.left_bottom()], Color32::from_rgb(30, 33, 40), Stroke::NONE));
    }
    pp.rect_filled(egui::Rect::from_min_size(pv.min, Vec2::new(32.0, pv.height())), CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, side);
    pp.rect_filled(egui::Rect::from_min_size(pv.min + Vec2::new(6.0, 8.0), Vec2::new(20.0, 6.0)), 3.0, acc);
    for i in 0..3 {
        pp.rect_filled(egui::Rect::from_min_size(pv.min + Vec2::new(42.0, 10.0 + i as f32 * 16.0), Vec2::new(74.0 - i as f32 * 14.0, 7.0)), 3.0, line);
    }
    ui.painter().text(r.left_bottom() + Vec2::new(14.0, -18.0), egui::Align2::LEFT_CENTER, lbl, egui::FontId::proportional(13.5), TEXT);
    if sel {
        ui.painter().circle_filled(r.right_bottom() + Vec2::new(-18.0, -18.0), 8.0, acc);
        ui.painter().text(r.right_bottom() + Vec2::new(-18.0, -18.0), egui::Align2::CENTER_CENTER, "✔", egui::FontId::proportional(10.0), theme::ON_ACCENT);
    }
    resp
}

/// Programmsymbol: Drehteil mit Wendeplatte
fn logo(p: &egui::Painter, r: egui::Rect, col: Color32) {
    let at = |x: f32, y: f32| egui::pos2(r.left() + x * r.width(), r.top() + y * r.height());
    let pts = vec![at(0.0, 0.3), at(0.45, 0.3), at(0.45, 0.15), at(1.0, 0.15), at(1.0, 0.85), at(0.45, 0.85), at(0.45, 0.7), at(0.0, 0.7)];
    p.add(egui::Shape::convex_polygon(vec![at(0.0, 0.3), at(0.45, 0.3), at(0.45, 0.7), at(0.0, 0.7)], col.gamma_multiply(0.55), Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![at(0.45, 0.15), at(1.0, 0.15), at(1.0, 0.85), at(0.45, 0.85)], col.gamma_multiply(0.55), Stroke::NONE));
    p.add(egui::Shape::closed_line(pts, Stroke::new(1.6f32, col)));
    p.line_segment([at(-0.05, 0.5), at(1.05, 0.5)], Stroke::new(1.0f32, col.gamma_multiply(0.7)));
}

/// Knopf Hell/Dunkel: Sonne bzw. Mond
fn sun_moon(ui: &mut egui::Ui, light: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(66.0, 48.0), Sense::click());
    let fill = if resp.hovered() { Color32::from_rgb(44, 48, 57) } else { CARD };
    ui.painter().rect(r, theme::rounding() + 4.0, fill, Stroke::new(1.0f32, CARD_LINE), egui::StrokeKind::Inside);
    let c = egui::pos2(r.center().x, r.top() + 16.0);
    ui.painter().text(egui::pos2(r.center().x, r.bottom() - 5.0), egui::Align2::CENTER_BOTTOM, if light { "Dunkel" } else { "Hell" }, egui::FontId::proportional(11.5), Color32::from_rgb(175, 181, 192));
    let (icon, col) = if light { (Icon::Moon, Color32::from_rgb(200, 205, 214)) } else { (Icon::Sun, Color32::from_rgb(255, 200, 80)) };
    icons::paint(ui.painter(), egui::Rect::from_center_size(c, Vec2::splat(20.0)), icon, col);
    resp
}
