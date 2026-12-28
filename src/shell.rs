//! Programmrahmen: oben die Tabs aller offenen Teile, darunter der Bereich, der zum Tab gehört
//!
//! Drehen, Fräsen und Laser sind eigene Apps (crate::app / crate::fraes::app / crate::laser::app); der
//! Skizzen-Editor gehört zum Drehen und wird auch für Fräs- und Laser-Skizzen und Werkzeugformen benutzt.

use crate::icons::{self, Icon};
use crate::theme::{self, ThemeMode};
use egui::{Color32, CornerRadius, RichText, Sense, Stroke, Vec2};
use std::path::PathBuf;

pub const NAME: &str = "Chiply";
/// Blau aus dem Logo („ly“)
pub const LOGO_BLUE: Color32 = Color32::from_rgb(52, 92, 255);

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Page {
    Start,
    Skizze,
    Drehen,
    Fraesen,
    Laser,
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
    Laser,
    Sicherung,
}

// Grundfarben (dunkel; im hellen Modus rechnet theme.rs sie um)
pub const PAGE_BG: Color32 = Color32::from_rgb(27, 30, 36);
pub const CARD: Color32 = Color32::from_rgb(35, 39, 47);
pub const CARD_LINE: Color32 = Color32::from_rgb(48, 53, 63);
pub const TEXT: Color32 = Color32::from_rgb(232, 235, 240);
pub const MUTED: Color32 = Color32::from_rgb(140, 147, 160);

/// Bereich, zu dem ein Tab gehört
#[derive(PartialEq, Clone, Copy, Debug)]
enum Art {
    Fraes,
    Dreh,
    Laser,
}

impl Art {
    fn page(self) -> Page {
        match self {
            Art::Fraes => Page::Fraesen,
            Art::Dreh => Page::Drehen,
            Art::Laser => Page::Laser,
        }
    }
}

/// Tab in der gemeinsamen Leiste
struct Tab {
    art: Art,
    nr: u64,
    /// mit „+“ angelegt: bleibt auch leer stehen
    fest: bool,
    /// Skizze war offen, als der Tab verlassen wurde (beim Fräsen mit Inhalt)
    skizze: Option<Option<crate::sketch::Sketch>>,
}

