//! Laser-Bereich: Teile auf dem Bauraum anordnen, Material wählen, Programm rechnen.

use super::geraet::Geraet;
use super::geraet_ui::{Maschine, Prog};
use super::job::{Job, Satz};
use super::kamera_ui::KameraUi;
use super::material::{self, Material, Quelle, Wert};
use super::projekt::{Art, Inhalt, Lage, Pixel, Projekt, Start, Teil};
use super::raster::BildArt;
use super::sim_ui::SimUi;
use super::test::{self, TestArt};
use super::zeit;
use crate::fraes::geom::*;
use crate::icons::Icon;
use crate::theme;
use crate::uikit::{self, dvk, fld, komma, lab, tbtn, LINE, MUTED, TXT};
use egui::{Align2, Area, Color32, CornerRadius, FontId, Id, Key, Order, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

pub const ROT: Color32 = Color32::from_rgb(255, 80, 70);
pub const BLAU: Color32 = Color32::from_rgb(80, 150, 255);
pub const GRUEN: Color32 = Color32::from_rgb(70, 200, 120);
pub const GELB: Color32 = Color32::from_rgb(240, 200, 80);

pub fn art_farbe(a: Art) -> Color32 {
    match a {
        Art::Schneiden => ROT,
        Art::Linie => BLAU,
        Art::Flaeche => GRUEN,
        Art::Aus => Color32::from_rgb(130, 136, 148),
    }
}

/// Geräte und Materialien, für alle Projekte gleich
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Daten {
    pub geraete: Vec<Geraet>,
    pub aktiv: usize,
    pub materialien: Vec<Material>,
}

impl Default for Daten {
    fn default() -> Self {
        Daten { geraete: vec![Geraet::default()], aktiv: 0, materialien: material::vorgaben() }
    }
}

fn datei(n: &str) -> Option<PathBuf> {
    crate::app::config_path().map(|p| p.join(n))
}

impl Daten {
    fn laden() -> Daten {
        let mut d: Daten = datei("laser.json").and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if d.geraete.is_empty() {
            d.geraete.push(Geraet::default());
        }
        d.aktiv = d.aktiv.min(d.geraete.len() - 1);
        d.geraete.iter_mut().for_each(Geraet::ordnen);
        d.materialien.iter_mut().for_each(Material::ordnen);
        d
    }
    fn sichern(&self) {
        if let Some(p) = datei("laser.json") {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            // erst daneben schreiben, damit ein Absturz nichts zerstört
            let t = p.with_extension("neu");
            if std::fs::write(&t, serde_json::to_string_pretty(self).unwrap_or_default()).is_ok() {
                let _ = std::fs::rename(&t, &p);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Modus {
    Cam,
    Sim,
    Geraet,
}

/// Ausschnitt der Zeichenfläche
#[derive(Clone, Copy)]
pub struct Ansicht {
    pub mitte: P,
    pub zoom: f64,
    pub passt: bool,
    /// Fenstergröße beim Einpassen; ändert sie sich, wird neu eingepasst, solange man nicht selbst verschoben hat
    gr: Vec2,
    bewegt: bool,
}

impl Ansicht {
    pub fn neu() -> Self {
        Ansicht { mitte: P::new(150.0, 100.0), zoom: 2.0, passt: false, gr: Vec2::ZERO, bewegt: false }
    }
    pub fn einpassen(&mut self, b: BBox, r: Rect, rand: [f32; 4]) {
        // rand: links, rechts, oben, unten
        let (w, h) = ((r.width() - rand[0] - rand[1]).max(50.0) as f64, (r.height() - rand[2] - rand[3]).max(50.0) as f64);
        self.zoom = (w / (b.max.x - b.min.x).max(1.0)).min(h / (b.max.y - b.min.y).max(1.0));
        let c = b.center();
        self.mitte = P::new(c.x + (rand[1] - rand[0]) as f64 / 2.0 / self.zoom, c.y + (rand[2] - rand[3]) as f64 / 2.0 / self.zoom);
        self.passt = true;
        self.gr = r.size();
        self.bewegt = false;
    }
    pub fn pos(&self, r: Rect, q: P) -> Pos2 {
        Pos2::new(r.center().x + ((q.x - self.mitte.x) * self.zoom) as f32, r.center().y - ((q.y - self.mitte.y) * self.zoom) as f32)
    }
    pub fn feld(&self, r: Rect, q: Pos2) -> P {
        P::new(self.mitte.x + (q.x - r.center().x) as f64 / self.zoom, self.mitte.y - (q.y - r.center().y) as f64 / self.zoom)
    }
    /// Rad zoomt, rechte und mittlere Taste schieben
    pub fn bedienen(&mut self, ui: &Ui, resp: &egui::Response, r: Rect) {
        if self.gr != r.size() && !self.bewegt {
            self.passt = false;
            ui.ctx().request_repaint();
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            let d = resp.drag_delta();
            self.mitte = P::new(self.mitte.x - d.x as f64 / self.zoom, self.mitte.y + d.y as f64 / self.zoom);
            self.bewegt = true;
        }
        if let Some(m) = resp.hover_pos() {
            let (d, z) = ui.input(|i| (i.smooth_scroll_delta.y as f64, i.zoom_delta() as f64));
            let f = (d * 0.004).exp() * z;
            if f != 1.0 {
                let a = self.feld(r, m);
                self.zoom = (self.zoom * f).clamp(0.05, 400.0);
                let b = self.feld(r, m);
                self.mitte = self.mitte.add(a.sub(b));
                self.bewegt = true;
            }
        }
    }
}

/// Bauraum mit Raster zeichnen
pub fn bauraum(p: &egui::Painter, r: Rect, a: &Ansicht, g: &Geraet, bild: Option<(egui::TextureId, f32)>) {
    p.rect_filled(r, 0.0, Color32::from_rgb(24, 26, 30));
    let f = Rect::from_two_pos(a.pos(r, P::new(0.0, 0.0)), a.pos(r, P::new(g.feld[0], g.feld[1])));
    p.rect_filled(f, 0.0, Color32::from_rgb(34, 37, 43));
    if let Some((t, k)) = bild {
        p.image(t, f, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE.gamma_multiply(k));
    }
    let mut d = 1.0;
    for k in [1.0, 5.0, 10.0, 50.0, 100.0, 500.0] {
        d = k;
        if k * a.zoom > 14.0 {
            break;
        }
    }
    let l = Color32::from_rgb(48, 53, 63);
    for (n, senk) in [(g.feld[0], true), (g.feld[1], false)] {
        for i in 1..(n / d).ceil() as usize {
            let v = i as f64 * d;
            let (x, y) = if senk { (P::new(v, 0.0), P::new(v, g.feld[1])) } else { (P::new(0.0, v), P::new(g.feld[0], v)) };
            p.line_segment([a.pos(r, x), a.pos(r, y)], Stroke::new(if i % 5 == 0 { 1.0f32 } else { 0.5 }, l));
        }
    }
    p.rect_stroke(f, 0.0, Stroke::new(1.5f32, Color32::from_rgb(120, 128, 142)), StrokeKind::Outside);
    // Nullpunkt vorne links
    let o = a.pos(r, P::new(0.0, 0.0));
    p.line_segment([o, o + Vec2::new(26.0, 0.0)], Stroke::new(2.0f32, ROT));
    p.line_segment([o, o - Vec2::new(0.0, 26.0)], Stroke::new(2.0f32, GRUEN));
    p.text(f.left_bottom() + Vec2::new(0.0, 5.0), Align2::LEFT_TOP, format!("Bauraum {} × {} mm · Raster {} mm", komma(g.feld[0], 0), komma(g.feld[1], 0), d), FontId::proportional(11.5), MUTED);
}

/// fertig gerechnetes Programm
pub struct Fertig {
    pub job: Job,
    pub zeiten: Vec<f32>,
    pub start: P,
}

impl Fertig {
    pub fn neu(job: Job, g: &Geraet) -> Fertig {
        let r = g.ref_punkt();
        let start = P::new(r[0], r[1]);
        Fertig { zeiten: zeit::zeiten(&job.saetze, g, start), job, start }
    }
    pub fn dauer(&self) -> f64 {
        self.zeiten.last().copied().unwrap_or(0.0) as f64
    }
}

type Schluessel = (Projekt, Material, Geraet);

const DAZU: &str = "DXF, SVG, PNG, JPG, Laserprojekt oder G-Code. Mehrere Dateien kommen nebeneinander. Geht auch durch Hineinziehen.";

fn letzter_stand() -> Option<Projekt> {
    datei("laser_letztes.lcam").and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok())
}

/// was gerade im Bauraum angeklickt wird
#[derive(Clone, Copy, PartialEq, Debug)]
enum Zeigen {
    Punkt,
    Kante(Option<P>),
}

/// Projekt in einem Tab, der gerade nicht zu sehen ist
struct Blatt {
    nr: u64,
    p: Projekt,
    sauber: Projekt,
    pfad: Option<PathBuf>,
    undo: Vec<Projekt>,
    redo: Vec<Projekt>,
}

fn name_von(pfad: &Option<PathBuf>, p: &Projekt) -> String {
    pfad.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).or(p.teile.first().map(|t| t.name.clone())).unwrap_or("Laserauftrag".into())
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Griff {
    Schieben,
    /// Ecke 0…3 (Maßstab), 4 = drehen
    Ecke(usize),
    Drehen,
    Rahmen,
}

/// Fenster der Testlaserung
struct TestFenster {
    r: test::Raster,
    wahl: Option<(usize, usize)>,
}

pub struct App {
    pub daten: Daten,
    daten_alt: Daten,
    pub p: Projekt,
    /// zuletzt gespeicherter Stand
    sauber: Projekt,
    pfad: Option<PathBuf>,
    undo: Vec<Projekt>,
    redo: Vec<Projekt>,
    stand: Projekt,
    pub sel: BTreeSet<usize>,
    /// einzelne Konturen eines Teils gewählt
    konturen: Option<(usize, BTreeSet<usize>)>,
    pub modus: Modus,
    pub ansicht: Ansicht,
    griff: Option<(Griff, P, Projekt)>,
    fest: bool,
    ablage: Vec<Teil>,
    rechnet: Option<(Schluessel, Receiver<Option<Fertig>>)>,
    lauf: Arc<AtomicU64>,
    pub fertig: Option<(Schluessel, Arc<Fertig>)>,
    bilder: HashMap<usize, (Arc<Pixel>, super::raster::BildEin, egui::TextureHandle)>,
    pub meldung: Option<(bool, String)>,
    mat_offen: bool,
    mat_wahl: usize,
    test: Option<TestFenster>,
    fuge: Option<[f64; 2]>,
    nachzeichnen: Option<(Box<crate::fraes::bildfenster::Bild>, usize)>,
    last_dir: Option<PathBuf>,
    pub sim: SimUi,
    pub masch: Maschine,
    pub kamera: KameraUi,
    /// Reihenfolge der letzten Sicherung des offenen Projekts
    gemerkt: Projekt,
    pub zu_einstellungen: bool,
    zeigen: Option<Zeigen>,
    blaetter: Vec<Blatt>,
    nr: u64,
    reiter: Option<crate::band::Reiter>,
    /// Mausposition im Bauraum
    zeiger: Option<P>,
    /// Skizze zeichnen gewünscht
    pub skizze_req: bool,
    /// von den Einstellungen zurück in den Laser-Bereich
    pub zur_seite: bool,
}

pub fn knopf(ui: &mut Ui, t: &str, an: bool) -> egui::Response {
    ui.add_enabled(an, egui::Button::new(RichText::new(t).strong().color(if an { theme::ON_ACCENT } else { MUTED })).fill(if an { theme::accent() } else { uikit::BTN }).min_size(Vec2::new(0.0, 28.0)))
}

pub fn titel(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).size(14.5).strong().color(TXT));
}

pub fn zeile(ui: &mut Ui, name: &str, tip: &str, w: egui::DragValue<'_>) -> egui::Response {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(150.0, 25.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_width(150.0);
            lab(ui, name, tip)
        });
        fld(ui, w, false, tip)
    })
    .inner
}

impl App {
    pub fn new() -> Self {
        let daten = Daten::laden();
        // Material und Stärke vom letzten Mal, das Teil selbst holt „Letzter Stand“
        let alt = letzter_stand().unwrap_or_default();
        let p = Projekt { material: alt.material, staerke: alt.staerke, ..Default::default() };
        App {
            daten_alt: daten.clone(),
            daten,
            sauber: p.clone(),
            stand: p.clone(),
            gemerkt: p.clone(),
            p,
            pfad: None,
            undo: Vec::new(),
            redo: Vec::new(),
            sel: BTreeSet::new(),
            konturen: None,
            modus: Modus::Cam,
            ansicht: Ansicht::neu(),
            griff: None,
            fest: true,
            ablage: Vec::new(),
            rechnet: None,
            lauf: Default::default(),
            fertig: None,
            bilder: HashMap::new(),
            meldung: None,
            mat_offen: false,
            mat_wahl: 0,
            test: None,
            fuge: None,
            nachzeichnen: None,
            last_dir: None,
            sim: SimUi::default(),
            masch: Maschine::neu(),
            kamera: KameraUi::default(),
            zu_einstellungen: false,
            zur_seite: false,
            zeigen: None,
            blaetter: Vec::new(),
            nr: uikit::neue_nummer(),
            reiter: None,
            zeiger: None,
            skizze_req: false,
        }
    }

    pub fn g(&self) -> &Geraet {
        &self.daten.geraete[self.daten.aktiv]
    }
    pub fn g_mut(&mut self) -> &mut Geraet {
        let i = self.daten.aktiv;
        &mut self.daten.geraete[i]
    }
    pub fn material(&self) -> Material {
        self.daten.materialien.iter().find(|m| m.name == self.p.material).or(self.daten.materialien.first()).cloned().unwrap_or_default()
    }
    fn material_mut(&mut self) -> Option<&mut Material> {
        let n = self.material().name;
        self.daten.materialien.iter_mut().find(|m| m.name == n)
    }
    pub fn machine_connected(&self) -> bool {
        self.masch.verbunden()
    }

    pub fn backup_entry(&self) -> Option<(String, Vec<u8>, Option<PathBuf>)> {
        if self.p.teile.is_empty() {
            return None;
        }
        let n = self.pfad.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or("Laser.lcam".into());
        Some((n, serde_json::to_vec(&self.p).ok()?, self.pfad.clone()))
    }

    /// alle offenen Projekte für Sicherung und Update
    pub fn backup_entries(&self) -> Vec<(String, Vec<u8>, Option<PathBuf>)> {
        let andere = self.blaetter.iter().filter(|b| !b.p.teile.is_empty()).filter_map(|b| {
            let n = b.pfad.as_ref().and_then(|p| p.file_name()).map_or_else(|| format!("{}.lcam", name_von(&b.pfad, &b.p)), |n| n.to_string_lossy().to_string());
            Some((n, serde_json::to_vec(&b.p).ok()?, b.pfad.clone()))
        });
        self.backup_entry().into_iter().chain(andere).collect()
    }

    /// Projekt nach Update oder Wiederherstellen öffnen
    pub fn reopen(&mut self, kopie: PathBuf, original: Option<PathBuf>) {
        self.laden(vec![kopie]);
        self.pfad = original;
    }

    pub fn beenden(&mut self) {
        self.masch.beenden();
        self.daten.sichern();
        self.merken();
    }

    fn merken(&mut self) {
        if self.p != self.gemerkt && !self.p.teile.is_empty() {
            self.gemerkt = self.p.clone();
            if let Some(f) = datei("laser_letztes.lcam") {
                let _ = std::fs::create_dir_all(f.parent().unwrap());
                let _ = std::fs::write(f, serde_json::to_string(&self.p).unwrap_or_default());
            }
        }
    }

    // ------------------------------------------------------------ Dateien

    fn fehler(&mut self, t: impl Into<String>) {
        self.meldung = Some((false, t.into()));
    }
    fn info(&mut self, t: impl Into<String>) {
        self.meldung = Some((true, t.into()));
    }

    fn laden_dialog(&mut self) {
        use crate::uikit::endungen;
        let mut alle = vec!["dxf", "svg", "lcam", "nc", "gcode", "ngc", "tap"];
        alle.extend(uikit::BILDER);
        let mut d = rfd::FileDialog::new().add_filter("Alle lesbaren Dateien", &endungen(&alle)).add_filter("Zeichnung (DXF, SVG)", &endungen(&["dxf", "svg"])).add_filter("Bild (PNG, JPG)", &endungen(uikit::BILDER)).add_filter("Chiply-Laserprojekt", &endungen(&["lcam"])).add_filter("G-Code", &endungen(&["nc", "gcode", "ngc", "tap"]));
        if let Some(o) = &self.last_dir {
            d = d.set_directory(o);
        }
        if let Some(l) = d.set_title("Dateien laden (mehrere mit Strg oder Umschalt)").pick_files() {
            self.laden(l);
        }
    }