pub struct Shell {
    tabs: Vec<Tab>,
    tab_zu: Option<(Art, u64)>,
    /// zuletzt gezeigter Tab: dorthin führt „Zurück“ aus Werkzeugen und Einstellungen
    zuletzt: Option<(Art, u64)>,
    /// wohin die offene Skizze gehört, wenn sie nicht zum Drehen ist
    skizze_fuer: Art,
    /// Dateien, für die noch der Bereich zu wählen ist
    wohin: Vec<PathBuf>,
    page: Page,
    tool_tab: ToolTab,
    set_tab: SetTab,
    dreh: crate::app::App,
    fraes: crate::fraes::app::App,
    laser: crate::laser::app::App,
    was_sketch: bool,
    // Sicherung
    bk: crate::backup::Einst,
    bk_msg: Option<(bool, String)>,
    bk_inspect: Option<(PathBuf, crate::backup::Inspect)>,
    bk_to_orig: bool,
    bk_restart: bool,
    /// nach dem Beenden wieder starten
    neustart: bool,
    /// Update-Fenster über den Knopf geöffnet
    upd_klick: bool,
    /// zuletzt gezeigter Tab je Bereich, fürs Menü links
    letzter: [Option<u64>; 3],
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
        let mut laser = crate::laser::app::App::new();
        let mut wieder: Vec<String> = Vec::new();
        let mut offen = std::env::args().nth(1).map_or(false, |a| a.to_lowercase().ends_with(".dcam")) || std::env::var_os("SPANCAM_WS").is_some();
        for (copy, orig) in crate::app::config_path().map(|d| crate::update::take_open(&d)).unwrap_or_default() {
            offen = true;
            let e = copy.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
            // jedes Projekt in seinen eigenen Tab
            let n = wieder.iter().filter(|w: &&String| **w == e).count();
            match e.as_str() {
                "lcam" => laser.reopen(copy, orig),
                "fcam" => {
                    if n > 0 {
                        fraes.blatt_neu();
                    }
                    fraes.load_project(copy);
                    mill_open = true;
                }
                _ => {
                    if n > 0 {
                        dreh.blatt_neu();
                    }
                    dreh.reopen(copy, orig);
                    mill_open = false;
                }
            }
            wieder.push(e);
        }
        let endung = std::env::args().nth(1).unwrap_or_default().rsplit('.').next().unwrap_or_default().to_lowercase();
        let arg_fcam = mill_open || endung == "fcam";
        let page = match std::env::var("SPANCAM_SEITE").or_else(|_| std::env::var("SPANCAM_WS")).unwrap_or_default().as_str() {
            "fraesen" => Page::Fraesen,
            "drehen" => Page::Drehen,
            "start" => Page::Start,
            "laser" => Page::Laser,
            "werkzeuge" | "werkzeuge-fraesen" | "werkzeug-erstellen" => Page::Werkzeuge,
            s if s.starts_with("einstellungen") => Page::Einstellungen,
            _ if std::env::args().nth(1).map_or(false, |a| a.to_lowercase().ends_with(".lcam")) => Page::Laser,
            _ if arg_fcam => Page::Fraesen,
            _ if wieder.iter().any(|w| w == "lcam") && !wieder.iter().any(|w| w == "dcam") => Page::Laser,
            _ if !offen => Page::Start,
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
            "einstellungen-laser" => SetTab::Laser,
            "einstellungen-sicherung" => SetTab::Sicherung,
            "einstellungen-updates" => SetTab::Updates,
            _ => SetTab::Aussehen,
        };
        let l: Vec<PathBuf> = std::env::args().skip(1).filter(|a| page == Page::Laser || a.to_lowercase().ends_with(".lcam")).map(PathBuf::from).collect();
        if !l.is_empty() {
            laser.laden(l);
        }
        let bk = crate::backup::Einst::laden();
        let bk_msg = crate::backup::ergebnis();
        let (page, set_tab) = if bk_msg.is_some() { (Page::Einstellungen, SetTab::Sicherung) } else { (page, set_tab) };
        let mut neu = Shell { tabs: Vec::new(), tab_zu: None, zuletzt: None, skizze_fuer: Art::Fraes, wohin: Vec::new(), page, tool_tab, set_tab, dreh, fraes, laser, was_sketch: false, bk, bk_msg, letzter: Default::default(), neustart: false, upd_klick: false, bk_inspect: None, bk_to_orig: false, bk_restart: false, frames: 0, ui_ms: 0.0, logo: None, gfx_restart: false };
        // „Öffnen mit“ aus dem Explorer: alles, was kein Projekt ist
        if sel.is_empty() && !["", "dcam", "fcam", "lcam"].contains(&endung.as_str()) {
            neu.oeffnen(std::env::args().skip(1).map(PathBuf::from).collect());
        }
        neu
    }

    /// alle offenen Projekte aus allen Tabs
    fn offene(&self) -> Vec<(String, Vec<u8>, Option<PathBuf>)> {
        crate::backup::eindeutig(self.dreh.backup_entries().into_iter().chain(self.fraes.backup_entries()).chain(self.laser.backup_entries()).collect())
    }

    /// Seite wechseln (Start, Werkzeuge, Einstellungen). Eine offene Skizze bleibt in ihrem Tab.
    fn goto(&mut self, p: Page) {
        if p != self.page && self.skizze_weg() {
            self.page = p;
        }
    }

    /// aus Werkzeugen und Einstellungen zum letzten Teil
    fn zurueck(&mut self) {
        match self.zuletzt.and_then(|j| self.tabs.iter().position(|t| (t.art, t.nr) == j)) {
            Some(i) => self.tab_zeigen(i),
            None => self.goto(Page::Start),
        }
    }

    // -------------------------------------------------------------- Dateien

    /// Dateien von der Startseite: Wenn die Endung es nicht sagt, wird gefragt, was damit passieren soll
    fn oeffnen(&mut self, l: Vec<PathBuf>) {
        let e = |p: &PathBuf| p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        for (end, a) in [("fcam", Art::Fraes), ("stl", Art::Fraes), ("dcam", Art::Dreh), ("lcam", Art::Laser)] {
            let t: Vec<PathBuf> = l.iter().filter(|p| e(p) == end).cloned().collect();
            if !t.is_empty() {
                self.oeffnen_als(t, a);
            }
        }
        self.wohin = l.into_iter().filter(|p| !["fcam", "stl", "dcam", "lcam"].contains(&e(p).as_str())).collect();
    }

    fn oeffnen_als(&mut self, l: Vec<PathBuf>, a: Art) {
        self.tab_neu(a, false);
        if self.page != a.page() {
            return;
        }
        match a {
            Art::Fraes => self.fraes.laden(l, None),
            Art::Laser => self.laser.laden(l),
            Art::Dreh => {
                for (i, p) in l.into_iter().enumerate() {
                    if i > 0 {
                        self.tab_neu(a, false);
                    }
                    self.dreh.open_path(p);
                }
            }
        }
    }

    fn wohin_frage(&mut self, ctx: &egui::Context) {
        if self.wohin.is_empty() {
            return;
        }
        let e: Vec<String> = self.wohin.iter().map(|p| p.extension().unwrap_or_default().to_string_lossy().to_lowercase()).collect();
        let kann = |a: Art| {
            e.iter().all(|e| {
                let e = e.as_str();
                match a {
                    Art::Fraes => crate::uikit::FRAES_ALLES.contains(&e) || e == "heic",
                    Art::Dreh => crate::uikit::DREH_ALLES.contains(&e),
                    Art::Laser => crate::uikit::BILDER.contains(&e) || ["dxf", "svg", "heic", "nc", "gcode", "ngc", "tap"].contains(&e),
                }
            })
        };
        let mut wahl = None;
        let mut zu = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Window::new("Datei öffnen").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
            let n = self.wohin[0].file_name().unwrap_or_default().to_string_lossy().to_string();
            ui.label(RichText::new(if self.wohin.len() == 1 { n } else { format!("{n} und {} weitere", self.wohin.len() - 1) }).strong().size(15.0));
            ui.add_space(8.0);
            let acc = theme::accent();
            let l = [(Art::Fraes, Icon::Pocket, "Fräsen", "Konturen, Taschen, Bohrungen, 3D-Flächen"), (Art::Dreh, Icon::Rough, "Drehen", "Rundes Teil auf der Drehmaschine"), (Art::Laser, Icon::Laser, "Lasern", "Ausschneiden und gravieren")];
            if !l.iter().any(|x| kann(x.0)) {
                ui.label("Diese Dateiart kennt Chiply nicht.");
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (a, ic, n, t) in l {
                    if kann(a) && big_card(ui, ic, n, t, acc, true).clicked() {
                        wahl = Some(a);
                    }
                }
            });
            ui.add_space(8.0);
            zu |= ui.button("Abbrechen").clicked();
        });
        if let Some(a) = wahl {
            let l = std::mem::take(&mut self.wohin);
            self.oeffnen_als(l, a);
        } else if zu {
            self.wohin.clear();
        }
    }

    // -------------------------------------------------------------- Tabs

    fn liste(&mut self, a: Art) -> Vec<crate::uikit::BlattInfo> {
        match a {
            Art::Fraes => self.fraes.blatt_liste(),
            Art::Dreh => self.dreh.blatt_liste(),
            Art::Laser => self.laser.blatt_liste(),
        }
    }

    /// Welcher Tab ist gerade zu sehen?
    fn tab_jetzt(&mut self) -> Option<(Art, u64)> {
        let a = match self.page {
            Page::Drehen => Art::Dreh,
            Page::Fraesen => Art::Fraes,
            Page::Laser => Art::Laser,
            Page::Skizze if self.dreh.ist_werkzeug_skizze() => return None,
            Page::Skizze if self.dreh.in_sketch() => if self.dreh.ist_fraes_skizze() { self.skizze_fuer } else { Art::Dreh },
            _ => return None,
        };
        self.liste(a).into_iter().find(|b| b.aktiv).map(|b| (a, b.nr))
    }

    /// Skizze für ein Fräs- oder Laserteil öffnen
    fn skizze_auf(&mut self, a: Art, sk: Option<crate::sketch::Sketch>) {
        self.skizze_fuer = a;
        self.dreh.begin_mill_sketch(sk);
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
            if let Some(t) = jetzt.and_then(|j| self.tabs.iter_mut().find(|t| (t.art, t.nr) == j)) {
                t.skizze = Some(sk);
            }
        }
        true
    }

    fn tab_zeigen(&mut self, i: usize) {
        let Some((art, nr)) = self.tabs.get(i).map(|t| (t.art, t.nr)) else { return };
        if self.tab_jetzt() == Some((art, nr)) || !self.skizze_weg() {
            return;
        }
        self.page = art.page();
        let ok = match art {
            Art::Fraes => self.fraes.blatt_zeigen(nr),
            Art::Dreh => self.dreh.blatt_zeigen(nr),
            Art::Laser => self.laser.blatt_zeigen(nr),
        };
        if !ok {
            return;
        }
        // war dort eine Skizze offen, geht es mit ihr weiter
        if let Some(sk) = self.tabs.iter_mut().find(|t| (t.art, t.nr) == (art, nr)).and_then(|t| t.skizze.take()) {
            if art == Art::Dreh {
                self.dreh.edit_lathe_sketch();
            } else {
                self.skizze_auf(art, sk);
            }
        }
    }

    fn tab_neu(&mut self, art: Art, skizze: bool) {
        if !self.skizze_weg() {
            return;
        }
        self.page = art.page();
        // ein leeres Projekt, das noch keinen Tab hat, zuerst nehmen
        let frei = self.liste(art).iter().find(|b| b.leer && !self.tabs.iter().any(|t| (t.art, t.nr) == (art, b.nr))).map(|b| b.nr);
        let ok = match (frei, art) {
            (Some(nr), Art::Dreh) => self.dreh.blatt_zeigen(nr),
            (Some(nr), Art::Fraes) => self.fraes.blatt_zeigen(nr),
            (Some(nr), Art::Laser) => self.laser.blatt_zeigen(nr),
            // aus der Maschinenansicht kommt man nur getrennt heraus
            (None, Art::Dreh) => self.dreh.blatt_frei() && { self.dreh.blatt_neu(); true },
            (None, Art::Fraes) => self.fraes.blatt_frei() && { self.fraes.blatt_neu(); true },
            (None, Art::Laser) => { self.laser.blatt_neu(); true }
        };
        if !ok {
            return;
        }
        if let Some((art, nr)) = self.tab_jetzt() {
            self.tabs.push(Tab { art, nr, fest: true, skizze: None });
        }
        if skizze {
            match art {
                Art::Dreh => self.dreh.new_lathe_sketch(),
                a => self.skizze_auf(a, None),
            }
        }
    }

    fn tab_schliessen(&mut self, art: Art, nr: u64) {
        let jetzt = self.tab_jetzt() == Some((art, nr));
        if jetzt && !self.skizze_weg() {
            return;
        }
        if !match art {
            Art::Fraes => self.fraes.blatt_schliessen(nr),
            Art::Dreh => self.dreh.blatt_schliessen(nr),
            Art::Laser => self.laser.blatt_schliessen(nr),
        } {
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| (t.art, t.nr) == (art, nr)) {
            self.tabs.remove(i);
            if jetzt {
                // der Nachbar rückt nach, egal welcher Art; ohne Nachbar die Startseite
                self.page = Page::Start;
                if !self.tabs.is_empty() {
                    self.tab_zeigen(i.saturating_sub(1).min(self.tabs.len() - 1));
                }
            }
        }
    }

    /// Eine Leiste für alles: Frästeile, Drehteile, Laseraufträge und Skizzen
    fn tab_leiste(&mut self, ctx: &egui::Context) {
        let jetzt = self.tab_jetzt();
        if jetzt.is_some() {
            self.zuletzt = jetzt;
            if let Some((a, nr)) = jetzt {
                self.letzter[a as usize] = Some(nr);
            }
        }
        let mut alle: Vec<(Art, crate::uikit::BlattInfo)> = Vec::new();
        for a in [Art::Dreh, Art::Fraes, Art::Laser] {
            alle.extend(self.liste(a).into_iter().map(|b| (a, b)));
        }
        // geschlossene und verlassene leere weg, neu geöffnete dazu
        let zuletzt = self.zuletzt;
        self.tabs.retain(|t| alle.iter().any(|(a, b)| (*a, b.nr) == (t.art, t.nr) && (!b.leer || t.fest || t.skizze.is_some() || jetzt.or(zuletzt) == Some((t.art, t.nr)))));
        for (a, b) in &alle {
            if (!b.leer || jetzt == Some((*a, b.nr))) && !self.tabs.iter().any(|t| (t.art, t.nr) == (*a, b.nr)) {
                self.tabs.push(Tab { art: *a, nr: b.nr, fest: false, skizze: None });
            }
        }
        let offen = self.dreh.in_sketch() && !self.dreh.ist_werkzeug_skizze();
        let zeilen: Vec<(Icon, &'static str, String)> = self.tabs.iter().map(|t| {
            let n = alle.iter().find(|(a, b)| (*a, b.nr) == (t.art, t.nr)).map(|x| &x.1);
            let skizze = t.skizze.is_some() || offen && jetzt == Some((t.art, t.nr));
            let name = n.map_or(String::new(), |n| if skizze && (n.leer || n.name == "Drehteil") { "Skizze".into() } else { n.name.clone() });
            match (skizze, t.art) {
                (true, Art::Dreh) => (Icon::Sketch, "Skizze für ein Drehteil", name),
                (true, Art::Fraes) => (Icon::Sketch, "Skizze für ein Frästeil", name),
                (true, Art::Laser) => (Icon::Sketch, "Skizze für einen Laserauftrag", name),
                (false, Art::Dreh) => (Icon::Rough, "Drehteil", name),
                (false, Art::Fraes) => (Icon::Pocket, "Frästeil", name),
                (false, Art::Laser) => (Icon::Laser, "Laserauftrag", name),
            }
        }).collect();
        let aktiv = jetzt.and_then(|j| self.tabs.iter().position(|t| (t.art, t.nr) == j));
        let leer: Vec<bool> = self.tabs.iter().map(|t| t.skizze.is_none() && !(offen && jetzt == Some((t.art, t.nr))) && alle.iter().any(|(a, b)| (*a, b.nr) == (t.art, t.nr) && b.leer)).collect();
        use crate::uikit::{blatt_leiste, blatt_schliessen, BlattAkt};
        let tid = self.logo(ctx);
        let ziel: std::cell::Cell<Option<Page>> = Default::default();
        let mut upd = false;
        let neu = self.dreh.update_version();
        let akt = blatt_leiste(ctx, &zeilen, aktiv, |ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(86.0, 27.0), Sense::click());
            let b = egui::Rect::from_min_size(r.min + Vec2::new(0.0, 1.0), Vec2::splat(25.0));
            theme::protect(b);
            ui.painter_at(b).image(tid, b, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            let g = ui.painter().layout_no_wrap("Chip".into(), egui::FontId::proportional(15.0), TEXT);
            let w = g.size().x;
            ui.painter().galley(egui::pos2(b.right() + 7.0, r.center().y - g.size().y / 2.0), g, TEXT);
            ui.painter().text(egui::pos2(b.right() + 7.0 + w, r.center().y), egui::Align2::LEFT_CENTER, "ly", egui::FontId::proportional(15.0), LOGO_BLUE);
            if resp.on_hover_text("Startseite").clicked() {
                ziel.set(Some(Page::Start));
            }
        }, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(v) = &neu {
                upd = ui.add(egui::Button::new(RichText::new(format!("Update {v}")).size(12.5).strong().color(theme::ON_ACCENT)).fill(theme::accent())).on_hover_text("Neue Version ansehen und installieren").clicked();
            }
            ui.add_space(4.0);
        });
        if upd {
            // die Meldung von selbst darf Estlcam nie verdecken, nur der Druck auf den Knopf
            self.dreh.upd_open = !(self.dreh.upd_open && self.upd_klick);
            self.upd_klick = self.dreh.upd_open;
        }
        if let Some(p) = ziel.get() {
            self.goto(p);
        }
        match akt {
            Some(BlattAkt::Wahl(i)) => self.tab_zeigen(i),
            Some(BlattAkt::Neu(a)) => self.tab_neu([Art::Fraes, Art::Dreh, Art::Laser][a as usize % 3], a >= 3),
            Some(BlattAkt::Zu(i)) => {
                let t = (self.tabs[i].art, self.tabs[i].nr);
                if leer[i] {
                    self.tab_schliessen(t.0, t.1);
                } else {
                    self.tab_zu = Some(t);
                }
            }
            None => {}
        }
        if let Some((art, nr)) = self.tab_zu {
            let n = self.tabs.iter().position(|t| (t.art, t.nr) == (art, nr)).and_then(|i| zeilen.get(i)).map_or(String::new(), |z| z.2.clone());
            match blatt_schliessen(ctx, "tab_zu", &n) {
                Some(true) => {
                    self.tab_zu = None;
                    self.tab_schliessen(art, nr);
                }
                Some(false) => self.tab_zu = None,
                None => {}
            }
        }
    }

    /// zum zuletzt gezeigten Teil eines Bereichs, sonst ein neues
    fn bereich(&mut self, a: Art) {
        if self.tab_jetzt().map_or(false, |j| j.0 == a) {
            return;
        }
        let i = self.letzter[a as usize].and_then(|n| self.tabs.iter().position(|t| (t.art, t.nr) == (a, n))).or_else(|| self.tabs.iter().rposition(|t| t.art == a));
        match i {
            Some(i) => self.tab_zeigen(i),
            None => self.tab_neu(a, false),
        }
    }

    /// Schmales Menü links: Symbole, ausgeklappt mit Namen
    fn menue(&mut self, ctx: &egui::Context) {
        let auf = crate::layout::lesen().menue;
        let jetzt = self.tab_jetzt().map(|j| j.0);
        let (page, sich) = (self.page, self.page == Page::Einstellungen && self.set_tab == SetTab::Sicherung);
        let mut klick = None;
        egui::SidePanel::left("menue").exact_width(if auf { 172.0 } else { 46.0 }).resizable(false).frame(egui::Frame::new().fill(Color32::from_rgb(22, 24, 30)).inner_margin(egui::Margin { left: 5, right: 5, top: 6, bottom: 8 })).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let hell = theme::is_light();
            let oben = [
                (0u8, Icon::More, "Einklappen", false),
                (1, Icon::Home, "Startseite", matches!(page, Page::Start)),
                (2, Icon::Pocket, "Fräsen", jetzt == Some(Art::Fraes)),
                (3, Icon::Rough, "Drehen", jetzt == Some(Art::Dreh)),
                (4, Icon::Laser, "Laser", jetzt == Some(Art::Laser)),
                (5, Icon::Tools, "Werkzeugliste", page == Page::Werkzeuge),
            ];
            let unten = [
                (8u8, Icon::Gear, "Einstellungen", page == Page::Einstellungen && !sich),
                (7, if hell { Icon::Moon } else { Icon::Sun }, if hell { "Dunkle Ansicht" } else { "Helle Ansicht" }, false),
                (6, Icon::Save, "Sicherung", sich),
            ];
            let mut zeile = |ui: &mut egui::Ui, (n, ic, t, an): (u8, Icon, &str, bool)| {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                let p = ui.painter();
                let col = if an { theme::ON_ACCENT } else { TEXT };
                if an {
                    p.rect_filled(r, theme::rounding(), theme::accent());
                } else if resp.hovered() {
                    p.rect_filled(r, theme::rounding(), Color32::from_rgb(44, 48, 57));
                }
                let c = egui::pos2(r.left() + 18.0, r.center().y);
                if n == 0 {
                    // Pfeil zum Aus- und Einklappen
                    let d = if auf { -3.0 } else { 3.0 };
                    for o in [-3.5f32, 3.5] {
                        p.add(egui::Shape::line(vec![c + Vec2::new(o - d, -5.0), c + Vec2::new(o + d, 0.0), c + Vec2::new(o - d, 5.0)], Stroke::new(1.8f32, MUTED)));
                    }
                } else {
                    crate::icons::paint(p, egui::Rect::from_center_size(c, Vec2::new(24.0, 19.0)), ic, col);
                }
                if auf {
                    p.text(egui::pos2(r.left() + 40.0, r.center().y), egui::Align2::LEFT_CENTER, t, egui::FontId::proportional(14.0), if n == 0 { MUTED } else { col });
                }
                if resp.clicked() {
                    klick = Some(n);
                }
                if !auf {
                    resp.on_hover_text(if n == 0 { "Menü ausklappen" } else { t });
                }
            };
            for z in oben {
                zeile(ui, z);
                if z.0 == 1 || z.0 == 4 {
                    ui.add_space(6.0);
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                for z in unten {
                    zeile(ui, z);
                }
            });
        });
        match klick {
            Some(0) => crate::layout::aendern(|l| l.menue = !auf),
            Some(1) => self.goto(Page::Start),
            Some(n @ 2..=4) => self.bereich([Art::Fraes, Art::Dreh, Art::Laser][n as usize - 2]),
            Some(5) if page == Page::Werkzeuge => self.zurueck(),
            Some(5) => {
                match jetzt {
                    Some(Art::Fraes) => self.tool_tab = ToolTab::Fraesen,
                    Some(Art::Dreh) => self.tool_tab = ToolTab::Drehen,
                    _ => {}
                }
                self.goto(Page::Werkzeuge);
            }
            Some(7) => theme::set_light(!theme::is_light()),
            Some(n) => {
                let ziel = if n == 6 { SetTab::Sicherung } else if sich { SetTab::Aussehen } else { self.set_tab };
                if page == Page::Einstellungen && self.set_tab == ziel {
                    self.zurueck();
                } else {
                    self.goto(Page::Einstellungen);
                    self.set_tab = ziel;
                }
            }
            None => {}
        }
    }

    fn logo(&mut self, ctx: &egui::Context) -> egui::TextureId {
        self.logo.get_or_insert_with(|| {
            let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], include_bytes!("../assets/icon_64.rgba"));
            ctx.load_texture("chiply_logo", img, egui::TextureOptions::LINEAR)
        }).id()
    }

    // -------------------------------------------------------------- Startseite

    fn start_seite(&mut self, ctx: &egui::Context) {
        let fallen: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !fallen.is_empty() {
            self.oeffnen(fallen);
        }
        let mut neu: Option<(Art, bool)> = None;
        let mut datei = false;
        let mut bk = None;
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let acc = theme::accent();
                // vier Karten nebeneinander, mittig
                let w = 4.0 * 236.0 + 3.0 * 14.0;
                let rand = ((ui.available_width() - w) / 2.0).max(0.0);
                ui.add_space((ui.available_height() * 0.12).min(110.0));
                let reihe = |ui: &mut egui::Ui, titel: &str, l: &[(Icon, &str, &str)]| -> Option<usize> {
                    let mut a = None;
                    ui.horizontal(|ui| {
                        ui.add_space(rand);
                        ui.vertical(|ui| {
                            ui.set_max_width(w.min(ui.available_width()));
                            ui.label(RichText::new(titel).size(18.0).strong().color(TEXT));
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                                for (i, (ic, n, t)) in l.iter().enumerate() {
                                    if big_card(ui, *ic, n, t, acc, true).clicked() {
                                        a = Some(i);
                                    }
                                }
                            });
                        });
                    });
                    ui.add_space(24.0);
                    a
                };
                match reihe(ui, "Womit möchtest du anfangen?", &[
                    (Icon::Dxf, "Datei öffnen", "Zeichnung, 3D-Teil, Bild oder Projekt. Hineinziehen geht auch."),
                    (Icon::Pocket, "Fräsen", "Frästeil aus DXF, SVG, Bild, STEP oder STL"),
                    (Icon::Rough, "Drehen", "Drehteil aus STEP oder DXF"),
                    (Icon::Laser, "Lasern", "Ausschneiden und Bilder gravieren"),
                ]) {
                    Some(0) => datei = true,
                    Some(i) => neu = Some(([Art::Fraes, Art::Dreh, Art::Laser][i - 1], false)),
                    None => {}
                }
                if let Some(i) = reihe(ui, "Selbst zeichnen", &[
                    (Icon::Sketch, "Skizze zum Fräsen", "Konturen, Bohrungen und Taschen zeichnen"),
                    (Icon::Sketch, "Skizze zum Drehen", "Halbprofil über der Drehachse zeichnen"),
                    (Icon::Sketch, "Skizze zum Lasern", "Teil zeichnen und ausschneiden"),
                ]) {
                    neu = Some(([Art::Fraes, Art::Dreh, Art::Laser][i], true));
                }
                bk = reihe(ui, "Deine Daten", &[
                    (Icon::Save, "Sicherung erstellen", "Werkzeuge, Maschinen, Einstellungen und offene Projekte in eine Datei"),
                    (Icon::Undo, "Wiederherstellen", "Alles aus einer Sicherung zurückholen"),
                ]);
            });
        });
        if let Some((a, s)) = neu {
            self.tab_neu(a, s);
        }
        if let Some(i) = bk {
            self.goto(Page::Einstellungen);
            self.set_tab = SetTab::Sicherung;
            if i == 0 {
                self.sichern_dialog();
            } else {
                self.waehlen_dialog();
            }
        }
        if datei {
            let mut alle: Vec<&str> = crate::uikit::FRAES_ALLES.to_vec();
            alle.extend(["p21", "dcam", "lcam", "heic"]);
            if let Some(l) = rfd::FileDialog::new().add_filter("Alle lesbaren Dateien", &crate::uikit::endungen(&alle)).add_filter("Chiply-Projekte", &crate::uikit::endungen(&["fcam", "dcam", "lcam"])).pick_files() {
                self.oeffnen(l);
            }
        }
        self.wohin_frage(ctx);
    }

    // -------------------------------------------------------------- Seite Werkzeugliste

    fn tools_page(&mut self, ctx: &egui::Context) {
        let mut zur = false;
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            zur = zurueck_knopf(ui);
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
        if zur {
            self.zurueck();
        }
    }

    // -------------------------------------------------------------- Seite Einstellungen

    fn settings_page(&mut self, ctx: &egui::Context) {
        let mut zur = false;
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            zur = zurueck_knopf(ui);
            page_head(ui, "Einstellungen", "Gilt für alle Projekte und wird sofort gespeichert.");
            let acc = theme::accent();
            ui.horizontal(|ui| {
                for (t, lbl) in [(SetTab::Aussehen, "Aussehen"), (SetTab::Bedienung, "Bedienung"), (SetTab::Drehmaschine, "Drehmaschine"), (SetTab::Fraese, "Fräse"), (SetTab::Laser, "Laser"), (SetTab::Sicherung, "Sicherung"), (SetTab::Updates, "Updates")] {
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
                SetTab::Laser => self.laser.einstellungen(ui),
                SetTab::Sicherung => self.backup_ui(ui, ctx),
            });
        });
        if zur {
            self.zurueck();
        }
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

    fn sichern_dialog(&mut self) {
        let (y, mo, d, _, _, _) = crate::backup::civil(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
        if let Some(p) = rfd::FileDialog::new().add_filter("Chiply-Sicherung", &["zip"]).set_file_name(format!("Chiply-Sicherung_{:04}-{:02}-{:02}.zip", y, mo, d)).save_file() {
            self.bk_msg = Some(match crate::backup::create(&p, &self.offene(), self.bk.projekte.as_deref()) {
                Ok(s) => (true, format!("Gesichert: {} Dateien ({} Projekte, {:.0} kB) in {}", s.files, s.projects, s.bytes as f64 / 1024.0, p.display())),
                Err(e) => (false, format!("Sicherung fehlgeschlagen: {}", e)),
            });
        }
    }

    fn waehlen_dialog(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter("Chiply-Sicherung", &["zip"]);
        if let Some(o) = self.bk.auto.as_ref().filter(|o| o.is_dir()) {
            d = d.set_directory(o);
        }
        if let Some(p) = d.pick_file() {
            self.pruefen(p);
        }
    }

    fn pruefen(&mut self, p: PathBuf) {
        match crate::backup::inspect(&p) {
            Ok(i) => {
                self.bk_inspect = Some((p, i));
                self.bk_msg = None;
            }
            Err(e) => self.bk_msg = Some((false, e)),
        }
    }

    fn backup_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let acc = theme::accent();
        let mut wahl: Option<PathBuf> = None;
        card(ui, |ui| {
            section(ui, "Sicherung erstellen", "Eine ZIP-Datei mit allen Einstellungen (Maschinen, Werkzeuge, Werkstoffe, Aussehen), den offenen Projekten und – wenn gewählt – deinem Projektordner.");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Projektordner").color(MUTED));
                let txt = self.bk.projekte.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "– keiner –".into());
                ui.label(RichText::new(txt).monospace());
                if ui.button("Wählen…").on_hover_text("Alle .dcam, .fcam, .dxf, .step und G-Code-Dateien darin werden mitgesichert").clicked() {
                    if let Some(d) = rfd::FileDialog::new().pick_folder() {
                        self.bk.projekte = Some(d);
                        self.bk.sichern();
                    }
                }
                if self.bk.projekte.is_some() && ui.button("Entfernen").clicked() {
                    self.bk.projekte = None;
                    self.bk.sichern();
                }
            });
            let n = crate::backup::collect(self.bk.projekte.as_deref()).len();
            let o = self.offene().len();
            ui.label(RichText::new(format!("{n} Dateien und {o} offene {} werden gesichert.", if o == 1 { "Projekt" } else { "Projekte" })).small().color(MUTED));
            ui.add_space(6.0);
            if accent_button(ui, "Sicherung erstellen…", acc).clicked() {
                self.sichern_dialog();
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section(ui, "Automatisch sichern", "Beim Beenden sichert Chiply alle Einstellungen und offenen Projekte, wenn sich etwas geändert hat. In OneDrive oder auf einem anderen Laufwerk hast du sie auch auf einem neuen Rechner.");
            let mut an = self.bk.auto.is_some();
            ui.horizontal(|ui| {
                if ui.checkbox(&mut an, "An").changed() {
                    self.bk.auto = if an { crate::backup::auto_vorschlag() } else { None };
                    self.bk.sichern();
                }
                if let Some(d) = self.bk.auto.clone() {
                    ui.label(RichText::new(d.display().to_string()).monospace());
                    if ui.button("Ordner ändern…").clicked() {
                        if let Some(n) = rfd::FileDialog::new().pick_folder() {
                            self.bk.auto = Some(n);
                            self.bk.sichern();
                        }
                    }
                }
            });
            if let Some(d) = &self.bk.auto {
                // nur ab und zu nachsehen, der Ordner kann in der Cloud liegen
                let id = egui::Id::new("bk_auto_liste");
                let t = ui.input(|i| i.time);
                let l: (f64, Vec<PathBuf>) = ui.data(|x| x.get_temp(id)).filter(|x: &(f64, Vec<PathBuf>)| t - x.0 < 5.0).unwrap_or_else(|| (t, crate::backup::automatische(d)));
                ui.data_mut(|x| x.insert_temp(id, l.clone()));
                if l.1.is_empty() {
                    ui.label(RichText::new("Noch keine automatische Sicherung vorhanden.").small().color(MUTED));
                }
                ui.horizontal_wrapped(|ui| {
                    for p in l.1.iter().take(6) {
                        let n = p.file_stem().unwrap_or_default().to_string_lossy().replace("Chiply-Sicherung_auto_", "");
                        let n = n.split_once('_').map_or(n.clone(), |(a, b)| { let d: Vec<&str> = a.split('-').collect(); format!("{}.{}.{} {}:{}", d.get(2).unwrap_or(&""), d.get(1).unwrap_or(&""), d[0], b.get(..2).unwrap_or(""), b.get(2..4).unwrap_or("")) });
                        if ui.button(n).on_hover_text("Diese Sicherung unten zum Wiederherstellen öffnen (Zeit in UTC)").clicked() {
                            wahl = Some(p.clone());
                        }
                    }
                });
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section(ui, "Aus Sicherung wiederherstellen", "Holt Einstellungen, Maschinen, Werkzeuge, Werkstoffe, Laser-Materialien und die offenen Projekte zurück, auch auf einem neuen Rechner. Der jetzige Stand wird vorher gesichert.");
            if ui.button("Sicherung auswählen…").clicked() {
                self.waehlen_dialog();
            }
            if let Some(p) = wahl {
                self.pruefen(p);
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
                if accent_button(ui, "Wiederherstellen und neu starten", acc).clicked() {
                    do_restore = true;
                }
            }
            if do_restore {
                if let Some((p, _)) = self.bk_inspect.take() {
                    match crate::backup::vormerken(&p, self.bk_to_orig) {
                        Ok(()) => {
                            self.neustart = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(e) => self.bk_msg = Some((false, format!("Wiederherstellen fehlgeschlagen: {e}"))),
                    }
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
            ui.label(RichText::new(format!("Sicherungen vor jedem Wiederherstellen: {}", d.display())).small().color(MUTED));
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
            let sk = self.fraes.skizze_oeffnen();
            self.skizze_auf(Art::Fraes, sk);
        }
        if std::mem::take(&mut self.laser.skizze_req) {
            self.skizze_auf(Art::Laser, None);
        }
        if let Some(r) = self.dreh.mill_result.take() {
            match (r, self.skizze_fuer) {
                (Some(sk), Art::Laser) => self.laser.skizze_nehmen(&sk),
                (Some(sk), _) => self.fraes.apply_sketch(sk),
                _ => {}
            }
            self.page = self.skizze_fuer.page();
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
        self.tab_leiste(ctx);
        self.menue(ctx);
        let sk = self.dreh.in_sketch();
        if sk {
            self.page = Page::Skizze;
        }
        self.was_sketch = sk;
        if self.page != Page::Fraesen {
            self.fraes.dock_weg();
        }
        self.fraes.dock_pause = self.tab_zu.is_some() || self.dreh.about_open || self.upd_klick && self.dreh.upd_open;
        match self.page {
            Page::Skizze if sk => eframe::App::update(&mut self.dreh, ctx, frame),
            Page::Skizze | Page::Start => self.start_seite(ctx),
            Page::Drehen => eframe::App::update(&mut self.dreh, ctx, frame),
            Page::Fraesen => eframe::App::update(&mut self.fraes, ctx, frame),
            Page::Laser => self.laser.update(ctx),
            Page::Werkzeuge => self.tools_page(ctx),
            Page::Einstellungen => self.settings_page(ctx),
        }
        if self.page != Page::Laser {
            self.laser.nebenher(ctx);
        }
        if std::mem::take(&mut self.laser.zu_einstellungen) {
            self.page = Page::Einstellungen;
            self.set_tab = SetTab::Laser;
        }
        if std::mem::take(&mut self.laser.zur_seite) {
            self.page = Page::Laser;
        }
        let machine = self.dreh.machine_connected() || self.fraes.machine_connected() || self.laser.machine_connected();
        let open: Vec<_> = if self.dreh.update_ready() { self.offene() } else { Vec::new() };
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
        self.laser.beenden();
        if !crate::backup::vorgemerkt() {
            if let Some(d) = &self.bk.auto {
                match crate::backup::automatisch(d, &self.offene()) {
                    Ok(_) => {}
                    Err(e) => crate::log(&format!("Automatische Sicherung: {e}")),
                }
            }
        }
        if self.neustart {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).spawn();
            }
        }
    }
}

// ------------------------------------------------------------------ Bausteine

fn page_frame() -> egui::Frame {
    egui::Frame::new().fill(PAGE_BG).inner_margin(egui::Margin { left: 28, right: 28, top: 22, bottom: 16 })
}

fn zurueck_knopf(ui: &mut egui::Ui) -> bool {
    let a = ui.add(egui::Button::new(RichText::new("‹  Zurück").size(14.0).color(theme::accent())).frame(false)).clicked();
    ui.add_space(4.0);
    a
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
    ui.painter().rect_filled(badge, theme::rounding() + 2.0, if enabled { Color32::from_rgba_unmultiplied(acc.r(), acc.g(), acc.b(), 45) } else { Color32::from_rgb(45, 49, 58) });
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