    pub fn laden(&mut self, l: Vec<PathBuf>) {
        let mut fehler = Vec::new();
        for p in l {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            let kurz = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
            let e = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            self.last_dir = p.parent().map(|d| d.to_path_buf());
            let r = match e.as_str() {
                "dxf" | "svg" => std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| {
                    let t = String::from_utf8_lossy(&b).to_string();
                    let raw = if e == "svg" { crate::fraes::svg::parse_svg(&t, 0.01).map(|r| r.0) } else { crate::fraes::dxf::parse_dxf(&t, 0.01) }?;
                    // Einzelstücke zu geschlossenen Zügen verbinden
                    let raw: Vec<_> = crate::fraes::model::build_contours(raw, 0.02).into_iter().map(|c| crate::fraes::dxf::RawPath { pts: c.pts, closed: c.closed, circle: c.circle }).collect();
                    Teil::vektor(&kurz, raw, Art::Schneiden).ok_or_else(|| "keine Konturen gefunden".to_string())
                }).map(|t| self.dazu(t)),
                "lcam" => std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Projekt>(&t).map_err(|_| "Das ist kein Chiply-Laserprojekt".to_string())).map(|q| {
                    // Projekt kommt in einen eigenen Tab
                    if !self.p.teile.is_empty() {
                        self.blatt_neu();
                    }
                    self.p = q.clone();
                    self.sauber = q;
                    self.pfad = Some(p.clone());
                    self.sel.clear();
                    self.konturen = None;
                    self.ansicht.passt = false;
                    if !self.daten.materialien.iter().any(|m| m.name == self.p.material) {
                        fehler.push(format!("{name}: Das Material „{}“ gibt es hier nicht, bitte neu wählen", self.p.material));
                    }
                }),
                "nc" | "gcode" | "ngc" | "tap" => std::fs::read(&p).map_err(|e| e.to_string()).map(|b| {
                    self.masch.prog = Some(Prog::datei(&kurz, String::from_utf8_lossy(&b).to_string(), self.g()));
                    self.modus = Modus::Geraet;
                }),
                "heic" => Err("HEIC-Fotos kann Chiply nicht lesen. Bitte als JPG oder PNG speichern".into()),
                "step" | "stp" | "stl" => Err("3D-Teile lassen sich nicht direkt lasern. Im Fräsen öffnen und als DXF speichern".into()),
                e if uikit::BILDER.contains(&e) => crate::fraes::bild::laden(&p).map(|g| {
                    let br = (self.g().feld[0] * 0.5).min(100.0).min(self.g().feld[1] * 0.5 * g.w as f64 / g.h.max(1) as f64);
                    self.dazu(Teil::bild(&kurz, Pixel { w: g.w, h: g.h, v: g.v }, br));
                }),
                _ => Err("Diese Dateiart kennt der Laser-Bereich nicht".into()),
            };
            if let Err(e) = r {
                fehler.push(format!("{name}: {e}"));
            }
        }
        if !fehler.is_empty() {
            self.fehler(fehler.join("\n"));
        }
    }

    /// Teil dazu: freie Stelle vorne links suchen
    fn dazu(&mut self, mut t: Teil) {
        let r = t.rahmen();
        let (w, h) = (r.max.x - r.min.x, r.max.y - r.min.y);
        let f = self.g().feld;
        let belegt: Vec<BBox> = self.p.teile.iter().map(|t| t.rahmen()).collect();
        let mut ort = P::new(5.0f64.min((f[0] - w).max(0.0)), 5.0f64.min((f[1] - h).max(0.0)));
        'suche: for j in 0..40 {
            for i in 0..60 {
                let q = P::new(5.0 + i as f64 * 5.0, 5.0 + j as f64 * 5.0);
                if q.x + w > f[0] || q.y + h > f[1] {
                    continue;
                }
                if belegt.iter().all(|b| q.x > b.max.x + 2.0 || q.x + w < b.min.x - 2.0 || q.y > b.max.y + 2.0 || q.y + h < b.min.y - 2.0) {
                    ort = q;
                    break 'suche;
                }
            }
        }
        t.mitte = t.mitte.add(ort.sub(r.min));
        if w > f[0] + 1e-6 || h > f[1] + 1e-6 {
            self.info(format!("{} ist mit {} × {} mm größer als der Bauraum. Rechts lässt sich die Größe ändern.", t.name, komma(w, 1), komma(h, 1)));
        }
        self.p.teile.push(t);
        self.sel = [self.p.teile.len() - 1].into();
        self.konturen = None;
        self.modus = Modus::Cam;
    }

    fn speichern(&mut self, unter: bool) {
        let ziel = if unter { None } else { self.pfad.clone() }.or_else(|| {
            let mut d = rfd::FileDialog::new().add_filter("Chiply-Laserprojekt", &["lcam"]).set_file_name(format!("{}.lcam", self.name()));
            if let Some(o) = &self.last_dir {
                d = d.set_directory(o);
            }
            d.save_file()
        });
        if let Some(p) = ziel {
            match serde_json::to_string(&self.p).map_err(|e| e.to_string()).and_then(|t| std::fs::write(&p, t).map_err(|e| e.to_string())) {
                Ok(()) => {
                    self.sauber = self.p.clone();
                    self.info(format!("Gespeichert: {}", p.display()));
                    self.pfad = Some(p);
                }
                Err(e) => self.fehler(format!("Speichern fehlgeschlagen: {e}")),
            }
        }
    }

    pub fn name(&self) -> String {
        name_von(&self.pfad, &self.p)
    }

    fn gcode_speichern(&mut self) {
        let Some((_, f)) = &self.fertig else { return };
        if let Some(e) = f.job.fehler.first() {
            let e = e.clone();
            return self.fehler(e);
        }
        let code = f.job.gcode(self.g(), &self.name());
        let mut d = rfd::FileDialog::new().add_filter("G-Code", &["nc", "gcode"]).set_file_name(format!("{}.nc", self.name()));
        if let Some(o) = &self.last_dir {
            d = d.set_directory(o);
        }
        if let Some(p) = d.save_file() {
            match std::fs::write(&p, code) {
                Ok(()) => self.info(format!("Gespeichert: {}. Zum Lasern muss am Board der Lasermodus an sein ($32=1).", p.display())),
                Err(e) => self.fehler(format!("Speichern fehlgeschlagen: {e}")),
            }
        }
    }

    // ------------------------------------------------------------ Rechnen

    fn rechnen(&mut self, ctx: &egui::Context) {
        if let Some((k, rx)) = &self.rechnet {
            if let Ok(f) = rx.try_recv() {
                if let Some(f) = f {
                    self.fertig = Some((k.clone(), Arc::new(f)));
                    self.sim.neu();
                }
                self.rechnet = None;
            }
        }
        let jetzt = (self.p.clone(), self.material(), self.g().clone());
        let bekannt = self.fertig.as_ref().map_or(false, |f| f.0 == jetzt) || self.rechnet.as_ref().map_or(false, |r| r.0 == jetzt);
        if !bekannt && self.griff.is_none() {
            // alte Rechnung abbrechen
            let nr = self.lauf.fetch_add(1, Ordering::Relaxed) + 1;
            let lauf = self.lauf.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let k = jetzt.clone();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let weiter = || lauf.load(Ordering::Relaxed) == nr;
                let (p, m, g) = &jetzt;
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.job(m, g, &weiter).map(|j| Fertig::neu(j, g))));
                let _ = tx.send(r.unwrap_or_else(|_| Some(Fertig::neu(Job { fehler: vec!["Beim Rechnen ist ein Fehler aufgetreten.".into()], ..Default::default() }, g))));
                ctx2.request_repaint();
            });
            self.rechnet = Some((k, rx));
        }
        if self.rechnet.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }

    /// Programm zum aktuellen Stand, wenn es fertig ist
    pub fn aktuell(&self) -> Option<Arc<Fertig>> {
        if self.rechnet.is_some() { None } else { self.fertig.as_ref().map(|f| f.1.clone()) }
    }

    /// Projekt an die Maschine geben
    fn an_maschine(&mut self) {
        let Some(f) = self.aktuell() else { return };
        let anker = f.job.rahmen().filter(|_| self.p.start != Start::Feld).map(|r| self.p.anker(&r));
        self.masch.prog = Some(Prog::job(&self.name(), f, anker));
        self.modus = Modus::Geraet;
    }

    /// läuft weiter, wenn eine andere Seite offen ist
    pub fn nebenher(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.pointer.any_down()) && self.daten != self.daten_alt {
            self.daten.geraete.iter_mut().for_each(Geraet::ordnen);
            self.daten_alt = self.daten.clone();
            self.daten.sichern();
        }
        // Kopf und Dauerfeuer nie unbeaufsichtigt weiterlaufen lassen
        let m = std::mem::replace(&mut self.modus, Modus::Cam);
        self.masch_hintergrund(ctx);
        self.modus = m;
        if self.kamera.offen() {
            self.kamera.bild_holen(ctx, &self.daten.geraete[self.daten.aktiv], false);
            self.kamera_fenster(ctx);
        }
        self.meldung_zeigen(ctx);
    }

    pub fn pruefjob(&mut self, name: &str, j: Job) {
        if let Some(e) = j.fehler.first() {
            let e = e.clone();
            return self.fehler(e);
        }
        let f = Arc::new(Fertig::neu(j, self.g()));
        self.masch.prog = Some(Prog::job(name, f, None));
        self.modus = Modus::Geraet;
        self.zur_seite = true;
    }

    /// Tischhöhe für Tests auf dem gewählten Material
    pub fn tisch_z(&self, schneiden: bool) -> Option<f64> {
        self.g().tisch_fuer(self.p.staerke, schneiden)
    }

    // ------------------------------------------------------------ Bild

    pub fn update(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.laden(dropped);
        }
        self.tasten(ctx);
        // Rückgängig: Stand nach jeder abgeschlossenen Änderung merken
        if self.p != self.stand && self.griff.is_none() && !ctx.input(|i| i.pointer.any_down()) {
            self.undo.push(std::mem::replace(&mut self.stand, self.p.clone()));
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        if !ctx.input(|i| i.pointer.any_down()) {
            if self.daten != self.daten_alt {
                self.daten.geraete.iter_mut().for_each(Geraet::ordnen);
                self.daten_alt = self.daten.clone();
                self.daten.sichern();
            }
            if ctx.input(|i| i.time) as u64 % 5 == 0 {
                self.merken();
            }
        }
        self.rechnen(ctx);
        let live = self.modus == Modus::Geraet && self.g().kamera.live;
        self.kamera.bild_holen(ctx, &self.daten.geraete[self.daten.aktiv], live);
        self.band(ctx);
        match self.modus {
            Modus::Cam => self.cam(ctx),
            Modus::Sim => {
                let f = self.fertig.as_ref().map(|f| f.1.clone());
                let g = self.g().clone();
                let rechnet = self.rechnet.is_some();
                self.sim.zeigen(ctx, f, &g, rechnet);
            }
            Modus::Geraet => self.geraet_seite(ctx),
        }
        self.masch_hintergrund(ctx);
        self.fenster(ctx);
    }

    fn tasten(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.modus != Modus::Cam || self.nachzeichnen.is_some() {
            return;
        }
        let treffer = |k: Key, um: bool| ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.command && modifiers.shift == um)));
        if treffer(Key::Z, false) {
            self.zurueck();
        }
        if treffer(Key::Y, false) || treffer(Key::Z, true) {
            self.vor();
        }
        if treffer(Key::A, false) {
            self.sel = (0..self.p.teile.len()).collect();
            self.konturen = None;
        }
        if treffer(Key::S, false) {
            self.speichern(false);
        }
        if treffer(Key::D, false) {
            self.verdoppeln();
        }
        let (kop, ein) = ctx.input(|i| (i.events.iter().any(|e| matches!(e, egui::Event::Copy)), i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))));
        if (kop || treffer(Key::C, false)) && !self.sel.is_empty() {
            self.ablage = self.sel.iter().map(|i| self.p.teile[*i].clone()).collect();
        }
        if (ein || treffer(Key::V, false)) && !self.ablage.is_empty() {
            for t in self.ablage.clone() {
                self.dazu(t);
            }
        }
        let (weg, esc, f, um) = ctx.input(|i| (i.key_pressed(Key::Delete), i.key_pressed(Key::Escape), i.key_pressed(Key::F), i.modifiers.shift));
        if weg {
            self.loeschen();
        }
        if esc && self.zeigen.take().is_none() {
            if self.konturen.take().is_none() {
                self.sel.clear();
            }
        }
        if f {
            self.ansicht.passt = false;
        }
        let schritt = if um { 10.0 } else { 1.0 };
        let mut d = P::new(0.0, 0.0);
        ctx.input(|i| {
            for (k, q) in [(Key::ArrowLeft, P::new(-1.0, 0.0)), (Key::ArrowRight, P::new(1.0, 0.0)), (Key::ArrowUp, P::new(0.0, 1.0)), (Key::ArrowDown, P::new(0.0, -1.0))] {
                if i.key_pressed(k) {
                    d = d.add(q.mul(schritt));
                }
            }
        });
        if d.len() > 0.0 {
            for i in &self.sel {
                self.p.teile[*i].mitte = self.p.teile[*i].mitte.add(d);
            }
        }
    }

    fn zurueck(&mut self) {
        if let Some(v) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.p, v));
            self.nach_wechsel();
        }
    }
    fn vor(&mut self) {
        if let Some(v) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.p, v));
            self.nach_wechsel();
        }
    }
    fn nach_wechsel(&mut self) {
        self.stand = self.p.clone();
        let n = self.p.teile.len();
        self.sel.retain(|i| *i < n);
        self.konturen = None;
    }

    fn loeschen(&mut self) {
        if let Some((t, k)) = self.konturen.take() {
            if let Some(Inhalt::Vektor(b)) = self.p.teile.get_mut(t).map(|t| &mut t.inhalt) {
                let mut i = 0;
                b.retain(|_| {
                    i += 1;
                    !k.contains(&(i - 1))
                });
                if !b.is_empty() {
                    return;
                }
            }
            self.sel = [t].into();
        }
        for i in std::mem::take(&mut self.sel).into_iter().rev() {
            self.p.teile.remove(i);
        }
    }

    fn verdoppeln(&mut self) {
        let l: Vec<Teil> = self.sel.iter().map(|i| self.p.teile[*i].clone()).collect();
        for t in l {
            self.dazu(t);
        }
    }

    fn art_setzen(&mut self, a: Art) {
        if let Some((t, k)) = &self.konturen {
            if let Some(Inhalt::Vektor(b)) = self.p.teile.get_mut(*t).map(|t| &mut t.inhalt) {
                for i in k {
                    b[*i].art = a;
                }
            }
            return;
        }
        for i in &self.sel {
            if let Inhalt::Vektor(b) = &mut self.p.teile[*i].inhalt {
                b.iter_mut().for_each(|b| b.art = a);
            }
        }
    }

    /// Art der Auswahl, wenn sie einheitlich ist
    fn art_jetzt(&self) -> Option<Art> {
        let mut l: Vec<Art> = Vec::new();
        if let Some((t, k)) = &self.konturen {
            if let Some(Inhalt::Vektor(b)) = self.p.teile.get(*t).map(|t| &t.inhalt) {
                l.extend(k.iter().filter_map(|i| b.get(*i)).map(|b| b.art));
            }
        } else {
            for i in &self.sel {
                if let Inhalt::Vektor(b) = &self.p.teile[*i].inhalt {
                    l.extend(b.iter().map(|b| b.art));
                }
            }
        }
        let a = *l.first()?;
        l.iter().all(|b| *b == a).then_some(a)
    }

    fn vektor_gewaehlt(&self) -> bool {
        self.konturen.is_some() || self.sel.iter().any(|i| matches!(self.p.teile[*i].inhalt, Inhalt::Vektor(_)))
    }

    /// Menüband oben
    fn band(&mut self, ctx: &egui::Context) {
        use crate::band::{gross, gruppe, klein, leiste, stapel, verbindung, Reiter};
        let seite = |m: Modus| match m { Modus::Cam => Reiter::Cam, Modus::Sim => Reiter::Simulation, Modus::Geraet => Reiter::Maschine };
        let vorher = seite(self.modus);
        let jetzt = self.reiter.unwrap_or(vorher);
        let (mut undo, mut redo, mut fit) = (false, false, false);
        let (hu, hr) = (!self.undo.is_empty(), !self.redo.is_empty());
        let (c, t) = self.masch.kurz();
        crate::band::bereich("Laser");
        let neu = leiste(ctx, jetzt, |ui| {
            verbindung(ui, c, &t);
            ui.add_space(6.0);
            fit = tbtn(ui, Icon::Fit, "", false, true).on_hover_text("Alles ins Bild holen (F)").clicked();
            ui.add_space(6.0);
            redo = tbtn(ui, Icon::Redo, "", false, hr).on_hover_text("Wiederholen (Strg+Y)").clicked();
            undo = tbtn(ui, Icon::Undo, "", false, hu).on_hover_text("Rückgängig (Strg+Z)").clicked();
        }, |ui| match jetzt {
            Reiter::Datei => {
                gruppe(ui, "Zeichnung", |ui| {
                    if gross(ui, Icon::FilePlus, "Hinzufügen", DAZU, false, true) {
                        self.laden_dialog();
                    }
                });
                gruppe(ui, "Projekt", |ui| {
                    if gross(ui, Icon::Dxf, "Projekt\nöffnen", "Chiply-Laserprojekt (.lcam)", false, true) {
                        let mut d = rfd::FileDialog::new().add_filter("Chiply-Laserprojekt", &["lcam"]);
                        if let Some(o) = &self.last_dir {
                            d = d.set_directory(o);
                        }
                        if let Some(p) = d.pick_file() {
                            self.laden(vec![p]);
                        }
                    }
                    if gross(ui, Icon::Save, "Projekt\nspeichern", "Teile, Material und Einstellungen in eine Datei (Strg+S)", false, true) {
                        self.speichern(false);
                    }
                    stapel(ui, |ui| {
                        if klein(ui, Icon::Save, "Speichern unter…", "Unter neuem Namen speichern", false, true) {
                            self.speichern(true);
                        }
                        if klein(ui, Icon::Undo, "Letzter Stand", "Automatisch gesicherten Stand öffnen, z. B. nach einem Absturz", false, true) {
                            match letzter_stand().filter(|p| !p.teile.is_empty()) {
                                Some(q) => {
                                    if !self.p.teile.is_empty() {
                                        self.blatt_neu();
                                    }
                                    self.p = q;
                                    self.ansicht.passt = false;
                                }
                                None => self.info("Kein automatisch gespeicherter Stand vorhanden"),
                            }
                        }
                    });
                });
                self.band_gcode(ui);
                gruppe(ui, "Programm", |ui| stapel(ui, |ui| {
                    if klein(ui, Icon::Cancel, "Beenden", "", false, true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }));
            }
            Reiter::Skizze => {
                gruppe(ui, "Skizze", |ui| {
                    if gross(ui, Icon::Sketch, "Zeichnen", "Teil selbst zeichnen. Mit „In CAM übernehmen“ kommt es in den Bauraum.", false, true) {
                        self.skizze_req = true;
                    }
                });
                self.band_teil(ui);
            }
            Reiter::Cam => self.band_cam(ui),
            Reiter::Simulation => {
                let ende = self.fertig.as_ref().map_or(0.0, |f| f.1.dauer());
                self.sim.band(ui, ende);
                self.band_ansicht(ui);
            }
            Reiter::Maschine => {
                let da = self.bereit();
                gruppe(ui, "Programm", |ui| {
                    if gross(ui, Icon::Control, "Aus dem CAM\nladen", "Das jetzige Laserprogramm an die Maschine geben. Gestartet wird erst rechts.", false, da) {
                        self.an_maschine();
                    }
                    if gross(ui, Icon::GCode, "Datei\nladen", "Fertigen G-Code aus einer Datei laden", false, true) {
                        self.gcode_laden();
                    }
                });
                self.band_laser(ui);
                gruppe(ui, "Einrichten", |ui| {
                    if gross(ui, Icon::Fit, "Brennpunkt-\nTest", "Nummerierte Linien in verschiedenen Höhen lasern, die dünnste ist der Brennpunkt", false, true) {
                        self.fokus_start();
                    }
                    if gross(ui, Icon::Flip, "Spiegel\neinstellen", "Schritt für Schritt: Der Kopf fährt an die Prüfstellen, du löst dort einen Puls aus und siehst, welcher Spiegel zu drehen ist", self.masch.spiegel_offen(), true) {
                        self.spiegel_start();
                    }
                    if gross(ui, Icon::Gear, "Laser\neinstellen", "Bauraum, Geschwindigkeiten, Endschalter, Leistung, Tisch, Kamera", false, true) {
                        self.zu_einstellungen = true;
                    }
                });
                self.band_ansicht(ui);
            }
            Reiter::Ansicht => {
                self.band_ansicht(ui);
                crate::band::layout_gruppe(ui);
            }
        });
        if undo {
            self.zurueck();
        }
        if redo {
            self.vor();
        }
        if fit {
            self.einpassen();
        }
        match neu {
            Some(r) if r.nur_band() => {
                self.reiter = Some(r);
                if r == Reiter::Skizze {
                    self.modus = Modus::Cam;
                }
            }
            Some(r) => {
                self.reiter = None;
                self.modus = match r { Reiter::Simulation => Modus::Sim, Reiter::Maschine => Modus::Geraet, _ => Modus::Cam };
            }
            None => {
                if seite(self.modus) != vorher {
                    self.reiter = None;
                }
            }
        }
    }

    fn einpassen(&mut self) {
        self.ansicht.passt = false;
        self.sim.ansicht.passt = false;
        self.masch.ansicht.passt = false;
    }

    /// Programm gerechnet und ohne Fehler?
    fn bereit(&self) -> bool {
        self.aktuell().map_or(false, |f| f.job.fehler.is_empty() && f.job.wege().is_some())
    }

    fn band_ansicht(&mut self, ui: &mut Ui) {
        use crate::band::{gross, gruppe};
        gruppe(ui, "Ansicht", |ui| {
            if gross(ui, Icon::Fit, "Einpassen", "Alles ins Bild holen (F)", false, true) {
                self.einpassen();
            }
            let da = self.g().kamera.kalib.is_some();
            let an = self.g().kamera.an && da;
            if gross(ui, Icon::Camera, "Kamera", if da { "Draufsicht der Webcam im Bauraum zeigen" } else { "Zuerst in den Laser-Einstellungen eine Webcam einmessen" }, an, da) {
                self.g_mut().kamera.an = !an;
            }
            if self.modus == Modus::Geraet {
                let k = &self.g().kamera;
                let (da, an) = (!k.name.is_empty(), k.live);
                if gross(ui, Icon::Play, "Live-\nBild", if da { "Bild der Webcam in einem eigenen Fenster zeigen, auch ohne Einmessen" } else { "Zuerst in den Laser-Einstellungen eine Webcam wählen" }, an && da, da) {
                    self.g_mut().kamera.live = !an;
                }
            }
        });
    }

    fn band_gcode(&mut self, ui: &mut Ui) {
        use crate::band::{gross, gruppe};
        let da = self.bereit();
        gruppe(ui, "G-Code", |ui| {
            if gross(ui, Icon::GCode, "Speichern", "G-Code in eine Datei speichern", false, da) {
                self.gcode_speichern();
            }
            if gross(ui, Icon::Control, "An\nMaschine", "Programm an den Laser geben. Gestartet wird erst dort.", false, da) {
                self.an_maschine();
            }
        });
    }

    fn band_teil(&mut self, ui: &mut Ui) {
        use crate::band::{gross, gruppe};
        let da = !self.sel.is_empty();
        gruppe(ui, "Teil", |ui| {
            if gross(ui, Icon::Layers, "Verdoppeln", "Auswahl noch einmal daneben setzen (Strg+D)", false, da) {
                self.verdoppeln();
            }
            if gross(ui, Icon::Trash, "Löschen", "Auswahl löschen (Entf)", false, da) {
                self.loeschen();
            }
        });
    }

    fn band_cam(&mut self, ui: &mut Ui) {
        use crate::band::{gross, gruppe};
        gruppe(ui, "Dateien", |ui| {
            if gross(ui, Icon::FilePlus, "Hinzufügen", DAZU, false, true) {
                self.laden_dialog();
            }
        });
        gruppe(ui, "Material", |ui| {
            if gross(ui, Icon::Layers, "Material-\nliste", "Leistung und Geschwindigkeit je Material und Stärke", self.mat_offen, true) {
                self.mat_offen = !self.mat_offen;
                self.mat_wahl = self.daten.materialien.iter().position(|m| m.name == self.material().name).unwrap_or(0);
            }
            if gross(ui, Icon::Grid, "Test-\nlaserung", "Raster mit verschiedenen Leistungen und Geschwindigkeiten. Danach das beste Feld anklicken.", self.test.is_some(), true) {
                self.test = if self.test.is_some() { None } else { Some(TestFenster { r: test::Raster::neu(TestArt::Schneiden, &self.material(), self.p.staerke, self.g()), wahl: None }) };
            }
            if gross(ui, Icon::Width, "Schnittfuge\nmessen", "Breite der Schnittfuge ausmessen, damit Teile maßhaltig werden", self.fuge.is_some(), true) {
                self.fuge = if self.fuge.is_some() { None } else { Some([20.0, 0.0]) };
            }
        });
        let (da, jetzt) = (self.vektor_gewaehlt(), self.art_jetzt());
        gruppe(ui, "Bearbeitung", |ui| {
            for (a, i, t, tip) in [
                (Art::Schneiden, Icon::Skip, "Schneiden", "Auswahl ausschneiden. Doppelklick auf eine Linie wählt einzelne Konturen."),
                (Art::Linie, Icon::Pen, "Linie\ngravieren", "Auswahl als Linie gravieren"),
                (Art::Flaeche, Icon::Pocket, "Fläche\ngravieren", "Geschlossene Konturen ausgefüllt gravieren"),
                (Art::Aus, Icon::Cancel, "Nicht\nlasern", "Auswahl auslassen"),
            ] {
                if gross(ui, i, t, tip, da && jetzt == Some(a), da) {
                    self.art_setzen(a);
                }
            }
        });
        let bild = self.sel.iter().copied().find(|i| matches!(self.p.teile[*i].inhalt, Inhalt::Bild { .. }));
        gruppe(ui, "Bild", |ui| {
            if gross(ui, Icon::Engrave, "Linien\ndaraus", "Aus einer gezeichneten Vorlage wird je Strich eine Linie zum Schneiden oder Gravieren", false, bild.is_some()) {
                self.nachzeichnen_start(bild.unwrap());
            }
        });
        gruppe(ui, "Werkstück", |ui| {
            let z = self.zeigen;
            if gross(ui, Icon::Zero, "Null-\npunkt", "Einen Punkt im Bauraum oder Kamerabild anklicken, dorthin wandert die Ecke vorne links von allen Teilen", z == Some(Zeigen::Punkt), !self.p.teile.is_empty()) {
                self.zeigen = if z == Some(Zeigen::Punkt) { None } else { Some(Zeigen::Punkt) };
            }
            if gross(ui, Icon::Tangent, "Schief\nausrichten", "Ecke des Werkstücks und einen zweiten Punkt auf seiner Kante anklicken. Alle Teile drehen und schieben sich passend dazu.", matches!(z, Some(Zeigen::Kante(_))), !self.p.teile.is_empty()) {
                self.zeigen = if matches!(z, Some(Zeigen::Kante(_))) { None } else { Some(Zeigen::Kante(None)) };
            }
        });
        self.band_teil(ui);
        self.band_gcode(ui);
    }

    /// Skizze als neues Teil in den Bauraum
    pub fn skizze_nehmen(&mut self, sk: &crate::sketch::Sketch) {
        let raw: Vec<_> = crate::fraes::model::contours_from_sketch(sk).into_iter().map(|c| crate::fraes::dxf::RawPath { pts: c.pts, closed: c.closed, circle: c.circle }).collect();
        match Teil::vektor("Skizze", raw, Art::Schneiden) {
            Some(t) => self.dazu(t),
            None => self.fehler("Die Skizze ist leer."),
        }
        self.reiter = None;
    }

    // ------------------------------------------------------------ Tabs

    pub fn blatt_liste(&mut self) -> Vec<uikit::BlattInfo> {
        let mut l: Vec<uikit::BlattInfo> = self.blaetter.iter().map(|b| uikit::BlattInfo { nr: b.nr, name: name_von(&b.pfad, &b.p), leer: b.p.teile.is_empty(), aktiv: false }).collect();
        l.push(uikit::BlattInfo { nr: self.nr, name: self.name(), leer: self.p.teile.is_empty(), aktiv: true });
        l.sort_by_key(|b| b.nr);
        l
    }

    /// das sichtbare Projekt ablegen und ein anderes hernehmen
    fn blatt_tausch(&mut self, b: Blatt) -> Blatt {
        self.griff = None;
        self.zeigen = None;
        self.sel.clear();
        self.konturen = None;
        self.test = None;
        self.fuge = None;
        self.nachzeichnen = None;
        self.reiter = None;
        if self.modus == Modus::Sim {
            self.modus = Modus::Cam;
        }
        self.ansicht.passt = false;
        self.stand = b.p.clone();
        Blatt {
            nr: std::mem::replace(&mut self.nr, b.nr),
            p: std::mem::replace(&mut self.p, b.p),
            sauber: std::mem::replace(&mut self.sauber, b.sauber),
            pfad: std::mem::replace(&mut self.pfad, b.pfad),
            undo: std::mem::replace(&mut self.undo, b.undo),
            redo: std::mem::replace(&mut self.redo, b.redo),
        }
    }

    pub fn blatt_zeigen(&mut self, nr: u64) -> bool {
        if nr == self.nr {
            return true;
        }
        let Some(i) = self.blaetter.iter().position(|b| b.nr == nr) else { return false };
        let b = self.blaetter.remove(i);
        let alt = self.blatt_tausch(b);
        self.blaetter.push(alt);
        true
    }

    pub fn blatt_neu(&mut self) {
        let b = self.blatt_leer();
        let alt = self.blatt_tausch(b);
        self.blaetter.push(alt);
        self.modus = Modus::Cam;
    }

    fn blatt_leer(&self) -> Blatt {
        // Material und Stärke bleiben, meist geht es damit weiter
        let p = Projekt { material: self.p.material.clone(), staerke: self.p.staerke, ..Default::default() };
        Blatt { nr: uikit::neue_nummer(), sauber: p.clone(), p, pfad: None, undo: Vec::new(), redo: Vec::new() }
    }

    pub fn blatt_schliessen(&mut self, nr: u64) -> bool {
        if nr == self.nr {
            let b = self.blaetter.pop().unwrap_or_else(|| self.blatt_leer());
            self.blatt_tausch(b);
        } else {
            self.blaetter.retain(|b| b.nr != nr);
        }
        self.merken();
        true
    }

    // ------------------------------------------------------------ CAM

    fn cam(&mut self, ctx: &egui::Context) {
        self.fusszeile(ctx);
        crate::band::baum(ctx, "laser_baum", |ui| self.baum(ui));
        crate::band::rechts(ctx, "laser_rechts", 330.0, |ui| self.rechts(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(24, 26, 30))).show(ctx, |ui| {
            let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
            let rect = resp.rect;
            if !self.ansicht.passt {
                let g = self.g().feld;
                let mut b = BBox::empty();
                b.add(P::new(0.0, 0.0));
                b.add(P::new(g[0], g[1]));
                self.ansicht.einpassen(b, rect, [24.0, 24.0, 24.0, 40.0]);
            }
            self.ansicht.bedienen(ui, &resp, rect);
            self.zeiger = resp.hover_pos().map(|m| self.ansicht.feld(rect, m));
            self.maus(ui, &resp, rect);
            let g = self.g().clone();
            bauraum(&painter, rect, &self.ansicht, &g, self.kamera.draufsicht(&g));
            self.zeichnen(ctx, &painter, rect);
            self.lage_zeichnen(&painter, rect);
            let t = match self.zeigen {
                Some(Zeigen::Punkt) => "Nullpunkt anklicken: Dorthin kommt die Ecke vorne links",
                Some(Zeigen::Kante(None)) => "Vordere linke Ecke des Werkstücks anklicken",
                Some(Zeigen::Kante(Some(_))) => "Weit entfernten Punkt auf derselben Kante anklicken",
                None => "",
            };
            if !t.is_empty() {
                crate::band::hinweis(ctx, "laser_zeigen", rect, |ui| {
                    ui.label(RichText::new(format!("{t}  ·  Rad zoomt, Esc bricht ab")).size(14.0).color(theme::ON_ACCENT));
                });
            }
            if self.p.teile.is_empty() {
                let c = self.ansicht.pos(rect, P::new(g.feld[0] / 2.0, g.feld[1] / 2.0));
                painter.text(c, Align2::CENTER_CENTER, "Zeichnung (DXF, SVG) oder Bild (PNG, JPG) laden oder hier hineinziehen", FontId::proportional(17.0), MUTED);
            }
        });
    }

    fn textur(&mut self, ctx: &egui::Context, i: usize) -> Option<egui::TextureId> {
        let Inhalt::Bild { px, ein } = &self.p.teile.get(i)?.inhalt else { return None };
        if let Some((a, e, t)) = self.bilder.get(&i) {
            if Arc::ptr_eq(a, px) && e == ein {
                return Some(t.id());
            }
        }
        // so, wie es gelasert wird: Dunkelheit als Deckkraft
        let tab = super::raster::tabelle(ein);
        let k = (px.w.max(px.h) as f64 / 1600.0).max(1.0);
        let (w, h) = ((px.w as f64 / k) as usize, (px.h as f64 / k) as usize);
        let sw = ein.art == BildArt::SchwarzWeiss;
        let s = 1.0 - ein.schwelle as f32 / 255.0;
        let v: Vec<Color32> = (0..w * h).map(|n| {
            let d = tab[px.v[((n / w) as f64 * k) as usize * px.w + ((n % w) as f64 * k) as usize] as usize];
            let d = if sw { (d > s + 0.002) as u8 as f32 } else { d };
            Color32::from_rgba_unmultiplied(196, 140, 84, (d * 255.0) as u8)
        }).collect();
        let t = ctx.load_texture(format!("laser_bild_{i}"), egui::ColorImage::new([w, h], v), egui::TextureOptions::LINEAR);
        let id = t.id();
        self.bilder.insert(i, (px.clone(), *ein, t));
        Some(id)
    }

    fn zeichnen(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) {
        for i in 0..self.p.teile.len() {
            let tex = self.textur(ctx, i);
            let t = &self.p.teile[i];
            let a = &self.ansicht;
            if let Some(id) = tex {
                let e = t.ecken().map(|q| a.pos(rect, q));
                let mut m = egui::Mesh::with_texture(id);
                for (q, uv) in e.iter().zip([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]) {
                    m.vertices.push(egui::epaint::Vertex { pos: *q, uv: Pos2::new(uv[0], uv[1]), color: Color32::WHITE });
                }
                m.indices = vec![0, 1, 2, 0, 2, 3];
                painter.add(Shape::mesh(m));
                painter.add(Shape::closed_line(e.to_vec(), Stroke::new(1.0f32, MUTED)));
            }
            if let Inhalt::Vektor(b) = &t.inhalt {
                let einzeln = self.konturen.as_ref().filter(|k| k.0 == i).map(|k| &k.1);
                for (k, b) in b.iter().enumerate() {
                    let q: Vec<Pos2> = b.pts.iter().map(|q| a.pos(rect, t.welt(*q))).collect();
                    let c = if t.aus { art_farbe(Art::Aus) } else { art_farbe(b.art) };
                    let dick = if einzeln.map_or(false, |e| e.contains(&k)) { 3.6f32 } else { 1.6 };
                    let c = if einzeln.is_some() && dick < 2.0 { c.gamma_multiply(0.55) } else { c };
                    zug(painter, q, b.zu, Stroke::new(dick, c));
                }
            }
        }
        // gefüllte Flächen: ein paar Zeilen andeuten
        for t in &self.p.teile {
            if let Inhalt::Vektor(b) = &t.inhalt {
                let l: Vec<Vec<P>> = b.iter().filter(|b| b.zu && b.art == Art::Flaeche).map(|b| b.pts.iter().map(|q| t.welt(*q)).collect()).collect();
                if !l.is_empty() {
                    let d = (4.0 / self.ansicht.zoom).max(0.3);
                    let mut s = Vec::new();
                    for z in super::raster::fuellen(&l, d, 1.0) {
                        for (x0, x1, _) in z.stuecke {
                            s.push(Shape::line_segment([self.ansicht.pos(rect, P::new(x0, z.y)), self.ansicht.pos(rect, P::new(x1, z.y))], Stroke::new(1.0f32, GRUEN.gamma_multiply(0.55))));
                        }
                    }
                    painter.extend(s);
                }
            }
        }
        // Auswahl
        let acc = theme::accent();
        for i in &self.sel {
            let e = self.p.teile[*i].ecken().map(|q| self.ansicht.pos(rect, q));
            painter.add(Shape::closed_line(e.to_vec(), Stroke::new(1.5f32, acc)));
        }
        if let (1, None) = (self.sel.len(), &self.konturen) {
            for (_, q) in self.griffe(rect) {
                painter.circle(q, 5.5, theme::ON_ACCENT, Stroke::new(1.5f32, acc));
            }
        }
        if let Some((Griff::Rahmen, a, _)) = &self.griff {
            if let Some(m) = ctx.pointer_latest_pos() {
                let r = Rect::from_two_pos(self.ansicht.pos(rect, *a), m);
                painter.rect(r, 0.0, acc.gamma_multiply(0.12), Stroke::new(1.0f32, acc), StrokeKind::Inside);
            }
        }
    }

    fn griffe(&self, rect: Rect) -> Vec<(Griff, Pos2)> {
        let Some(t) = self.sel.iter().next().and_then(|i| self.p.teile.get(*i)) else { return Vec::new() };
        let e = t.ecken().map(|q| self.ansicht.pos(rect, q));
        let mut v: Vec<(Griff, Pos2)> = e.iter().enumerate().map(|(i, q)| (Griff::Ecke(i), *q)).collect();
        // Drehen: über der oberen Kante
        let (o, m) = (e[2] + (e[3] - e[2]) * 0.5, self.ansicht.pos(rect, t.mitte));
        let r = o - m;
        v.push((Griff::Drehen, o + r / r.length().max(1.0) * 26.0));
        v
    }

    /// Teil unter der Maus, bei Zeichnungen auch die Kontur
    fn treffer(&self, q: P) -> Option<(usize, Option<usize>)> {
        let tol = 7.0 / self.ansicht.zoom;
        let mut best: Option<(f64, usize, usize)> = None;
        for (i, t) in self.p.teile.iter().enumerate() {
            if let Inhalt::Vektor(b) = &t.inhalt {
                for (k, b) in b.iter().enumerate() {
                    let w: Vec<P> = b.pts.iter().map(|q| t.welt(*q)).collect();
                    let n = if b.zu { w.len() } else { w.len() - 1 };
                    let d = (0..n).map(|j| dist_point_seg(q, w[j], w[(j + 1) % w.len()])).fold(f64::INFINITY, f64::min);
                    if d < tol && best.map_or(true, |b| d < b.0) {
                        best = Some((d, i, k));
                    }
                }
            }
        }
        if let Some((_, i, k)) = best {
            return Some((i, Some(k)));
        }
        // sonst das kleinste Teil, in dessen Rahmen die Maus steht
        self.p.teile.iter().enumerate().filter(|(_, t)| {
            let l = t.lokal(q);
            l.x.abs() <= t.gr[0] / 2.0 + 1e-6 && l.y.abs() <= t.gr[1] / 2.0 + 1e-6
        }).min_by(|a, b| {
            let f = |t: &Teil| t.masse()[0] * t.masse()[1];
            f(a.1).total_cmp(&f(b.1))
        }).map(|(i, _)| (i, None))
    }

    /// Teile an die Lage des Werkstücks legen
    fn lage_setzen(&mut self, l: Lage) {
        self.p.umlegen(l);
        // eingemessen ist im Bauraum, nicht am Kopf
        self.p.start = Start::Feld;
        self.konturen = None;
    }

    /// Nullpunkt, Kanten und was gerade angeklickt wird
    fn lage_zeichnen(&self, p: &egui::Painter, rect: Rect) {
        let a = &self.ansicht;
        let rot = Color32::from_rgb(235, 70, 60);
        let gruen = Color32::from_rgb(40, 180, 90);
        if let Some(l) = &self.p.lage {
            let o = a.pos(rect, l.p);
            let (s, c) = (l.w.to_radians().sin() as f32, l.w.to_radians().cos() as f32);
            for (d, f, n) in [(Vec2::new(c, -s), rot, "X"), (Vec2::new(-s, -c), gruen, "Y")] {
                p.arrow(o, d * 46.0, Stroke::new(2.2f32, f));
                p.text(o + d * 58.0, Align2::CENTER_CENTER, n, FontId::proportional(13.0), f);
            }
            p.circle_filled(o, 4.0, theme::accent());
        }
        if let (Some(Zeigen::Kante(Some(q))), Some(m)) = (self.zeigen, self.zeiger) {
            let (u, v) = (a.pos(rect, q), a.pos(rect, m));
            let d = (v - u).normalized() * 4000.0;
            p.line_segment([u - d, u + d], Stroke::new(1.0f32, theme::accent().gamma_multiply(0.6)));
            p.line_segment([u, v], Stroke::new(2.5f32, theme::accent()));
            p.circle_filled(u, 5.0, theme::accent());
        }
    }

    fn karte_lage(&mut self, ui: &mut Ui) {
        let Some(mut l) = self.p.lage else { return };
        titel(ui, "Lage des Werkstücks");
        let alt = l;
        ui.horizontal(|ui| {
            lab(ui, "X", "Ecke des Werkstücks");
            fld(ui, dvk(&mut l.p.x).speed(0.1).suffix(" mm").max_decimals(2), false, "Ecke des Werkstücks im Bauraum");
            lab(ui, "Y", "Ecke des Werkstücks");
            fld(ui, dvk(&mut l.p.y).speed(0.1).suffix(" mm").max_decimals(2), false, "Ecke des Werkstücks im Bauraum");
        });
        ui.horizontal(|ui| {
            lab(ui, "Winkel", "so schräg liegt die Kante");
            fld(ui, dvk(&mut l.w).speed(0.05).range(-180.0..=180.0).suffix("°").max_decimals(2), false, "Winkel der Kante gegen den Uhrzeigersinn");
            lab(ui, "Abstand", "zu beiden Kanten");
            fld(ui, dvk(&mut l.abstand).speed(0.1).range(-500.0..=500.0).suffix(" mm").max_decimals(1), false, "So weit bleibt die Zeichnung von beiden Kanten weg");
        });
        if l != alt {
            self.lage_setzen(l);
        }
        ui.horizontal(|ui| {
            if ui.button("Wieder gerade").on_hover_text("Alle Teile zurückdrehen, die Ecke bleibt").clicked() {
                self.lage_setzen(Lage { w: 0.0, ..l });
            }
            if ui.button("Vergessen").on_hover_text("Die Teile bleiben liegen, nur der eingemessene Nullpunkt wird gelöscht").clicked() {
                self.p.lage = None;
            }
        });
        ui.label(RichText::new("Vor dem Lasern „Rahmen abfahren“ und nachsehen, ob es passt. Das Kamerabild stimmt nur, wenn das Material so hoch liegt wie beim Einmessen.").size(12.0).color(MUTED));
    }

    fn maus(&mut self, ui: &Ui, resp: &egui::Response, rect: Rect) {
        let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos()) else { return };
        let q = self.ansicht.feld(rect, pos);
        if let Some(z) = self.zeigen {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            if resp.clicked() {
                self.zeigen = match z {
                    Zeigen::Punkt => {
                        let l = self.p.lage.unwrap_or_default();
                        self.lage_setzen(Lage { p: q, ..l });
                        None
                    }
                    Zeigen::Kante(None) => Some(Zeigen::Kante(Some(q))),
                    Zeigen::Kante(Some(a)) => match Lage::aus_kante(a, q) {
                        Some(l) => {
                            let abstand = self.p.lage.map_or(0.0, |l| l.abstand);
                            self.lage_setzen(Lage { abstand, ..l });
                            None
                        }
                        None => Some(z),
                    },
                };
            }
            return;
        }
        let strg = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        if resp.double_clicked() {
            if let Some((i, Some(k))) = self.treffer(q) {
                self.sel = [i].into();
                self.konturen = Some((i, [k].into()));
            }
            return;
        }
        if resp.clicked() {
            let t = self.treffer(q);
            match (&mut self.konturen, t) {
                (Some((i, l)), Some((j, Some(k)))) if *i == j => {
                    if strg {
                        if !l.remove(&k) {
                            l.insert(k);
                        }
                    } else {
                        *l = [k].into();
                    }
                }
                (_, Some((i, _))) => {
                    self.konturen = None;
                    if strg {
                        if !self.sel.remove(&i) {
                            self.sel.insert(i);
                        }
                    } else {
                        self.sel = [i].into();
                    }
                }
                _ => {
                    self.konturen = None;
                    self.sel.clear();
                }
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            let p0 = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
            let q0 = self.ansicht.feld(rect, p0);
            let gr = if self.sel.len() == 1 && self.konturen.is_none() { self.griffe(rect).into_iter().find(|g| g.1.distance(p0) < 11.0).map(|g| g.0) } else { None };
            let gr = gr.or_else(|| self.treffer(q0).map(|(i, _)| {
                if !self.sel.contains(&i) {
                    if !strg {
                        self.sel.clear();
                    }
                    self.sel.insert(i);
                    self.konturen = None;
                }
                Griff::Schieben
            })).unwrap_or(Griff::Rahmen);
            self.griff = Some((gr, q0, self.p.clone()));
        }
        if let Some((gr, q0, alt)) = self.griff.clone() {
            if resp.dragged_by(egui::PointerButton::Primary) {
                match gr {
                    Griff::Schieben => {
                        for i in &self.sel {
                            self.p.teile[*i].mitte = alt.teile[*i].mitte.add(q.sub(q0));
                        }
                    }
                    Griff::Ecke(e) => {
                        if let Some(i) = self.sel.iter().next().copied() {
                            let a = &alt.teile[i];
                            // gegenüberliegende Ecke bleibt stehen
                            let fest = a.ecken()[(e + 2) % 4];
                            let (s, c) = a.dreh.to_radians().sin_cos();
                            let l = |d: P| P::new(d.x * c + d.y * s, -d.x * s + d.y * c);
                            let (v0, v1) = (l(a.ecken()[e].sub(fest)), l(q.sub(fest)));
                            let mut f = [v1.x / nz(v0.x), v1.y / nz(v0.y)];
                            if self.fest != ui.input(|i| i.modifiers.shift) {
                                let k = ((v1.x * v0.x + v1.y * v0.y) / v0.dot(v0).max(1e-12)).max(0.01);
                                f = [k, k];
                            }
                            let f = f.map(|v| v.max(0.01));
                            let t = &mut self.p.teile[i];
                            t.mass = [a.mass[0] * f[0], a.mass[1] * f[1]];
                            let m = P::new(v0.x * f[0] / 2.0, v0.y * f[1] / 2.0);
                            t.mitte = fest.add(P::new(m.x * c - m.y * s, m.x * s + m.y * c));
                        }
                    }
                    Griff::Drehen => {
                        if let Some(i) = self.sel.iter().next().copied() {
                            let m = alt.teile[i].mitte;
                            let mut w = q.sub(m).angle().to_degrees() - 90.0;
                            if !ui.input(|i| i.modifiers.shift) {
                                // rastet alle 15° ein
                                let r = (w / 15.0).round() * 15.0;
                                if (w - r).abs() < 3.0 {
                                    w = r;
                                }
                            }
                            self.p.teile[i].dreh = ((w * 10.0).round() / 10.0).rem_euclid(360.0);
                        }
                    }
                    Griff::Rahmen => {}
                }
            }
            if resp.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                if gr == Griff::Rahmen {
                    let (a, b) = (P::new(q0.x.min(q.x), q0.y.min(q.y)), P::new(q0.x.max(q.x), q0.y.max(q.y)));
                    let drin = |r: &BBox| r.min.x >= a.x && r.min.y >= a.y && r.max.x <= b.x && r.max.y <= b.y;
                    // im Einzelkontur-Modus Konturen fangen, sonst Teile
                    let einzeln = self.konturen.as_ref().map(|k| k.0).and_then(|i| match &self.p.teile[i].inhalt {
                        Inhalt::Vektor(v) => Some((i, v.iter().enumerate().filter(|(_, v)| drin(&BBox::of(&v.pts.iter().map(|q| self.p.teile[i].welt(*q)).collect::<Vec<_>>()))).map(|v| v.0).collect::<BTreeSet<_>>())),
                        _ => None,
                    }).filter(|e| !e.1.is_empty());
                    if einzeln.is_some() {
                        self.konturen = einzeln;
                    } else {
                        self.konturen = None;
                        self.sel = self.p.teile.iter().enumerate().filter(|(_, t)| drin(&t.rahmen())).map(|t| t.0).collect();
                    }
                }
                self.griff = None;
            }
        }
    }

    fn fusszeile(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("laser_status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                ui.label(RichText::new("Klick wählt · Strg+Klick mehrere · Doppelklick einzelne Konturen · rechts verschieben · Rad zoomt").size(12.5).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let t = self.zeiger.map(|q| format!("X {}  Y {}", komma(q.x, 1), komma(q.y, 1))).unwrap_or_default();
                    ui.allocate_ui_with_layout(Vec2::new(150.0, 20.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.set_min_width(150.0);
                        ui.label(RichText::new(t).monospace().size(12.0).color(MUTED));
                    });
                    if let Some(f) = self.aktuell().filter(|f| f.job.wege().is_some()) {
                        ui.label(RichText::new(format!("Dauer rund {}", zeit::dauer_text(f.dauer()))).size(12.5).color(MUTED));
                    }
                });
            });
        });
    }

    /// Baum links: Material und die Teile mit dem, was an ihnen gelasert wird
    fn baum(&mut self, ui: &mut Ui) {
        use crate::band::{abschnitt, zeile, ziehen, Zeile};
        let name = self.name();
        if zeile(ui, "kopf", Zeile { icon: Some(Icon::Laser), text: &name, fett: true, gewaehlt: self.sel.is_empty(), ..Default::default() }).resp.clicked() {
            self.sel.clear();
            self.konturen = None;
        }
        let st = format!("{} mm", komma(self.p.staerke, 1));
        let m = self.material().name;
        if zeile(ui, "mat", Zeile { tiefe: 1, icon: Some(Icon::Layers), text: &m, neben: &st, ..Default::default() }).resp.on_hover_text("Materialliste öffnen").clicked() {
            self.mat_offen = true;
            self.mat_wahl = self.daten.materialien.iter().position(|x| x.name == m).unwrap_or(0);
        }
        abschnitt(ui, "Teile");
        let mut akt: Option<(usize, &'static str)> = None;
        let mut mv: Option<(usize, usize)> = None;
        let mut kont: Option<(usize, BTreeSet<usize>)> = None;
        let strg = ui.input(|i| i.modifiers.command);
        for (i, t) in self.p.teile.iter().enumerate() {
            let bild = matches!(t.inhalt, Inhalt::Bild { .. });
            let ma = t.masse();
            let mass = format!("{} × {}", komma(ma[0], 0), komma(ma[1], 0));
            let k = zeile(ui, ("teil", i), Zeile { icon: Some(if bild { Icon::Camera } else { Icon::Dxf }), text: &t.name, neben: &mass, gewaehlt: self.sel.contains(&i) && self.konturen.is_none(), aus: t.aus, auge: Some(!t.aus), ziehbar: true, ..Default::default() });
            mv = ziehen(ui, &k, i).or(mv);
            if k.auge {
                akt = Some((i, "aus"));
            } else if k.resp.clicked() {
                akt = Some((i, if strg { "dazu" } else { "wahl" }));
            }
            k.resp.context_menu(|ui| {
                for (id, n) in [("dup", "Verdoppeln"), ("aus", if t.aus { "Wieder lasern" } else { "Auslassen" }), ("del", "Löschen")] {
                    if ui.button(n).clicked() {
                        akt = Some((i, id));
                        ui.close();
                    }
                }
            });
            match &t.inhalt {
                Inhalt::Bild { ein, .. } => {
                    if zeile(ui, ("bild", i), Zeile { tiefe: 1, icon: Some(Icon::Pocket), farbe: Some(art_farbe(Art::Flaeche)), text: "Bild gravieren", neben: ein.art.name(), aus: t.aus, ..Default::default() }).resp.clicked() {
                        akt = Some((i, "wahl"));
                    }
                }
                Inhalt::Vektor(b) => {
                    for (a, ic, n) in [(Art::Flaeche, Icon::Pocket, "Fläche gravieren"), (Art::Linie, Icon::Pen, "Linie gravieren"), (Art::Schneiden, Icon::Skip, "Schneiden"), (Art::Aus, Icon::Cancel, "Nicht lasern")] {
                        let l: BTreeSet<usize> = b.iter().enumerate().filter(|x| x.1.art == a).map(|x| x.0).collect();
                        if l.is_empty() {
                            continue;
                        }
                        let an = self.konturen.as_ref().map_or(false, |k| k.0 == i && k.1 == l);
                        let zahl = format!("{}×", l.len());
                        if zeile(ui, ("art", i, n), Zeile { tiefe: 1, icon: Some(ic), farbe: Some(art_farbe(a)), text: n, neben: &zahl, gewaehlt: an, aus: t.aus, ..Default::default() }).resp.on_hover_text("Klick wählt diese Konturen. Oben lässt sich dann eine andere Bearbeitung geben.").clicked() {
                            kont = Some((i, l));
                        }
                    }
                }
            }
        }
        if self.p.teile.is_empty() {
            ui.label(RichText::new("noch leer, oben „Hinzufügen“").size(12.0).color(MUTED));
        }
        if let Some((i, l)) = kont {
            self.sel = [i].into();
            self.konturen = Some((i, l));
        }
        if let Some((a, b)) = mv.filter(|(a, b)| a != b && a + 1 != *b) {
            let t = self.p.teile.remove(a);
            let z = if a < b { b - 1 } else { b };
            self.p.teile.insert(z, t);
            self.sel = [z].into();
            self.konturen = None;
        }
        if let Some((i, a)) = akt {
            match a {
                "aus" => self.p.teile[i].aus = !self.p.teile[i].aus,
                "dazu" => {
                    self.konturen = None;
                    if !self.sel.remove(&i) {
                        self.sel.insert(i);
                    }
                }
                _ => {
                    self.konturen = None;
                    self.sel = [i].into();
                    match a {
                        "dup" => self.verdoppeln(),
                        "del" => self.loeschen(),
                        _ => {}
                    }
                }
            }
        }
    }

    fn rechts(&mut self, ui: &mut Ui) {
        let karte = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui)| {
            uikit::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                f(ui);
            });
        };
        karte(ui, &mut |ui| self.karte_material(ui));
        if !self.sel.is_empty() {
            karte(ui, &mut |ui| self.karte_auswahl(ui));
        }
        if self.p.lage.is_some() {
            karte(ui, &mut |ui| self.karte_lage(ui));
        }
        karte(ui, &mut |ui| self.karte_job(ui));
    }

    fn karte_material(&mut self, ui: &mut Ui) {
        titel(ui, "Material");
        let m = self.material();
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("l_mat").selected_text(&m.name).width(180.0).show_ui(ui, |ui| {
                for n in self.daten.materialien.iter().map(|m| m.name.clone()).collect::<Vec<_>>() {
                    if ui.selectable_label(n == m.name, &n).clicked() {
                        self.p.material = n;
                        self.p.eigen = [None; 4];
                    }
                }
            });
            if ui.button("Liste…").clicked() {
                self.mat_offen = true;
                self.mat_wahl = self.daten.materialien.iter().position(|x| x.name == m.name).unwrap_or(0);
            }
        });
        if let Some(w) = m.gefahr() {
            ui.label(RichText::new(w).color(ROT).strong());
        }
        zeile(ui, "Materialstärke", "Danach richten sich Schnittwerte und Tischhöhe", dvk(&mut self.p.staerke).speed(0.1).range(0.05..=100.0).suffix(" mm").max_decimals(2));
        let (w, q) = self.p.werte(&m);
        let hat = |a: usize| self.p.teile.iter().any(|t| match &t.inhalt {
            Inhalt::Bild { .. } => a == 3,
            Inhalt::Vektor(b) => a < 3 && b.iter().any(|b| b.art == Art::ALLE[a]),
        });
        let hat = [hat(0), hat(1), hat(2), hat(3)];
        ui.add_space(2.0);
        egui::Grid::new("l_werte").num_columns(4).spacing([6.0, 4.0]).show(ui, |ui| {
            for t in ["", "Leistung", "Tempo", "Mal"] {
                ui.label(RichText::new(t).size(11.5).color(MUTED));
            }
            ui.end_row();
            for (i, n) in ["Schneiden", "Linie", "Fläche", "Bild"].iter().enumerate() {
                if !hat[i] && !(i == 0 && self.p.teile.is_empty()) {
                    continue;
                }
                let eigen = self.p.eigen[i].is_some();
                let c = if eigen { theme::accent() } else { TXT };
                let r = ui.add(egui::Label::new(RichText::new(*n).size(12.5).color(c)).sense(Sense::click())).on_hover_text(if eigen { "Nur in diesem Projekt geändert. Rechtsklick nimmt wieder den Wert aus der Materialliste." } else { "Aus der Materialliste. Ändern gilt nur für dieses Projekt." });
                let mut v = w[i];
                let g = self.g().grenze;
                let a = ui.add_sized([62.0, 22.0], dvk(&mut v.leistung).speed(0.5).range(1.0..=g).suffix(" %").max_decimals(1));
                let b = ui.add_sized([76.0, 22.0], dvk(&mut v.tempo).speed(0.5).range(0.5..=1000.0).suffix(" mm/s").max_decimals(1));
                let d = ui.add_sized([34.0, 22.0], egui::DragValue::new(&mut v.n).range(1..=20));
                if a.changed() || b.changed() || d.changed() {
                    self.p.eigen[i] = Some(v);
                }
                r.context_menu(|ui| {
                    if ui.button("Wert aus der Materialliste nehmen").clicked() {
                        self.p.eigen[i] = None;
                        ui.close();
                    }
                    if ui.button("In die Materialliste übernehmen").clicked() {
                        let d = self.p.staerke;
                        if let Some(m) = self.material_mut() {
                            m.start = false;
                            match i {
                                0 => m.eintragen(d, v),
                                1 => m.linie = v,
                                2 => m.flaeche = v,
                                _ => m.bild = v,
                            }
                        }
                        self.p.eigen[i] = None;
                        ui.close();
                    }
                });
                ui.end_row();
            }
        });
        if q != Quelle::Liste && hat[0] {
            ui.label(RichText::new(if q == Quelle::Zwischen { "Schnittwerte aus den Nachbarstärken gerechnet" } else { "Schnittwerte geschätzt, bitte testen" }).size(12.0).color(GELB));
        }
        ui.checkbox(&mut self.p.fuge_an, format!("Schnittfuge ausgleichen ({} mm)", komma(m.fuge, 2))).on_hover_text("Außen wird um die halbe Fuge weiter außen geschnitten, Löcher weiter innen. So stimmen die Maße.");
    }

    fn karte_auswahl(&mut self, ui: &mut Ui) {
        if let Some((_, k)) = &self.konturen {
            titel(ui, &format!("{} {} gewählt", k.len(), if k.len() == 1 { "Kontur" } else { "Konturen" }));
            ui.label(RichText::new("Oben Schneiden, Linie, Fläche oder „Nicht lasern“ wählen. Strg+Klick nimmt weitere dazu, Esc zeigt wieder das ganze Teil.").size(12.0).color(MUTED));
            return;
        }
        if self.sel.len() > 1 {
            titel(ui, &format!("{} Teile gewählt", self.sel.len()));
            return;
        }
        let i = *self.sel.iter().next().unwrap();
        let g = self.g().feld;
        let Some(t) = self.p.teile.get_mut(i) else { return };
        titel(ui, &t.name.clone());
        let r = t.rahmen();
        let m = t.masse();
        let (mut b, mut h) = (m[0], m[1]);
        ui.horizontal(|ui| {
            lab(ui, "Breite", "");
            if fld(ui, dvk(&mut b).speed(0.2).range(0.1..=5000.0).suffix(" mm").max_decimals(2), false, "Breite vor dem Drehen").changed() && m[0] > 1e-9 {
                let f = b / m[0];
                t.mass[0] *= f;
                if self.fest {
                    t.mass[1] *= f;
                }
            }
            lab(ui, "Höhe", "");
            if fld(ui, dvk(&mut h).speed(0.2).range(0.1..=5000.0).suffix(" mm").max_decimals(2), false, "Höhe vor dem Drehen").changed() && m[1] > 1e-9 {
                let f = h / m[1];
                t.mass[1] *= f;
                if self.fest {
                    t.mass[0] *= f;
                }
            }
        });
        ui.checkbox(&mut self.fest, "Seitenverhältnis halten");
        let (mut x, mut y) = (r.min.x, r.min.y);
        ui.horizontal(|ui| {
            lab(ui, "X", "linke Kante");
            if fld(ui, dvk(&mut x).speed(0.2).suffix(" mm").max_decimals(2), false, "Abstand der linken Kante vom Rand").changed() {
                t.mitte.x += x - r.min.x;
            }
            lab(ui, "Y", "vordere Kante");
            if fld(ui, dvk(&mut y).speed(0.2).suffix(" mm").max_decimals(2), false, "Abstand der vorderen Kante vom Rand").changed() {
                t.mitte.y += y - r.min.y;
            }
        });
        ui.horizontal(|ui| {
            lab(ui, "Drehen", "gegen den Uhrzeigersinn");
            if fld(ui, dvk(&mut t.dreh).speed(0.5).suffix("°").max_decimals(1), false, "Winkel gegen den Uhrzeigersinn").changed() {
                t.dreh = t.dreh.rem_euclid(360.0);
            }
            if ui.button("90°").clicked() {
                t.dreh = (t.dreh + 90.0).rem_euclid(360.0);
            }
        });
        ui.horizontal(|ui| {
            if ui.button("↔ Spiegeln").on_hover_text("links und rechts tauschen").clicked() {
                t.mass[0] = -t.mass[0];
            }
            if ui.button("↕ Spiegeln").on_hover_text("oben und unten tauschen").clicked() {
                t.mass[1] = -t.mass[1];
            }
            if ui.button("Mitte").on_hover_text("In die Mitte des Bauraums setzen").clicked() {
                let c = r.center();
                t.mitte = t.mitte.add(P::new(g[0] / 2.0 - c.x, g[1] / 2.0 - c.y));
            }
        });
        let mut linien = false;
        if let Inhalt::Bild { ein, px } = &mut t.inhalt {
            ui.separator();
            titel(ui, "Bild gravieren");
            ui.horizontal(|ui| {
                lab(ui, "Art", "");
                egui::ComboBox::from_id_salt("l_bart").selected_text(ein.art.name()).width(150.0).show_ui(ui, |ui| {
                    for a in BildArt::ALLE {
                        ui.selectable_value(&mut ein.art, a, a.name());
                    }
                });
            });
            let sl = |ui: &mut Ui, n: &str, v: &mut f64, r: std::ops::RangeInclusive<f64>, st: f64| {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(80.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_width(80.0);
                        lab(ui, n, "Doppelklick auf den Regler setzt zurück")
                    });
                    ui.spacing_mut().slider_width = 130.0;
                    if ui.add(egui::Slider::new(v, r).max_decimals(2).custom_formatter(|n, _| komma(n, if n.abs() < 10.0 && n.fract() != 0.0 { 2 } else { 0 }))).double_clicked() {
                        *v = st;
                    }
                });
            };
            sl(ui, "Helligkeit", &mut ein.hell, -100.0..=100.0, 0.0);
            sl(ui, "Kontrast", &mut ein.kontrast, -100.0..=100.0, 0.0);
            sl(ui, "Mitteltöne", &mut ein.gamma, 0.2..=5.0, 1.0);
            if ein.art == BildArt::SchwarzWeiss {
                sl(ui, "Schwelle", &mut ein.schwelle, 1.0..=254.0, 128.0);
            }
            ui.checkbox(&mut ein.umkehren, "Umkehren").on_hover_text("Helle Stellen lasern statt dunkler, zum Beispiel für Glas, Schiefer oder eloxiertes Alu");
            ui.label(RichText::new(format!("{} × {} Bildpunkte", px.w, px.h)).size(12.0).color(MUTED));
            linien = ui.button("Linien daraus machen…").on_hover_text("Aus einer Zeichnung wird je Strich eine Linie zum Schneiden oder Gravieren").clicked();
        }
        if linien {
            self.nachzeichnen_start(i);
        }
    }

    fn nachzeichnen_start(&mut self, i: usize) {
        let Some(t) = self.p.teile.get(i) else { return };
        let Inhalt::Bild { px, .. } = &t.inhalt else { return };
        // das Fenster liest eine Datei: Bild kurz ablegen
        let f = std::env::temp_dir().join(format!("{}.png", t.name.replace(|c: char| !c.is_alphanumeric() && c != '_' && c != '-', "_")));
        let ok = image::GrayImage::from_raw(px.w as u32, px.h as u32, px.v.clone()).map_or(false, |b| b.save(&f).is_ok());
        if ok {
            let mut b = crate::fraes::bildfenster::Bild::neu(f, false, 0);
            b.laser = true;
            self.nachzeichnen = Some((Box::new(b), i));
        } else {
            self.fehler("Das Bild lässt sich nicht umwandeln.");
        }
    }

    fn karte_job(&mut self, ui: &mut Ui) {
        titel(ui, "Programm");
        ui.horizontal(|ui| {
            lab(ui, "Start", "Wo das Programm auf der Maschine liegt");
            let n = |s: Start| match s {
                Start::Feld => "wie gezeichnet",
                Start::KopfVorneLinks => "Kopf steht vorne links",
                Start::KopfMitte => "Kopf steht in der Mitte",
            };
            egui::ComboBox::from_id_salt("l_start").selected_text(n(self.p.start)).width(180.0).show_ui(ui, |ui| {
                for s in [Start::Feld, Start::KopfVorneLinks, Start::KopfMitte] {
                    ui.selectable_value(&mut self.p.start, s, n(s));
                }
            });
        });
        let Some(f) = self.aktuell() else {
            ui.label(RichText::new("wird gerechnet …").color(MUTED));
            return;
        };
        if f.job.wege().is_none() {
            ui.label(RichText::new("Noch nichts zu lasern").color(MUTED));
        } else {
            let r = f.job.rahmen();
            ui.label(RichText::new(format!("Dauer rund {}", zeit::dauer_text(f.dauer()))).size(15.0).strong().color(TXT));
            if let Some(r) = r {
                ui.label(RichText::new(format!("{} × {} mm · {} Sätze", komma(r.max.x - r.min.x, 1), komma(r.max.y - r.min.y, 1), f.job.saetze.iter().filter(|s| matches!(s, Satz::Linie { .. } | Satz::Fahr(_))).count())).size(12.0).color(MUTED));
            }
        }
        for e in &f.job.fehler {
            ui.label(RichText::new(e).color(ROT));
        }
        for h in &f.job.hinweise {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new("⚠").color(GELB));
                ui.add(egui::Label::new(RichText::new(h).size(12.5).color(TXT)).wrap());
            });
        }
    }

    // ------------------------------------------------------------ Fenster

    fn fenster(&mut self, ctx: &egui::Context) {
        // die Testfenster warten, bis man vom Gerät zurückkommt
        if self.modus == Modus::Cam {
            self.material_fenster(ctx);
            self.test_fenster(ctx);
            self.fuge_fenster(ctx);
        }
        if let Some((b, i)) = &mut self.nachzeichnen {
            use crate::fraes::bildfenster::Ergebnis;
            let i = *i;
            match b.zeigen(ctx) {
                Ergebnis::Offen => {}
                Ergebnis::Zu => self.nachzeichnen = None,
                Ergebnis::Nehmen(raw, _) => {
                    self.nachzeichnen = None;
                    if let Some(alt) = self.p.teile.get(i).cloned() {
                        if let Some(mut t) = Teil::vektor(&alt.name, raw, Art::Schneiden) {
                            t.mitte = alt.mitte;
                            t.dreh = alt.dreh;
                            // so groß wie das Bild war, außer die Größe wurde im Fenster gewählt
                            self.p.teile[i] = t;
                            self.sel = [i].into();
                        }
                    }
                }
            }
        }
        self.kamera_fenster(ctx);
        self.meldung_zeigen(ctx);
    }

    fn meldung_zeigen(&mut self, ctx: &egui::Context) {
        if let Some((gut, t)) = self.meldung.clone() {
            if gut {
                // unten einblenden und nach ein paar Sekunden weg
                let id = Id::new("laser_info");
                let jetzt = ctx.input(|i| i.time);
                let seit = ctx.data_mut(|d| {
                    let e = d.get_temp::<(String, f64)>(id).filter(|e| e.0 == t).unwrap_or((t.clone(), jetzt));
                    d.insert_temp(id, e.clone());
                    e.1
                });
                Area::new(id).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, [0.0, -18.0]).show(ctx, |ui| {
                    uikit::card().show(ui, |ui| {
                        ui.set_max_width(620.0);
                        ui.label(RichText::new(&t).color(TXT));
                    });
                });
                if jetzt - seit > 6.0 {
                    self.meldung = None;
                    ctx.data_mut(|d| d.remove::<(String, f64)>(id));
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                }
            } else {
                let mut zu = false;
                egui::Window::new("Das geht so nicht").id(Id::new("laser_fehler")).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, -40.0]).order(Order::Foreground).show(ctx, |ui| {
                    ui.set_width(430.0);
                    ui.label(&t);
                    ui.add_space(8.0);
                    zu = ui.button("OK").clicked() || ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter));
                });
                if zu {
                    self.meldung = None;
                }
            }
        }
    }

    fn material_fenster(&mut self, ctx: &egui::Context) {
        if !self.mat_offen {
            return;
        }
        let mut offen = true;
        egui::Window::new("Materialliste").id(Id::new("laser_mat")).open(&mut offen).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(720.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(220.0);
                    egui::ScrollArea::vertical().id_salt("l_ml").max_height(380.0).show(ui, |ui| {
                        for (i, m) in self.daten.materialien.iter().enumerate() {
                            let t = if m.start { format!("{}  ·  Startwerte", m.name) } else { m.name.clone() };
                            if ui.selectable_label(i == self.mat_wahl, t).clicked() {
                                self.mat_wahl = i;
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("+ Neu").clicked() {
                            let n = (1..).map(|i| if i == 1 { "Neues Material".to_string() } else { format!("Neues Material {i}") }).find(|n| !self.daten.materialien.iter().any(|m| m.name == *n)).unwrap();
                            self.daten.materialien.push(Material { name: n, ..Default::default() });
                            self.mat_wahl = self.daten.materialien.len() - 1;
                        }
                        if ui.button("Kopieren").clicked() {
                            if let Some(mut m) = self.daten.materialien.get(self.mat_wahl).cloned() {
                                let n = m.name.clone();
                                m.name = (2..).map(|i| format!("{n} {i}")).find(|n| !self.daten.materialien.iter().any(|m| m.name == *n)).unwrap();
                                self.daten.materialien.push(m);
                                self.mat_wahl = self.daten.materialien.len() - 1;
                            }
                        }
                        if ui.add_enabled(self.daten.materialien.len() > 1, egui::Button::new("Löschen")).clicked() {
                            self.daten.materialien.remove(self.mat_wahl.min(self.daten.materialien.len() - 1));
                            self.mat_wahl = self.mat_wahl.saturating_sub(1);
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(470.0);
                    let grenze = self.g().grenze;
                    let namen: Vec<String> = self.daten.materialien.iter().map(|m| m.name.clone()).collect();
                    let gewaehlt = self.p.material.clone();
                    let i = self.mat_wahl.min(namen.len().saturating_sub(1));
                    let Some(m) = self.daten.materialien.get_mut(i) else { return };
                    let vorher = m.clone();
                    let mut n = m.name.clone();
                    if ui.add(egui::TextEdit::singleline(&mut n).desired_width(300.0)).changed() && !n.trim().is_empty() && !namen.iter().enumerate().any(|(k, x)| k != i && *x == n) {
                        if gewaehlt == m.name {
                            self.p.material = n.clone();
                        }
                        m.name = n;
                    }
                    if let Some(w) = m.gefahr() {
                        ui.label(RichText::new(w).color(ROT).strong());
                    }
                    let wert = |ui: &mut Ui, w: &mut Wert| {
                        ui.add_sized([70.0, 23.0], dvk(&mut w.leistung).speed(0.5).range(1.0..=grenze.max(1.0)).suffix(" %").max_decimals(1));
                        ui.add_sized([90.0, 23.0], dvk(&mut w.tempo).speed(0.5).range(0.5..=1000.0).suffix(" mm/s").max_decimals(1));
                        ui.add_sized([44.0, 23.0], egui::DragValue::new(&mut w.n).range(1..=20)).on_hover_text("Durchgänge");
                    };
                    ui.add_space(6.0);
                    titel(ui, "Schneiden");
                    let mut weg = None;
                    egui::Grid::new("l_ms").num_columns(5).spacing([8.0, 5.0]).show(ui, |ui| {
                        for t in ["Stärke", "Leistung", "Tempo", "Mal", ""] {
                            ui.label(RichText::new(t).size(11.5).color(MUTED));
                        }
                        ui.end_row();
                        for (k, (d, w)) in m.schneiden.iter_mut().enumerate() {
                            ui.add_sized([80.0, 23.0], dvk(d).speed(0.1).range(0.05..=100.0).suffix(" mm").max_decimals(2));
                            wert(ui, w);
                            if ui.small_button("×").on_hover_text("Zeile löschen").clicked() {
                                weg = Some(k);
                            }
                            ui.end_row();
                        }
                    });
                    if let Some(k) = weg {
                        m.schneiden.remove(k);
                    }
                    if ui.button("+ Stärke").clicked() {
                        let d = m.schneiden.last().map_or(3.0, |s| s.0 + 1.0);
                        let w = m.schnitt(d).0;
                        m.schneiden.push((d, Wert { tempo: (w.tempo * 10.0).round() / 10.0, ..w }));
                    }
                    ui.add_space(6.0);
                    titel(ui, "Gravieren");
                    egui::Grid::new("l_mg").num_columns(4).spacing([8.0, 5.0]).show(ui, |ui| {
                        for (n, w) in [("Linie", &mut m.linie), ("Fläche", &mut m.flaeche), ("Bild", &mut m.bild)] {
                            ui.label(n);
                            wert(ui, w);
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    zeile(ui, "Zeilenabstand", "Abstand der Gravurzeilen. Bei der K40 passen etwa 0,1 bis 0,2 mm.", dvk(&mut m.zeile).speed(0.005).range(0.03..=2.0).suffix(" mm").max_decimals(3));
                    zeile(ui, "Schnittfuge", "So breit schneidet der Laser. Links unter „Schnittfuge“ lässt sie sich ausmessen.", dvk(&mut m.fuge).speed(0.005).range(0.0..=2.0).suffix(" mm").max_decimals(3));
                    ui.checkbox(&mut m.konstant, "Gleichbleibende Leistung").on_hover_text("Aus: Die Leistung geht in Ecken mit der Geschwindigkeit zurück, die Ecken verbrennen weniger. An: hilft, wenn der Schnitt in Ecken nicht durchgeht.");
                    if *m != vorher && m.name == vorher.name {
                        m.start = false;
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Die Startwerte sind vorsichtige Schätzungen für eine Röhre mit 40 W. Mach vor dem ersten Teil eine Testlaserung.").size(12.0).color(MUTED));
        });
        if !offen {
            self.mat_offen = false;
            self.daten.materialien.iter_mut().for_each(Material::ordnen);
        }
    }

    fn test_fenster(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.test.take() else { return };
        let (mut offen, mut los, mut nehmen) = (true, false, false);
        let m = self.material();
        let g = self.g().clone();
        egui::Window::new("Testlaserung").id(Id::new("laser_test")).open(&mut offen).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(760.0);
            ui.label(format!("{} mit {} mm. Nach rechts wird es schneller, nach oben stärker.", m.name, komma(self.p.staerke, 1)));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (a, n) in [(TestArt::Schneiden, "Schneiden"), (TestArt::Linie, "Linie gravieren"), (TestArt::Flaeche, "Fläche gravieren")] {
                    if uikit::umschalter(ui, n, t.r.art == a).clicked() {
                        t.r = test::Raster { ort: t.r.ort, ..test::Raster::neu(a, &m, self.p.staerke, &g) };
                        t.wahl = None;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    let r = &mut t.r;
                    let paar = |ui: &mut Ui, n: &str, v: &mut [f64; 2], hi: f64, e: &'static str| {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(Vec2::new(70.0, 25.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_width(70.0);
                                lab(ui, n, "")
                            });
                            fld(ui, dvk(&mut v[0]).speed(0.5).range(1.0..=hi).suffix(e).max_decimals(1), false, "von");
                            ui.label("–");
                            fld(ui, dvk(&mut v[1]).speed(0.5).range(1.0..=hi).suffix(e).max_decimals(1), false, "bis");
                        });
                    };
                    paar(ui, "Leistung", &mut r.leistung, g.grenze, " %");
                    paar(ui, "Tempo", &mut r.tempo, g.v_max[0], " mm/s");
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(70.0, 25.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_width(70.0);
                            lab(ui, "Felder", "")
                        });
                        ui.add(egui::DragValue::new(&mut r.n[0]).range(2..=12));
                        ui.label("×");
                        ui.add(egui::DragValue::new(&mut r.n[1]).range(2..=12));
                    });
                    zeile(ui, "Feldgröße", "", dvk(&mut r.feld).speed(0.2).range(4.0..=40.0).suffix(" mm").max_decimals(1));
                    zeile(ui, "Platz links", "Abstand vom linken Rand des Bauraums", dvk(&mut r.ort.x).speed(0.5).range(0.0..=g.feld[0]).suffix(" mm").max_decimals(1));
                    zeile(ui, "Platz vorne", "Abstand vom vorderen Rand des Bauraums", dvk(&mut r.ort.y).speed(0.5).range(0.0..=g.feld[1]).suffix(" mm").max_decimals(1));
                    if let Some((i, k)) = t.wahl.filter(|w| w.0 < r.n[0] && w.1 < r.n[1]) {
                        let w = r.wert(i, k);
                        ui.add_space(4.0);
                        ui.label(RichText::new(format!("Gewählt: {} % und {} mm/s", komma(w.leistung, if w.leistung.fract() == 0.0 { 0 } else { 1 }), komma(w.tempo, if w.tempo.fract() == 0.0 { 0 } else { 1 }))).strong().color(TXT));
                    }
                });
                // Vorschau, Felder anklickbar
                let gr = Vec2::new(430.0, 330.0);
                let (resp, p) = ui.allocate_painter(gr, Sense::click());
                let r = &t.r;
                let ende = r.ecke(r.n[0] - 1, r.n[1] - 1).add(P::new(r.feld, r.feld));
                let k = ((gr.x - 20.0) as f64 / (ende.x - r.ort.x)).min((gr.y - 20.0) as f64 / (ende.y - r.ort.y));
                let sc = |q: P| resp.rect.left_bottom() + Vec2::new(10.0 + ((q.x - r.ort.x) * k) as f32, -10.0 - ((q.y - r.ort.y) * k) as f32);
                p.rect_filled(resp.rect, theme::rounding(), Color32::from_rgb(34, 37, 43));
                let f = FontId::proportional(11.0);
                for i in 0..r.n[0] {
                    p.text(sc(r.ecke(i, 0).add(P::new(r.feld / 2.0, -1.2))), Align2::CENTER_TOP, komma(r.wert(i, 0).tempo, 0), f.clone(), MUTED);
                }
                for j in 0..r.n[1] {
                    p.text(sc(r.ecke(0, j).add(P::new(-1.2, r.feld / 2.0))), Align2::RIGHT_CENTER, komma(r.wert(0, j).leistung, 0), f.clone(), MUTED);
                }
                let max = r.wert(0, r.n[1] - 1);
                for i in 0..r.n[0] {
                    for j in 0..r.n[1] {
                        let q = Rect::from_two_pos(sc(r.ecke(i, j)), sc(r.ecke(i, j).add(P::new(r.feld, r.feld))));
                        let w = r.wert(i, j);
                        let e = ((w.leistung / w.tempo) / (max.leistung / max.tempo)).sqrt() as f32;
                        let c = Color32::from_rgb(196, 140, 84).gamma_multiply(0.25 + 0.75 * e);
                        let an = t.wahl == Some((i, j));
                        p.rect(q, 1.0, if r.art == TestArt::Schneiden { Color32::TRANSPARENT } else { c }, Stroke::new(if an { 3.0f32 } else { 1.5 }, if an { theme::accent() } else { c }), StrokeKind::Inside);
                        if resp.clicked() && resp.interact_pointer_pos().map_or(false, |m| q.contains(m)) {
                            t.wahl = Some((i, j));
                        }
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                los = knopf(ui, "Test an Maschine", true).on_hover_text("Bereitet den Test vor. Gestartet wird erst dort.").clicked();
                nehmen = ui.add_enabled(t.wahl.is_some(), egui::Button::new("Gewähltes Feld ins Material übernehmen").min_size(Vec2::new(0.0, 28.0))).on_hover_text("Zuerst im Bild das beste Feld anklicken").clicked();
            });
            ui.label(RichText::new(match t.r.art {
                TestArt::Schneiden => "Nimm das schnellste Feld, das sauber herausfällt.",
                TestArt::Linie => "Nimm das Feld mit klarer, dunkler Linie ohne verbrannten Rand.",
                TestArt::Flaeche => "Nimm das Feld mit gleichmäßig dunkler Fläche ohne tiefe Rillen.",
            }).size(12.5).color(MUTED));
        });
        if nehmen {
            if let Some((i, k)) = t.wahl {
                let (w, d, a) = (t.r.wert(i, k), self.p.staerke, t.r.art);
                if let Some(m) = self.material_mut() {
                    m.start = false;
                    match a {
                        TestArt::Schneiden => m.eintragen(d, w),
                        TestArt::Linie => m.linie = w,
                        TestArt::Flaeche => {
                            m.flaeche = w;
                            m.bild = w;
                        }
                    }
                }
                self.p.eigen = [None; 4];
                self.info(format!("In der Materialliste gespeichert: {} % und {} mm/s", w.leistung, w.tempo).replace('.', ","));
            }
        }
        let job = los.then(|| t.r.job(&g, self.tisch_z(t.r.art == TestArt::Schneiden)));
        if offen {
            self.test = Some(t);
        }
        if let Some(j) = job {
            self.pruefjob("Testlaserung", j);
        }
    }

    fn fuge_fenster(&mut self, ctx: &egui::Context) {
        let Some(mut v) = self.fuge else { return };
        let (mut offen, mut los, mut neu) = (true, false, None);
        egui::Window::new("Schnittfuge ausmessen").id(Id::new("laser_fuge")).open(&mut offen).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, -30.0]).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label("1. Ein Quadrat ohne Ausgleich schneiden lassen.");
            zeile(ui, "Kantenlänge", "", dvk(&mut v[0]).speed(0.5).range(5.0..=100.0).suffix(" mm").max_decimals(1));
            los = knopf(ui, "Quadrat an Maschine", true).clicked();
            ui.add_space(8.0);
            ui.label("2. Das ausgeschnittene Quadrat mit dem Messschieber messen.");
            zeile(ui, "Gemessen", "Breite des ausgeschnittenen Teils", dvk(&mut v[1]).speed(0.01).range(0.0..=200.0).suffix(" mm").max_decimals(3));
            let f = v[0] - v[1];
            if v[1] > 0.0 {
                if f > 0.0 && f < 1.0 {
                    ui.label(RichText::new(format!("Schnittfuge: {} mm", komma(f, 2))).strong().color(TXT));
                    if ui.button("Ins Material übernehmen").clicked() {
                        neu = Some((f * 1000.0).round() / 1000.0);
                    }
                } else {
                    ui.label(RichText::new("Das passt nicht: Das Teil muss etwas kleiner sein als gezeichnet, höchstens 1 mm.").color(GELB));
                }
            }
        });
        self.fuge = offen.then_some(v);
        if let Some(f) = neu {
            if let Some(m) = self.material_mut() {
                m.fuge = f;
            }
            self.fuge = None;
            self.info(format!("Schnittfuge {} mm gespeichert", komma(f, 2)));
        }
        if los {
            let (w, g) = (self.p.werte(&self.material()).0[0], self.g().clone());
            self.pruefjob("Quadrat für die Schnittfuge", test::fuge(P::new(10.0, 10.0), v[0], &w, &g, self.tisch_z(true)));
        }
    }
}

/// Linienzug ohne die langen Spitzen, die an sehr scharfen Ecken entstehen
fn zug(p: &egui::Painter, mut q: Vec<Pos2>, zu: bool, s: Stroke) {
    q.dedup_by(|a, b| a.distance(*b) < 0.3);
    if zu && q.len() > 2 {
        q.push(q[0]);
    }
    let mut a = 0;
    for i in 1..q.len().saturating_sub(1) {
        let (u, v) = ((q[i] - q[i - 1]).normalized(), (q[i + 1] - q[i]).normalized());
        if u.dot(v) < -0.2 {
            p.add(Shape::line(q[a..=i].to_vec(), s));
            a = i;
        }
    }
    if q.len() >= 2 {
        p.add(Shape::line(q[a..].to_vec(), s));
    }
}

fn nz(v: f64) -> f64 {
    if v.abs() < 1e-9 { 1e-9 } else { v }
}

pub fn linie(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0f32, LINE));
}

pub fn ecken() -> CornerRadius {
    CornerRadius::same(theme::rounding() as u8)
}
