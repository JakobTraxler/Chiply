//! Oberfläche (egui): CAM-Ansicht und Maschinensteuerung.

use crate::fraes::anordnen;
use crate::fraes::flach::{self, Flach, Strich};
use crate::fraes::cam::{self, Mv, PreviewSeg, P3};
use crate::fraes::dxf;
use crate::fraes::gcode;
use crate::fraes::geom::*;
use crate::fraes::model::*;
use crate::fraes::sender::{self, Cmd, Sender};
use crate::fraes::thread;
use crate::icons::{paint, Icon};
use crate::simkit::{self, SimStep};
use egui::{Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[path = "ui.rs"]
mod ui;
#[path = "menue.rs"]
mod menue;
#[path = "laden.rs"]
mod laden;
#[path = "autozeichnung.rs"]
mod autozeichnung;
#[path = "blaetter.rs"]
mod blaetter;

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Cam,
    Maschine,
}

#[derive(PartialEq, Clone, Copy)]
enum RightTab {
    Bearbeitung,
    Werkzeuge,
    Einstellungen,
}

enum Dialog {
    Kreis { x: f64, y: f64, d: f64 },
    Rechteck { x: f64, y: f64, w: f64, h: f64 },
    Hilfe,
}

/// Ansicht (2D von oben oder gedreht in 3D)
struct View {
    c: P,
    zc: f64,
    s: f64,
    d3: bool,
    yaw: f64,
    tilt: f64,
    fitted: bool,
}

impl View {
    fn new() -> Self {
        View { c: P::new(50.0, 30.0), zc: 0.0, s: 4.0, d3: false, yaw: -0.6, tilt: 0.9, fitted: false }
    }
    fn angles(&self) -> (f64, f64) {
        if self.d3 {
            (self.yaw, self.tilt)
        } else {
            (0.0, 0.0)
        }
    }
    fn to_screen(&self, rect: Rect, x: f64, y: f64, z: f64) -> Pos2 {
        let (yaw, tilt) = self.angles();
        let dx = x - self.c.x;
        let dy = y - self.c.y;
        let dz = z - self.zc;
        let xr = dx * yaw.cos() - dy * yaw.sin();
        let yr = dx * yaw.sin() + dy * yaw.cos();
        let v = -(yr * tilt.cos() + dz * tilt.sin());
        let cen = rect.center();
        Pos2::new(cen.x + (xr * self.s) as f32, cen.y + (v * self.s) as f32)
    }
    fn p(&self, rect: Rect, p: P3) -> Pos2 {
        self.to_screen(rect, p.x, p.y, p.z)
    }
    /// nur 2D
    fn to_world(&self, rect: Rect, pos: Pos2) -> P {
        let cen = rect.center();
        P::new(self.c.x + (pos.x - cen.x) as f64 / self.s, self.c.y - (pos.y - cen.y) as f64 / self.s)
    }
    fn fit(&mut self, bb: BBox, rect: Rect) {
        if !bb.is_valid() {
            return;
        }
        let w = (bb.max.x - bb.min.x).max(1.0);
        let h = (bb.max.y - bb.min.y).max(1.0);
        self.c = bb.center();
        self.zc = 0.0;
        self.s = ((rect.width() as f64 / w).min(rect.height() as f64 / h) * 0.85).clamp(0.01, 2000.0);
        self.fitted = true;
    }
    fn zoom_at(&mut self, rect: Rect, pos: Pos2, factor: f64) {
        if self.d3 {
            // Punkt unter der Maus bleibt stehen
            let alt = self.s;
            self.s = (self.s * factor).clamp(0.01, 5000.0);
            if crate::bedienung::maus().zur_maus {
                self.pan((pos - rect.center()) * (1.0 - self.s / alt) as f32);
            }
            return;
        }
        let w = self.to_world(rect, pos);
        self.s = (self.s * factor).clamp(0.01, 5000.0);
        let cen = rect.center();
        self.c = P::new(w.x - (pos.x - cen.x) as f64 / self.s, w.y + (pos.y - cen.y) as f64 / self.s);
    }
    /// Maus in der 3D-Ansicht: Tasten und Richtungen aus den Einstellungen
    fn maus3(&mut self, ui: &egui::Ui, resp: &egui::Response) {
        let (dreh, schieb) = crate::bedienung::bewegung(ui, resp);
        if let Some(d) = dreh {
            self.yaw += d[0];
            self.tilt = (self.tilt + d[1]).clamp(0.0, std::f64::consts::FRAC_PI_2);
        }
        if let Some(d) = schieb {
            self.pan(d);
        }
    }
    fn pan(&mut self, d: Vec2) {
        let (yaw, tilt) = self.angles();
        let dxr = d.x as f64 / self.s;
        // in der Bildebene: genau so weit wie die Maus, egal wie flach man schaut
        let up = -d.y as f64 / self.s;
        let dyr = up * tilt.cos();
        self.zc -= up * tilt.sin();
        self.c.x -= dxr * yaw.cos() + dyr * yaw.sin();
        self.c.y -= -dxr * yaw.sin() + dyr * yaw.cos();
    }
}

/// Vorschau-Polylinien
struct PolyRun {
    pts: Vec<P3>,
    rapid: bool,
    op: Option<usize>,
    /// Zeilennummer (Maschinenansicht)
    line: usize,
}

fn runs_from_segs(segs: &[PreviewSeg], lines: Option<&[usize]>) -> Vec<PolyRun> {
    let mut runs: Vec<PolyRun> = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let line = lines.map(|l| l[i]).unwrap_or(0);
        if let Some(r) = runs.last_mut() {
            let last = *r.pts.last().unwrap();
            if r.rapid == s.rapid && r.op == s.op && last.dist(s.a) < 1e-9 && (lines.is_none() || r.line == line) && r.pts.len() < 2000 {
                r.pts.push(s.b);
                continue;
            }
        }
        runs.push(PolyRun { pts: vec![s.a, s.b], rapid: s.rapid, op: s.op, line });
    }
    runs
}

#[allow(dead_code)]
struct ProgCache {
    moves: Vec<Mv>,
    /// zeitlich aufgelöste Bahnen (gemeinsam für Anzeige, 3D-Vorschau und Simulation)
    segs: std::sync::Arc<Vec<cam::TimedSeg>>,
    total: f64,
    /// Draufsicht: jede Strecke einmal
    flach: Flach,
    time_min: f64,
    warnings: Vec<String>,
    errors: Vec<String>,
    bbox: BBox,
    stege: Vec<cam::Steg>,
    teile: usize,
    bahn: super::bahn::Bahn,
}

struct MachineProg {
    name: String,
    lines: Vec<(usize, String)>,
    runs: Vec<PolyRun>,
    bbox: BBox,
    errors: Vec<String>,
}

struct MSim {
    segs: std::sync::Arc<Vec<cam::TimedSeg>>,
    total: f64,
    t: f64,
    playing: bool,
    speed: f64,
    last: Instant,
    hm: cam::HeightMap,
    tex: Option<egui::TextureHandle>,
    /// G-Code wie gespeichert (alle Dateien hintereinander)
    lines: Vec<String>,
    /// Zeile je Simulations-Segment
    seg_line: Vec<usize>,
    /// Beginn jedes Arbeitsschritts: Bearbeitung, G-Code-Zeile, Zeit
    starts: Vec<(usize, usize, f64)>,
    /// Stand der Kacheln im 2D-Bild
    tex_stand: Vec<u32>,
}

pub struct App {
    sim: Option<MSim>,
    /// Fenster „3D-Teil“ (STEP/STL → Zeichnung)
    teil3d: Option<Box<super::teil3d::Teil3d>>,
    /// Fenster „Bild nachzeichnen“
    bild: Option<Box<super::bildfenster::Bild>>,
    /// 3D-Teil, aus dem die jetzige Zeichnung stammt (für „G-Code automatisch“)
    modell: Option<Box<super::teil3d::Teil3d>>,
    lade: laden::Laden,
    /// Automatik aus der Zeichnung: Fenster und zuletzt benutzte Tiefen
    auto_zeichnung: Option<autozeichnung::AutoZ>,
    auto_merk: std::collections::HashMap<String, (super::auto::Boden, f64)>,
    /// Tabs: die nicht sichtbaren Projekte, das sichtbare liegt in den Feldern hier
    blaetter: blaetter::Blaetter,
    /// Bericht nach „G-Code automatisch“
    auto_bericht: Option<(String, Vec<String>)>,
    auto_req: bool,
    /// 3D-Vorschau: Werkstück nach dem ganzen Programm (Schlüssel = Programm)
    preview_hm: Option<(String, cam::HeightMap)>,
    /// Bahnen für 3D, zusammengefasst (Schlüssel = Programm)
    bahn3: Option<(String, Vec<flach::Strecke>)>,
    path_mesh: Option<(String, std::sync::Arc<crate::gl3d::MeshData>)>,
    /// 3D: Fräsbahnen über dem Werkstück zeigen
    paths3d: bool,
    gewicht: super::gewicht::Rechner,
    /// Simulation: Bahnen zeigen
    sim_bahnen: bool,
    /// Feinheit des Höhenfelds (Zellen über die längste Seite) für 3D und Simulation
    mesh_res: f64,
    path_at: Instant,
    /// nur für Bildschirmtests: nach dem Einpassen auf (x, y) mit Faktor zoomen
    demo_zoom: Option<(f64, f64, f64)>,
    /// Netz des Höhenfelds (Schlüssel, Netz)
    hm_mesh: super::netz::Netz,
    sim_on: bool,
    project: Project,
    sel: BTreeSet<usize>,
    sel_op: Option<usize>,
    sel_tool: usize,
    /// Werkzeugeditor: Reiter und Werkstoff für Richtwerte
    tool_tab: u8,
    cut_mat: usize,
    tool_cam: crate::view3d::Cam3,
    view: View,
    mview: View,
    show_width: bool,
    show_rapids: bool,
    mode: Mode,
    tab: RightTab,
    prog_key: String,
    /// 3D-Bahnen werden im Hintergrund gerechnet: Schlüssel, Ergebnis, Beginn
    rechnet: Option<(String, std::sync::mpsc::Receiver<ProgCache>, Instant, std::sync::Arc<super::stand::Stand>)>,
    /// 3D-Ansicht: das Teil aus der CAD-Datei statt des gefrästen Werkstücks (None = solange es keine Bearbeitungen gibt)
    original: Option<bool>,
    /// sein Netz (Schlüssel = Lage) und das gerade entstehende
    orig_netz: Option<(String, std::sync::Arc<crate::gl3d::MeshData>)>,
    orig_neu: Option<(String, std::sync::mpsc::Receiver<crate::gl3d::MeshData>)>,
    /// Simulation öffnen, sobald das Programm fertig gerechnet ist
    sim_dann: bool,
    /// Reiter, der nur andere Knöpfe zeigt (Datei, Skizze, Ansicht)
    pub reiter: Option<crate::band::Reiter>,
    prog: Option<ProgCache>,
    dialog: Option<Dialog>,
    status: String,
    /// letzte Übergabe an Estlcam (Fenster mit den nächsten Schritten)
    /// Estlcam-Fenster im Reiter „Maschine“
    dock: super::dock::Dock,
    dock_an: bool,
    /// im Rahmen ist ein Fenster offen, das sonst unter Estlcam läge
    pub dock_pause: bool,
    est_info: Option<EstInfo>,
    est_req: bool,
    box_start: Option<Pos2>,
    /// Startpunkt der gewählten Bearbeitung per Klick setzen
    pick_start: bool,
    /// Werkstück-Nullpunkt: Fenster und Punkt anklicken
    zero_open: bool,
    pick_zero: bool,
    sender: Sender,
    ports: Vec<String>,
    port: String,
    baud: u32,
    rx_buf: usize,
    mprog: Option<MachineProg>,
    mdi: String,
    jog_step: f64,
    jog_feed: f64,
    last_dir: Option<PathBuf>,
    /// Fenster Werkzeugbibliothek / Einstellungen
    /// Shell soll die Werkzeugliste bzw. die Einstellungen zeigen
    pub tools_open: bool,
    pub settings_open: bool,
    /// Arbeitsbereich der Fräse (für alle Projekte)
    area: WorkArea,
    show_msgs: bool,
    /// Rückgängig/Wiederholen: Projektstände als JSON
    undo: Vec<String>,
    redo: Vec<String>,
    committed: String,
    dirty_check: bool,
    /// Wunsch an das Hauptprogramm: Fräs-Skizze öffnen
    pub sketch_req: bool,
    umz_skizze: Option<crate::sketch::Sketch>,
    /// Hilfe › Nach Updates suchen
    pub update_req: bool,
    /// schwebende Felder (Aufbau wie beim Drehen)
    mu: ui::MillUi,
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("FraesCAM"))
}

fn load_tools() -> Option<Vec<Tool>> {
    let p = config_path()?.join("werkzeuge.json");
    let s = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&s).ok()
}

fn save_tools(tools: &[Tool]) -> Result<PathBuf, String> {
    let dir = config_path().ok_or("Kein Konfigurationsordner")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join("werkzeuge.json");
    std::fs::write(&p, serde_json::to_string_pretty(tools).unwrap()).map_err(|e| e.to_string())?;
    Ok(p)
}

/// Ergebnis von „Mit Estlcam CNC fräsen“
#[derive(Clone)]
struct EstInfo {
    file: PathBuf,
    ok: bool,
    lines: Vec<String>,
}

/// gemerkter Pfad zu Estlcam12_CNC.exe
fn estlcam_exe() -> Option<PathBuf> {
    let saved = config_path().and_then(|d| std::fs::read_to_string(d.join("estlcam.txt")).ok()).map(|s| PathBuf::from(s.trim())).filter(|p| p.is_file());
    saved.or_else(|| super::estlcam::find_exe(&super::estlcam::program_roots()))
}

fn load_area() -> WorkArea {
    config_path()
        .and_then(|d| std::fs::read_to_string(d.join("maschine.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_area(a: &WorkArea) -> Result<PathBuf, String> {
    let dir = config_path().ok_or("Kein Konfigurationsordner")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join("maschine.json");
    std::fs::write(&p, serde_json::to_string_pretty(a).unwrap()).map_err(|e| e.to_string())?;
    Ok(p)
}

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}
fn c32a(c: [u8; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

const ORANGE: Color32 = Color32::from_rgb(255, 150, 30);

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let tools = load_tools().unwrap_or_else(default_tools);
        let ports = sender::list_ports();
        let port = ports.first().cloned().unwrap_or_default();
        let mut app = App {
            sim: None,
            teil3d: None,
            bild: None,
            modell: None,
            lade: Default::default(),
            auto_zeichnung: None,
            auto_merk: Default::default(),
            blaetter: Default::default(),
            auto_bericht: None,
            auto_req: false,
            preview_hm: None,
            bahn3: None,
            path_mesh: None,
            paths3d: true,
            gewicht: Default::default(),
            sim_bahnen: true,
            mesh_res: 600.0,
            path_at: Instant::now(),
            demo_zoom: None,
            hm_mesh: Default::default(),
            sim_on: false,
            project: Project { tools, ..Default::default() },
            sel: BTreeSet::new(),
            sel_op: None,
            sel_tool: 0,
            tool_tab: 0,
            cut_mat: 2,
            tool_cam: crate::view3d::Cam3 { yaw: -0.6, elev: 0.35, s: 4.0, c: [0.0; 3], pan: Vec2::ZERO, fitted: false },
            view: View::new(),
            mview: View::new(),
            show_width: true,
            show_rapids: true,
            mode: Mode::Cam,
            tab: RightTab::Bearbeitung,
            prog_key: String::new(),
            rechnet: None,
            original: None,
            orig_netz: None,
            orig_neu: None,
            sim_dann: false,
            reiter: None,
            prog: None,
            dialog: None,
            dock: Default::default(),
            dock_pause: false,
            dock_an: config_path().and_then(|d| std::fs::read_to_string(d.join("steuerung.txt")).ok()).map_or_else(|| estlcam_exe().is_some(), |s| s.trim() == "estlcam"),
            est_info: None,
            est_req: false,
            status: "DXF-Datei öffnen oder hineinziehen, Konturen anklicken, Bearbeitung zuweisen.".into(),
            box_start: None,
            pick_start: false,
            zero_open: false,
            pick_zero: false,
            sender: Sender::new(),
            ports,
            port,
            baud: 115200,
            rx_buf: 1000,
            mprog: None,
            mdi: String::new(),
            jog_step: 1.0,
            jog_feed: 1500.0,
            last_dir: None,
            tools_open: false,
            settings_open: false,
            area: load_area(),
            show_msgs: false,
            undo: Vec::new(),
            redo: Vec::new(),
            committed: String::new(),
            dirty_check: true,
            mu: Default::default(),
            sketch_req: false,
            umz_skizze: None,
            update_req: false,
        };
        // im gemeinsamen Programm: nur Fräs-Projekte hier öffnen
        if let Some(a) = crate::uikit::start_datei(".fcam", "fraesen") {
            app.open_path(a);
        }
        if let Ok(v) = std::env::var("FRAESCAM_DEMO") {
            // nur für Bildschirmfotos: Konturen wählen, Ansicht wählen
            for part in v.split(',') {
                match part {
                    "3d" => app.view.d3 = true,
                    x if x.starts_with("auto=") => app.auto_oeffnen(PathBuf::from(&x[5..])),
                    x if x.starts_with("teil=") => app.open_3d(PathBuf::from(&x[5..])),
                    x if x.starts_with("zoom=") => {
                        let v: Vec<f64> = x[5..].split(':').filter_map(|q| q.parse().ok()).collect();
                        if v.len() == 3 {
                            app.demo_zoom = Some((v[0], v[1], v[2]));
                        }
                    }
                    x if x.starts_with("mres=") => app.mesh_res = x[5..].parse().unwrap_or(600.0),
                    x if x.starts_with("tilt=") => app.view.tilt = x[5..].parse().unwrap_or(0.9),
                    "width" => app.show_width = true,
                    "roh" | "rohrund" => {
                        app.mu.roh = true;
                        app.mu.roh_rund = part == "rohrund";
                        app.project.stock = Some(app.project.stock_around(app.mu.roh_rund));
                    }
                    "tools" => app.tools_open = true,
                    x if x.starts_with("ttab") => app.tool_tab = x[4..].parse().unwrap_or(0),
                    x if x.starts_with("tsel") => app.sel_tool = x[4..].parse::<usize>().unwrap_or(0).min(app.project.tools.len().saturating_sub(1)),
                    "settings" => app.settings_open = true,
                    "zero" => app.zero_open = true,
                    "adv" => app.mu.adv = true,
                    "text" => app.new_text(),
                    "teilweise" => app.project.teilweise = true,
                    "autoz" => app.auto_zeichnung_auf(),
                    x if x.starts_with("laden=") => app.laden(x[6..].split(';').map(PathBuf::from).collect(), None),
                    x if x.starts_with("wahl=") => app.sel_op = x[5..].parse().ok(),
                    "menue" => {
                        app.sel = (0..app.project.contours.len()).collect();
                        app.mu.platte.offen = true;
                    }
                    "fuellen" => {
                        app.sel = (0..app.project.contours.len()).collect();
                        app.mu.platte.offen = true;
                        app.platte_start(true);
                    }
                    "anordnen" => {
                        app.sel = (0..app.project.contours.len()).collect();
                        app.mu.arrange = true;
                    }
                    x if x.starts_with("op=") => {
                        app.sel_op = x[3..].parse().ok();
                    }
                    x if x.starts_with("fun=") => {
                        if let Some(k) = OpKind::ALL.iter().find(|k| k.label() == &x[4..]) {
                            app.start_kind(*k);
                        }
                    }
                    "estlcam" => app.est_req = true,
                    x if x.starts_with("zpos=") => {
                        app.project.zero.pos = match &x[5..] {
                            "rv" => ZeroPos::RechtsVorne,
                            "m" => ZeroPos::Mitte,
                            "z" => ZeroPos::Zeichnung,
                            "rh" => ZeroPos::RechtsHinten,
                            _ => ZeroPos::LinksVorne,
                        }
                    }
                    x if x.starts_with("area=") => {
                        let v: Vec<f64> = x[5..].split(':').filter_map(|q| q.parse().ok()).collect();
                        if v.len() >= 3 {
                            app.area = WorkArea { enabled: true, x: v[0], y: v[1], z: v[2], zero: (v.len() >= 5).then(|| P::new(v[3], v[4])), ..WorkArea::default() };
                        }
                    }
                    "machine" => app.mode = Mode::Maschine,
                    "sim" => app.sim_on = true,
                    x if x.starts_with("t=") => {
                        app.refresh_program();
                        while let Some(r) = app.rechnet.take() {
                            app.prog = r.1.recv().ok(); // nur für Bildschirmfotos
                        }
                        app.build_sim();
                        if let (Ok(f), Some(s)) = (x[2..].parse::<f64>(), app.sim.as_mut()) {
                            s.t = s.total * f;
                        }
                    }
                    x if x.starts_with("tempo=") => {
                        if let (Ok(f), Some(s)) = (x[6..].parse::<f64>(), app.sim.as_mut()) {
                            s.speed = f;
                            s.playing = true;
                        }
                    }
                    x if x.starts_with("op") => app.sel_op = x[2..].parse().ok(),
                    _ => {}
                }
            }
        }
        app
    }

    // ------------------------------------------------------------------ Daten

    /// Neue Zeichnung: Konturen ersetzen, Bearbeitungen zurücksetzen
    fn set_drawing(&mut self, raw: Vec<dxf::RawPath>, path: &std::path::Path) {
        let cs = build_contours(raw, self.project.settings.join_tol);
        let n_closed = cs.iter().filter(|c| c.closed).count();
        let n_circ = cs.iter().filter(|c| c.circle.is_some()).count();
        self.status = format!(
            "{}: {} Konturen ({} geschlossen, {} Kreise, {} offen)",
            path.file_name().unwrap_or_default().to_string_lossy(),
            cs.len(),
            n_closed,
            n_circ,
            cs.len() - n_closed
        );
        self.project.contours = cs;
        self.project.texts.clear();
        self.project.ops.clear();
        self.project.stock = None;
        self.project.zero.rohteil = false;
        self.project.source_name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        self.modell = None;
        self.original = None;
        self.auto_bericht = None;
        self.sel.clear();
        self.sel_op = None;
        self.view.fitted = false;
    }

    /// STEP/STL: Fenster zum Drehen und Fläche wählen
    fn open_3d(&mut self, path: PathBuf) {
        self.last_dir = path.parent().map(|p| p.to_path_buf());
        self.teil3d = Some(Box::new(super::teil3d::Teil3d::neu(path)));
    }

    fn bild_fenster(&mut self, ctx: &egui::Context) {
        use super::bildfenster::Ergebnis;
        let Some(b) = self.bild.as_mut() else { return };
        match b.zeigen(ctx) {
            Ergebnis::Offen => {}
            Ergebnis::Zu => {
                self.bild = None;
                self.laden_weiter();
            }
            Ergebnis::Nehmen(raw, skizze) => {
                let p = b.pfad.clone();
                self.bild = None;
                let vorher = if self.lade.dazu { self.project.contours.len() } else { 0 };
                self.aufnehmen(raw, &p);
                self.view.d3 = false;
                self.laden_weiter();
                if skizze {
                    self.sel = (vorher..self.project.contours.len()).collect();
                    self.umzeichnen_mit(0.12);
                }
            }
        }
    }

    fn teil3d_fenster(&mut self, ctx: &egui::Context) {
        use super::teil3d::Ergebnis;
        let Some(t) = self.teil3d.as_mut() else { return };
        match t.zeigen(ctx) {
            Ergebnis::Offen => {}
            Ergebnis::Zu => {
                self.teil3d = None;
                self.laden_weiter();
            }
            Ergebnis::Anderes => {
                if let Some(p) = self.teil_waehlen() {
                    self.modell = None;
                    self.teil3d = None;
                    self.auto_datei(p);
                }
            }
            Ergebnis::Fertig(e, roh) => {
                let mut t = self.teil3d.take().unwrap();
                t.auto_aus();
                let name = t.pfad.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let gezeichnet = self.project.stock.is_some();
                let pr = &mut self.project;
                pr.contours = e.contours;
                pr.ops = e.ops;
                pr.texts.clear();
                pr.sketch = None;
                pr.source_name = name;
                pr.stock = Some(roh);
                if !gezeichnet {
                    // X0 Y0 an der vorderen linken Ecke des Rohteils
                    pr.zero.rohteil = true;
                    pr.zero.pos = ZeroPos::LinksVorne;
                }
                self.modell = Some(t);
                self.original = None;
                self.sel.clear();
                self.sel_op = None;
                self.mode = Mode::Cam;
                self.sim_on = false;
                self.sim = None;
                self.view.d3 = false;
                self.view.fitted = false;
                self.prog_key.clear();
                let n = self.project.ops.len();
                self.status = format!("G-Code automatisch: {} Bearbeitungen angelegt", n);
                let min = e.minuten;
                self.auto_bericht = Some((format!("{} Bearbeitungen · {} {} · rund {}:{:02} min", n, e.werkzeuge, if e.werkzeuge == 1 { "Werkzeug" } else { "Werkzeugeinsätze" }, min as i64, ((min - min.floor()) * 60.0) as i64), e.hinweise));
            }
            Ergebnis::Nehmen(d, netz) => {
                let p = t.pfad.clone();
                let teil = self.teil3d.take();
                match dxf::parse_dxf(&d, 0.002) {
                    Ok(raw) => {
                        let allein = !self.lade.dazu;
                        let vorher = if allein { 0 } else { self.project.contours.len() };
                        self.aufnehmen(raw, &p);
                        if let Some((netz, lo)) = netz {
                            // Netz an die Umrisse hängen, passend zur Lage der neuen Konturen
                            let mut bb = BBox::empty();
                            for q in self.project.contours.iter().skip(vorher).flat_map(|c| c.pts.iter()) {
                                bb.add(*q);
                            }
                            if bb.is_valid() {
                                let lage = anordnen::Abb::schieben(P::new(bb.min.x - lo[0], bb.min.y - lo[1]));
                                for c in self.project.contours.iter_mut().skip(vorher).filter(|c| c.closed && c.depth == 0) {
                                    c.relief = Some(super::relief::Relief { netz, lage, z0: 0.0, grenze: false });
                                }
                            }
                        }
                        if allein {
                            self.modell = teil;
                        }
                        self.view.d3 = false;
                        self.laden_weiter();
                    }
                    Err(e) => self.status = format!("Fehler: {}", e),
                }
            }
        }
    }

    fn teil_waehlen(&self) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new().set_title("3D-Teil oder Zeichnung für den automatischen G-Code wählen").add_filter("3D-Teil oder Zeichnung", &crate::uikit::endungen(&["step", "stp", "stl", "dxf", "svg"]));
        if let Some(dir) = &self.last_dir {
            d = d.set_directory(dir);
        }
        d.pick_file()
    }

    /// Datei für die Automatik: 3D-Teil ins 3D-Fenster, Zeichnung laden und nach den Tiefen fragen
    fn auto_datei(&mut self, p: PathBuf) {
        if p.extension().map_or(false, |e| e.eq_ignore_ascii_case("dxf") || e.eq_ignore_ascii_case("svg")) {
            self.laden(vec![p], Some(false));
            if self.project.contours.iter().any(|c| c.closed) {
                self.auto_zeichnung_auf();
            }
        } else {
            self.auto_oeffnen(p);
        }
    }

    fn auto_oeffnen(&mut self, p: PathBuf) {
        self.last_dir = p.parent().map(|p| p.to_path_buf());
        let mut t = Box::new(super::teil3d::Teil3d::neu(p));
        t.auto_modus(self.project.stock.clone(), self.project.tools.clone(), self.project.settings.clone(), !self.project.contours.is_empty());
        self.teil3d = Some(t);
    }

    /// „G-Code automatisch“: das 3D-Teil der Zeichnung nehmen oder danach fragen
    pub fn auto_start(&mut self) {
        self.auto_bericht = None;
        if let Some(mut t) = self.modell.take() {
            t.auto_modus(self.project.stock.clone(), self.project.tools.clone(), self.project.settings.clone(), !self.project.ops.is_empty());
            self.teil3d = Some(t);
        } else if self.project.contours.iter().any(|c| c.closed) {
            self.auto_zeichnung_auf();
        } else if let Some(p) = self.teil_waehlen() {
            self.auto_datei(p);
        }
    }

    fn auto_bericht_fenster(&mut self, ctx: &egui::Context) {
        let Some((kopf, hin)) = &self.auto_bericht else { return };
        let (sim, zu) = crate::uikit::auto_bericht(ctx, "auto_bericht", kopf, "Das Programm wurde simuliert und mit den Vorgaben verglichen.", hin, "Spannpratzen und Schraubstock kennt Chiply nicht. Vor dem Start immer die Simulation ansehen.");
        if sim {
            self.refresh_program();
            if self.rechnet.is_some() {
                self.sim_dann = true;
            } else {
                self.build_sim();
                self.sim_on = true;
            }
        }
        if zu {
            self.auto_bericht = None;
        }
    }

    /// `dazu`: None = nachfragen, wenn schon etwas da ist
    fn open_dxf_dialog(&mut self, dazu: Option<bool>) {
        use crate::uikit::{endungen, FRAES_ALLES, FRAES_TEIL};
        let mut d = rfd::FileDialog::new();
        if dazu != Some(true) {
            d = d.add_filter("Alle lesbaren Dateien", &endungen(FRAES_ALLES));
        }
        d = d.add_filter("Zeichnung, Bild oder 3D-Teil", &endungen(FRAES_TEIL)).add_filter("Zeichnung (DXF, SVG)", &endungen(&["dxf", "svg"])).add_filter("3D-Teil (STEP, STL)", &endungen(&["step", "stp", "stl"])).add_filter("Bild (PNG, JPG)", &endungen(crate::uikit::BILDER));
        if dazu != Some(true) {
            d = d.add_filter("Chiply-Fräsprojekt", &endungen(&["fcam"])).add_filter("G-Code", &endungen(&["nc", "gcode", "ngc", "tap", "txt"]));
        }
        if let Some(dir) = &self.last_dir {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.set_title("Dateien laden (mehrere mit Strg oder Umschalt)").pick_files() {
            self.laden(p, dazu);
        }
    }

    fn save_project(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter("FräsCAM-Projekt", &["fcam"]).set_file_name(format!(
            "{}.fcam",
            if self.project.source_name.is_empty() { "projekt" } else { &self.project.source_name }
        ));
        if let Some(dir) = &self.last_dir {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.save_file() {
            match super::relief::projekt_text(&self.project) {
                Ok(s) => match std::fs::write(&p, s) {
                    Ok(_) => self.status = format!("Projekt gespeichert: {}", p.display()),
                    Err(e) => self.status = format!("Fehler beim Speichern: {}", e),
                },
                Err(e) => self.status = format!("Fehler: {}", e),
            }
        }
    }

    /// Datei von der Kommandozeile / „Öffnen mit“
    pub fn open_path(&mut self, p: PathBuf) {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "dxf" | "svg" | "step" | "stp" | "stl" | "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "heic" => self.laden(vec![p], Some(false)),
            "fcam" => self.load_project(p),
            "nc" | "gcode" | "ngc" | "tap" | "txt" => {
                if let Ok(s) = std::fs::read_to_string(&p) {
                    self.load_machine_program(p.file_name().unwrap_or_default().to_string_lossy().to_string(), &s);
                    self.mode = Mode::Maschine;
                }
            }
            _ => self.status = format!("Unbekannter Dateityp: {}", p.display()),
        }
    }

    fn open_project(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter("FräsCAM-Projekt", &["fcam"]);
        if let Some(dir) = &self.last_dir {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.pick_file() {
            self.load_project(p);
        }
    }

    pub fn load_project(&mut self, p: PathBuf) {
        {
            match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<Project>(&s).map_err(|e| e.to_string())) {
                Ok(mut pr) => {
                    let fehlt = super::relief::netze_laden(&mut pr);
                    analyze_nesting(&mut pr.contours);
                    fix_islands(&mut pr);
                    self.project = pr;
                    self.sel.clear();
                    self.sel_op = None;
                    self.view.fitted = false;
                    self.status = format!("Projekt geladen: {}{}", p.display(), if fehlt > 0 { " · 3D-Fläche unlesbar, das Teil bitte neu laden" } else { "" });
                    self.merge_tool_library();
                    self.last_dir = p.parent().map(|x| x.to_path_buf());
                }
                Err(e) => self.status = format!("Projekt nicht lesbar: {}", e),
            }
        }
    }

    fn refresh_program(&mut self) {
        // fertig gerechnetes Programm abholen
        if let Some((key, rx, _, st)) = &self.rechnet {
            match rx.try_recv() {
                Ok(p) => {
                    if *key == self.prog_key {
                        self.prog = Some(p);
                        self.sim = None;
                        // Vorschau und Bahnen im Raum gehören noch zum alten Programm
                        (self.preview_hm, self.bahn3, self.path_mesh) = (None, None, None);
                    }
                    self.rechnet = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.status = if st.abgebrochen() { "Berechnung abgebrochen. Sie startet neu, sobald du etwas an den Bearbeitungen änderst.".into() } else { "Fehler: Die 3D-Bahnen ließen sich nicht berechnen.".into() };
                    self.rechnet = None;
                }
            }
        }
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for c in &self.project.contours {
                c.pts.iter().for_each(|q| (q.x.to_bits(), q.y.to_bits()).hash(&mut h));
                c.relief.as_ref().map(|r| (r.netz, r.lage.t.x.to_bits(), r.lage.t.y.to_bits(), r.lage.m.map(f64::to_bits))).hash(&mut h);
            }
            serde_json::to_string(&(&self.project.ops, &self.project.tools, &self.project.settings, self.project.contours.len(), h.finish(), &self.area)).unwrap_or_default()
        };
        if key == self.prog_key || self.rechnet.is_some() {
            return;
        }
        let gleich = self.prog.is_some() && self.project.ops.iter().any(|o| o.enabled && o.kind.ist_3d());
        self.prog_key = key.clone();
        self.sim = None;
        if !self.project.ops.iter().any(|o| o.enabled && o.kind.ist_3d()) {
            self.prog = Some(programm(&self.project, &self.area));
            return;
        }
        // 3D-Bahnen dauern länger: im Hintergrund, bis dahin bleibt das alte Bild stehen
        let (tx, rx) = std::sync::mpsc::channel();
        let (p, a) = (self.project.clone(), self.area.clone());
        let stand = std::sync::Arc::new(super::stand::Stand::default());
        let st = stand.clone();
        std::thread::spawn(move || {
            if let Some(r) = super::stand::mit(&st, || programm(&p, &a)) {
                let _ = tx.send(r);
            }
        });
        // schon einmal gerechnete Bahnen sind sofort da
        match rx.recv_timeout(std::time::Duration::from_millis(60)) {
            Ok(p) => self.prog = Some(p),
            Err(_) => {
                if !gleich {
                    self.prog = None;
                }
                self.rechnet = Some((key, rx, Instant::now(), stand));
            }
        }
    }

    /// Hinweis im Bild, solange die 3D-Bahnen gerechnet werden
    fn rechnet_anzeige(&self, ctx: &egui::Context, rect: Rect) {
        let Some((_, _, t0, stand)) = &self.rechnet else { return };
        let sek = t0.elapsed().as_secs_f64();
        if sek < 0.3 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        egui::Area::new(egui::Id::new("rechnet3d")).order(egui::Order::Foreground).pivot(egui::Align2::CENTER_TOP).fixed_pos(rect.center_top() + Vec2::new(0.0, 14.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| {
                if super::stand::anzeige(ui, stand, 340.0, sek) {
                    stand.abbrechen();
                }
            });
        });
    }

    /// Lagen des 3D-Teils in der Zeichnung (bei Kopien mehrere)
    fn teile_3d(&self) -> Vec<super::relief::Relief> {
        let mut v: Vec<super::relief::Relief> = Vec::new();
        for r in self.project.contours.iter().filter_map(|c| c.relief.as_ref()) {
            if !v.iter().any(|x| x.netz == r.netz && x.lage == r.lage) {
                v.push(r.clone());
            }
        }
        v
    }

    /// Zeigt die 3D-Ansicht gerade das Teil aus der CAD-Datei?
    fn zeigt_original(&self) -> bool {
        self.view.d3 && !self.sim_on && self.original.unwrap_or(!self.project.ops.iter().any(|o| o.enabled)) && self.project.contours.iter().any(|c| c.relief.is_some())
    }

    fn original_netz(&mut self, ctx: &egui::Context) -> Option<std::sync::Arc<crate::gl3d::MeshData>> {
        let teile = self.teile_3d();
        let key = teile.iter().map(|r| format!("{}{:?}{}|", r.netz, r.lage, r.z0)).collect::<String>();
        if let Some((k, rx)) = &self.orig_neu {
            match rx.try_recv() {
                Ok(m) => {
                    self.orig_netz = Some((k.clone(), std::sync::Arc::new(m)));
                    self.orig_neu = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                Err(_) => {
                    self.orig_netz = Some((k.clone(), Default::default()));
                    self.orig_neu = None;
                }
            }
        }
        if self.orig_neu.is_none() && self.orig_netz.as_ref().map_or(true, |n| n.0 != key) {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut m = crate::gl3d::MeshData::default();
                for r in &teile {
                    m.append(&super::relief::bild(r, crate::gl3d::rgba(crate::simkit::FERTIG3)));
                }
                let _ = tx.send(m);
            });
            self.orig_neu = Some((key, rx));
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        self.orig_netz.as_ref().map(|n| n.1.clone())
    }

    fn gcode_files(&self, force_m6: bool) -> Option<Vec<(String, String)>> {
        let prog = self.prog.as_ref()?;
        let mut s = self.project.settings.clone();
        if force_m6 {
            s.tool_change = ToolChangeMode::M6;
            s.target = Target::GrblHal;
        }
        let title = if self.project.source_name.is_empty() { "FraesCAM".to_string() } else { self.project.source_name.clone() };
        // auf den Werkstück-Nullpunkt umrechnen
        let (o, dz) = self.project.zero_xyz();
        let mv = cam::shift_moves(&prog.moves, o, dz);
        Some(gcode::write(&mv, &s, &title).files)
    }

    /// Programm noch in Arbeit? Dann gibt es weder G-Code noch Simulation.
    fn noch_am_rechnen(&mut self) -> bool {
        if self.rechnet.is_some() {
            self.status = "Die 3D-Bahnen werden noch gerechnet – gleich noch einmal versuchen.".into();
        }
        self.rechnet.is_some()
    }

    fn export_gcode(&mut self) {
        if self.noch_am_rechnen() {
            return;
        }
        if let Some(p) = &self.prog {
            if !p.errors.is_empty() {
                self.status = "Programm hat Fehler – bitte zuerst beheben (siehe links unten).".into();
                return;
            }
        }
        let Some(files) = self.gcode_files(false) else { return };
        let name = if self.project.source_name.is_empty() { "programm".to_string() } else { self.project.source_name.clone() };
        let mut d = rfd::FileDialog::new().add_filter("G-Code", &["nc", "gcode", "ngc", "tap"]).set_file_name(format!("{}.nc", name));
        if let Some(dir) = &self.last_dir {
            d = d.set_directory(dir);
        }
        if let Some(path) = d.save_file() {
            let mut written = Vec::new();
            if files.len() == 1 {
                if let Err(e) = std::fs::write(&path, &files[0].1) {
                    self.status = format!("Fehler beim Schreiben: {}", e);
                    return;
                }
                written.push(path.display().to_string());
            } else {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let ext = path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or("nc".into());
                for (i, (label, code)) in files.iter().enumerate() {
                    let fname = format!("{}_{}_{}.{}", stem, i + 1, label, ext);
                    let p = path.with_file_name(fname);
                    if let Err(e) = std::fs::write(&p, code) {
                        self.status = format!("Fehler beim Schreiben: {}", e);
                        return;
                    }
                    written.push(p.file_name().unwrap().to_string_lossy().to_string());
                }
            }
            self.status = format!("G-Code gespeichert: {}", written.join(", "));
        }
    }

    /// „Mit Estlcam CNC fräsen“: Programm im Estlcam-Format speichern und in der Estlcam-Steuerung öffnen.
    /// Es fährt nichts von selbst los – Nullpunkt und Start bleiben in Estlcam.
    fn mill_with_estlcam(&mut self, ctx: &egui::Context) {
        if self.noch_am_rechnen() {
            return;
        }
        let Some(p) = &self.prog else {
            self.status = "Noch keine Bearbeitung angelegt.".into();
            return;
        };
        if !p.errors.is_empty() {
            self.status = "Programm hat Fehler – bitte zuerst beheben (siehe links unten).".into();
            return;
        }
        let mut s = self.project.settings.clone();
        s.target = Target::Estlcam;
        s.tool_change = ToolChangeMode::M6;
        let name = if self.project.source_name.is_empty() { "programm".to_string() } else { self.project.source_name.clone() };
        let (o, dz) = self.project.zero_xyz();
        let mv = cam::shift_moves(&p.moves, o, dz);
        let out = gcode::write(&mv, &s, &name);
        let Some((_, code)) = out.files.first() else { return };
        let bad = super::estlcam::check(code);
        if !bad.is_empty() {
            self.status = format!("Nicht übergeben – {} Zeilen passen nicht zu Estlcam: {}", bad.len(), bad[0]);
            return;
        }
        let zmin = gcode::parse(code).segs.iter().map(|q| q.b.z).fold(0.0, f64::min);
        let mut lines = Vec::new();
        let mut tools: Vec<String> = Vec::new();
        for op in self.project.ops.iter().filter(|o| o.enabled) {
            if let Some(t) = self.project.tool(op.tool_id) {
                if !tools.contains(&t.label()) {
                    tools.push(t.label());
                }
            }
        }
        lines.push(format!("Werkzeuge: {}", tools.join(", ")));
        lines.push(format!("Nullpunkt: {}, Z0 = {}", self.project.zero.pos.label(), if self.project.zero.bottom { "Unterkante Material" } else { "Oberkante Material" }));
        lines.push(format!("Tiefster Punkt: Z {} mm", fmt_num(zmin)));
        if !p.warnings.is_empty() {
            lines.push(format!("Achtung: {} Hinweise im Programm, z. B. {}", p.warnings.len(), p.warnings[0]));
        }
        let Some(dir) = super::estlcam::out_dir() else {
            self.status = "Kein Dokumente-Ordner gefunden.".into();
            return;
        };
        let file = match super::estlcam::write_numbered(&dir, &name, code) {
            Ok(f) => f,
            Err(e) => {
                self.status = format!("Fehler beim Schreiben: {}", e);
                return;
            }
        };
        // Pfad in die Zwischenablage, falls Estlcam die Datei nicht selbst lädt
        ctx.copy_text(file.display().to_string());
        let exe = estlcam_exe().or_else(|| {
            let e = rfd::FileDialog::new().set_title("Estlcam-Steuerung wählen (Estlcam12_CNC.exe)").add_filter("Estlcam CNC", &["exe"]).pick_file()?;
            if let Some(d) = config_path() {
                let _ = std::fs::create_dir_all(&d);
                let _ = std::fs::write(d.join("estlcam.txt"), e.display().to_string());
            }
            Some(e)
        });
        // läuft Estlcam schon, darf kein zweites dazukommen: Nur eines kann mit der Maschine reden
        let schon = super::dock::Dock::laeuft();
        let res = match &exe {
            _ if schon => Ok(()),
            Some(e) => super::estlcam::launch(e, &file),
            None => Err("Estlcam12_CNC.exe nicht gefunden".into()),
        };
        self.status = match &res {
            Ok(_) => format!("An Estlcam übergeben: {}", file.display()),
            Err(e) => format!("Datei gespeichert, Estlcam aber nicht gestartet: {}", e),
        };
        if let Err(e) = &res {
            lines.push(format!("Estlcam wurde nicht gestartet: {}", e));
        }
        if schon {
            lines.insert(0, "Estlcam ist schon offen. Dort die Datei öffnen und mit Strg+V den Pfad einfügen, er liegt in der Zwischenablage.".into());
        }
        self.est_info = Some(EstInfo { file, ok: res.is_ok(), lines });
        if self.dock_an {
            self.mode = Mode::Maschine;
        }
    }

    fn dock_setzen(&mut self, an: bool) {
        self.dock_an = an;
        if !an {
            self.dock.loesen();
        }
        if let Some(d) = config_path() {
            let _ = std::fs::create_dir_all(&d);
            let _ = std::fs::write(d.join("steuerung.txt"), if an { "estlcam" } else { "chiply" });
        }
    }

    /// eine andere Seite ist offen
    pub fn dock_weg(&mut self) {
        self.dock.weg();
    }

    fn estlcam_oeffnen(&mut self) {
        let exe = estlcam_exe().or_else(|| {
            let e = rfd::FileDialog::new().set_title("Estlcam-Steuerung wählen (Estlcam12_CNC.exe)").add_filter("Estlcam CNC", &["exe"]).pick_file()?;
            if let Some(d) = config_path() {
                let _ = std::fs::create_dir_all(&d);
                let _ = std::fs::write(d.join("estlcam.txt"), e.display().to_string());
            }
            Some(e)
        });
        if let Some(e) = exe.filter(|_| !super::dock::Dock::laeuft()) {
            self.status = match super::estlcam::oeffnen(&e) {
                Ok(_) => "Estlcam wird geöffnet …".into(),
                Err(e) => format!("Estlcam nicht gestartet: {e}"),
            };
        }
    }

    /// Reiter „Maschine“ mit dem Estlcam-Fenster
    fn dock_seite(&mut self, ctx: &egui::Context) {
        use super::dock::{Lage, Zustand};
        if let Some(i) = self.est_info.clone() {
            // Hinweise zur Übergabe stehen darüber, ein Fenster läge unter Estlcam
            egui::TopBottomPanel::top("est_hinweis").show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if i.ok { "Programm übergeben" } else { "Programm gespeichert, Estlcam bitte selbst öffnen" }).strong());
                    ui.label(RichText::new(i.file.display().to_string()).monospace().small());
                    if ui.button("Pfad kopieren").clicked() {
                        ui.ctx().copy_text(i.file.display().to_string());
                    }
                    if ui.button("Ausblenden").clicked() {
                        self.est_info = None;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for l in &i.lines {
                        ui.label(RichText::new(format!("•  {l}   ")).size(12.5));
                    }
                });
                ui.add_space(4.0);
            });
        }
        let r = egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::from_rgb(24, 26, 30))).show(ctx, |ui| ui.max_rect()).inner;
        let k = ctx.pixels_per_point();
        let px = |v: f32| (v * k).round() as i32;
        let frei = Lage { x: px(r.left()), y: px(r.top()), b: px(r.right()) - px(r.left()), h: px(r.bottom()) - px(r.top()) };
        // ein offenes Chiply-Fenster hat Vorrang
        let z = if self.settings_open || self.dock_pause || egui::Popup::is_any_open(ctx) { self.dock.weg(); return } else { self.dock.zeigen(frei) };
        ctx.request_repaint_after(std::time::Duration::from_millis(if z == Zustand::Weg { 700 } else { 60 }));
        let mut los = false;
        match z {
            Zustand::Da => {}
            Zustand::ZuGross => self.status = "Estlcam braucht mehr Platz. Chiply größer machen oder die Knöpfe oben mit Doppelklick auf den Reiter einklappen.".into(),
            Zustand::Weg | Zustand::Gesperrt => {
                egui::Area::new(egui::Id::new("est_leer")).order(egui::Order::Middle).pivot(egui::Align2::CENTER_CENTER).fixed_pos(r.center()).show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.vertical_centered(|ui| {
                        if z == Zustand::Gesperrt {
                            ui.label(RichText::new("Windows lässt das Andocken nicht zu").size(18.0).strong());
                            ui.label("Estlcam läuft vermutlich mit Administratorrechten. Starte es ohne, dann legt Chiply es hierher. Du kannst es auch einfach als eigenes Fenster benutzen.");
                        } else {
                            ui.label(RichText::new("Estlcam ist nicht offen").size(18.0).strong());
                            ui.label("Sein Fenster erscheint hier, sobald es läuft. Nullpunkt, Start, Pause und Handrad bleiben in Estlcam.");
                            ui.add_space(8.0);
                            los = ui.add(egui::Button::new(RichText::new("Estlcam öffnen").strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent()).min_size(egui::vec2(150.0, 34.0))).clicked();
                        }
                    });
                });
            }
        }
        if los {
            self.estlcam_oeffnen();
        }
    }

    fn est_window(&mut self, ctx: &egui::Context) {
        if self.dock_an && self.mode == Mode::Maschine {
            return;
        }
        let Some(info) = &self.est_info else { return };
        let mut open = true;
        let mut close = false;
        egui::Window::new("Mit Estlcam CNC fräsen").open(&mut open).collapsible(false).resizable(false).default_width(470.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(RichText::new(if info.ok { "Programm gespeichert, Estlcam wurde gestartet." } else { "Programm gespeichert – Estlcam bitte selbst öffnen." }).strong().size(15.0));
            ui.add_space(4.0);
            ui.label(RichText::new(info.file.display().to_string()).monospace().small());
            ui.add_space(6.0);
            for l in &info.lines {
                ui.label(format!("•  {}", l));
            }
            ui.add_space(6.0);
            ui.label("Ist in Estlcam kein Programm geladen? Dort die Datei öffnen und mit Strg+V den Pfad einfügen – er liegt schon in der Zwischenablage.");
            ui.label("Einheiten in Estlcam: mm und mm/min. Nullpunkt setzen und Start machst du in Estlcam.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Pfad nochmals kopieren").clicked() {
                    ui.ctx().copy_text(info.file.display().to_string());
                }
                #[cfg(windows)]
                if ui.button("Ordner öffnen").clicked() {
                    if let Some(d) = info.file.parent() {
                        let _ = std::process::Command::new("explorer").arg(d).spawn();
                    }
                }
                if ui.button("Schließen").clicked() {
                    close = true;
                }
            });
        });
        if !open || close {
            self.est_info = None;
        }
    }

    fn send_to_machine(&mut self) {
        if self.dock_an {
            // im Reiter „Maschine“ liegt Estlcam, also geht das Programm dorthin
            self.est_req = true;
            return;
        }
        if self.noch_am_rechnen() {
            return;
        }
        if let Some(p) = &self.prog {
            if !p.errors.is_empty() {
                self.status = "Programm hat Fehler – bitte zuerst beheben.".into();
                return;
            }
        }
        let Some(files) = self.gcode_files(true) else { return };
        let name = if self.project.source_name.is_empty() { "Programm".to_string() } else { self.project.source_name.clone() };
        self.load_machine_program(name, &files[0].1);
        self.mode = Mode::Maschine;
    }

    fn load_machine_program(&mut self, name: String, code: &str) {
        let parsed = gcode::parse(code);
        let mut bb = BBox::empty();
        for s in &parsed.segs {
            bb.add(s.a.xy());
            bb.add(s.b.xy());
        }
        let lines: Vec<(usize, String)> = code
            .lines()
            .enumerate()
            .filter_map(|(i, l)| {
                let c = sender::clean_line(l);
                if c.is_empty() || c == "%" {
                    None
                } else {
                    Some((i, c))
                }
            })
            .collect();
        self.mprog = Some(MachineProg { name, lines, runs: runs_from_segs(&parsed.segs, Some(&parsed.seg_line)), bbox: bb, errors: parsed.errors });
        self.mview.fitted = false;
    }

    fn add_op(&mut self, kind: OpKind) {
        let contours: Vec<usize> = self.sel.iter().copied().collect();
        if contours.is_empty() {
            return;
        }
        // Werte wie vor dem Klicken eingestellt (Karte unten rechts), Werkzeug = das in der Tabelle gewählte
        let mut op = self.mu.neu.take().filter(|o| o.kind == kind).unwrap_or_else(|| self.draft(kind));
        op.contours = contours.clone();
        if kind.is_thread() {
            // Größe nach dem Loch vorschlagen, wenn vorher keine gewählt wurde
            if self.mu.neu_thr.take().map_or(true, |t| t == op.thread.standard) {
                if let Some(t) = self.project.contours[contours[0]].circle.and_then(|(_, r)| thread::guess(2.0 * r, kind == OpKind::GewindeInnen)) {
                    op.thread.standard = t.name.to_string();
                    op.thread.major = t.major;
                    op.thread.pitch = t.pitch;
                    op.thread.angle = t.angle;
                }
            }
            op.name = format!("{} {}", kind.label(), op.thread.standard);
        }
        if kind.ist_3d() {
            match super::relief::tiefe(&self.project, contours[0]) {
                Some(t) => op.depth = ((t + op.z_top) * 1000.0).round() / 1000.0,
                None => self.status = "3D-Fräsen braucht ein 3D-Teil: STEP oder STL laden, in die Zeichnung übernehmen und den Umriss anklicken.".into(),
            }
        }
        // Außenkonturen bleiben am Schluss, damit das Teil bis dahin fest ist
        let mut at = self.project.ops.len();
        if kind != OpKind::KonturAussen {
            while at > 0 && self.project.ops[at - 1].kind == OpKind::KonturAussen {
                at -= 1;
            }
        }
        self.project.ops.insert(at, op);
        self.sel_op = Some(at);
        self.tab = RightTab::Bearbeitung;
    }

    fn op_of_contour(&self, ci: usize) -> Option<usize> {
        self.project.ops.iter().rposition(|o| o.contours.contains(&ci))
    }

    /// Werkstück nach dem ganzen Programm (für die 3D-Vorschau beim Programmieren)
    fn ensure_preview_hm(&mut self) {
        let key = format!("{:?}|{}", self.project.stock, self.prog_key);
        if self.preview_hm.as_ref().map_or(false, |p| p.0 == key) {
            return;
        }
        let Some(pc) = &self.prog else { return };
        let (segs, total) = (pc.segs.clone(), pc.total);
        let Some(mut hm) = self.sim_stock(&segs) else { return };
        hm.advance(&segs, total + 1.0);
        self.preview_hm = Some((key, hm));
    }

    /// Rohteil für Simulation und Vorschau: eingezeichnetes Rohteil, sonst ein Rechteck um Teil und Bahnen
    fn sim_stock(&self, segs: &[cam::TimedSeg]) -> Option<cam::HeightMap> {
        let (bb, top, deep) = self.sim_box(segs)?;
        // feine Spitzen (V-Nut, Gravur) brauchen ein feineres Raster, sonst verschwimmt die Kontur
        let fein = self.project.ops.iter().enumerate().any(|(i, o)| o.enabled && self.ist_gravur(i));
        let res = |b: &BBox| {
            let span = (b.max.x - b.min.x).max(b.max.y - b.min.y);
            let r = if fein { self.mesh_res.max((span / 0.05).min(1500.0)) } else { self.mesh_res };
            // große Platte, kleiner Fräser: mindestens rund acht Zellen über den Fräser, solange der Speicher reicht
            let d = self.project.ops.iter().filter(|o| o.enabled).filter_map(|o| self.project.tool(o.tool_id)).map(|t| t.diameter).fold(f64::INFINITY, f64::min);
            if !d.is_finite() {
                return r;
            }
            let flaeche = (b.max.x - b.min.x) * (b.max.y - b.min.y);
            let zelle = (d / 8.0).max((flaeche / 9.0e6 * (600.0 / self.mesh_res).clamp(0.5, 4.0)).sqrt()).max(span / 4000.0);
            r.max(span / zelle)
        };
        let Some(s) = &self.project.stock else { return Some(cam::HeightMap::with_res(bb, top, deep, res(&bb))) };
        let bottom = if s.z > 0.0 { -s.z } else { deep };
        let mut hm = cam::HeightMap::with_res(s.bbox(), top, bottom.min(top - 0.1), res(&s.bbox()));
        hm.round = s.rund.then_some((s.c, s.w / 2.0));
        hm.thick = s.z > 0.0;
        Some(hm)
    }

    fn sim_box(&self, segs: &[cam::TimedSeg]) -> Option<(BBox, f64, f64)> {
        let mut bb = BBox::empty();
        for c in &self.project.contours {
            for p in &c.pts {
                bb.add(*p);
            }
        }
        let dmax = self.project.tools.iter().map(|t| t.diameter).fold(0.0, f64::max);
        for s in segs.iter().filter(|s| !s.rapid) {
            bb.add(s.a.xy());
            bb.add(s.b.xy());
        }
        if !bb.is_valid() {
            return None;
        }
        bb.min = bb.min.sub(P::new(dmax / 2.0 + 2.0, dmax / 2.0 + 2.0));
        bb.max = bb.max.add(P::new(dmax / 2.0 + 2.0, dmax / 2.0 + 2.0));
        let top = self.project.ops.iter().map(|o| o.z_top).fold(f64::NEG_INFINITY, f64::max);
        let top = if top.is_finite() { top } else { 0.0 };
        let bottom = segs.iter().map(|s| s.b.z).fold(top, f64::min);
        Some((bb, top, bottom.min(top - 0.1)))
    }

    fn build_sim(&mut self) {
        let Some(pc) = &self.prog else { return };
        let (segs, total) = (pc.segs.clone(), pc.total);
        let Some(hm) = self.sim_stock(&segs) else { return };
        let speed = self.sim.as_ref().map(|s| s.speed).unwrap_or(10.0);
        // G-Code-Zeilen den Segmenten zuordnen (Endpunkte der Reihe nach abgleichen)
        let mut lines: Vec<String> = Vec::new();
        for (name, text) in self.gcode_files(false).unwrap_or_default() {
            if !lines.is_empty() {
                lines.push(format!("(=== nächste Datei: {} ===)", name));
            }
            lines.extend(text.lines().map(|l| l.to_string()));
        }
        let parsed = gcode::parse(&lines.join("\n"));
        let mut found: Vec<Option<usize>> = vec![None; segs.len()];
        let mut j = 0usize;
        for (k, sg) in segs.iter().enumerate() {
            let mut jj = j;
            while jj < parsed.segs.len() && jj < j + 600 {
                if parsed.segs[jj].b.dist(sg.b) < 0.02 {
                    found[k] = Some(parsed.seg_line[jj]);
                    j = jj + 1;
                    break;
                }
                jj += 1;
            }
        }
        // Zwischenpunkte von Bögen gehören zur nächsten gefundenen Zeile
        let mut seg_line = vec![0usize; segs.len()];
        let mut next = lines.len().saturating_sub(1);
        for k in (0..segs.len()).rev() {
            if let Some(l) = found[k] {
                next = l;
            }
            seg_line[k] = next;
        }
        let mut starts: Vec<(usize, usize, f64)> = Vec::new();
        for (k, g) in segs.iter().enumerate() {
            if let Some(oi) = g.op.filter(|&o| starts.last().map_or(true, |l| l.0 != o)) {
                starts.push((oi, seg_line[k], g.t0));
            }
        }
        self.sim = Some(MSim { starts, tex_stand: Vec::new(), segs, total, t: 0.0, playing: false, speed, last: Instant::now(), hm, tex: None, lines, seg_line });
    }

    /// aktuelles Segment und Position zur Simulationszeit
    fn sim_cursor(&self) -> Option<(usize, P3)> {
        let s = self.sim.as_ref()?;
        if s.segs.is_empty() {
            return None;
        }
        let k = s.segs.partition_point(|g| g.t0 <= s.t).saturating_sub(1);
        let g = &s.segs[k];
        let f = if g.dur > 0.0 { ((s.t - g.t0) / g.dur).clamp(0.0, 1.0) } else { 1.0 };
        Some((k, P3::new(g.a.x + (g.b.x - g.a.x) * f, g.a.y + (g.b.y - g.a.y) * f, g.a.z + (g.b.z - g.a.z) * f)))
    }

    /// Arbeitsschritte der Simulation und der gerade laufende
    fn sim_steps(&self) -> (Vec<SimStep>, Option<usize>) {
        let Some(s) = self.sim.as_ref() else { return (Vec::new(), None) };
        let mut v: Vec<SimStep> = Vec::new();
        // Teil für Teil: dieselbe Bearbeitung kommt öfter dran
        let oft = s.starts.len() > self.project.ops.len();
        let mut wie_oft = vec![0usize; self.project.ops.len()];
        for &(oi, line, t0) in &s.starts {
            let Some(op) = self.project.ops.get(oi) else { continue };
            let t = self.project.tool(op.tool_id);
            if let Some(l) = v.last_mut() {
                l.t1 = t0;
            }
            v.push(SimStep {
                op: oi,
                line,
                name: if oft {
                    wie_oft[oi] += 1;
                    format!("{} · {}", wie_oft[oi], op.name)
                } else {
                    op.name.clone()
                },
                color: c32(op.kind.color()),
                tool: t.map(|t| format!("T{} · Ø{}", t.id, fmt_num(t.diameter))).unwrap_or_default(),
                code: t.map(|t| t.label()).unwrap_or_default(),
                t0,
                t1: s.total,
            });
        }
        let cur = v.iter().rposition(|x| x.t0 <= s.t);
        (v, cur)
    }

    /// Springen: vorwärts einfach weiter, rückwärts neu aufbauen
    fn sim_jump(&mut self, t: f64) {
        let Some(s) = self.sim.as_mut() else { return };
        s.playing = false;
        if t < s.hm.done_until {
            s.hm.reset();
        }
        s.t = t;
    }

    /// Links: Arbeitsschritte als Karten (wie beim Drehen)
    fn sim_left(&mut self, ui: &mut egui::Ui) {
        let (steps, cur) = self.sim_steps();
        let Some(s) = self.sim.as_ref() else { return };
        let sub = format!("{} Schritte · {} min", steps.len(), simkit::min_sec(s.total));
        if let Some(t) = simkit::step_list(ui, &sub, &steps, cur, s.t, 8.0) {
            self.sim_jump(t);
            ui.ctx().request_repaint();
        }
    }

    /// Rechts: G-Code mit aktueller Zeile (wie beim Drehen)
    fn sim_code(&mut self, ui: &mut egui::Ui) {
        let cur = self.sim_cursor();
        let Some(s) = self.sim.as_ref() else { return };
        let line = cur.and_then(|(k, _)| s.seg_line.get(k).copied()).unwrap_or(0);
        if let Some(i) = simkit::code_list(ui, &s.lines, line, s.playing) {
            // Ende der Bewegung dieser Zeile, sonst Anfang der nächsten
            let last = (0..s.segs.len()).rev().find(|&k| s.seg_line[k] == i).map(|k| s.segs[k].t0 + s.segs[k].dur);
            let next = (0..s.segs.len()).find(|&k| s.seg_line[k] >= i).map(|k| s.segs[k].t0 + 1e-6);
            let t = last.or(next).unwrap_or(s.total);
            self.sim_jump(t);
            ui.ctx().request_repaint();
        }
    }

    /// Anzeige, Schild und Legende über der Simulation (2D und 3D, wie beim Drehen)
    fn sim_overlay(&self, painter: &egui::Painter, rect: Rect) {
        let (steps, cs) = self.sim_steps();
        let Some(s) = self.sim.as_ref() else { return };
        let (zp, dz) = self.project.zero_xyz();
        let (pos, sg) = match self.sim_cursor() {
            Some((k, p)) => (P3::new(p.x - zp.x, p.y - zp.y, p.z + dz), Some(&s.segs[k])),
            None => (P3::new(0.0, 0.0, 0.0), None),
        };
        let rpm = sg.and_then(|g| g.tool.as_ref()).map_or(0.0, |t| t.rpm);
        let vc = sg.and_then(|g| g.tool.as_ref()).map_or(0.0, |t| std::f64::consts::PI * t.diameter * t.rpm / 1000.0);
        let feed = match sg {
            Some(g) if g.rapid => "Eilgang".to_string(),
            Some(g) if g.dur > 0.0 => format!("{:.0} mm/min", g.a.dist(g.b) / g.dur * 60.0),
            _ => "–".into(),
        };
        let low = [("S", if rpm > 0.0 { format!("{:.0}", rpm) } else { "aus".into() }), ("Vc", if rpm > 0.0 { format!("{:.0}", vc) } else { "–".into() }), ("F", feed)];
        simkit::dro_tile(painter, rect, &[("X", pos.x), ("Y", pos.y), ("Z", pos.z)], low);
        if let Some(st) = cs.and_then(|k| steps.get(k)) {
            simkit::step_pill(painter, rect, &st.name.to_uppercase(), st.color, &st.code);
        }
        let mut bb = BBox::empty();
        for p in self.project.contours.iter().flat_map(|c| c.pts.iter()) {
            bb.add(*p);
        }
        let desc = if bb.is_valid() { format!("{} × {} mm", fmt_mm(bb.max.x - bb.min.x), fmt_mm(bb.max.y - bb.min.y)) } else { String::new() };
        let name = if self.project.source_name.is_empty() { "Frästeil" } else { &self.project.source_name };
        let badge = if self.project.settings.target == Target::Estlcam { "FRÄSEN · Estlcam" } else { "FRÄSEN · grblHAL" };
        simkit::footer(painter, rect, badge, name, &desc, self.view.d3);
    }

    fn sim_bar(&mut self, ui: &mut egui::Ui) {
        if self.sim.is_none() {
            self.build_sim();
        }
        let Some(s) = self.sim.as_mut() else {
            ui.label("Keine Bearbeitungen zum Simulieren.");
            return;
        };
        let now = Instant::now();
        let dt = now.duration_since(s.last).as_secs_f64().min(0.1);
        s.last = now;
        if s.playing {
            s.t = (s.t + dt * s.speed).min(s.total);
            if s.t >= s.total {
                s.playing = false;
            }
            ui.ctx().request_repaint();
        }
        let mut rebuild_to: Option<f64> = None;
        let mut tt = s.t;
        let moved = ui.horizontal(|ui| {
            ui.label(format!("{} / {}", simkit::min_sec(s.t), simkit::min_sec(s.total)));
            ui.spacing_mut().slider_width = ui.available_width() - 10.0;
            ui.add(egui::Slider::new(&mut tt, 0.0..=s.total.max(0.001)).show_value(false)).changed()
        }).inner;
        if moved {
            s.playing = false;
            if tt < s.t {
                rebuild_to = Some(tt);
            } else {
                s.t = tt;
            }
        }
        if let Some(t) = rebuild_to {
            if t < s.hm.done_until {
                s.hm.reset();
            }
            s.t = t;
        }
        // Material abtragen und Textur erneuern
        if let Some(s) = self.sim.as_mut() {
            s.hm.advance(&s.segs, s.t);
            // nur die Kacheln erneuern, in denen sich etwas geändert hat
            if s.tex.is_none() || s.tex_stand.len() != s.hm.stand.len() {
                let img = hm_bild(&s.hm, 0, 0, s.hm.nx, s.hm.ny);
                s.tex = Some(ui.ctx().load_texture("hm", img, egui::TextureOptions::LINEAR));
                s.tex_stand = s.hm.stand.clone();
            } else if s.tex_stand != s.hm.stand {
                let (tx, _) = s.hm.kacheln();
                let n = s.tex_stand.iter().zip(&s.hm.stand).filter(|(a, b)| a != b).count();
                let tex = s.tex.as_mut().unwrap();
                if n * 3 > s.hm.stand.len() {
                    tex.set(hm_bild(&s.hm, 0, 0, s.hm.nx, s.hm.ny), egui::TextureOptions::LINEAR);
                } else {
                    for k in (0..s.hm.stand.len()).filter(|&k| s.tex_stand[k] != s.hm.stand[k]) {
                        let (i0, j0) = (k % tx * cam::KACHEL, k / tx * cam::KACHEL);
                        let (w, h) = (cam::KACHEL.min(s.hm.nx - i0), cam::KACHEL.min(s.hm.ny - j0));
                        tex.set_partial([i0, s.hm.ny - j0 - h], hm_bild(&s.hm, i0, j0, w, h), egui::TextureOptions::LINEAR);
                    }
                }
                s.tex_stand = s.hm.stand.clone();
            }
        }
    }

    // ------------------------------------------------------------------ Zeichnen

    fn draw_grid(&self, painter: &egui::Painter, rect: Rect, v: &View) {
        painter.rect_filled(rect, 0.0, if v.d3 { crate::view3d::BG3 } else { Color32::from_rgb(24, 26, 30) });
        if !v.d3 {
            // Raster mit passender Teilung
            let mut step = 1.0;
            while step * v.s < 25.0 {
                step *= 10.0;
            }
            let tl = v.to_world(rect, rect.left_top());
            let br = v.to_world(rect, rect.right_bottom());
            let col = Color32::from_rgb(34, 37, 43);
            let mut x = (tl.x / step).floor() * step;
            let mut n = 0;
            while x <= br.x && n < 400 {
                let a = v.to_screen(rect, x, tl.y, 0.0);
                painter.line_segment([Pos2::new(a.x, rect.top()), Pos2::new(a.x, rect.bottom())], Stroke::new(1.0f32, col));
                x += step;
                n += 1;
            }
            let mut y = (br.y / step).floor() * step;
            n = 0;
            while y <= tl.y && n < 400 {
                let a = v.to_screen(rect, tl.x, y, 0.0);
                painter.line_segment([Pos2::new(rect.left(), a.y), Pos2::new(rect.right(), a.y)], Stroke::new(1.0f32, col));
                y += step;
                n += 1;
            }
            painter.text(rect.left_bottom() + Vec2::new(6.0, -6.0), egui::Align2::LEFT_BOTTOM, if self.sim_on { String::new() } else { format!("Raster {} mm", fmt_num(step)) }, egui::FontId::proportional(11.0), Color32::GRAY);
        }
    }

    /// Achsen und Symbol am Werkstück-Nullpunkt
    fn draw_zero(&self, painter: &egui::Painter, rect: Rect, v: &View) {
        let (zp, dz) = self.project.zero_xyz();
        let z0 = -dz;
        let o = v.to_screen(rect, zp.x, zp.y, z0);
        let l = (40.0 / v.s).max(1.0);
        painter.line_segment([o, v.to_screen(rect, zp.x + l, zp.y, z0)], Stroke::new(2.0f32, Color32::from_rgb(220, 70, 70)));
        painter.line_segment([o, v.to_screen(rect, zp.x, zp.y + l, z0)], Stroke::new(2.0f32, Color32::from_rgb(70, 200, 90)));
        if v.d3 {
            painter.line_segment([o, v.to_screen(rect, zp.x, zp.y, z0 + l)], Stroke::new(2.0f32, Color32::from_rgb(80, 130, 255)));
        }
        // Nullpunkt-Symbol (Kreis mit zwei gefüllten Vierteln)
        let rr = 7.0f32;
        painter.circle_filled(o, rr, Color32::from_gray(235));
        for a0 in [0.0f32, std::f32::consts::PI] {
            let mut pts = vec![o];
            for k in 0..=8 {
                let a = a0 + k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                pts.push(Pos2::new(o.x + rr * a.cos(), o.y + rr * a.sin()));
            }
            painter.add(Shape::convex_polygon(pts, Color32::from_gray(30), Stroke::NONE));
        }
        painter.circle_stroke(o, rr, Stroke::new(1.2f32, Color32::from_gray(30)));
        painter.text(o + Vec2::new(10.0, 8.0), egui::Align2::LEFT_TOP, if self.project.zero.bottom { "X0 Y0 · Z0 unten" } else { "X0 Y0" }, egui::FontId::proportional(11.0), Color32::from_gray(200));
    }

    /// Eingezeichnetes Rohteil hinter der Zeichnung; ragt das Teil hinaus, wird der Rand rot
    fn draw_stock(&self, painter: &egui::Painter, rect: Rect, v: &View) {
        let Some(s) = &self.project.stock else { return };
        let ok = self.project.stock_margin().map_or(true, |m| m >= -1e-6);
        let col = if ok { Color32::from_rgb(214, 140, 96) } else { Color32::from_rgb(255, 80, 70) };
        let b = s.bbox();
        let pts: Vec<Pos2> = if s.rund {
            (0..160).map(|k| k as f64 / 160.0 * std::f64::consts::TAU).map(|a| v.to_screen(rect, s.c.x + s.w / 2.0 * a.cos(), s.c.y + s.w / 2.0 * a.sin(), 0.0)).collect()
        } else {
            [(b.min.x, b.min.y), (b.max.x, b.min.y), (b.max.x, b.max.y), (b.min.x, b.max.y)].map(|(x, y)| v.to_screen(rect, x, y, 0.0)).to_vec()
        };
        let act = self.mu.roh;
        if !v.d3 {
            // eigene Farbe mit Schraffur: so ist es sofort als Rohteil zu erkennen
            let hell = crate::theme::is_light();
            let clip = painter.with_clip_rect(rect.shrink(0.25));
            crate::theme::protect_clip(rect.shrink(0.25));
            let (fl, sch) = if hell { (Color32::from_rgb(247, 226, 204), Color32::from_rgb(236, 206, 176)) } else { (Color32::from_rgb(84, 56, 38), Color32::from_rgb(104, 70, 48)) };
            clip.add(Shape::convex_polygon(pts.clone(), fl, Stroke::NONE));
            let r = Rect::from_points(&pts);
            let m = r.center();
            let rad = r.width() / 2.0;
            // Striche fest an der Zeichnung, damit sie beim Verschieben mitwandern
            let st = 14.0f32;
            let mut d = ((r.left() - r.bottom()).max(rect.left() - rect.bottom()) / st).floor() * st;
            while d < (r.right() - r.top()).min(rect.right() - rect.top()) {
                // Gerade x = y + d
                let (mut y0, mut y1) = (r.top().max(r.left() - d), r.bottom().min(r.right() - d));
                if s.rund {
                    let e = (m.x - m.y - d) / 2.0;
                    let h2 = rad * rad / 2.0 - e * e;
                    if h2 <= 0.0 {
                        d += st;
                        continue;
                    }
                    (y0, y1) = (m.y + e - h2.sqrt(), m.y + e + h2.sqrt());
                }
                if y1 > y0 {
                    clip.line_segment([Pos2::new(y0 + d, y0), Pos2::new(y1 + d, y1)], Stroke::new(1.0f32, sch));
                }
                d += st;
            }
        }
        painter.add(Shape::closed_line(pts, Stroke::new(if act { 2.5f32 } else { 1.5 }, col)));
        if v.d3 {
            return;
        }
        let font = egui::FontId::proportional(12.0);
        let txt = if s.rund { format!("Rohteil Ø{}", fmt_mm(s.w)) } else { format!("Rohteil {} × {} mm", fmt_mm(s.w), fmt_mm(s.h)) };
        let p = v.to_screen(rect, b.min.x, b.max.y, 0.0);
        painter.text(p + Vec2::new(2.0, -5.0), egui::Align2::LEFT_BOTTOM, txt, font, col);
        if act {
            let hs: Vec<(f64, f64)> = if s.rund {
                vec![(b.min.x, s.c.y), (b.max.x, s.c.y), (s.c.x, b.min.y), (s.c.x, b.max.y)]
            } else {
                vec![(b.min.x, b.min.y), (b.max.x, b.min.y), (b.max.x, b.max.y), (b.min.x, b.max.y), (b.min.x, s.c.y), (b.max.x, s.c.y), (s.c.x, b.min.y), (s.c.x, b.max.y)]
            };
            for (x, y) in hs {
                painter.rect(Rect::from_center_size(v.to_screen(rect, x, y, 0.0), Vec2::splat(9.0)), 2.0, Color32::WHITE, Stroke::new(1.5f32, col), egui::StrokeKind::Outside);
            }
        }
    }

    /// Rohteil mit der Maus: am Rand ziehen = Größe, innen = verschieben, daneben = neu aufziehen
    fn stock_input(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect) {
        let tol = 9.0 / self.view.s;
        let grip = |s: &Rohteil, w: P| -> ui::Griff {
            let b = s.bbox();
            if s.rund {
                return if s.margin(w).abs() < tol { ui::Griff::Rand(0, 0) } else if s.margin(w) > 0.0 { ui::Griff::Schieben(w) } else { ui::Griff::Neu(w) };
            }
            if s.margin(w) < -tol {
                return ui::Griff::Neu(w);
            }
            let side = |v: f64, lo: f64, hi: f64| if (v - lo).abs() < tol { -1 } else if (v - hi).abs() < tol { 1 } else { 0 };
            match (side(w.x, b.min.x, b.max.x), side(w.y, b.min.y, b.max.y)) {
                (0, 0) => ui::Griff::Schieben(w),
                (x, y) => ui::Griff::Rand(x, y),
            }
        };
        let rund = self.mu.roh_rund;
        if let (Some(q), None) = (resp.hover_pos(), self.mu.griff) {
            let w = self.view.to_world(rect, q);
            use egui::CursorIcon as I;
            ui.ctx().set_cursor_icon(match self.project.stock.as_ref().map(|s| grip(s, w)) {
                Some(ui::Griff::Schieben(_)) => I::Move,
                Some(ui::Griff::Rand(0, 0)) => I::ResizeHorizontal,
                Some(ui::Griff::Rand(_, 0)) => I::ResizeHorizontal,
                Some(ui::Griff::Rand(0, _)) => I::ResizeVertical,
                Some(ui::Griff::Rand(x, y)) => if x == y { I::ResizeNeSw } else { I::ResizeNwSe },
                _ => I::Crosshair,
            });
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(q) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                let w = self.view.to_world(rect, q);
                self.mu.griff = Some(self.project.stock.as_ref().map_or(ui::Griff::Neu(w), |s| grip(s, w)));
                self.mu.griff_alt = self.project.stock.clone();
            }
        }
        if let (Some(g), Some(q)) = (self.mu.griff, resp.interact_pointer_pos()) {
            let w = self.view.to_world(rect, q);
            let z = self.mu.griff_alt.as_ref().map_or(0.0, |s| s.z);
            let half = |v: f64| (v * 2.0).round() / 2.0;
            let neu = match (g, &self.mu.griff_alt) {
                (ui::Griff::Neu(a), _) if a.dist(w) > 4.0 / self.view.s => Some(Rohteil::aus(rund, a, w, z)),
                (ui::Griff::Schieben(a), Some(s)) => Some(Rohteil { c: P::new(s.c.x + half(w.x - a.x), s.c.y + half(w.y - a.y)), ..s.clone() }),
                (ui::Griff::Rand(..), Some(s)) if s.rund => {
                    let d = (2.0 * half(s.c.dist(w))).max(1.0);
                    Some(Rohteil { w: d, h: d, ..s.clone() })
                }
                (ui::Griff::Rand(x, y), Some(s)) => {
                    // gegenüberliegende Seite bleibt stehen
                    let b = s.bbox();
                    let pull = |k: i32, v: f64, lo: f64, hi: f64| match k {
                        -1 => ((hi - (hi - v).max(1.0) * 1.0).min(hi - 1.0), hi),
                        1 => (lo, v.max(lo + 1.0)),
                        _ => (lo, hi),
                    };
                    let (x0, x1) = pull(x, half(w.x), b.min.x, b.max.x);
                    let (y0, y1) = pull(y, half(w.y), b.min.y, b.max.y);
                    Some(Rohteil { c: P::new((x0 + x1) / 2.0, (y0 + y1) / 2.0), w: x1 - x0, h: y1 - y0, ..s.clone() })
                }
                _ => None,
            };
            if neu.is_some() {
                self.project.stock = neu;
            }
        }
        if resp.drag_stopped() {
            self.mu.griff = None;
            self.mu.griff_alt = None;
        }
    }

    /// Schneidet dieser Schritt mit einer Spitze (V-Nut, Gravur, Fase)?
    fn ist_gravur(&self, op: usize) -> bool {
        self.project.ops.get(op).map_or(false, |o| o.kind == OpKind::VCarve || o.kind != OpKind::Bohren && self.project.tool(o.tool_id).map_or(false, |t| t.kind.is_vbit()))
    }

    fn paths_mesh(&self, sim: bool) -> crate::gl3d::MeshData {
        let mut m = crate::gl3d::MeshData::default();
        let rgb = |c: Color32| crate::gl3d::rgba(c);
        let p3 = |p: &P3| [p.x, p.y, p.z];
        // Gravuren: das Netz zeichnet die Kanten selbst, Striche darüber würden die Nut verdecken
        let spitz = |o: Option<usize>| sim && o.map_or(false, |o| self.ist_gravur(o));
        let mut weg = vec![false; self.project.contours.len()];
        for (o, op) in self.project.ops.iter().enumerate() {
            if op.enabled && spitz(Some(o)) {
                op.contours.iter().for_each(|&c| if let Some(w) = weg.get_mut(c) { *w = true });
            }
        }
        for (_, c) in self.project.contours.iter().enumerate().filter(|(i, _)| !weg[*i]) {
            let n = c.pts.len();
            for k in 0..if c.closed { n } else { n.saturating_sub(1) } {
                let (a, b) = (c.pts[k], c.pts[(k + 1) % n]);
                m.stroke([a.x, a.y, 0.02], [b.x, b.y, 0.02], rgb(Color32::from_rgb(250, 246, 238)));
            }
        }
        let col = |op: Option<usize>| op.and_then(|o| self.project.ops.get(o)).map_or(Color32::LIGHT_BLUE, |o| c32(o.kind.color()));
        let rapid = rgb(Color32::from_rgb(178, 72, 72));
        match self.sim.as_ref().filter(|_| sim) {
            Some(s) => {
                for g in self.bahn3.iter().flat_map(|b| b.1.iter()).take_while(|g| g.t0 <= s.t).filter(|g| g.rapid || !spitz(g.op)) {
                    let f = if g.dur > 0.0 { ((s.t - g.t0) / g.dur).clamp(0.0, 1.0) } else { 1.0 };
                    let b = P3::new(g.a.x + (g.b.x - g.a.x) * f, g.a.y + (g.b.y - g.a.y) * f, g.a.z + (g.b.z - g.a.z) * f);
                    m.stroke(p3(&g.a), p3(&b), if g.rapid { rapid } else { rgb(col(g.op)) });
                }
            }
            None => {
                for g in self.bahn3.iter().flat_map(|b| b.1.iter()).filter(|g| !g.rapid || self.show_rapids) {
                    m.stroke(p3(&g.a), p3(&g.b), if g.rapid { rapid } else { rgb(col(g.op)) });
                }
            }
        }
        m
    }

    /// Programm in der Steuerung: gefahrene Zeilen grün. Zusammenhängende Stücke werden ein Linienzug.
    fn draw_runs(&self, painter: &egui::Painter, rect: Rect, v: &View, runs: &[PolyRun], done_line: usize) {
        let clip = rect.expand(4.0);
        let mut cur: Vec<Pos2> = Vec::new();
        let mut kind: Option<(bool, bool)> = None;
        let solid = runs.iter().filter(|r| r.rapid).count() > 2000;
        let mut flush = |cur: &mut Vec<Pos2>, kind: Option<(bool, bool)>| {
            let pts = flach::thin(std::mem::take(cur).into_iter());
            let Some((rapid, done)) = kind else { return };
            if pts.len() < 2 || !Rect::from_points(&pts).intersects(clip) || rapid && !self.show_rapids {
                return;
            }
            if rapid {
                let st = Stroke::new(1.0f32, Color32::from_rgb(200, 80, 80));
                if solid {
                    painter.add(Shape::line(pts, st));
                } else {
                    painter.extend(Shape::dashed_line(&pts, st, 4.0, 4.0));
                }
            } else {
                let col = if done { Color32::from_rgb(90, 220, 120) } else { Color32::from_rgb(110, 160, 230) };
                painter.add(Shape::line(pts, Stroke::new(1.2f32, col)));
            }
        };
        for r in runs {
            let k = Some((r.rapid, r.line <= done_line));
            let first = v.p(rect, r.pts[0]);
            if k != kind || cur.len() > 1000 || cur.last().map_or(true, |l| l.distance(first) > 0.01) {
                flush(&mut cur, kind);
                kind = k;
                cur.push(first);
            }
            cur.extend(r.pts[1..].iter().map(|p| v.p(rect, *p)));
        }
        flush(&mut cur, kind);
    }

    /// Kontur an dieser Stelle (nächste Linie, sonst das Loch oder die Fläche unter der Maus)
    fn kontur_bei(&self, w: P) -> Option<(usize, f64)> {
        let tol = 8.0 / self.view.s;
        let mut best: Option<(usize, f64)> = None;
        for (i, c) in self.project.contours.iter().enumerate() {
            let b = c.bbox();
            if w.x < b.min.x - tol || w.x > b.max.x + tol || w.y < b.min.y - tol || w.y > b.max.y + tol {
                continue;
            }
            let n = c.pts.len();
            let segs = if c.closed { n } else { n - 1 };
            for k in 0..segs {
                let d = dist_point_seg(w, c.pts[k], c.pts[(k + 1) % n]);
                if d < tol && best.map_or(true, |bb| d < bb.1) {
                    best = Some((i, d));
                }
            }
        }
        // im Inneren eines Kreises geklickt: das Loch ist gemeint
        let kind = self.mu.pick.map(|p| p.kind);
        if best.map_or(true, |b| kind.map_or(false, |k| !ui::fits(k, &self.project.contours[b.0]))) {
            let mut inner: Option<(usize, f64)> = None;
            for (i, c) in self.project.contours.iter().enumerate() {
                if c.circle.is_none() && kind.is_none() || kind.map_or(false, |k| !ui::fits(k, c)) || !c.closed || !point_in_poly(w, &c.pts) {
                    continue;
                }
                let a = area(&c.pts).abs();
                if inner.map_or(true, |b| a < b.1) {
                    inner = Some((i, a));
                }
            }
            if let Some((i, _)) = inner {
                best = Some((i, 0.0));
            }
        }
        best
    }

    /// Rechtsklick: worauf bezieht sich das Menü? Angeklicktes wird gewählt, eine passende Auswahl bleibt.
    fn rechtsklick(&mut self, w: P, steg: Option<usize>) {
        self.mu.menu_pos = Some(w);
        self.mu.menu_steg = steg;
        if let Some(s) = steg.and_then(|k| self.prog.as_ref()?.stege.get(k).copied()) {
            self.sel = [s.contour].into();
            self.sel_op = Some(s.op);
            return;
        }
        self.mu.ziel_kontur = true;
        let b = anordnen::bbox_of(&self.project, &self.sel);
        let t = 6.0 / self.view.s;
        let innen = b.is_valid() && w.x > b.min.x - t && w.x < b.max.x + t && w.y > b.min.y - t && w.y < b.max.y + t;
        let hit = self.kontur_bei(w).map(|h| h.0).or_else(|| {
            // Fläche einer geschlossenen Kontur: die innerste
            let c = &self.project.contours;
            (0..c.len()).filter(|&i| c[i].closed && point_in_poly(w, &c[i].pts)).min_by(|&p, &q| area(&c[p].pts).abs().total_cmp(&area(&c[q].pts).abs()))
        });
        match hit {
            Some(i) if !self.sel.contains(&i) && !(innen && self.sel.len() > 1) => {
                self.sel = anordnen::gruppe_von(&self.project, i).into_iter().collect();
                self.sel_op = self.op_of_contour(i);
            }
            None if !innen => self.sel.clear(),
            _ => {}
        }
    }

    /// Haltesteg unter der Maus (Nummer in der Liste des Programms); die gewählte Bearbeitung geht vor
    fn steg_bei(&self, rect: Rect, q: Pos2) -> Option<usize> {
        if self.view.d3 {
            return None;
        }
        let l = &self.prog.as_ref()?.stege;
        l.iter().enumerate().map(|(i, s)| (i, self.view.to_screen(rect, s.q.x, s.q.y, 0.0).distance(q), self.sel_op == Some(s.op))).filter(|x| x.1 < 11.0).min_by(|a, b| b.2.cmp(&a.2).then(a.1.total_cmp(&b.1))).map(|x| x.0)
    }

    /// automatisch verteilte Stege dieser Kontur festschreiben; gibt (Bearbeitung, Kontur, Nummer des Punkts) zurück
    fn steg_fest(&mut self, k: usize) -> Option<(usize, usize, usize)> {
        let l = &self.prog.as_ref()?.stege;
        let s = *l.get(k)?;
        let c = self.project.contours.get(s.contour)?;
        let alle: Vec<P> = l.iter().filter(|x| x.op == s.op && x.contour == s.contour).map(|x| x.p).collect();
        let o = self.project.ops.get_mut(s.op)?;
        o.tab_at.retain(|q| !cam::auf_kontur(c, *q));
        let n = o.tab_at.len();
        let nr = alle.iter().position(|q| q.dist(s.p) < 1e-9)?;
        o.tab_at.extend(alle);
        Some((s.op, s.contour, n + nr))
    }

    /// Haltestege als gelbe Klötze quer über der Bahn
    fn stege_zeichnen(&self, painter: &egui::Painter, rect: Rect, maus: Option<Pos2>) {
        let Some(p) = &self.prog else { return };
        let v = &self.view;
        let nah = maus.and_then(|q| self.steg_bei(rect, q));
        let gelb = Color32::from_rgb(255, 205, 40);
        for (i, s) in p.stege.iter().enumerate() {
            let Some(o) = self.project.ops.get(s.op) else { continue };
            let m = v.to_screen(rect, s.q.x, s.q.y, if v.d3 { s.z } else { 0.0 });
            if !rect.expand(10.0).contains(m) {
                continue;
            }
            let r = self.project.tool(o.tool_id).map_or(1.5, |t| t.diameter / 2.0);
            // Richtung quer zur Bahn: von der Kontur zur Bahnmitte
            let quer = s.q.sub(s.p);
            let quer = if quer.len() > 1e-6 { quer.norm() } else { P::new(1.0, 0.0) };
            let laengs = P::new(-quer.y, quer.x);
            let (a, b) = (r.max(4.0 / v.s), (o.tab_width / 2.0).max(3.0 / v.s));
            let ecke = |x: f64, y: f64| {
                let w = s.q.add(quer.mul(x)).add(laengs.mul(y));
                v.to_screen(rect, w.x, w.y, if v.d3 { s.z } else { 0.0 })
            };
            let pts = vec![ecke(-a, -b), ecke(a, -b), ecke(a, b), ecke(-a, b)];
            let gew = self.sel_op == Some(s.op);
            let f = if self.sel_op.is_some() && !gew { 0.4 } else { 1.0 };
            painter.add(Shape::convex_polygon(pts, gelb.gamma_multiply(f), Stroke::new(if gew || nah == Some(i) { 2.0f32 } else { 1.0f32 }, Color32::from_rgb(70, 45, 0).gamma_multiply(f))));
            if nah == Some(i) || self.mu.steg.is_some() && gew {
                painter.circle_stroke(m, 11.0, Stroke::new(2.0f32, gelb));
            }
        }
        if nah.is_some() || self.mu.steg.is_some() {
            painter.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }

    fn cam_canvas(&mut self, ui: &mut egui::Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        if !self.view.fitted {
            let mut bb = BBox::empty();
            for c in &self.project.contours {
                for p in &c.pts {
                    bb.add(*p);
                }
            }
            if let Some(s) = &self.project.stock {
                bb.add(s.bbox().min);
                bb.add(s.bbox().max);
            }
            if bb.is_valid() {
                let fr = if self.sim_on { rect } else { Self::free_rect(if self.auto_zeichnung.is_some() { Rect::from_min_max(rect.min + Vec2::new(340.0, 0.0), rect.max) } else { rect }, bb) };
                self.view.fit(bb, fr);
                if !self.view.d3 {
                    let d = fr.center() - rect.center();
                    self.view.c = P::new(self.view.c.x - d.x as f64 / self.view.s, self.view.c.y + d.y as f64 / self.view.s);
                }
            } else {
                self.view.fitted = true;
            }
            if let Some((x, y, f)) = self.demo_zoom.take() {
                self.view.c = P::new(x, y);
                self.view.s *= f;
            }
        }
        // Eingaben
        let f = crate::bedienung::zoom(ui, &resp);
        if let Some(pos) = resp.hover_pos().filter(|_| f != 1.0) {
            self.view.zoom_at(rect, pos, f);
        }
        if !self.view.d3 && (resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle)) {
            self.view.pan(resp.drag_delta());
        }
        let shift = ui.input(|i| i.modifiers.shift || i.modifiers.ctrl || i.modifiers.command);
        if self.view.d3 {
            self.view.maus3(ui, &resp);
        } else if self.mu.roh && !self.sim_on && !self.pick_zero {
            self.stock_input(ui, &resp, rect);
        } else {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                let press = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                // Fenster „Anordnen“ oder „Text“ offen: gewählte Konturen mit der Maus ziehen
                let grab = press.map(|q| self.view.to_world(rect, q)).filter(|w| {
                    let b = anordnen::bbox_of(&self.project, &self.sel);
                    let t = 6.0 / self.view.s;
                    self.mu.can_drag() && !self.sim_on && b.is_valid() && w.x > b.min.x - t && w.x < b.max.x + t && w.y > b.min.y - t && w.y < b.max.y + t
                });
                // Haltesteg angefasst? Dann bekommen die Stege dieser Kontur feste Plätze
                self.mu.steg = press.filter(|_| !self.sim_on).and_then(|q| self.steg_bei(rect, q)).and_then(|k| self.steg_fest(k));
                let grab = grab.filter(|_| self.mu.steg.is_none());
                self.mu.grab = grab;
                if grab.is_none() && self.mu.steg.is_none() {
                    self.box_start = press;
                }
            }
            if let (Some((oi, ci, k)), Some(q)) = (self.mu.steg, resp.interact_pointer_pos()) {
                let w = self.view.to_world(rect, q);
                if let (Some(c), Some(o)) = (self.project.contours.get(ci), self.project.ops.get_mut(oi)) {
                    if let Some(t) = o.tab_at.get_mut(k) {
                        *t = cam::naechster(c, w);
                    }
                }
                if resp.drag_stopped() {
                    self.mu.steg = None;
                }
            }
            if let (Some(g), Some(q)) = (self.mu.grab, resp.interact_pointer_pos()) {
                let w = self.view.to_world(rect, q);
                let d = w.sub(g);
                if d.len() > 0.5 / self.view.s {
                    anordnen::anwenden(&mut self.project, &self.sel, anordnen::Abb::schieben(d));
                    self.mu.grab = Some(w);
                }
                if resp.drag_stopped() {
                    self.mu.grab = None;
                }
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                if let (Some(a), Some(b)) = (self.box_start.take(), resp.interact_pointer_pos()) {
                    let wa = self.view.to_world(rect, a);
                    let wb = self.view.to_world(rect, b);
                    let (x0, x1) = (wa.x.min(wb.x), wa.x.max(wb.x));
                    let (y0, y1) = (wa.y.min(wb.y), wa.y.max(wb.y));
                    let ids: Vec<usize> = self.project.contours.iter().enumerate().filter(|(_, c)| {
                        let b = c.bbox();
                        b.min.x >= x0 && b.max.x <= x1 && b.min.y >= y0 && b.max.y <= y1
                    }).map(|x| x.0).collect();
                    if self.mu.pick.is_some() && !self.sim_on {
                        self.pick_contours(&ids);
                    } else {
                        if !shift {
                            self.sel.clear();
                            self.sel_op = None;
                        }
                        self.sel.extend(ids);
                    }
                }
            }
            if resp.clicked() && self.pick_zero {
                // Nullpunkt: auf Eckpunkte und Kreismitten einrasten
                if let Some(pos) = resp.interact_pointer_pos() {
                    let w = self.view.to_world(rect, pos);
                    let tol = 10.0 / self.view.s;
                    let mut best: Option<(P, f64)> = None;
                    for c in &self.project.contours {
                        let cands: Vec<P> = match c.circle {
                            Some((cc, _)) => vec![cc],
                            None => c.pts.clone(),
                        };
                        for q in cands {
                            let d = q.dist(w);
                            if d < tol && best.map_or(true, |b| d < b.1) {
                                best = Some((q, d));
                            }
                        }
                    }
                    let q = best.map(|b| b.0).unwrap_or(w);
                    self.project.zero.pos = ZeroPos::Punkt;
                    self.project.zero.pt = q;
                    self.status = format!("Nullpunkt gesetzt (Zeichnung X {:.2} Y {:.2})", q.x, q.y);
                }
                self.pick_zero = false;
            } else if resp.clicked() && self.pick_start {
                // Startpunkt: auf die nächste Kontur der Bearbeitung einrasten
                if let (Some(pos), Some(oi)) = (resp.interact_pointer_pos(), self.sel_op) {
                    let w = self.view.to_world(rect, pos);
                    if let Some(op) = self.project.ops.get(oi) {
                        let mut best: Option<(P, f64)> = None;
                        for &ci in &op.contours {
                            let Some(c) = self.project.contours.get(ci) else { continue };
                            let n = c.pts.len();
                            let segs = if c.closed { n } else { n.saturating_sub(1) };
                            for k in 0..segs {
                                let (a, b) = (c.pts[k], c.pts[(k + 1) % n]);
                                let ab = b.sub(a);
                                let l2 = ab.dot(ab);
                                let t = if l2 > 1e-18 { (w.sub(a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
                                let q = a.lerp(b, t);
                                let d = q.dist(w);
                                if best.map_or(true, |bb| d < bb.1) {
                                    best = Some((q, d));
                                }
                            }
                        }
                        let q = best.map(|b| b.0).unwrap_or(w);
                        self.project.ops[oi].start_pt = Some(q);
                        self.status = format!("Startpunkt gesetzt: X {:.2} Y {:.2}", q.x, q.y);
                    }
                }
                self.pick_start = false;
            } else if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let w = self.view.to_world(rect, pos);
                    let best = self.kontur_bei(w);
                    self.mu.ziel_kontur = true;
                    match best {
                        Some((i, _)) if self.mu.pick.is_some() && !self.sim_on => {
                            let g = anordnen::gruppe_von(&self.project, i);
                            self.pick_contours(&g)
                        }
                        None if self.mu.pick.is_some() && !self.sim_on => {}
                        Some((i, _)) => {
                            if shift {
                                let g = anordnen::gruppe_von(&self.project, i);
                                if self.sel.contains(&i) {
                                    self.sel.retain(|x| !g.contains(x));
                                } else {
                                    self.sel.extend(g);
                                }
                            } else {
                                self.sel = anordnen::gruppe_von(&self.project, i).into_iter().collect();
                                // Bearbeitung zu dieser Kontur anzeigen
                                self.sel_op = self.op_of_contour(i);
                            }
                        }
                        None => {
                            if !shift {
                                self.sel.clear();
                                self.sel_op = None;
                            }
                        }
                    }
                }
            }
        }

        if !self.sim_on && !self.view.d3 && self.mu.pick.is_none() {
            if resp.secondary_clicked() {
                if let Some(q) = resp.interact_pointer_pos() {
                    let w = self.view.to_world(rect, q);
                    let s = self.steg_bei(rect, q);
                    self.rechtsklick(w, s);
                }
            }
            let mut act = None;
            resp.context_menu(|ui| act = self.kontext_menu(ui));
            if let Some(a) = act {
                self.kontext_aktion(a);
            }
        }
        // Zeichnen
        let v = &self.view;
        self.draw_grid(&painter, rect, v);
        let sim_active = self.sim_on && self.sim.is_some();
        if v.d3 {
            // 3D auf der Grafikkarte: Werkstück (Höhenfeld) und Fräser mit Tiefenpuffer
            let mut meshes: Vec<std::sync::Arc<crate::gl3d::MeshData>> = Vec::new();
            if sim_active {
                let s = self.sim.as_ref().unwrap();
                self.hm_mesh.update(&s.hm);
                meshes.extend(self.hm_mesh.meshes());
                if let Some((p, Some(t))) = self.sim_cursor().map(|(k, p)| (p, self.sim.as_ref().unwrap().segs[k].tool.clone())) {
                    meshes.push(std::sync::Arc::new(mill_tool_mesh(&t, p, true)));
                }
            } else if self.zeigt_original() {
                meshes.extend(self.original_netz(ui.ctx()));
            } else if self.prog.is_some() {
                // Vorschau: fertiges Werkstück nach allen Bearbeitungen
                self.ensure_preview_hm();
                if let Some((_, hm)) = &self.preview_hm {
                    self.hm_mesh.update(hm);
                    meshes.extend(self.hm_mesh.meshes());
                }
            }
            if (if sim_active { self.sim_bahnen } else { self.paths3d }) && !(self.zeigt_original() && self.project.ops.is_empty()) {
                // Bahnen und Konturen als Striche im Raum: hinter dem Werkstück sind sie verdeckt
                let key = match self.sim.as_ref().filter(|_| sim_active) {
                    Some(s) => format!("sim|{}|{}|{}", s.t.to_bits(), s.playing, self.prog_key),
                    None => format!("pre|{}|{}", self.show_rapids, self.prog_key),
                };
                if self.bahn3.as_ref().map_or(true, |b| b.0 != self.prog_key) {
                    self.bahn3 = Some((self.prog_key.clone(), self.prog.as_ref().map(|p| flach::strecken(&p.segs)).unwrap_or_default()));
                }
                // bei langen Programmen beim Abspielen nicht in jedem Bild neu
                let lang = self.bahn3.as_ref().map_or(0, |b| b.1.len()) > 4000;
                let warten = lang && sim_active && self.sim.as_ref().map_or(false, |s| s.playing) && self.path_at.elapsed().as_secs_f64() < 0.1;
                if self.path_mesh.as_ref().map_or(true, |m| m.0 != key && !(warten && m.0.starts_with("sim|"))) {
                    self.path_at = Instant::now();
                    let m = self.paths_mesh(sim_active);
                    self.path_mesh = Some((key, std::sync::Arc::new(m)));
                }
                meshes.push(self.path_mesh.as_ref().unwrap().1.clone());
            }
            let v = &self.view;
            let cam = crate::view3d::Cam3 { yaw: v.yaw, elev: std::f64::consts::FRAC_PI_2 - v.tilt, s: v.s, c: [v.c.x, v.c.y, v.zc], pan: Vec2::ZERO, fitted: true };
            crate::gl3d::paint(&painter, rect, &cam, meshes);
        }
        let v = &self.view;
        if sim_active && !v.d3 {
            let s = self.sim.as_ref().unwrap();
            if let Some(tex) = &s.tex {
                let hm = &s.hm;
                let tl = v.to_screen(rect, hm.x0, hm.y0 + hm.cell * hm.ny as f64, 0.0);
                let br = v.to_screen(rect, hm.x0 + hm.cell * hm.nx as f64, hm.y0, 0.0);
                painter.image(tex.id(), Rect::from_min_max(tl, br), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
        }
        if !sim_active {
            self.draw_stock(&painter, rect, v);
        }
        // Fläche, die der Fräser wirklich abträgt
        if self.show_width && !v.d3 && !sim_active {
            if let Some(p) = &self.prog {
                let o = v.to_screen(rect, 0.0, 0.0, 0.0);
                p.bahn.paint(&painter, o, v.s as f32, self.sel_op);
            }
        }
        self.draw_zero(&painter, rect, v);
        let op_sel_contours: BTreeSet<usize> = self.sel_op.and_then(|i| self.project.ops.get(i)).map(|o| o.contours.iter().copied().collect()).unwrap_or_default();
        let isl: Vec<usize> = self.sel_op.and_then(|i| self.project.ops.get(i)).filter(|o| o.kind == OpKind::Tasche && o.insel == Some(true)).map(|o| pocket_areas(&self.project, o).into_iter().flat_map(|a| a.1).collect()).unwrap_or_default();
        // letzte Bearbeitung je Kontur (einmal statt für jede Kontur alle Bearbeitungen zu durchsuchen)
        let mut op_of: Vec<Option<usize>> = vec![None; self.project.contours.len()];
        for (oi, o) in self.project.ops.iter().enumerate() {
            for &ci in &o.contours {
                if let Some(x) = op_of.get_mut(ci) {
                    *x = Some(oi);
                }
            }
        }
        for (i, c) in self.project.contours.iter().enumerate() {
            let pts = flach::thin(c.pts.iter().chain(c.pts.first().filter(|_| c.closed)).map(|p| v.to_screen(rect, p.x, p.y, 0.0)));
            if pts.is_empty() || !Rect::from_points(&pts).intersects(rect.expand(4.0)) {
                continue;
            }
            let (w, col) = if sim_active {
                (1.2f32, Color32::from_rgba_unmultiplied(235, 238, 245, 150))
            } else if isl.contains(&i) {
                (3.0f32, Color32::from_rgb(70, 215, 110))
            } else if self.sel.contains(&i) {
                (3.0f32, ORANGE)
            } else if op_sel_contours.contains(&i) {
                (2.5f32, Color32::WHITE)
            } else if let Some(oi) = op_of[i] {
                (1.6f32, c32(self.project.ops[oi].kind.color()))
            } else if c.closed {
                (1.3f32, Color32::from_rgb(200, 200, 205))
            } else {
                (1.3f32, Color32::from_rgb(150, 150, 150))
            };
            if !v.d3 || self.sel.contains(&i) || op_sel_contours.contains(&i) {
                if !sim_active && op_sel_contours.contains(&i) {
                    // heller Schein: gewählte Bearbeitung auf einen Blick finden
                    painter.add(Shape::line(pts.clone(), Stroke::new(9.0f32, crate::theme::accent().gamma_multiply(0.55))));
                }
                painter.add(Shape::line(pts, Stroke::new(w, col)));
            }
        }
        if sim_active {
            let s = self.sim.as_ref().unwrap();
            if let Some(p) = self.prog.as_ref().filter(|_| !v.d3 && self.sim_bahnen) {
                let ops = &self.project.ops;
                let st = |rapid: bool, op: Option<usize>| {
                    let c = if rapid { Color32::from_rgba_unmultiplied(200, 80, 80, 90) } else { op.and_then(|o| ops.get(o)).map_or(Color32::LIGHT_BLUE, |o| c32(o.kind.color())).gamma_multiply(if op.map_or(false, |o| self.ist_gravur(o)) { 0.12 } else { 0.75 }) };
                    Some(Strich::new(1.0, c, false))
                };
                painter.extend(p.flach.shapes(rect, v.to_screen(rect, p.flach.base.x, p.flach.base.y, 0.0), v.s, Some(s.t), &st));
            }
            let cur = self.sim_cursor().map(|(k, p)| (p, s.segs[k].tool.clone()));
            if let Some((p, tool)) = cur {
                let d = tool.as_ref().map(|t| t.diameter).unwrap_or(3.0);
                let c = v.p(rect, p);
                if !v.d3 {
                    painter.circle(c, ((d / 2.0) * v.s) as f32, Color32::from_rgba_unmultiplied(240, 200, 60, 90), Stroke::new(2.0f32, Color32::from_rgb(255, 220, 90)));
                }
            }
            self.sim_overlay(&painter, rect);
        } else if let Some(p) = self.prog.as_ref().filter(|_| !v.d3) {
            let ops = &self.project.ops;
            let st = |rapid: bool, op: Option<usize>| match rapid {
                true => self.show_rapids.then(|| Strich::new(1.0, Color32::from_rgb(200, 80, 80), true)),
                false => {
                    let c = op.and_then(|o| ops.get(o)).map_or(Color32::LIGHT_BLUE, |o| c32(o.kind.color()));
                    let (w, f) = if self.sel_op.is_none() { (1.2, 1.0) } else if op == self.sel_op { (2.2, 1.0) } else { (1.0, 0.35) };
                    Some(Strich::new(w, c.gamma_multiply(f), false))
                }
            };
            painter.extend(p.flach.shapes(rect, v.to_screen(rect, p.flach.base.x, p.flach.base.y, 0.0), v.s, None, &st));
        }
        if !sim_active {
            self.auto_tiefen_zeichnen(&painter, rect);
            self.stege_zeichnen(&painter, rect, resp.hover_pos());
        }
        if let (Some(a), Some(b)) = (self.box_start, resp.interact_pointer_pos()) {
            if resp.dragged_by(egui::PointerButton::Primary) && !v.d3 {
                let r = Rect::from_two_pos(a, b);
                painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(255, 150, 30, 25));
                painter.rect_stroke(r, 0.0, Stroke::new(1.0f32, ORANGE), egui::StrokeKind::Middle);
            }
        }
        if self.area.enabled {
            // Arbeitsbereich: mit bekanntem Nullpunkt an der echten Lage, sonst an der linken vorderen Ecke des Programms
            let a = &self.area;
            let bb = self.prog.as_ref().map(|p| p.bbox).filter(|b| b.is_valid());
            let zo = self.project.zero_xyz().0;
            let (x0, y0, known) = match (a.zero, bb) {
                (Some(z), _) => (zo.x - z.x, zo.y - z.y, true),
                (None, Some(b)) => (b.min.x, b.min.y, false),
                (None, None) => (0.0, 0.0, false),
            };
            let bad = self.prog.as_ref().map_or(false, |p| p.warnings.iter().any(|w| w.starts_with("Arbeitsbereich")));
            let col = if bad { Color32::from_rgb(255, 90, 80) } else { Color32::from_rgb(140, 150, 165) };
            let cs = [(x0, y0), (x0 + a.x, y0), (x0 + a.x, y0 + a.y), (x0, y0 + a.y)].map(|(x, y)| v.to_screen(rect, x, y, 0.0));
            for k in 0..4 {
                painter.extend(Shape::dashed_line(&[cs[k], cs[(k + 1) % 4]], Stroke::new(1.2f32, col), 8.0, 5.0));
            }
            let lbl = format!("Arbeitsbereich {} × {} mm{}", fmt_mm(a.x), fmt_mm(a.y), if known { "" } else { " (Lage des Nullpunkts nicht eingestellt)" });
            // Beschriftung immer im sichtbaren Bereich
            let lp = Pos2::new((cs[3].x + 4.0).clamp(rect.left() + 4.0, rect.right() - 300.0), (cs[3].y + 4.0).clamp(rect.top() + 24.0, rect.bottom() - 40.0));
            painter.text(lp, egui::Align2::LEFT_TOP, lbl, egui::FontId::proportional(12.0), col);
        }
        if let Some(sp) = self.sel_op.and_then(|i| self.project.ops.get(i)).and_then(|o| o.start_pt) {
            let c = v.to_screen(rect, sp.x, sp.y, 0.0);
            painter.circle(c, 6.0, Color32::from_rgb(60, 200, 90), Stroke::new(1.5f32, Color32::WHITE));
            painter.text(c + Vec2::new(9.0, -9.0), egui::Align2::LEFT_BOTTOM, "Start", egui::FontId::proportional(12.0), Color32::from_rgb(120, 230, 140));
        }
        if self.pick_zero {
            painter.text(rect.center_top() + Vec2::new(0.0, 26.0), egui::Align2::CENTER_TOP, "Nullpunkt: in die Zeichnung klicken – rastet auf Ecken und Kreismitten ein (Esc = abbrechen)", egui::FontId::proportional(15.0), Color32::from_rgb(120, 230, 140));
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.pick_zero = false;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if self.pick_start {
            painter.text(rect.center_top() + Vec2::new(0.0, 26.0), egui::Align2::CENTER_TOP, "Startpunkt: auf die Kontur klicken (Esc = abbrechen)", egui::FontId::proportional(15.0), Color32::from_rgb(120, 230, 140));
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.pick_start = false;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let cursor = resp.hover_pos().map(|pos| v.to_world(rect, pos));
        if self.project.contours.is_empty() {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "DXF, SVG, Bild, STEP oder STL hier hineinziehen\noder oben „Öffnen“", egui::FontId::proportional(20.0), Color32::from_gray(120));
        }
        let hint = if self.sim_on {
            ""
        } else if v.d3 {
            "Links drehen · rechts verschieben · Rad zoomen"
        } else if self.mu.pick.is_some() || self.mu.roh || self.project.contours.is_empty() {
            ""
        } else {
            "Klick wählt · Strg+Klick mehrere · Rahmen aufziehen · rechts verschieben · Rad zoomt"
        };
        painter.text(rect.left_top() + Vec2::new(118.0, 14.0), egui::Align2::LEFT_TOP, hint, egui::FontId::proportional(12.0), Color32::from_gray(150));
        self.mu.cursor = cursor;
    }

    // ------------------------------------------------------------------ CAM-Panels

    /// Skizze aus dem Skizzen-Editor übernehmen: ihre Konturen ersetzen die bisherigen Skizzen-Konturen,
    /// Bearbeitungen behalten ihre Konturen (gleiche Lage und Größe werden wiedererkannt)
    pub fn project_sketch(&mut self) -> Option<crate::sketch::Sketch> {
        self.project.umzeichnen.clear();
        self.project.sketch.clone()
    }

    /// Geladene Konturen als Skizze öffnen: die ausgewählten, sonst alle
    pub(super) fn umzeichnen(&mut self) {
        self.umzeichnen_mit(0.005);
    }

    /// Nachgezeichnete Bilder dürfen gröber sein, dann bleiben es wenige, gut greifbare Bögen
    fn umzeichnen_mit(&mut self, tol: f64) {
        let geladen = |i: &usize| self.project.contours.get(*i).map_or(false, |c| !c.from_sketch);
        let mut v: Vec<usize> = self.sel.iter().copied().filter(geladen).collect();
        if v.is_empty() {
            v = (0..self.project.contours.len()).filter(geladen).collect();
        }
        if v.is_empty() {
            self.sketch_req = true;
            return;
        }
        let sk = super::umzeichnen::skizze(&self.project, &v, self.project.sketch.clone(), tol);
        if sk.edges.len() > super::umzeichnen::GRENZE {
            self.status = format!("Das sind {} Linien und Bögen, zu viele für eine Skizze. Wähle zuerst nur die Konturen aus, die du ändern willst.", sk.edges.len());
            return;
        }
        self.project.umzeichnen = v;
        self.umz_skizze = Some(sk);
        self.sketch_req = true;
    }

    /// Skizze, die der Skizzen-Reiter öffnen soll
    pub fn skizze_oeffnen(&mut self) -> Option<crate::sketch::Sketch> {
        match self.umz_skizze.take() {
            Some(sk) => Some(sk),
            None => self.project_sketch(),
        }
    }

    pub fn hat_geladene(&self) -> bool {
        self.project.contours.iter().any(|c| !c.from_sketch)
    }

    pub fn umzeichnen_start(&mut self) {
        self.umzeichnen();
    }

    pub fn apply_sketch(&mut self, sk: crate::sketch::Sketch) {
        let new_cs = crate::fraes::model::contours_from_sketch(&sk);
        let mut old = std::mem::take(&mut self.project.contours);
        for i in std::mem::take(&mut self.project.umzeichnen) {
            if let Some(c) = old.get_mut(i) {
                c.from_sketch = true;
            }
        }
        let mut map: Vec<Option<usize>> = vec![None; old.len()];
        let mut cs: Vec<Contour> = Vec::new();
        for (i, c) in old.iter().enumerate() {
            if !c.from_sketch {
                map[i] = Some(cs.len());
                cs.push(c.clone());
            }
        }
        let first_new = cs.len();
        cs.extend(new_cs);
        let same = |a: &Contour, b: &Contour| {
            let (ba, bb) = (a.bbox(), b.bbox());
            a.closed == b.closed && ba.min.dist(bb.min) < 1e-3 && ba.max.dist(bb.max) < 1e-3 && (area(&a.pts).abs() - area(&b.pts).abs()).abs() < 0.05 * area(&a.pts).abs().max(0.01)
        };
        for (i, c) in old.iter().enumerate().filter(|(_, c)| c.from_sketch) {
            map[i] = (first_new..cs.len()).find(|&j| same(c, &cs[j]));
        }
        // geänderte Konturen: die Bearbeitungen gehen zu der neuen Kontur mit, die am besten auf der alten liegt
        let deckung = |a: &Contour, b: &Contour| {
            let (a, b, ca, cb) = (a.bbox(), b.bbox(), a.closed, b.closed);
            let l = |lo: f64, hi: f64| (hi - lo).max(0.01);
            let fl = |b: &BBox| l(b.min.x, b.max.x) * l(b.min.y, b.max.y);
            let s = l(a.min.x.max(b.min.x), a.max.x.min(b.max.x)) * l(a.min.y.max(b.min.y), a.max.y.min(b.max.y));
            if ca == cb { s / (fl(&a) + fl(&b) - s) } else { 0.0 }
        };
        let mut frei: Vec<usize> = (first_new..cs.len()).filter(|j| !map.contains(&Some(*j))).collect();
        let mut paare: Vec<(f64, usize, usize)> = old.iter().enumerate().filter(|(i, c)| c.from_sketch && map[*i].is_none()).flat_map(|(i, c)| frei.iter().map(move |&j| (i, j, c)).collect::<Vec<_>>()).map(|(i, j, c)| (deckung(c, &cs[j]), i, j)).filter(|x| x.0 > 0.4).collect();
        paare.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, i, j) in paare {
            if map[i].is_none() && frei.contains(&j) {
                map[i] = Some(j);
                frei.retain(|x| *x != j);
            }
        }
        // 3D-Fläche und Gruppe bleiben an der Kontur
        for (i, c) in old.iter().enumerate().filter(|(_, c)| c.from_sketch) {
            if let Some(j) = map[i] {
                cs[j].relief = c.relief.clone();
                cs[j].group = c.group;
            }
        }
        analyze_nesting(&mut cs);
        for op in self.project.ops.iter_mut() {
            op.contours = op.contours.iter().filter_map(|&k| map.get(k).copied().flatten()).collect();
            op.islands = op.islands.iter().filter_map(|&k| map.get(k).copied().flatten()).collect();
        }
        let n_new = cs.len() - first_new;
        self.project.contours = cs;
        self.project.sketch = Some(sk);
        if self.project.source_name.is_empty() {
            self.project.source_name = "Skizze".into();
        }
        self.sel.clear();
        self.view.fitted = false;
        self.prog_key.clear();
        self.status = format!("Skizze übernommen: {} Kontur(en). Jetzt Konturen anklicken und oben eine Bearbeitung wählen.", n_new);
    }

    fn snapshot(&self) -> String {
        serde_json::to_string(&self.project).unwrap_or_default()
    }

    fn restore(&mut self, s: &str) {
        if let Ok(p) = serde_json::from_str::<Project>(s) {
            self.project = p;
            self.committed = s.to_string();
            self.sim = None;
            self.sim_on = false;
            self.prog_key.clear();
            if self.sel_op.map_or(false, |i| i >= self.project.ops.len()) {
                self.sel_op = None;
            }
            let n = self.project.contours.len();
            self.sel.retain(|&i| i < n);
        }
    }

    fn do_undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let cur = self.snapshot();
            self.redo.push(cur);
            self.restore(&s);
            self.status = "Rückgängig".into();
        } else {
            self.status = "Nichts zum Rückgängigmachen".into();
        }
    }

    fn do_redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let cur = self.snapshot();
            self.undo.push(cur);
            self.restore(&s);
            self.status = "Wiederholt".into();
        }
    }

    /// Änderungen als Rückgängig-Schritt merken, sobald nichts mehr gezogen oder getippt wird
    fn track_changes(&mut self, ctx: &egui::Context) {
        // bloße Mausbewegungen ändern nichts am Projekt
        if ctx.input(|i| i.events.iter().any(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_) | egui::Event::PointerGone | egui::Event::MouseWheel { .. })) || i.pointer.any_released()) {
            self.dirty_check = true;
        }
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input();
        if busy || !self.dirty_check {
            return;
        }
        self.dirty_check = false;
        let now = self.snapshot();
        if self.committed.is_empty() {
            self.committed = now;
            return;
        }
        if now != self.committed {
            let old = std::mem::replace(&mut self.committed, now);
            self.undo.push(old);
            // große Projekte: höchstens etwa 60 MB für Rückgängig
            while self.undo.len() > 100 || self.undo.len() > 5 && self.undo.iter().map(|u| u.len()).sum::<usize>() > 60_000_000 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    fn op_action(&mut self, i: usize, a: i32) {
        let ops = &mut self.project.ops;
        if i >= ops.len() {
            return;
        }
        match a {
            0 => {
                ops.remove(i);
                self.sel_op = None;
            }
            -1 if i > 0 => {
                ops.swap(i, i - 1);
                self.sel_op = Some(i - 1);
            }
            1 if i + 1 < ops.len() => {
                ops.swap(i, i + 1);
                self.sel_op = Some(i + 1);
            }
            _ => {}
        }
    }

    /// Werkstück-Nullpunkt wählen: 9 Lagen am Teil, wie Zeichnung, Punkt anklicken; Z0 oben/unten
    fn zero_editor(&mut self, ui: &mut egui::Ui) {
        let z = &mut self.project.zero;
        if self.project.stock.is_some() {
            ui.horizontal(|ui| {
                ui.label("X0 Y0 am");
                ui.radio_value(&mut z.rohteil, false, "Teil");
                ui.radio_value(&mut z.rohteil, true, "Rohteil");
            });
        }
        let am_roh = z.rohteil && self.project.stock.is_some();
        ui.label(RichText::new(format!("X0 Y0 am {} – auf einen Punkt klicken:", if am_roh { "Rohteil" } else { "Teil" })).small().color(Color32::GRAY));
        // Teil als Rechteck mit 9 Klickpunkten
        let (rect, _) = ui.allocate_exact_size(Vec2::new(190.0, 132.0), Sense::hover());
        let part = Rect::from_min_max(rect.min + Vec2::new(16.0, 14.0), rect.max - Vec2::new(16.0, 30.0));
        let painter = ui.painter_at(rect);
        painter.rect_filled(part, 3.0, Color32::from_rgb(70, 64, 52));
        painter.rect_stroke(part, 3.0, Stroke::new(1.0f32, Color32::from_rgb(200, 180, 140)), egui::StrokeKind::Middle);
        painter.text(part.center_bottom() + Vec2::new(0.0, 20.0), egui::Align2::CENTER_CENTER, "vorne (Bediener)", egui::FontId::proportional(10.0), Color32::GRAY);
        for (r, row) in ZeroPos::GRID.iter().enumerate() {
            for (c, pos) in row.iter().enumerate() {
                let pt = Pos2::new(part.left() + part.width() * c as f32 / 2.0, part.top() + part.height() * r as f32 / 2.0);
                let hit = Rect::from_center_size(pt, Vec2::splat(18.0));
                let resp = ui.interact(hit, ui.id().with(("zp", r, c)), Sense::click()).on_hover_text(pos.label());
                let sel = z.pos == *pos;
                let fill = if sel { Color32::from_rgb(60, 200, 90) } else if resp.hovered() { Color32::from_gray(200) } else { Color32::from_gray(120) };
                painter.circle_filled(pt, if sel { 7.0 } else { 5.0 }, fill);
                if resp.clicked() {
                    z.pos = *pos;
                    self.pick_zero = false;
                }
            }
        }
        ui.horizontal(|ui| {
            if ui.selectable_label(z.pos == ZeroPos::Zeichnung, "wie Zeichnung").on_hover_text("Ursprung der DXF-Datei bzw. der Skizze").clicked() {
                z.pos = ZeroPos::Zeichnung;
            }
            if ui.selectable_label(z.pos == ZeroPos::Punkt || self.pick_zero, "Punkt anklicken …").on_hover_text("Danach in der Zeichnung klicken – rastet auf Ecken und Kreismitten ein (z. B. Mitte einer Bohrung)").clicked() {
                self.pick_zero = true;
                self.view.d3 = false;
            }
        });
        ui.label(RichText::new(format!("jetzt: {}{}", if am_roh && z.pos.frac().is_some() { "Rohteil " } else { "" }, z.pos.label())).strong());
        ui.separator();
        ui.label("Z0");
        ui.horizontal(|ui| {
            ui.radio_value(&mut z.bottom, false, "Oberkante Werkstück");
            ui.radio_value(&mut z.bottom, true, "Unterkante (Tisch / Opferplatte)");
        });
        let thick = self.project.thickness();
        let z = &mut self.project.zero;
        if z.bottom {
            ui.horizontal(|ui| {
                ui.label("Materialstärke");
                ui.add(egui::DragValue::new(&mut z.thickness).speed(0.1).range(0.0..=500.0).suffix(" mm").max_decimals(2));
                if z.thickness <= 0.0 {
                    ui.label(RichText::new(format!("0 = tiefste Bearbeitung ({} mm)", fmt_mm(thick))).small().color(Color32::GRAY));
                }
            });
        }
        let (o, dz) = self.project.zero_xyz();
        ui.label(RichText::new(format!("Nullpunkt liegt in der Zeichnung bei X {:.2} Y {:.2}{}. Alle Koordinaten im G-Code, in der Simulation und unten rechts beziehen sich darauf.", o.x, o.y, if dz > 0.0 { format!(", Z0 {} mm unter der Oberkante", fmt_mm(dz)) } else { String::new() })).small().color(Color32::GRAY));
    }

    fn op_editor(&mut self, ui: &mut egui::Ui) {
        let Some(oi) = self.sel_op.filter(|&i| i < self.project.ops.len()) else {
            ui.label(RichText::new("Keine Bearbeitung gewählt").strong().size(15.0));
            ui.add_space(8.0);
            ui.label(RichText::new("So geht's:").strong());
            ui.label("1. DXF laden oder Kreis/Rechteck einfügen (Maße in mm, Nullpunkt der Zeichnung = Werkstücknullpunkt, Z0 = Oberfläche)\n2. Konturen anklicken – mehrere mit Umschalt/Strg oder einem Rahmen\n3. Oben eine Bearbeitung wählen\n4. Hier Werkzeug und Tiefe einstellen\n5. G-Code speichern oder an die Maschine");
            ui.add_space(8.0);
            ui.label(RichText::new("Werkzeuge und Steuerprogramm (grblHAL / Estlcam) stellst du links unter „Werkzeugliste“ und „Einstellungen → Fräse“ ein.").small().color(Color32::GRAY));
            return;
        };
        let sel_now: Vec<usize> = self.sel.iter().copied().collect();
        let zero_o_editor = self.project.zero_xyz().0;
        let Project { ops, tools, contours, .. } = &mut self.project;
        let op = &mut ops[oi];
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(34.0, 28.0), Sense::hover());
            paint(ui.painter(), r, op_icon(op.kind), c32(op.kind.color()));
            ui.label(RichText::new(op.kind.label()).strong().size(16.0).color(c32(op.kind.color())));
        });
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut op.name);
        });
        ui.label(RichText::new(op.kind.help()).small().color(Color32::GRAY));
        ui.horizontal(|ui| {
            ui.label(format!("{} Kontur(en)", op.contours.len()));
            if ui.add_enabled(!sel_now.is_empty(), egui::Button::new("Auswahl übernehmen")).on_hover_text("Die aktuell gewählten Konturen dieser Bearbeitung zuweisen").clicked() {
                op.contours = sel_now.clone();
            }
        });
        ui.separator();

        let mut tool_changed = false;
        egui::Grid::new("opgrid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Werkzeug");
            let cur = tools.iter().find(|t| t.id == op.tool_id).map(|t| t.label()).unwrap_or("— fehlt —".into());
            egui::ComboBox::from_id_salt("tool").selected_text(cur).width(190.0).show_ui(ui, |ui| {
                for t in tools.iter() {
                    if ui.selectable_value(&mut op.tool_id, t.id, format!("{} ({})", t.label(), t.kind.label())).changed() {
                        tool_changed = true;
                    }
                }
            });
            ui.end_row();
            let mut st = -op.z_top;
            num(ui, "Starttiefe", &mut st, 0.1, -500.0..=500.0, " mm");
            op.z_top = if st == 0.0 { 0.0 } else { -st };
            let depth_label = match op.kind {
                OpKind::GewindeInnen | OpKind::GewindeAussen => "Gewindelänge",
                _ => "Tiefe",
            };
            if op.kind == OpKind::Fase {
                num(ui, "Fasenbreite", &mut op.chamfer, 0.05, 0.01..=50.0, " mm");
                num(ui, "Spitze tiefer", &mut op.chamfer_extra, 0.05, 0.0..=10.0, " mm");
            } else {
                num(ui, depth_label, &mut op.depth, 0.1, 0.0..=500.0, " mm");
            }
            if !op.kind.is_thread() && !matches!(op.kind, OpKind::Bohren | OpKind::Fase) {
                num(ui, "Zustellung (0 = Wkz.)", &mut op.stepdown, 0.05, 0.0..=100.0, " mm");
            }
            if matches!(op.kind, OpKind::KonturAussen | OpKind::KonturInnen | OpKind::Tasche | OpKind::GewindeInnen | OpKind::GewindeAussen | OpKind::Kreistasche | OpKind::Fase) {
                ui.label("Fräsrichtung");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut op.climb, true, "Gleichlauf");
                    ui.radio_value(&mut op.climb, false, "Gegenlauf");
                });
                ui.end_row();
            }
            if matches!(op.kind, OpKind::KonturAussen | OpKind::KonturInnen | OpKind::Tasche | OpKind::Kreistasche) {
                num(ui, "Aufmaß", &mut op.allowance, 0.01, -5.0..=20.0, " mm");
            }
            if op.kind == OpKind::Bohren {
                num(ui, "Spanbrechen alle (0=aus)", &mut op.peck, 0.1, 0.0..=100.0, " mm");
                num(ui, "Verweilzeit unten", &mut op.dwell, 0.1, 0.0..=60.0, " s");
            }
        });

        if op.kind == OpKind::VCarve {
            ui.checkbox(&mut op.flat, "Boden räumen").on_hover_text("Wo die Form breiter ist, als die Tiefe erlaubt, den ebenen Boden mit dem Stichel ausräumen. Bei großen Flächen besser vorher eine Tasche mit dem Schaftfräser.");
        }
        if op.kind == OpKind::Fase {
            if let Some(t) = tools.iter().find(|t| t.id == op.tool_id) {
                let info = match crate::fraes::cam::chamfer_geom(op, t) {
                    Some((o, zt)) => format!("Spitze {} mm tief, Werkzeugmitte {} mm neben der Kante", fmt_mm(zt), fmt_mm(o)),
                    None => "Werkzeug ohne Spitzenwinkel – Fasenfräser oder Gravierstichel wählen".to_string(),
                };
                ui.label(RichText::new(info).small().color(Color32::GRAY));
            }
            ui.label(RichText::new("Außenkonturen werden außen angefast, Löcher und Taschen innen (nach der Verschachtelung).").small().color(Color32::GRAY));
        }
        let mut pick = false;
        let zero_o = zero_o_editor;
        if matches!(op.kind, OpKind::KonturAussen | OpKind::KonturInnen | OpKind::Tasche | OpKind::AufLinie | OpKind::Kreistasche | OpKind::Fase) {
            ui.separator();
            ui.label(RichText::new("Strategie").strong());
            let tool_d = tools.iter().find(|t| t.id == op.tool_id).map(|t| t.diameter).unwrap_or(6.0);
            egui::Grid::new("strat").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                if op.kind == OpKind::Tasche {
                    ui.label("Räumstrategie");
                    egui::ComboBox::from_id_salt("pstrat").selected_text(op.strategy.label()).width(190.0).show_ui(ui, |ui| {
                        for st in PocketStrategy::ALL {
                            ui.selectable_value(&mut op.strategy, st, st.label()).on_hover_text(st.help());
                        }
                    });
                    ui.end_row();
                    if matches!(op.strategy, PocketStrategy::Zeilen | PocketStrategy::ZeilenEinseitig) {
                        num(ui, "Räumwinkel", &mut op.line_angle, 1.0, -180.0..=180.0, "°");
                    }
                    if op.strategy == PocketStrategy::Wirbel {
                        let mut w = if op.troch_width > 0.0 { op.troch_width } else { tool_d * 1.6 };
                        ui.label("Bahnbreite");
                        if ui.add(egui::DragValue::new(&mut w).speed(0.1).range(0.1..=200.0).suffix(" mm").max_decimals(2)).on_hover_text("Breite, die ein Wirbelgang ausräumt (größer als der Werkzeug-Ø)").changed() {
                            op.troch_width = w;
                        }
                        ui.end_row();
                        num(ui, "Vorschub je Kreis", &mut op.troch_step, 0.5, 1.0..=100.0, " % Ø");
                    } else if op.strategy.adaptiv() {
                        num(ui, "Eingriff seitlich", &mut op.adapt_pct, 0.5, 3.0..=60.0, " % Ø");
                    } else {
                        num(ui, "Bahnabstand", &mut op.stepover_pct, 1.0, 5.0..=95.0, " % Ø");
                    }
                    ui.label("Restmaterial");
                    let cur = if op.rest_tool == 0 { "aus".to_string() } else { tools.iter().find(|t| t.id == op.rest_tool).map(|t| format!("nach {}", t.label())).unwrap_or(format!("nach T{} (fehlt)", op.rest_tool)) };
                    egui::ComboBox::from_id_salt("rest").selected_text(cur).width(190.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut op.rest_tool, 0, "aus – ganze Tasche räumen");
                        for t in tools.iter().filter(|t| t.diameter > tool_d + 1e-6) {
                            ui.selectable_value(&mut op.rest_tool, t.id, format!("nur was {} stehen ließ", t.label()));
                        }
                    }).response.on_hover_text("Restmaterial wie in großen CAM-Programmen: zuerst die Tasche mit einem großen Fräser, dann diese Tasche mit dem kleinen Fräser nur in den Ecken und engen Stellen, an die der große nicht hinkam.");
                    ui.end_row();
                }
                if op.kind == OpKind::Kreistasche {
                    num(ui, "Bahnüberlappung", &mut op.stepover_pct, 1.0, 5.0..=95.0, " % Ø");
                }
                if (op.kind != OpKind::AufLinie || !op.troch) && op.kind != OpKind::Fase && op.rest_tool == 0 {
                    ui.label("Eintauchen");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut op.entry, Entry::Senkrecht, "senkrecht");
                        if op.kind != OpKind::Kreistasche {
                            ui.radio_value(&mut op.entry, Entry::Rampe, "Rampe");
                        }
                        if matches!(op.kind, OpKind::KonturAussen | OpKind::KonturInnen) {
                            ui.radio_value(&mut op.entry, Entry::Kontur, "mit der Kontur").on_hover_text(Entry::Kontur.help());
                        }
                        if matches!(op.kind, OpKind::Tasche | OpKind::Kreistasche) {
                            ui.radio_value(&mut op.entry, Entry::Helix, "Helix");
                        }
                        if op.kind == OpKind::Tasche {
                            ui.radio_value(&mut op.entry, Entry::Vorgebohrt, "vorgebohrt").on_hover_text(Entry::Vorgebohrt.help());
                        }
                    });
                    ui.end_row();
                }
                if !matches!(op.kind, OpKind::Tasche | OpKind::Kreistasche) && matches!(op.entry, Entry::Helix | Entry::Vorgebohrt) {
                    op.entry = Entry::Rampe;
                }
                if op.entry == Entry::Kontur && !matches!(op.kind, OpKind::KonturAussen | OpKind::KonturInnen) {
                    op.entry = if op.kind == OpKind::Tasche { Entry::Helix } else { Entry::Rampe };
                }
                if op.kind == OpKind::Kreistasche && op.entry == Entry::Rampe {
                    op.entry = Entry::Helix;
                }
                let entry_shown = (op.kind != OpKind::AufLinie || !op.troch) && op.kind != OpKind::Fase && op.rest_tool == 0;
                if entry_shown && op.entry != Entry::Senkrecht {
                    num(ui, if op.entry == Entry::Helix { "Helix-Steigung" } else { "Rampenwinkel" }, &mut op.ramp_angle, 0.5, 0.5..=45.0, "°");
                }
                if entry_shown && op.entry == Entry::Helix && op.kind == OpKind::Tasche {
                    num(ui, "Helix-Ø", &mut op.helix_pct, 1.0, 10.0..=95.0, " % Wkz.");
                }
            });
            if matches!(op.kind, OpKind::KonturAussen | OpKind::KonturInnen | OpKind::AufLinie) {
                ui.checkbox(&mut op.troch, "Wirbelfräsen (trochoidal)").on_hover_text("Das Werkzeug fährt kleine Kreise und schiebt sich dabei vorwärts: breite Nut in voller Tiefe mit wenig Umschlingung – schonend für Werkzeug und Maschine (wie in Estlcam).");
                if op.troch {
                    egui::Grid::new("troch").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        let mut w = if op.troch_width > 0.0 { op.troch_width } else { tool_d * 1.6 };
                        ui.label("Nutbreite");
                        if ui.add(egui::DragValue::new(&mut w).speed(0.1).range(0.1..=200.0).suffix(" mm").max_decimals(2)).changed() {
                            op.troch_width = w;
                        }
                        ui.end_row();
                        num(ui, "Vorschub je Kreis", &mut op.troch_step, 0.5, 1.0..=100.0, " % Ø");
                    });
                    ui.label(RichText::new("Zustellung: „Zustellung“ oben oder 0 = ganze Schneidenlänge in einem Durchgang").small().color(Color32::GRAY));
                }
            }
            if matches!(op.kind, OpKind::KonturAussen | OpKind::KonturInnen | OpKind::Tasche | OpKind::Kreistasche) {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut op.finish_pass, "Schlichtbahn").on_hover_text("Erst mit Schlichtzugabe schruppen, dann die Wand in voller Tiefe (so tief die Schneide reicht) in einem Durchgang schlichten – saubere, gerade Wände.");
                    if op.finish_pass {
                        ui.label("Zugabe");
                        ui.add(egui::DragValue::new(&mut op.finish_allow).speed(0.01).range(0.0..=5.0).suffix(" mm").max_decimals(2));
                        if op.kind != OpKind::Kreistasche && !op.corners {
                            ui.label("Anfahrweg").on_hover_text("Die Schlichtbahn taucht neben der Wand ein und fährt auf dieser Länge schräg heran, am Ende ebenso wieder weg. So bleibt an der Wand keine Marke. 0 = gerade an der Wand eintauchen.");
                            ui.add(egui::DragValue::new(&mut op.lead).speed(0.1).range(0.0..=50.0).suffix(" mm").max_decimals(1));
                        }
                    }
                });
                if op.kind != OpKind::Kreistasche {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut op.corners, "Ecken räumen").on_hover_text("Für Steckverbindungen: In Innenecken fährt das Werkzeug bis in die Ecke, damit der Fräsradius nicht stört und eckige Gegenstücke (Zapfen, Platten, Holzverbindungen) hineinpassen.");
                        if op.corners {
                            egui::ComboBox::from_id_salt("cstyle").selected_text(op.corner_style.label()).width(170.0).show_ui(ui, |ui| {
                                for st in [CornerStyle::Diagonal, CornerStyle::X, CornerStyle::Y, CornerStyle::LangeKante] {
                                    ui.selectable_value(&mut op.corner_style, st, st.label()).on_hover_text(match st {
                                        CornerStyle::Diagonal => "Schräg in die Ecke – kleinste Ausbuchtung, sitzt in beiden Wänden",
                                        CornerStyle::X => "Seitlich in X-Richtung (T-Bone): Ausbuchtung nur in den Wänden quer zu X",
                                        CornerStyle::Y => "Seitlich in Y-Richtung (T-Bone): Ausbuchtung nur in den Wänden quer zu Y",
                                        CornerStyle::LangeKante => "Fährt entlang der längeren Wand, die Ausbuchtung sitzt in der kürzeren – die langen Seiten bleiben gerade",
                                    });
                                }
                            });
                        }
                    });
                }
            }
            ui.horizontal(|ui| {
                ui.label("Startpunkt");
                let txt = match op.start_pt {
                    Some(p) => format!("X {:.1} Y {:.1}", p.x - zero_o.x, p.y - zero_o.y),
                    None => "automatisch".to_string(),
                };
                ui.label(RichText::new(txt).color(Color32::GRAY));
                if ui.small_button("setzen").on_hover_text("Danach auf die Kontur klicken").clicked() {
                    pick = true;
                }
                if op.start_pt.is_some() && ui.small_button("auto").clicked() {
                    op.start_pt = None;
                }
            });
        }

        if matches!(op.kind, OpKind::KonturAussen | OpKind::KonturInnen) {
            ui.separator();
            ui.checkbox(&mut op.tabs, "Haltestege");
            if op.tabs {
                egui::Grid::new("tabs").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Anzahl");
                    ui.add(egui::DragValue::new(&mut op.tab_count).range(1..=50));
                    ui.end_row();
                    num(ui, "Breite", &mut op.tab_width, 0.1, 0.1..=100.0, " mm");
                    num(ui, "Höhe", &mut op.tab_height, 0.05, 0.05..=100.0, " mm");
                    ui.label("Form");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut op.tab_tri, false, "rechteckig");
                        ui.radio_value(&mut op.tab_tri, true, "dreieckig (3D)").on_hover_text("Das Werkzeug fährt schräg über den Steg – weniger Ruck, Steg lässt sich leichter heraustrennen");
                    });
                    ui.end_row();
                });
            }
        }

        if op.kind.is_thread() {
            ui.separator();
            ui.label(RichText::new("Gewinde").strong());
            let internal = op.kind == OpKind::GewindeInnen;
            egui::Grid::new("thr").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Größe");
                egui::ComboBox::from_id_salt("thrsel").selected_text(op.thread.standard.clone()).height(400.0).show_ui(ui, |ui| {
                    for t in thread::TABLE {
                        if ui.selectable_label(op.thread.standard == t.name, format!("{}  (P {:.3})", t.name, t.pitch)).clicked() {
                            op.thread.standard = t.name.to_string();
                            op.thread.major = t.major;
                            op.thread.pitch = t.pitch;
                            op.thread.angle = t.angle;
                            op.name = format!("{} {}", op.kind.label(), t.name);
                        }
                    }
                    if ui.selectable_label(op.thread.standard == "Benutzerdefiniert", "Benutzerdefiniert").clicked() {
                        op.thread.standard = "Benutzerdefiniert".into();
                    }
                });
                ui.end_row();
                let custom = op.thread.standard == "Benutzerdefiniert";
                ui.add_enabled_ui(custom, |ui| {
                    ui.label("Nenn-Ø");
                });
                ui.add_enabled(custom, egui::DragValue::new(&mut op.thread.major).speed(0.1).range(0.5..=500.0).suffix(" mm"));
                ui.end_row();
                ui.label("Steigung");
                ui.add_enabled(custom, egui::DragValue::new(&mut op.thread.pitch).speed(0.01).range(0.1..=20.0).suffix(" mm"));
                ui.end_row();
                ui.label("Flankenwinkel");
                ui.add_enabled(custom, egui::DragValue::new(&mut op.thread.angle).speed(1.0).range(29.0..=90.0).suffix("°"));
                ui.end_row();
                ui.label("Richtung");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut op.thread.right_hand, true, "Rechts");
                    ui.radio_value(&mut op.thread.right_hand, false, "Links");
                });
                ui.end_row();
                ui.label("Radiale Durchgänge");
                ui.add(egui::DragValue::new(&mut op.thread.passes).range(1..=20));
                ui.end_row();
                ui.label("Leerdurchgänge");
                ui.add(egui::DragValue::new(&mut op.thread.spring_passes).range(0..=5));
                ui.end_row();
                num(ui, "Korrektur (+ tiefer)", &mut op.thread.correction, 0.005, -2.0..=2.0, " mm");
                ui.label("Vorschub");
                ui.checkbox(&mut op.thread.feed_comp, "an der Schneide");
                ui.end_row();
            });
            if let Some(tool) = tools.iter().find(|t| t.id == op.tool_id) {
                let c = thread::calc(op, tool, internal);
                ui.add_space(4.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    if internal {
                        ui.label(RichText::new(format!("Kernloch vorbohren: Ø {:.2} mm", c.core_drill)).strong());
                        ui.label(format!("Kern-Ø Mutter D1: {:.3}   Nenn-Ø: {:.3}", c.minor, c.major));
                    } else {
                        ui.label(RichText::new(format!("Zapfen-Ø: {:.2} mm (≈ Nenn-Ø − 0,1·P: {:.2})", c.major, c.major - 0.1 * op.thread.pitch)).strong());
                        ui.label(format!("Kern-Ø Bolzen d3: {:.3}", c.minor));
                    }
                    ui.label(format!("Profiltiefe radial: {:.3}   Bahnradius: {:.3}", c.h, c.r_final));
                    ui.label(format!(
                        "{}: {} Umdrehung(en) je Durchgang, {} Durchgänge",
                        if tool.teeth > 1 { format!("Mehrzahn ({} Zähne)", tool.teeth) } else { "Einzahn".to_string() },
                        c.revolutions,
                        c.radii.len()
                    ));
                    let ccw = internal == op.climb;
                    let up = ccw == op.thread.right_hand;
                    ui.label(format!("Bahn: {} , {}", if ccw { "G3 (gegen Uhrzeiger)" } else { "G2 (im Uhrzeiger)" }, if up { "von unten nach oben" } else { "von oben nach unten" }));
                    for e in &c.errors {
                        ui.label(RichText::new(format!("⛔ {}", e)).color(Color32::from_rgb(255, 90, 90)));
                    }
                    for w in &c.warnings {
                        ui.label(RichText::new(format!("⚠ {}", w)).color(Color32::from_rgb(240, 200, 80)));
                    }
                });
                if let Some(&ci) = op.contours.first() {
                    if let Some((_, r)) = contours.get(ci).and_then(|c| c.circle) {
                        ui.label(RichText::new(format!("Gewählter Kreis: Ø {:.3}", 2.0 * r)).small());
                    }
                }
            }
        }
        let _ = tool_changed;
        if op.contours.len() > 1 {
            ui.checkbox(&mut op.keep_order, "Reihenfolge wie angeklickt").on_hover_text("Sonst fährt Chiply die Löcher und Linien auf kurzem Weg an");
        }
        if pick {
            self.pick_start = true;
            self.view.d3 = false;
        }
        let Project { ops, tools, .. } = &mut self.project;
        let op = &mut ops[oi];
        ui.separator();
        if let Some(t) = tools.iter().find(|t| t.id == op.tool_id) {
            ui.label(RichText::new(format!(
                "Werkzeugwerte: {} U/min · F {} · Eintauchen {} · Zustellung {} mm",
                fmt_num(t.rpm),
                fmt_num(t.feed),
                fmt_num(t.plunge),
                fmt_num(t.stepdown)
            ))
            .small()
            .color(Color32::GRAY));
            // Grenzwerte des Werkzeugs (werden beim Berechnen eingehalten)
            let mut w = Vec::new();
            let _ = cam::apply_limits(op, t, &mut w);
            for x in w {
                ui.label(RichText::new(format!("⚠ {}", x.split_once(": ").map(|q| q.1).unwrap_or(&x))).small().color(Color32::from_rgb(255, 190, 90)));
            }
        }
    }

    /// Aktuelles Fräsprojekt für die Sicherung
    pub fn machine_connected(&self) -> bool {
        self.sender.snapshot().connected
    }

    pub fn backup_entry(&self) -> Option<(String, Vec<u8>, Option<std::path::PathBuf>)> {
        if self.project.contours.is_empty() && self.project.ops.is_empty() {
            return None;
        }
        let name = format!("{}.fcam", if self.project.source_name.is_empty() { "fraesteil" } else { &self.project.source_name });
        super::relief::projekt_text(&self.project).ok().map(|s| (name, s.into_bytes(), None))
    }

    pub fn tool_library(&mut self, ui: &mut egui::Ui) {
        if self.project.tools.is_empty() {
            self.project.tools.extend(default_tools());
        }
        let before = serde_json::to_string(&self.project.tools).unwrap_or_default();
        self.tool_library_ui(ui);
        // Werkzeugliste gilt für alle Projekte (wie in Estlcam): jede Änderung gleich speichern
        if serde_json::to_string(&self.project.tools).unwrap_or_default() != before {
            if let Err(e) = save_tools(&self.project.tools) {
                self.status = format!("Werkzeugliste nicht gespeichert: {}", e);
            }
        }
    }

    /// Werkzeuge der gespeicherten Werkzeugliste ergänzen, die im Projekt fehlen
    fn merge_tool_library(&mut self) {
        let Some(lib) = load_tools() else { return };
        let mut added = 0;
        let mut differ = Vec::new();
        for t in lib {
            match self.project.tools.iter().find(|x| x.id == t.id) {
                None => {
                    self.project.tools.push(t);
                    added += 1;
                }
                Some(x) if x.name != t.name || x.kind != t.kind || (x.diameter - t.diameter).abs() > 1e-9 => differ.push(format!("T{}", t.id)),
                _ => {}
            }
        }
        self.project.tools.sort_by_key(|t| t.id);
        if added > 0 || !differ.is_empty() {
            self.status = format!(
                "{}{}{}",
                self.status,
                if added > 0 { format!(" · {} Werkzeug(e) aus der Werkzeugliste ergänzt", added) } else { String::new() },
                if differ.is_empty() { String::new() } else { format!(" · {} im Projekt anders als in der Werkzeugliste (Projekt gilt)", differ.join(", ")) }
            );
        }
    }

    fn tool_library_ui(&mut self, ui: &mut egui::Ui) {
        if self.sel_tool >= self.project.tools.len() {
            self.sel_tool = 0;
        }
        ui.horizontal_top(|ui| {
            // Liste
            ui.vertical(|ui| {
                ui.set_width(250.0);
                egui::ScrollArea::vertical().id_salt("ftools").max_height(420.0).show(ui, |ui| {
                    for (i, t) in self.project.tools.iter().enumerate() {
                        let sel = self.sel_tool == i;
                        let fr = egui::Frame::new().fill(if sel { Color32::from_rgb(28, 60, 90) } else { Color32::TRANSPARENT }).corner_radius(4.0).inner_margin(egui::Margin::symmetric(4, 2));
                        let r = fr.show(ui, |ui| {
                            ui.set_width(236.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("T{}", t.id)).strong().monospace());
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&t.name).strong());
                                    ui.label(RichText::new(format!("{} · Ø{}", t.kind.label(), fmt_mm(t.diameter))).small().color(Color32::GRAY));
                                });
                            });
                        });
                        if r.response.interact(Sense::click()).clicked() {
                            self.sel_tool = i;
                        }
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(360.0);
                self.tool_editor(ui);
            });
            ui.separator();
            ui.vertical(|ui| {
                if let Some(t) = self.project.tools.get(self.sel_tool).cloned() {
                    ui.horizontal_top(|ui| {
                        mill_tool_drawing(ui, &t);
                        // 3D-Ansicht des Werkzeugs (mit der Maus drehbar)
                        let (resp, painter) = ui.allocate_painter(Vec2::new(240.0, 420.0), Sense::click_and_drag());
                        let rect = resp.rect;
                        painter.rect_filled(rect, 5.0, Color32::from_rgb(26, 28, 33));
                        let h = t.stickout_eff().max(t.diameter);
                        if !self.tool_cam.fitted {
                            let rmax = t.profile().iter().map(|q| q.1).fold(0.0, f64::max).max(0.5);
                            self.tool_cam.fit([-rmax, -rmax, 0.0], [rmax, rmax, h], rect);
                            self.tool_cam.c = [0.0, 0.0, h / 2.0];
                            self.tool_cam.s = ((rect.height() as f64 - 50.0) / (h + rmax)).min((rect.width() as f64 - 30.0) / (2.2 * rmax)).clamp(0.05, 500.0);
                        }
                        self.tool_cam.input(ui, &resp);
                        if resp.double_clicked() {
                            self.tool_cam.fitted = false;
                        }
                        let m = mill_tool_mesh(&t, P3::new(0.0, 0.0, 0.0), false);
                        crate::gl3d::paint(&painter, rect, &self.tool_cam, vec![std::sync::Arc::new(m)]);
                        painter.text(rect.left_bottom() + Vec2::new(6.0, -6.0), egui::Align2::LEFT_BOTTOM, "3D · ziehen = drehen · Doppelklick = einpassen", egui::FontId::proportional(10.5), Color32::GRAY);
                    });
                }
            });
        });
    }

    fn tool_editor(&mut self, ui: &mut egui::Ui) {
        let tools = &mut self.project.tools;
        ui.horizontal(|ui| {
            if ui.button("Neu").on_hover_text("Kopie des gewählten Werkzeugs als neues Werkzeug").clicked() {
                let id = tools.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                let mut t = tools[self.sel_tool].clone();
                t.id = id;
                t.name = "Neues Werkzeug".into();
                tools.push(t);
                self.sel_tool = tools.len() - 1;
                self.tool_cam.fitted = false;
            }
            if ui.button("Löschen").clicked() && tools.len() > 1 {
                tools.remove(self.sel_tool);
                self.sel_tool = 0;
            }
            ui.label(RichText::new("wird automatisch gespeichert und gilt für alle Projekte").small().color(Color32::GRAY));
        });
        ui.separator();
        ui.horizontal(|ui| {
            for (k, l) in ["Werkzeug", "Geometrie", "Schnittdaten", "Grenzen"].iter().enumerate() {
                ui.selectable_value(&mut self.tool_tab, k as u8, *l);
            }
        });
        ui.add_space(4.0);
        let sel = self.sel_tool;
        let taken: Vec<(u32, String)> = tools.iter().enumerate().filter(|(i, _)| *i != sel).map(|(_, t)| (t.id, t.label())).collect();
        let mut renumber: Option<(u32, u32)> = None;
        let mut id_msg: Option<String> = None;
        let t = &mut tools[self.sel_tool];
        let before = (t.kind, t.diameter, t.flute_len, t.shank_d, t.stickout);
        match self.tool_tab {
            0 => {
                egui::Grid::new("tool0").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Nummer T");
                    let mut id = t.id;
                    if ui.add(egui::DragValue::new(&mut id).range(1..=999)).changed() && id != t.id {
                        if let Some((_, other)) = taken.iter().find(|(x, _)| *x == id) {
                            id_msg = Some(format!("T{} ist schon vergeben ({})", id, other));
                        } else {
                            renumber = Some((t.id, id));
                            t.id = id;
                        }
                    }
                    ui.end_row();
                    ui.label("Name");
                    ui.text_edit_singleline(&mut t.name);
                    ui.end_row();
                    ui.label("Typ");
                    egui::ComboBox::from_id_salt("tkind").selected_text(t.kind.label()).width(200.0).show_ui(ui, |ui| {
                        for k in ToolKind::ALL {
                            ui.selectable_value(&mut t.kind, k, k.label());
                        }
                    });
                    ui.end_row();
                    ui.label("Schneidstoff");
                    egui::ComboBox::from_id_salt("tmat").selected_text(if t.tool_mat.is_empty() { "VHM" } else { t.tool_mat.as_str() }).show_ui(ui, |ui| {
                        for m in ["VHM", "HSS", "HSS-E (Kobalt)", "VHM beschichtet", "Diamant (PKD)"] {
                            ui.selectable_value(&mut t.tool_mat, m.to_string(), m);
                        }
                    });
                    ui.end_row();
                    ui.label("Notiz");
                    ui.add(egui::TextEdit::multiline(&mut t.note).desired_rows(2).desired_width(220.0).hint_text("Hersteller, Bestellnummer …"));
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label(RichText::new(match t.kind {
                    ToolKind::Schaftfraeser => "Schaftfräser: Konturen, Taschen, Bohrungen (Helix). Stirn flach.",
                    ToolKind::Kugelfraeser => "Kugelfräser: Stirn als Halbkugel – für Rundungen und 3D-Flächen. Taschenboden wird wellig.",
                    ToolKind::Torusfraeser => "Torusfräser: Schaftfräser mit Eckenradius – stabile Ecken, Boden mit Radius zur Wand.",
                    ToolKind::Planfraeser => "Planfräser: großer Ø, kurze Schneide – zum Planen der Oberfläche.",
                    ToolKind::Bohrer => "Bohrer: Bohren mit Spitzenwinkel.",
                    ToolKind::Gravierstichel => "Gravierstichel (V): Gravur auf Linie. Breite hängt von der Tiefe ab.",
                    ToolKind::Fasenfraeser => "Fasenfräser / Senker: Fasen und Senkungen, mit Spitzen-Ø.",
                    ToolKind::Gewindefraeser => "Gewindefräser: Innen- und Außengewinde per Helix (Einzahn oder mehrere Zahnreihen).",
                }).small().color(Color32::GRAY));
            }
            1 => {
                egui::Grid::new("tool1").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    num(ui, if t.kind == ToolKind::Gewindefraeser { "Ø an Zahnspitze" } else { "Schneiden-Ø" }, &mut t.diameter, 0.01, 0.05..=200.0, " mm");
                    ui.label("Schneiden (Zähne)");
                    ui.add(egui::DragValue::new(&mut t.flutes).range(1..=16));
                    ui.end_row();
                    ui.label("Schneidenlänge").on_hover_text("0 = automatisch (3 × Ø)");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut t.flute_len).speed(0.1).range(0.0..=200.0).suffix(" mm").max_decimals(2));
                        if t.flute_len <= 0.0 {
                            ui.label(RichText::new(format!("auto {}", fmt_mm(t.flute_len_eff()))).small().color(Color32::GRAY));
                        }
                    });
                    ui.end_row();
                    ui.label("Schaft-Ø").on_hover_text("0 = wie Schneiden-Ø");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut t.shank_d).speed(0.1).range(0.0..=50.0).suffix(" mm").max_decimals(2));
                        if t.shank_d <= 0.0 {
                            ui.label(RichText::new(format!("auto {}", fmt_mm(t.shank_d_eff()))).small().color(Color32::GRAY));
                        }
                    });
                    ui.end_row();
                    ui.label("Ausspannlänge").on_hover_text("Länge ab Spannzange (0 = automatisch). Wichtig für tiefe Taschen.");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut t.stickout).speed(0.2).range(0.0..=300.0).suffix(" mm").max_decimals(1));
                        if t.stickout <= 0.0 {
                            ui.label(RichText::new(format!("auto {}", fmt_mm(t.stickout_eff()))).small().color(Color32::GRAY));
                        }
                    });
                    ui.end_row();
                    if t.kind == ToolKind::Torusfraeser {
                        num(ui, "Eckenradius", &mut t.corner_r, 0.05, 0.0..=50.0, " mm");
                    }
                    if matches!(t.kind, ToolKind::Gravierstichel | ToolKind::Bohrer | ToolKind::Fasenfraeser | ToolKind::Gewindefraeser) {
                        num(ui, if t.kind == ToolKind::Gewindefraeser { "Profilwinkel" } else { "Spitzenwinkel" }, &mut t.angle, 1.0, 0.0..=180.0, "°");
                    }
                    if matches!(t.kind, ToolKind::Gravierstichel | ToolKind::Fasenfraeser) {
                        num(ui, "Spitzen-Ø", &mut t.tip_d, 0.01, 0.0..=50.0, " mm");
                    }
                    if t.kind == ToolKind::Gewindefraeser {
                        ui.label("Zahnreihen");
                        ui.add(egui::DragValue::new(&mut t.teeth).range(1..=60)).on_hover_text("1 = Einzahn-Gewindefräser (fräst die ganze Länge per Helix). Mehr Zähne: je Abschnitt eine Umdrehung.");
                        ui.end_row();
                    }
                });
            }
            3 => {
                ui.label(RichText::new("Schutz vor Tippfehlern: Beim Berechnen werden Schritte auf diese Werte begrenzt (mit Hinweis). 0 = keine Grenze.").small().color(Color32::GRAY));
                ui.add_space(4.0);
                egui::Grid::new("tool3").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Eintauchwinkel max.").on_hover_text("Größter Winkel beim Eintauchen: 90° = darf senkrecht eintauchen (Bohrer, über Mitte schneidende Fräser). Planfräser oder Fräser ohne Stirnschneide z. B. 2–10°. Schritte mit „senkrecht“ tauchen dann mit Rampe bzw. Helix ein.");
                    ui.add(egui::DragValue::new(&mut t.max_ramp).speed(0.5).range(0.0..=90.0).suffix("°").max_decimals(1));
                    ui.end_row();
                    ui.label("Zustellung max.").on_hover_text("Größte Zustellung je Durchgang – auch für Wirbelfräsen und Schlichtbahnen „in ganzer Schneidenlänge“");
                    ui.add(egui::DragValue::new(&mut t.max_stepdown).speed(0.05).range(0.0..=200.0).suffix(" mm").max_decimals(2));
                    ui.end_row();
                    ui.label("Vorschub max.");
                    ui.add(egui::DragValue::new(&mut t.max_feed).speed(10.0).range(0.0..=30000.0).suffix(" mm/min").max_decimals(0));
                    ui.end_row();
                    ui.label("Drehzahl max.").on_hover_text("z. B. für große Planfräser oder Werkzeuge mit Drehzahlgrenze laut Hersteller");
                    ui.add(egui::DragValue::new(&mut t.max_rpm).speed(100.0).range(0.0..=60000.0).suffix(" U/min").max_decimals(0));
                    ui.end_row();
                });
                ui.add_space(4.0);
                if ui.button("Typische Werte vorschlagen").on_hover_text("Eintauchwinkel nach Werkzeugart, Zustellung höchstens die Schneidenlänge").clicked() {
                    t.max_ramp = match t.kind {
                        ToolKind::Planfraeser => 10.0,
                        ToolKind::Gewindefraeser => 2.0,
                        _ => 90.0,
                    };
                    t.max_stepdown = (t.flute_len_eff() * 10.0).floor() / 10.0;
                }
                let mut hints = Vec::new();
                if t.max_stepdown > 0.0 && t.stepdown > t.max_stepdown + 1e-9 {
                    hints.push(format!("Zustellung im Reiter Schnittdaten ({} mm) ist größer als das Maximum", fmt_mm(t.stepdown)));
                }
                if t.max_feed > 0.0 && t.feed > t.max_feed + 1e-9 {
                    hints.push(format!("Vorschub ({:.0} mm/min) ist größer als das Maximum", t.feed));
                }
                if t.max_rpm > 0.0 && t.rpm > t.max_rpm + 0.5 {
                    hints.push(format!("Drehzahl ({:.0} U/min) ist größer als das Maximum", t.rpm));
                }
                for h in hints {
                    ui.label(RichText::new(format!("⚠ {}", h)).small().color(Color32::from_rgb(255, 190, 90)));
                }
            }
            _ => {
                // Richtwerte: vc und fz je Werkstoff (für VHM, HSS etwa 35 %)
                const MATS: [(&str, f64, f64, f64); 7] = [
                    ("Weichholz / MDF", 600.0, 0.08, 1.0),
                    ("Hartholz / Multiplex", 450.0, 0.06, 0.8),
                    ("Kunststoff (POM, PA, PE)", 300.0, 0.05, 0.5),
                    ("Aluminium", 300.0, 0.03, 0.3),
                    ("Messing", 200.0, 0.025, 0.25),
                    ("Stahl (Baustahl)", 100.0, 0.02, 0.15),
                    ("Edelstahl", 60.0, 0.015, 0.1),
                ];
                ui.horizontal(|ui| {
                    ui.label("Richtwerte für");
                    egui::ComboBox::from_id_salt("cutmat").selected_text(MATS[self.cut_mat.min(MATS.len() - 1)].0).width(190.0).show_ui(ui, |ui| {
                        for (k, m) in MATS.iter().enumerate() {
                            ui.selectable_value(&mut self.cut_mat, k, m.0);
                        }
                    });
                    if ui.button("übernehmen").on_hover_text("vc, fz, Zustellung und Eintauchvorschub für diesen Werkstoff, Ø und Schneidstoff eintragen").clicked() {
                        let (_, vc, fz6, apf) = MATS[self.cut_mat.min(MATS.len() - 1)];
                        let hss = t.tool_mat.starts_with("HSS");
                        t.vc = if hss { vc * 0.35 } else { vc };
                        t.fz = ((fz6 * (t.diameter / 6.0).powf(0.7)).clamp(0.005, 0.3) * 1000.0).round() / 1000.0;
                        t.stepdown = ((t.diameter * apf).max(0.1) * 10.0).round() / 10.0;
                        if t.max_stepdown > 0.0 {
                            t.stepdown = t.stepdown.min(t.max_stepdown);
                        }
                    }
                });
                ui.add_space(4.0);
                egui::Grid::new("tool2").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Schnittgeschwindigkeit vc").on_hover_text("0 = Drehzahl fest eintragen");
                    ui.add(egui::DragValue::new(&mut t.vc).speed(1.0).range(0.0..=3000.0).suffix(" m/min").max_decimals(0));
                    ui.end_row();
                    ui.label("Vorschub je Zahn fz").on_hover_text("0 = Vorschub fest eintragen");
                    ui.add(egui::DragValue::new(&mut t.fz).speed(0.001).range(0.0..=1.0).suffix(" mm").max_decimals(4));
                    ui.end_row();
                    // aus vc / fz rechnen
                    let max_rpm = if t.max_rpm > 0.0 { t.max_rpm.min(24000.0) } else { 24000.0 };
                    if t.vc > 0.0 && t.diameter > 0.0 {
                        t.rpm = (t.vc * 1000.0 / (std::f64::consts::PI * t.diameter)).min(max_rpm).round();
                    }
                    if t.fz > 0.0 && t.rpm > 0.0 {
                        t.feed = (t.rpm * t.flutes.max(1) as f64 * t.fz).round().max(1.0);
                        if t.max_feed > 0.0 {
                            t.feed = t.feed.min(t.max_feed);
                        }
                    }
                    ui.label("Drehzahl");
                    ui.add_enabled(t.vc <= 0.0, egui::DragValue::new(&mut t.rpm).speed(100.0).range(0.0..=60000.0).suffix(" U/min"));
                    ui.end_row();
                    ui.label("Vorschub");
                    ui.add_enabled(t.fz <= 0.0, egui::DragValue::new(&mut t.feed).speed(10.0).range(1.0..=30000.0).suffix(" mm/min"));
                    ui.end_row();
                    num(ui, "Eintauchvorschub", &mut t.plunge, 10.0, 1.0..=20000.0, " mm/min");
                    num(ui, "Zustellung (ap)", &mut t.stepdown, 0.05, 0.01..=100.0, " mm");
                    if t.kind.is_endmill() {
                        num(ui, "Schlichten: Vorschub (0 = gleich)", &mut t.fin_feed, 10.0, 0.0..=30000.0, " mm/min");
                        num(ui, "Schlichten: Drehzahl (0 = gleich)", &mut t.fin_rpm, 100.0, 0.0..=100000.0, " U/min");
                        num(ui, "Bohren: Vorschub (0 = Eintauchen)", &mut t.drill_feed, 10.0, 0.0..=20000.0, " mm/min");
                    }
                });
                if t.rpm >= 24000.0 && t.vc > 0.0 {
                    ui.label(RichText::new("Drehzahl auf 24 000 U/min begrenzt (Spindel)").small().color(Color32::from_rgb(255, 190, 90)));
                }
                if t.rpm > 0.0 && t.flutes > 0 {
                    ui.label(RichText::new(format!("ergibt: vc = {:.0} m/min · fz = {:.4} mm · Zustellung = {:.0} % vom Ø", std::f64::consts::PI * t.diameter * t.rpm / 1000.0, t.feed / (t.rpm * t.flutes as f64), 100.0 * t.stepdown / t.diameter.max(0.01))).small().color(Color32::GRAY));
                }
            }
        }
        if before != (t.kind, t.diameter, t.flute_len, t.shank_d, t.stickout) {
            self.tool_cam.fitted = false;
        }
        if let Some(m) = id_msg {
            self.status = m;
        }
        // Schritte, die das Werkzeug benutzen, gehen mit auf die neue Nummer
        if let Some((old, new)) = renumber {
            for o in self.project.ops.iter_mut().filter(|o| o.tool_id == old) {
                o.tool_id = new;
            }
            for o in self.project.ops.iter_mut().filter(|o| o.rest_tool == old) {
                o.rest_tool = new;
            }
        }
    }

    pub fn settings_editor(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.project.settings;
        egui::Grid::new("set").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            num(ui, "Sicherheitshöhe Z", &mut s.safe_z, 0.5, 0.5..=200.0, " mm");
            num(ui, "Abstand über Oberfläche", &mut s.clearance, 0.1, 0.1..=50.0, " mm");
            ui.label("Steuerprogramm").on_hover_text("Für wen der G-Code geschrieben wird.\nEstlcam: nur G00–G03 und M00/M03/M05/M06, Vollkreise werden geteilt, Verweilzeiten fallen weg (Spindel-Hochlaufzeit in Estlcam einstellen).\n„An Maschine“ im eingebauten Sender nimmt immer grblHAL.");
            egui::ComboBox::from_id_salt("target")
                .selected_text(match s.target {
                    Target::GrblHal => "grblHAL",
                    Target::Estlcam => "Estlcam (Controller XL)",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.target, Target::GrblHal, "grblHAL");
                    ui.selectable_value(&mut s.target, Target::Estlcam, "Estlcam (Controller XL)");
                });
            ui.end_row();
            ui.label("Werkzeugwechsel");
            egui::ComboBox::from_id_salt("tc")
                .selected_text(match s.tool_change {
                    ToolChangeMode::M6 => "M6 (grblHAL / eingebauter Sender)",
                    ToolChangeMode::M0 => "M0-Pause (Grbl 1.1)",
                    ToolChangeMode::Dateien => "Eigene Datei je Werkzeug",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.tool_change, ToolChangeMode::M6, "M6 (grblHAL / eingebauter Sender)");
                    ui.selectable_value(&mut s.tool_change, ToolChangeMode::M0, "M0-Pause (Grbl 1.1)");
                    ui.selectable_value(&mut s.tool_change, ToolChangeMode::Dateien, "Eigene Datei je Werkzeug");
                });
            ui.end_row();
            num(ui, "Spindel-Anlaufzeit", &mut s.spindle_delay, 0.5, 0.0..=30.0, " s");
            ui.label("Bögen erkennen (G2/G3)");
            ui.checkbox(&mut s.arc_fit, "");
            ui.end_row();
            num(ui, "Toleranz", &mut s.arc_tol, 0.001, 0.001..=0.1, " mm");
            num(ui, "Eilgang (Zeitschätzung)", &mut s.rapid_feed, 100.0, 100.0..=30000.0, " mm/min");
            num(ui, "DXF Verbindungstoleranz", &mut s.join_tol, 0.01, 0.001..=2.0, " mm");
        });
        ui.label(RichText::new("Die Verbindungstoleranz gilt beim nächsten DXF-Import: Linienenden, die näher als dieser Wert beieinander liegen, werden zu einer Kontur verbunden.").small().color(Color32::GRAY));
    }

    /// Daten der Fräse: Spindel, Vorschub, Arbeitsbereich (Einstellungen → Fräse, für alle Projekte)
    pub fn machine_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.area.clone();
        let a = &mut self.area;
        egui::Grid::new("millmach").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut a.name);
            ui.end_row();
            num(ui, "Höchstdrehzahl Spindel", &mut a.max_rpm, 100.0, 0.0..=60000.0, " U/min");
            num(ui, "Mindestdrehzahl Spindel", &mut a.min_rpm, 100.0, 0.0..=30000.0, " U/min");
            num(ui, "Spindelleistung", &mut a.spindle_kw, 0.1, 0.0..=50.0, " kW");
            num(ui, "Höchster Vorschub", &mut a.max_feed, 100.0, 0.0..=50000.0, " mm/min");
        });
        ui.label(RichText::new("0 = keine Prüfung. Liegt ein Werkzeug darüber, erscheint ein Hinweis – es wird nichts blockiert.").small().color(Color32::GRAY));
        ui.add_space(8.0);
        ui.checkbox(&mut a.enabled, RichText::new("Arbeitsbereich der Fräse prüfen").strong()).on_hover_text("Zeigt den Verfahrbereich in der Ansicht und warnt, wenn das Programm nicht hineinpasst. Es wird nichts blockiert.");
        if a.enabled {
            egui::Grid::new("area").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                num(ui, "Verfahrweg X", &mut a.x, 1.0, 1.0..=5000.0, " mm");
                num(ui, "Verfahrweg Y", &mut a.y, 1.0, 1.0..=5000.0, " mm");
                num(ui, "Verfahrweg Z", &mut a.z, 1.0, 1.0..=1000.0, " mm");
                ui.label("Lage des Nullpunkts");
                let mut known = a.zero.is_some();
                if ui.checkbox(&mut known, "bekannt").on_hover_text("Ohne Lage wird nur geprüft, ob das Teil von der Größe her passt.").changed() {
                    a.zero = if known { Some(P::new(a.x / 2.0, a.y / 2.0)) } else { None };
                }
                ui.end_row();
                if let Some(z) = a.zero.as_mut() {
                    num(ui, "  X ab linker Kante", &mut z.x, 1.0, -5000.0..=5000.0, " mm");
                    num(ui, "  Y ab vorderer Kante", &mut z.y, 1.0, -5000.0..=5000.0, " mm");
                }
            });
            ui.label(RichText::new("Gilt für alle Fräsprojekte. Geprüft werden alle Bahnen samt Werkzeugradius und der Z-Weg von der Sicherheitshöhe bis zum tiefsten Punkt.").small().color(Color32::GRAY));
        }
        if self.area != before {
            if let Err(e) = save_area(&self.area) {
                self.status = format!("Arbeitsbereich nicht gespeichert: {}", e);
            }
        }
    }

    // ------------------------------------------------------------------ Maschine

    fn machine_left(&mut self, ui: &mut egui::Ui, st: &sender::Shared) {
        ui.add_space(4.0);
        ui.label(RichText::new("Verbindung").strong().size(15.0));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("port").selected_text(if self.port.is_empty() { "—".to_string() } else { self.port.clone() }).width(130.0).show_ui(ui, |ui| {
                for p in &self.ports {
                    ui.selectable_value(&mut self.port, p.clone(), p);
                }
            });
            if ui.small_button("⟳").on_hover_text("Ports neu suchen").clicked() {
                self.ports = sender::list_ports();
                if !self.ports.contains(&self.port) {
                    self.port = self.ports.first().cloned().unwrap_or_default();
                }
            }
            egui::ComboBox::from_id_salt("baud").selected_text(self.baud.to_string()).width(80.0).show_ui(ui, |ui| {
                for b in [115200u32, 250000, 500000, 921600, 57600] {
                    ui.selectable_value(&mut self.baud, b, b.to_string());
                }
            });
        });
        ui.horizontal(|ui| {
            if !st.connected {
                if ui.add_enabled(!self.port.is_empty(), egui::Button::new("🔌 Verbinden")).clicked() {
                    self.sender.send(Cmd::SetRxBuffer(self.rx_buf));
                    self.sender.send(Cmd::Connect { port: self.port.clone(), baud: self.baud });
                }
            } else if ui.button("Trennen").clicked() {
                self.sender.send(Cmd::Disconnect);
            }
            ui.label("Puffer");
            if ui.add(egui::DragValue::new(&mut self.rx_buf).range(64..=16384)).on_hover_text("Empfangspuffer des Controllers in Byte. grblHAL meist 1024 (Wert 1000), Grbl 1.1: 127").changed() {
                self.sender.send(Cmd::SetRxBuffer(self.rx_buf));
            }
        });
        if !st.version.is_empty() {
            ui.label(RichText::new(&st.version).small().color(Color32::GRAY));
        }
        ui.separator();
        let state_col = if st.state.starts_with("Idle") {
            Color32::from_rgb(90, 220, 120)
        } else if st.state.starts_with("Run") || st.state.starts_with("Jog") {
            Color32::from_rgb(110, 170, 255)
        } else if st.state.starts_with("Hold") || st.state.starts_with("Door") || st.state.starts_with("Tool") {
            Color32::from_rgb(240, 200, 80)
        } else if st.state.starts_with("Alarm") {
            Color32::from_rgb(255, 80, 80)
        } else {
            Color32::GRAY
        };
        ui.label(RichText::new(&st.state).size(22.0).strong().color(state_col));
        let w = st.wpos();
        let mut zero: Option<&str> = None;
        for (i, ax) in ["X", "Y", "Z"].iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(*ax).size(24.0).strong()).wrap_mode(egui::TextWrapMode::Extend));
                ui.add(egui::Label::new(RichText::new(format!("{:>9.3}", w[i])).monospace().size(24.0)).wrap_mode(egui::TextWrapMode::Extend));
                if ui.button(format!("{}0", ax)).on_hover_text(format!("{} hier auf Null setzen", ax)).clicked() {
                    zero = Some(ax);
                }
            });
            ui.add(egui::Label::new(RichText::new(format!("    Maschine {:>9.3}", st.mpos[i])).monospace().size(10.5).color(Color32::GRAY)).wrap_mode(egui::TextWrapMode::Extend));
        }
        if let Some(ax) = zero {
            self.sender.line(&format!("G10 L20 P0 {}0", ax));
        }
        ui.horizontal(|ui| {
            if ui.button("XY0").clicked() {
                self.sender.line("G10 L20 P0 X0 Y0");
            }
            if ui.button("XYZ0").clicked() {
                self.sender.line("G10 L20 P0 X0 Y0 Z0");
            }
            if ui.button("Gehe zu XY0").on_hover_text("Fährt erst auf Sicherheitshöhe, dann zu X0 Y0").clicked() {
                self.sender.line(&format!("G90 G0 Z{}", fmt_num(self.project.settings.safe_z)));
                self.sender.line("G0 X0 Y0");
            }
        });
        ui.label(RichText::new(format!("F {:.0} mm/min   S {:.0} U/min", st.feed, st.rpm)).monospace());
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("🏠 Referenzfahrt").clicked() {
                self.sender.line("$H");
            }
            if ui.button("🔓 Entsperren").on_hover_text("$X – Alarm aufheben").clicked() {
                self.sender.line("$X");
            }
            if ui.button(RichText::new("Reset").color(Color32::from_rgb(255, 120, 120))).on_hover_text("Soft-Reset (Strg-X)").clicked() {
                self.sender.rt(0x18);
            }
        });
        ui.separator();
        ui.label(RichText::new("Verfahren (Jog)").strong());
        ui.horizontal(|ui| {
            for s in [0.01, 0.1, 1.0, 10.0, 50.0] {
                ui.selectable_value(&mut self.jog_step, s, fmt_num(s));
            }
            ui.label("mm");
        });
        ui.horizontal(|ui| {
            ui.label("Vorschub");
            ui.add(egui::DragValue::new(&mut self.jog_feed).range(10.0..=20000.0).suffix(" mm/min"));
        });
        let mut jog: Option<(char, f64)> = None;
        let bs = Vec2::new(46.0, 34.0);
        egui::Grid::new("jog").spacing([4.0, 4.0]).show(ui, |ui| {
            ui.label("");
            if ui.add(egui::Button::new("Y+").min_size(bs)).clicked() {
                jog = Some(('Y', 1.0));
            }
            ui.label("");
            if ui.add(egui::Button::new("Z+").min_size(bs)).clicked() {
                jog = Some(('Z', 1.0));
            }
            ui.end_row();
            if ui.add(egui::Button::new("X−").min_size(bs)).clicked() {
                jog = Some(('X', -1.0));
            }
            ui.label("");
            if ui.add(egui::Button::new("X+").min_size(bs)).clicked() {
                jog = Some(('X', 1.0));
            }
            ui.label("");
            ui.end_row();
            ui.label("");
            if ui.add(egui::Button::new("Y−").min_size(bs)).clicked() {
                jog = Some(('Y', -1.0));
            }
            ui.label("");
            if ui.add(egui::Button::new("Z−").min_size(bs)).clicked() {
                jog = Some(('Z', -1.0));
            }
            ui.end_row();
        });
        ui.label(RichText::new("Tastatur: Pfeiltasten X/Y, Bild auf/ab Z (wenn kein Textfeld aktiv)").small().color(Color32::GRAY));
        if !ui.ctx().wants_keyboard_input() {
            ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowLeft) {
                    jog = Some(('X', -1.0));
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    jog = Some(('X', 1.0));
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    jog = Some(('Y', 1.0));
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    jog = Some(('Y', -1.0));
                }
                if i.key_pressed(egui::Key::PageUp) {
                    jog = Some(('Z', 1.0));
                }
                if i.key_pressed(egui::Key::PageDown) {
                    jog = Some(('Z', -1.0));
                }
            });
        }
        if let Some((ax, dir)) = jog {
            self.sender.line(&format!("$J=G91 G21 {}{} F{}", ax, fmt_num(dir * self.jog_step), fmt_num(self.jog_feed)));
        }
        ui.separator();
        ui.label(RichText::new("Override").strong());
        ui.horizontal(|ui| {
            ui.label(format!("Vorschub {:>3} %", st.ov[0]));
            if ui.small_button("−10").clicked() {
                self.sender.rt(0x92);
            }
            if ui.small_button("100").clicked() {
                self.sender.rt(0x90);
            }
            if ui.small_button("+10").clicked() {
                self.sender.rt(0x91);
            }
        });
        ui.horizontal(|ui| {
            ui.label(format!("Spindel  {:>3} %", st.ov[2]));
            if ui.small_button("−10").clicked() {
                self.sender.rt(0x9B);
            }
            if ui.small_button("100").clicked() {
                self.sender.rt(0x99);
            }
            if ui.small_button("+10").clicked() {
                self.sender.rt(0x9A);
            }
        });
    }

    fn machine_center(&mut self, ui: &mut egui::Ui, st: &sender::Shared) {
        ui.horizontal(|ui| {
            if ui.button("📂 G-Code laden").clicked() {
                let mut d = rfd::FileDialog::new().add_filter("G-Code", &["nc", "gcode", "ngc", "tap", "txt"]);
                if let Some(dir) = &self.last_dir {
                    d = d.set_directory(dir);
                }
                if let Some(p) = d.pick_file() {
                    match std::fs::read_to_string(&p) {
                        Ok(s) => self.load_machine_program(p.file_name().unwrap_or_default().to_string_lossy().to_string(), &s),
                        Err(e) => self.status = format!("Datei nicht lesbar: {}", e),
                    }
                }
            }
            let running = st.stream.running;
            let can_start = st.connected && !running && self.mprog.is_some() && st.state.starts_with("Idle");
            if ui.add_enabled(can_start, egui::Button::new(RichText::new("▶ Start").strong())).on_disabled_hover_text("Verbinden, Programm laden, Maschine muss im Zustand Idle sein").clicked() {
                if let Some(mp) = &self.mprog {
                    self.sender.send(Cmd::Start(mp.lines.clone()));
                }
            }
            if ui.add_enabled(st.connected, egui::Button::new("⏸ Pause")).on_hover_text("Vorschub halten (!)").clicked() {
                self.sender.rt(b'!');
            }
            if ui.add_enabled(st.connected, egui::Button::new("⏵ Weiter")).on_hover_text("Fortsetzen (~), auch nach M0").clicked() {
                self.sender.rt(b'~');
            }
            if ui.add_enabled(running, egui::Button::new(RichText::new("⏹ Stopp").color(Color32::from_rgb(255, 120, 120)))).clicked() {
                self.sender.send(Cmd::Stop);
            }
            ui.checkbox(&mut self.mview.d3, "3D");
            if ui.button("Einpassen").clicked() {
                self.mview.fitted = false;
            }
        });
        if let Some(mp) = &self.mprog {
            let s = &st.stream;
            let frac = if s.total > 0 { s.acked as f32 / s.total as f32 } else { 0.0 };
            ui.horizontal(|ui| {
                ui.label(format!("{} · {} Zeilen", mp.name, mp.lines.len()));
                ui.add(egui::ProgressBar::new(frac).show_percentage().desired_width(240.0));
                if let Some(t) = s.started {
                    let el = s.finished_after.unwrap_or_else(|| t.elapsed()).as_secs();
                    ui.label(format!("{}:{:02} min", el / 60, el % 60));
                }
                if s.done {
                    ui.label(RichText::new("✔ fertig").color(Color32::from_rgb(90, 220, 120)));
                }
            });
            for e in mp.errors.iter().take(3) {
                ui.label(RichText::new(format!("⚠ {}", e)).color(Color32::from_rgb(240, 200, 80)));
            }
            if let Some(e) = &s.error {
                ui.label(RichText::new(format!("⛔ {}", e)).color(Color32::from_rgb(255, 90, 90)));
            }
        }
        // Zeichenfläche
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        if !self.mview.fitted {
            if let Some(mp) = &self.mprog {
                self.mview.fit(mp.bbox, rect);
            } else {
                self.mview.fitted = true;
            }
        }
        let f = crate::bedienung::zoom(ui, &resp);
        if let Some(pos) = resp.hover_pos().filter(|_| f != 1.0) {
            self.mview.zoom_at(rect, pos, f);
        }
        if self.mview.d3 {
            self.mview.maus3(ui, &resp);
        } else if [egui::PointerButton::Primary, egui::PointerButton::Secondary, egui::PointerButton::Middle].into_iter().any(|b| resp.dragged_by(b)) {
            self.mview.pan(resp.drag_delta());
        }
        let v = &self.mview;
        self.draw_grid(&painter, rect, v);
        if let Some(mp) = &self.mprog {
            let done_line = if st.stream.acked > 0 { st.stream.last_line } else { 0 };
            self.draw_runs(&painter, rect, v, &mp.runs, done_line);
        } else {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Kein Programm geladen\n(im CAM „An Maschine“ drücken oder G-Code laden)", egui::FontId::proportional(18.0), Color32::from_gray(120));
        }
        if st.connected {
            let w = st.wpos();
            let p = v.to_screen(rect, w[0], w[1], w[2]);
            painter.circle_stroke(p, 7.0, Stroke::new(2.0f32, Color32::from_rgb(255, 80, 80)));
            painter.line_segment([p - Vec2::new(11.0, 0.0), p + Vec2::new(11.0, 0.0)], Stroke::new(1.5f32, Color32::from_rgb(255, 80, 80)));
            painter.line_segment([p - Vec2::new(0.0, 11.0), p + Vec2::new(0.0, 11.0)], Stroke::new(1.5f32, Color32::from_rgb(255, 80, 80)));
        }
    }

    fn console(&mut self, ui: &mut egui::Ui, st: &sender::Shared) {
        ui.horizontal(|ui| {
            ui.label("Befehl:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.mdi).desired_width(300.0).hint_text("z. B. G0 X10 oder $$"));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Senden").clicked() || enter) && !self.mdi.trim().is_empty() {
                self.sender.line(self.mdi.trim());
                self.mdi.clear();
                r.request_focus();
            }
            if ui.button("$$").on_hover_text("Einstellungen anzeigen").clicked() {
                self.sender.line("$$");
            }
            if ui.button("$G").on_hover_text("Aktive G-Code-Modi").clicked() {
                self.sender.line("$G");
            }
        });
        egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            for l in &st.console {
                let col = if l.starts_with('!') || l.contains("error") || l.contains("ALARM") {
                    Color32::from_rgb(255, 110, 110)
                } else if l.starts_with('>') {
                    Color32::from_rgb(150, 190, 255)
                } else {
                    Color32::from_gray(190)
                };
                ui.label(RichText::new(l).monospace().size(11.5).color(col));
            }
        });
    }
}

fn num(ui: &mut egui::Ui, label: &str, v: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>, suffix: &str) {
    ui.label(label);
    ui.add(egui::DragValue::new(v).speed(speed).range(range).suffix(suffix).max_decimals(3));
    ui.end_row();
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Dateien per Drag & Drop
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.laden(dropped, None);
        }
        // Tastatur
        if !ctx.wants_keyboard_input() && self.mode == Mode::Cam {
            ctx.input(|i| {
                if i.key_pressed(egui::Key::F) {
                    self.view.fitted = false;
                }
                if i.key_pressed(egui::Key::Escape) {
                    self.sel.clear();
                }
                if i.modifiers.command && i.key_pressed(egui::Key::A) {
                    self.sel = (0..self.project.contours.len()).collect();
                }
            });
            let (z, y) = ctx.input(|i| {
                // Modifikatoren aus dem Tastenereignis selbst (Strg kann im selben Bild schon wieder los sein)
                let hit = |k: egui::Key, shift: bool| {
                    i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.command && modifiers.shift == shift))
                };
                (hit(egui::Key::Z, false), hit(egui::Key::Y, false) || hit(egui::Key::Z, true))
            });
            if z {
                self.do_undo();
            }
            if y {
                self.do_redo();
            }
            // Entf löscht die gewählte Bearbeitung (wie beim Drehen)
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                if let Some(i) = self.sel_op {
                    self.op_action(i, 0);
                } else if !self.sel.is_empty() {
                    self.delete_contours();
                }
            }
        }
        self.track_changes(ctx);
        // beim Ziehen von Konturen erst nach dem Loslassen neu rechnen
        if self.mu.grab.is_none() {
            self.refresh_program();
        }
        if self.rechnet.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        } else if std::mem::take(&mut self.sim_dann) {
            self.build_sim();
            self.sim_on = true;
        }
        let st = self.sender.snapshot();

        self.band(ctx, &st);
        if self.est_req && self.prog.is_some() {
            self.est_req = false;
            self.mill_with_estlcam(ctx);
        }
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| self.fusszeile(ui));

        if !(self.dock_an && self.mode == Mode::Maschine) {
            self.dock.weg();
        }
        match self.mode {
            Mode::Cam => {
                if self.sim_on {
                    // Aufbau wie die Simulation beim Drehen: oben Bedienung, links Anzeige, rechts G-Code
                    egui::TopBottomPanel::top("simbar").show(ctx, |ui| self.sim_bar(ui));
                    egui::SidePanel::left("simsteps_m").resizable(false).exact_width(248.0).show(ctx, |ui| self.sim_left(ui));
                    egui::SidePanel::right("simcode").resizable(true).default_width(290.0).show(ctx, |ui| self.sim_code(ui));
                } else {
                    crate::band::baum(ctx, "mill_baum", |ui| self.baum(ui));
                    self.feld_rechts(ctx);
                }
                let r = egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let r = ui.max_rect();
                    self.cam_canvas(ui);
                    r
                });
                if !self.sim_on {
                    self.overlays(ctx, r.inner);
                }
            }
            Mode::Maschine if self.dock_an => self.dock_seite(ctx),
            Mode::Maschine => {
                egui::SidePanel::left("mleft").resizable(true).default_width(300.0).show(ctx, |ui| {
                    egui::ScrollArea::vertical().id_salt("mleftscroll").show(ui, |ui| self.machine_left(ui, &st));
                });
                egui::TopBottomPanel::bottom("console").resizable(true).default_height(170.0).show(ctx, |ui| self.console(ui, &st));
                egui::CentralPanel::default().show(ctx, |ui| self.machine_center(ui, &st));
            }
        }

        self.est_window(ctx);
        if std::mem::take(&mut self.auto_req) {
            self.auto_start();
        }
        self.laden_frage(ctx);
        self.teil3d_fenster(ctx);
        self.bild_fenster(ctx);
        self.auto_bericht_fenster(ctx);
        if self.zero_open {
            let mut open = true;
            egui::Window::new("Nullpunkt (X0 Y0 Z0)").open(&mut open).resizable(false).default_pos(egui::pos2(700.0, 170.0)).show(ctx, |ui| self.zero_editor(ui));
            if !open {
                self.zero_open = false;
            }
        }
        // Werkzeugwechsel-Dialog
        if let Some(tc) = &st.stream.tool_change {
            egui::Window::new("Werkzeugwechsel").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
                ui.label(RichText::new(tc).strong());
                ui.label("Das Programm wartet. Die Spindel ist aus.\n\n1. Werkzeug wechseln\n2. Z auf der Oberfläche neu nullen (links „Z0“, Verfahren mit Jog)\n3. Wieder auf sichere Höhe fahren\n4. „Weiter“ drücken");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("✔ Weiter").strong()).clicked() {
                        self.sender.send(Cmd::ToolChangeDone);
                    }
                    if ui.button("Programm abbrechen").clicked() {
                        self.sender.send(Cmd::Stop);
                    }
                });
            });
            if self.mode != Mode::Maschine {
                self.mode = Mode::Maschine;
            }
        }

        // Dialoge
        let mut close = false;
        let mut add: Option<Contour> = None;
        if let Some(d) = &mut self.dialog {
            match d {
                Dialog::Kreis { x, y, d } => {
                    egui::Window::new("Kreis einfügen").collapsible(false).show(ctx, |ui| {
                        egui::Grid::new("kr").num_columns(2).show(ui, |ui| {
                            num(ui, "Mitte X", x, 0.1, -10000.0..=10000.0, " mm");
                            num(ui, "Mitte Y", y, 0.1, -10000.0..=10000.0, " mm");
                            num(ui, "Durchmesser", d, 0.1, 0.1..=10000.0, " mm");
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Einfügen").clicked() {
                                let c = P::new(*x, *y);
                                add = Some(Contour { pts: circle_points(c, *d / 2.0, 0.002), closed: true, circle: Some((c, *d / 2.0)), depth: 0, parent: None, from_sketch: false, group: 0, relief: None });
                            }
                            if ui.button("Schließen").clicked() {
                                close = true;
                            }
                        });
                    });
                }
                Dialog::Rechteck { x, y, w, h } => {
                    egui::Window::new("Rechteck einfügen").collapsible(false).show(ctx, |ui| {
                        egui::Grid::new("re").num_columns(2).show(ui, |ui| {
                            num(ui, "Ecke X", x, 0.1, -10000.0..=10000.0, " mm");
                            num(ui, "Ecke Y", y, 0.1, -10000.0..=10000.0, " mm");
                            num(ui, "Breite", w, 0.1, 0.1..=10000.0, " mm");
                            num(ui, "Höhe", h, 0.1, 0.1..=10000.0, " mm");
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Einfügen").clicked() {
                                add = Some(Contour {
                                    pts: vec![P::new(*x, *y), P::new(*x + *w, *y), P::new(*x + *w, *y + *h), P::new(*x, *y + *h)],
                                    closed: true,
                                    circle: None,
                                    depth: 0,
                                    parent: None,
                                    from_sketch: false,
                                    relief: None,
                                    group: 0,
                                });
                            }
                            if ui.button("Schließen").clicked() {
                                close = true;
                            }
                        });
                    });
                }
                Dialog::Hilfe => {
                    egui::Window::new("Hilfe").collapsible(false).default_width(520.0).show(ctx, |ui| {
                        ui.label(HELP);
                        if ui.button("Schließen").clicked() {
                            close = true;
                        }
                    });
                }
            }
        }
        if let Some(c) = add {
            self.project.contours.push(c);
            analyze_nesting(&mut self.project.contours);
            self.sel.clear();
            self.sel.insert(self.project.contours.len() - 1);
            if self.project.contours.len() == 1 {
                self.view.fitted = false;
            }
        }
        if close {
            self.dialog = None;
        }

        if st.connected {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl App {
    pub(super) fn dateiname(&mut self) -> String {
        self.blatt_liste().into_iter().find(|b| b.aktiv).map(|b| b.name).unwrap_or("Frästeil".into())
    }

    fn simulation_an(&mut self) {
        self.mode = Mode::Cam;
        if !self.sim_on {
            if self.rechnet.is_some() {
                self.sim_dann = true;
            } else {
                self.sim_on = true;
                self.build_sim();
            }
        }
    }

    /// Menüband oben
    fn band(&mut self, ctx: &egui::Context, st: &sender::Shared) {
        use crate::band::{gross, gruppe, klein, leiste, stapel, verbindung, Reiter};
        use crate::uikit::{tbtn, umschalter};
        let seite = if self.mode == Mode::Maschine { Reiter::Maschine } else if self.sim_on { Reiter::Simulation } else { Reiter::Cam };
        let jetzt = self.reiter.unwrap_or(seite);
        // zwei Teile des Programms brauchen beide Zugriff: erst merken, dann ausführen
        let (mut undo, mut redo, mut d3, mut fit) = (false, false, None, false);
        let (hu, hr, ist3, cam) = (!self.undo.is_empty(), !self.redo.is_empty(), self.view.d3, self.mode == Mode::Cam);
        let verb = if st.connected { (Color32::from_rgb(70, 200, 120), format!("{} {}", st.port, st.state)) } else { (Color32::from_rgb(110, 116, 128), "Nicht verbunden".to_string()) };
        crate::band::bereich("Fräsen");
        let neu = leiste(ctx, jetzt, |ui| {
            verbindung(ui, verb.0, &verb.1);
            ui.add_space(6.0);
            if cam {
                if tbtn(ui, Icon::Fit, "", false, true).on_hover_text("Alles ins Bild holen (F)").clicked() {
                    fit = true;
                }
                if umschalter(ui, "3D", ist3).on_hover_text(format!("Werkstück und Fräsbahnen räumlich: {} (änderbar in Einstellungen › Bedienung)", crate::bedienung::hilfe())).clicked() {
                    d3 = Some(true);
                }
                if umschalter(ui, "2D", !ist3).on_hover_text("Draufsicht").clicked() {
                    d3 = Some(false);
                }
                ui.add_space(6.0);
            }
            redo = tbtn(ui, Icon::Redo, "", false, hr).on_hover_text("Wiederholen (Strg+Y)").clicked();
            undo = tbtn(ui, Icon::Undo, "", false, hu).on_hover_text("Rückgängig (Strg+Z)").clicked();
        }, |ui| match jetzt {
            Reiter::Datei => {
                gruppe(ui, "Zeichnung", |ui| {
                    if gross(ui, Icon::Dxf, "Öffnen", "Zeichnung (DXF, SVG), Bild (PNG, JPG), 3D-Teil (STEP, STL), Projekt oder G-Code", false, true) {
                        self.open_dxf_dialog(None);
                    }
                    if gross(ui, Icon::FilePlus, "Einfügen", "Eine oder mehrere Zeichnungen und 3D-Teile neben die vorhandene setzen", false, !self.project.contours.is_empty()) {
                        self.open_dxf_dialog(Some(true));
                    }
                });
                gruppe(ui, "Projekt", |ui| {
                    if gross(ui, Icon::Dxf, "Projekt\nöffnen", "Chiply-Fräsprojekt (.fcam)", false, true) {
                        self.open_project();
                    }
                    if gross(ui, Icon::Save, "Projekt\nspeichern", "Alles in eine Datei: Zeichnung, Werkzeuge und Bearbeitungen", false, true) {
                        self.save_project();
                    }
                });
                self.band_gcode(ui);
                gruppe(ui, "Programm", |ui| stapel(ui, |ui| {
                    if klein(ui, Icon::Text, "Bedienung", "Kurze Hilfe", false, true) {
                        self.dialog = Some(Dialog::Hilfe);
                    }
                    if klein(ui, Icon::Swap, "Nach Updates suchen", "", false, true) {
                        self.update_req = true;
                    }
                    if klein(ui, Icon::Cancel, "Beenden", "", false, true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }));
            }
            Reiter::Skizze => {
                gruppe(ui, "Skizze", |ui| {
                    if gross(ui, Icon::Sketch, "Zeichnen", "Frästeil selbst zeichnen oder die vorhandene Skizze bearbeiten", false, true) {
                        self.mu.act = "sketch";
                    }
                    if gross(ui, Icon::Pen, "Umzeichnen", "Geladene Konturen (DXF, STEP, SVG) als Skizze öffnen und ändern. Sind Konturen ausgewählt, nur diese. Bearbeitungen bleiben an den Konturen.", false, !self.project.contours.is_empty()) {
                        self.mu.act = "umzeichnen";
                    }
                });
                gruppe(ui, "Einfügen", |ui| {
                    for (ic, name, id, tip) in [(Icon::Circle, "Kreis", "kreis", "Kreis mit Koordinaten einfügen, z. B. für eine Bohrung"), (Icon::Rect, "Rechteck", "rechteck", "Rechteck mit Koordinaten einfügen"), (Icon::Text, "Text", "text", "Text mit jeder Schrift des Rechners oder einer einlinigen Gravurschrift")] {
                        if gross(ui, ic, name, tip, false, true) {
                            self.mu.act = id;
                        }
                    }
                });
                gruppe(ui, "Ändern", |ui| {
                    if gross(ui, Icon::Arrange, "Anordnen", "Gewählte Konturen verschieben, drehen, spiegeln, skalieren, vervielfältigen, verbinden", self.mu.arrange, !self.sel.is_empty() || self.mu.arrange) {
                        self.mu.act = "arrange";
                    }
                    if gross(ui, Icon::Trash, "Löschen", "Gewählte Konturen löschen", false, !self.sel.is_empty()) {
                        self.delete_contours();
                    }
                });
            }
            Reiter::Cam => self.band_cam(ui),
            Reiter::Simulation => {
                let da = self.sim.is_some();
                let (spielt, ende) = self.sim.as_ref().map_or((false, false), |s| (s.playing, s.t >= s.total));
                gruppe(ui, "Abspielen", |ui| {
                    if gross(ui, Icon::First, "Anfang", "Zum Anfang", false, da) {
                        self.sim_jump(0.0);
                    }
                    if gross(ui, if spielt { Icon::Halt } else { Icon::Play }, if spielt { "Pause" } else { "Abspielen" }, "Programm abspielen und Materialabtrag ansehen", spielt, da) {
                        if ende {
                            self.sim_jump(0.0);
                        }
                        if let Some(s) = self.sim.as_mut() {
                            s.playing = !spielt;
                        }
                    }
                    if gross(ui, Icon::Last, "Ende", "Fertiges Teil zeigen", false, da) {
                        if let Some(s) = self.sim.as_mut() {
                            s.t = s.total;
                            s.playing = false;
                        }
                    }
                });
                gruppe(ui, "Tempo", |ui| stapel(ui, |ui| {
                    ui.add_space(16.0);
                    if let Some(s) = self.sim.as_mut() {
                        ui.spacing_mut().slider_width = 130.0;
                        ui.add(egui::Slider::new(&mut s.speed, 0.25..=500.0).logarithmic(true).suffix("×").max_decimals(2));
                    }
                }));
                self.band_ansicht(ui);
            }
            Reiter::Maschine => {
                let est = self.dock_an;
                gruppe(ui, "Steuerung", |ui| {
                    if gross(ui, Icon::Machine, "Estlcam", "Das Estlcam-CNC-Programm liegt in diesem Reiter", est, true) && !est {
                        self.dock_setzen(true);
                    }
                    if gross(ui, Icon::Control, "Chiply\n(grblHAL)", "Eingebauter Sender für grblHAL. Das Estlcam-Fenster wird dabei wieder frei, es läuft weiter.", !est, true) && est {
                        self.dock_setzen(false);
                    }
                });
                gruppe(ui, "Programm", |ui| {
                    if !est && gross(ui, Icon::Control, "Aus dem CAM\nladen", "Das jetzige Fräsprogramm in den Sender laden", false, !self.project.ops.is_empty()) {
                        self.send_to_machine();
                    }
                    if gross(ui, Icon::GCode, "An Estlcam\nübergeben", "Programm für Estlcam speichern und dort öffnen. Es fährt nichts von selbst los.", false, !self.project.ops.is_empty()) {
                        self.est_req = true;
                    }
                });
                gruppe(ui, "Einrichten", |ui| {
                    if gross(ui, Icon::Gear, "Fräse\neinstellen", "Bauraum, Spindel und G-Code-Ausgabe", false, true) {
                        self.settings_open = true;
                    }
                });
            }
            Reiter::Ansicht => {
                self.band_ansicht(ui);
                crate::band::layout_gruppe(ui);
            }
        });
        if undo {
            self.do_undo();
        }
        if redo {
            self.do_redo();
        }
        if let Some(d) = d3 {
            self.view.d3 = d;
        }
        if fit {
            self.view.fitted = false;
        }
        match neu {
            Some(r) if r.nur_band() => {
                self.reiter = Some(r);
                // gezeichnet wird auf der Zeichenfläche vom CAM
                if r == Reiter::Skizze {
                    self.mode = Mode::Cam;
                    self.sim_on = false;
                }
            }
            Some(r) => {
                self.reiter = None;
                match r {
                    Reiter::Simulation => self.simulation_an(),
                    Reiter::Maschine => self.mode = Mode::Maschine,
                    _ => {
                        self.mode = Mode::Cam;
                        self.sim_on = false;
                    }
                }
            }
            // die Seite hat sich anders geändert (z. B. „An Maschine“): Reiter folgt
            None => {
                let danach = if self.mode == Mode::Maschine { Reiter::Maschine } else if self.sim_on { Reiter::Simulation } else { Reiter::Cam };
                if danach != seite {
                    self.reiter = None;
                }
            }
        }
    }

    fn band_ansicht(&mut self, ui: &mut egui::Ui) {
        use crate::band::{gross, gruppe, klein, stapel};
        gruppe(ui, "Ansicht", |ui| {
            if gross(ui, Icon::Rect, "2D", "Draufsicht", !self.view.d3, true) {
                self.view.d3 = false;
            }
            if gross(ui, Icon::Cube, "3D", "Werkstück und Fräsbahnen räumlich", self.view.d3, true) {
                self.view.d3 = true;
            }
            if gross(ui, Icon::Fit, "Einpassen", "Alles ins Bild holen (F)", false, true) {
                self.view.fitted = false;
            }
            if self.view.d3 && gross(ui, Icon::Swap, "Zurück-\nsetzen", "Blickrichtung zurücksetzen", false, true) {
                self.view.yaw = -0.6;
                self.view.tilt = 0.9;
                self.view.fitted = false;
            }
        });
        if self.view.d3 && !self.sim_on && self.project.contours.iter().any(|c| c.relief.is_some()) {
            gruppe(ui, "Teil", |ui| {
                let o = self.zeigt_original();
                if gross(ui, Icon::Step, "Original", "Das Teil so, wie es in der CAD-Datei ist", o, true) {
                    self.original = Some(true);
                }
                if gross(ui, Icon::Fine3d, "Gefräst", "Werkstück, wie es nach allen Bearbeitungen aussieht", !o, true) {
                    self.original = Some(false);
                }
            });
        }
        gruppe(ui, "Zeigen", |ui| stapel(ui, |ui| {
            if self.sim_on {
                if klein(ui, Icon::Engrave, "Bahnen", "Fräsbahnen ein- und ausblenden", self.sim_bahnen, true) {
                    self.sim_bahnen = !self.sim_bahnen;
                }
            } else if self.view.d3 {
                if klein(ui, Icon::Engrave, "Bahnen", "Fräsbahnen über dem Werkstück zeigen", self.paths3d, true) {
                    self.paths3d = !self.paths3d;
                }
            } else if klein(ui, Icon::Width, "Fräsbreite", "Fläche zeigen, die der Fräser abträgt. Rot = bleibt in der Tasche stehen, weil der Fräser nicht hinkommt.", self.show_width, true) {
                self.show_width = !self.show_width;
            }
            if klein(ui, Icon::Line, "Eilgänge", "Wege ohne Schnitt zeigen", self.show_rapids, true) {
                self.show_rapids = !self.show_rapids;
            }
        }));
        gruppe(ui, "Feinheit in 3D", |ui| stapel(ui, |ui| {
            ui.add_space(16.0);
            let lbl = |r: f64| match r as i64 {
                0..=350 => "grob",
                351..=700 => "mittel",
                701..=1100 => "fein",
                _ => "sehr fein",
            };
            let old = self.mesh_res;
            egui::ComboBox::from_id_salt("mres").selected_text(lbl(self.mesh_res)).width(110.0).show_ui(ui, |ui| {
                for r in [300.0, 600.0, 1000.0, 1500.0] {
                    ui.selectable_value(&mut self.mesh_res, r, format!("{} ({} Zellen)", lbl(r), r as i64));
                }
            }).response.on_hover_text("Auflösung des Werkstücks in 3D und in der Simulation. Feiner zeigt kleine Details genauer, braucht aber mehr Rechenzeit.");
            if self.mesh_res != old {
                self.preview_hm = None;
                let neu = self.sim.as_ref().and_then(|x| self.sim_stock(&x.segs));
                if let (Some(sim), Some(hm)) = (self.sim.as_mut(), neu) {
                    sim.hm = hm;
                    sim.tex = None;
                }
            }
        }));
    }
}

const HELP: &str = "ABLAUF\n\
1. DXF oder SVG laden (oben „Öffnen“ oder ins Fenster ziehen). Maßeinheit mm, Zeichnungsnullpunkt = Werkstücknullpunkt.\n\
2. Rechts das Werkzeug wählen, oben die Funktion (Außen, Innen, Tasche, Bohren …), rechts darunter die Tiefe.\n\
3. Konturen anklicken oder mit einem Rahmen aufziehen – alles gehört zur selben Bearbeitung. Rechts Werkzeug, Tiefe usw. einstellen.\n\
4. Reihenfolge links im Baum durch Ziehen festlegen oder „Laufweg optimieren“ drücken. Oben rechts unter „G-Code“ speichern oder an die Maschine geben.\n\n\
Z-NULL: Z = 0 ist die Werkstückoberfläche, Tiefen werden positiv eingegeben.\n\n\
GEWINDE: Kreis der Bohrung (bzw. des Zapfens) wählen, dann „Gewinde innen/außen“. Das Programm schlägt anhand des Kreises die Größe vor. Innengewinde brauchen ein vorgebohrtes Kernloch (Ø wird angezeigt). Einzahn-Fräser fahren eine durchgehende Helix, Mehrzahn-Fräser je Abschnitt eine Umdrehung. Bei Passungsproblemen „Korrektur“ in kleinen Schritten (0,02 mm) erhöhen.\n\n\
MASCHINE: grblHAL-Controller per USB verbinden. Nullpunkt setzen (X0/Y0/Z0), Programm starten. Bei M6 hält das Programm an, damit du das Werkzeug wechseln und Z neu nullen kannst.";


/// Programm erzeugen und alles vorbereiten, was Anzeige und Simulation davon brauchen
fn programm(project: &Project, area: &WorkArea) -> ProgCache {
    let start = P3::new(0.0, 0.0, project.settings.safe_z);
    let prog = cam::generate(project);
    let (segs, t, _) = cam::preview(&prog.moves, start);
    let mut bb = BBox::empty();
    for s in &segs {
        bb.add(s.a.xy());
        bb.add(s.b.xy());
    }
    let (timed, total) = cam::timed(&prog.moves, start, project.settings.rapid_feed);
    let rapid_time: f64 = segs.iter().filter(|s| s.rapid).map(|s| s.a.dist(s.b)).sum::<f64>() / project.settings.rapid_feed.max(1.0);
    let mut warnings = prog.warnings;
    warnings.extend(cam::check_area(&segs, project, area));
    let bahn = super::bahn::Bahn::new(project, &segs);
    ProgCache { bahn, flach: Flach::new(&timed), segs: std::sync::Arc::new(timed), total, moves: prog.moves, stege: prog.stege, teile: prog.teile, time_min: t + rapid_time, warnings, errors: prog.errors, bbox: bb }
}

fn op_icon(k: OpKind) -> Icon {
    match k {
        OpKind::KonturAussen => Icon::MillOut,
        OpKind::KonturInnen => Icon::MillIn,
        OpKind::AufLinie => Icon::Engrave,
        OpKind::Tasche => Icon::Pocket,
        OpKind::Bohren => Icon::DrillTop,
        OpKind::GewindeInnen => Icon::ThreadMillIn,
        OpKind::GewindeAussen => Icon::ThreadMillOut,
        OpKind::Kreistasche => Icon::CirclePocket,
        OpKind::Fase => Icon::Chamfer,
        OpKind::VCarve => Icon::VCarve,
        OpKind::Schruppen3d => Icon::Rough3d,
        OpKind::Schlichten3d => Icon::Fine3d,
    }
}

fn short_label(k: OpKind) -> &'static str {
    match k {
        OpKind::KonturAussen => "Außen",
        OpKind::KonturInnen => "Innen",
        OpKind::AufLinie => "Gravur / Linie",
        OpKind::Tasche => "Tasche",
        OpKind::Bohren => "Bohren",
        OpKind::GewindeInnen => "Gewinde innen",
        OpKind::GewindeAussen => "Gewinde außen",
        OpKind::Kreistasche => "Kreistasche",
        OpKind::Fase => "Fase",
        OpKind::VCarve => "V-Carving",
        OpKind::Schruppen3d => "3D Schruppen",
        OpKind::Schlichten3d => "3D Schlichten",
    }
}

fn fmt_mm(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Seitenansicht des Fräswerkzeugs mit Maßen (wie beim Drehen)
fn mill_tool_drawing(ui: &mut egui::Ui, t: &Tool) {
    let (resp, painter) = ui.allocate_painter(Vec2::new(240.0, 420.0), Sense::hover());
    let rect = resp.rect;
    painter.rect_filled(rect, 5.0, Color32::from_rgb(26, 28, 33));
    let prof = t.profile();
    let total = prof.iter().map(|q| q.0).fold(0.0, f64::max).max(1.0);
    let rmax = prof.iter().map(|q| q.1).fold(0.0, f64::max).max(0.1);
    let sc = ((rect.height() as f64 - 120.0) / total).min((rect.width() as f64 - 100.0) / (2.0 * rmax));
    let cx = rect.center().x - 14.0;
    let bottom = rect.bottom() - 44.0;
    let to = |x: f64, y: f64| Pos2::new(cx + (x * sc) as f32, bottom - (y * sc) as f32);
    let fl = t.flute_len_eff();
    let steel = Color32::from_rgb(150, 156, 168);
    let gold = Color32::from_rgb(214, 160, 40);
    let edge = Stroke::new(1.0f32, Color32::from_rgb(70, 72, 80));
    // Umriss als Streifen (Höhe, Radius) → beide Seiten; Schneide gold, Schaft grau
    for w in prof.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.0 - b.0).abs() < 1e-9 && a.1.min(b.1) <= 1e-9 {
            continue;
        }
        let col = if 0.5 * (a.0 + b.0) < fl - 1e-6 { gold } else { steel };
        let poly = vec![to(-a.1, a.0), to(a.1, a.0), to(b.1, b.0), to(-b.1, b.0)];
        painter.add(Shape::convex_polygon(poly, col, Stroke::NONE));
    }
    let outline: Vec<Pos2> = prof.iter().map(|q| to(q.1, q.0)).chain(prof.iter().rev().map(|q| to(-q.1, q.0))).collect();
    painter.add(Shape::closed_line(outline, edge));
    // Spannuten andeuten
    if t.kind.is_endmill() || t.kind == ToolKind::Bohrer {
        let r = t.diameter / 2.0;
        let n = 6;
        let start = if t.kind == ToolKind::Bohrer { t.cone_len() } else { t.corner_r_eff() };
        for k in 0..n {
            let y = start + (fl - start) * (k as f64 + 0.3) / n as f64;
            painter.line_segment([to(-r, y), to(r, y + (fl - start) / n as f64 * 0.7)], Stroke::new(1.1f32, Color32::from_rgb(120, 85, 10)));
        }
    }
    // Maße
    let dimc = Color32::from_rgb(110, 170, 255);
    let st = Stroke::new(1.0f32, dimc);
    let f = egui::FontId::proportional(12.0);
    let r = t.diameter / 2.0;
    let y = bottom + 16.0;
    painter.line_segment([Pos2::new(to(-r, 0.0).x, y), Pos2::new(to(r, 0.0).x, y)], st);
    painter.text(Pos2::new(cx, y + 2.0), egui::Align2::CENTER_TOP, format!("Ø {}", fmt_mm(t.diameter)), f.clone(), dimc);
    let x = to(rmax, 0.0).x + 12.0;
    painter.line_segment([Pos2::new(x, bottom), Pos2::new(x, to(0.0, fl).y)], st);
    painter.text(Pos2::new(x + 3.0, (bottom + to(0.0, fl).y) / 2.0), egui::Align2::LEFT_CENTER, format!("{}", fmt_mm(fl)), f.clone(), dimc);
    let x2 = x + 34.0;
    painter.line_segment([Pos2::new(x2, bottom), Pos2::new(x2, to(0.0, total).y)], st);
    painter.text(Pos2::new(x2 + 3.0, to(0.0, total * 0.6).y), egui::Align2::LEFT_CENTER, format!("{}", fmt_mm(total)), f.clone(), dimc);
    let extra = match t.kind {
        ToolKind::Gravierstichel | ToolKind::Fasenfraeser => format!("{}° · Spitze Ø{}", fmt_mm(t.angle), fmt_mm(t.tip_d)),
        ToolKind::Bohrer => format!("Spitze {}°", fmt_mm(t.angle)),
        ToolKind::Gewindefraeser => format!("{} Zahnreihen", t.teeth),
        ToolKind::Kugelfraeser => format!("R{} · z = {}", fmt_mm(t.diameter / 2.0), t.flutes),
        ToolKind::Torusfraeser => format!("R{} · z = {}", fmt_mm(t.corner_r_eff()), t.flutes),
        _ => format!("z = {}", t.flutes),
    };
    painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, format!("T{} · {}", t.id, t.kind.label()), egui::FontId::proportional(12.0), Color32::from_gray(200));
    painter.text(rect.left_top() + Vec2::new(8.0, 24.0), egui::Align2::LEFT_TOP, extra, egui::FontId::proportional(11.0), Color32::GRAY);
    if t.rpm > 0.0 {
        painter.text(rect.left_top() + Vec2::new(8.0, 40.0), egui::Align2::LEFT_TOP, format!("{:.0} U/min · F{:.0}", t.rpm, t.feed), egui::FontId::proportional(11.0), Color32::GRAY);
    }
}

/// Draufsicht auf einen Ausschnitt des Werkstücks (oberste Bildzeile = größtes Y)
fn hm_bild(hm: &cam::HeightMap, i0: usize, j0: usize, w: usize, h: usize) -> egui::ColorImage {
    let mut img = egui::ColorImage::new([w, h], vec![Color32::TRANSPARENT; w * h]);
    let span = (hm.top - hm.bottom).max(0.01) as f32;
    let voll = hm.top as f32 - 1e-3;
    let at = |i: isize, j: isize| hm.h[j.clamp(0, hm.ny as isize - 1) as usize * hm.nx + i.clamp(0, hm.nx as isize - 1) as usize];
    let steep = (2.5 * hm.cell).max(0.05) as f32;
    for j in j0..j0 + h {
        for i in i0..i0 + w {
            let z = hm.h[j * hm.nx + i];
            let outside = hm.round.map_or(false, |(c, r)| P::new(hm.x0 + (i as f64 + 0.5) * hm.cell, hm.y0 + (j as f64 + 0.5) * hm.cell).dist(c) > r);
            let col = if outside || hm.thick && z as f64 <= hm.bottom + 1e-4 {
                // neben dem runden Rohteil oder ganz durchgefräst
                Color32::TRANSPARENT
            } else if z >= voll {
                simkit::ROH
            } else {
                let f = ((hm.top as f32 - z) / span).clamp(0.0, 1.0);
                let (a, b) = (i as isize, j as isize);
                let nb = [at(a - 1, b), at(a + 1, b), at(a, b - 1), at(a, b + 1)];
                // Schräge (V-Nut, Fase): Licht von links hinten, sonst eben
                let g = |lo: f32, hi: f32| if (lo - z).abs() < steep && (hi - z).abs() < steep { (hi - lo) / (2.0 * hm.cell as f32) } else { 0.0 };
                let (gx, gy) = (g(nb[0], nb[1]), g(nb[2], nb[3]));
                let n = (1.0 + gx * gx + gy * gy).sqrt();
                let schraeg = n > 1.02;
                // bearbeitet: golden mit Schraffur wie beim Drehen, tiefer = dunkler; Schrägen ohne Schraffur
                let c = if !schraeg && (i + hm.ny - 1 - j) % 9 < 2 { simkit::SCHRAFFUR } else { simkit::FERTIG };
                let mut l = 1.0 - 0.55 * f;
                if schraeg {
                    l *= 1.0 + 0.45 * (gx * 0.6 - gy * 0.8) / n;
                    if nb.iter().any(|x| *x >= voll) {
                        // Rand der Nut deutlich absetzen
                        l *= 0.35;
                    }
                }
                let q = |v: u8| (v as f32 * l).clamp(0.0, 255.0) as u8;
                Color32::from_rgb(q(c.r()), q(c.g()), q(c.b()))
            };
            img.pixels[(j0 + h - 1 - j) * w + i - i0] = col;
        }
    }
    img
}

/// Fräser als 3D-Körper (Schneide hell, Schaft dunkler), Spitze bei p
fn mill_tool_mesh(t: &Tool, p: P3, holder: bool) -> crate::gl3d::MeshData {
    use crate::gl3d::MeshData;
    let prof = t.profile();
    let fl = t.flute_len_eff();
    let mut m = MeshData::default();
    let cut = Color32::from_rgb(240, 184, 72);
    let shank = Color32::from_rgb(196, 206, 222);
    let pp = prof.clone();
    crate::view3d::revolve(&mut m, &prof, 0.0, std::f64::consts::TAU, 48, &|e| if pp.get(e).map_or(false, |q| q.0 < fl - 1e-6) { cut } else { shank }, shank);
    // Spiralnuten als dunkle Bänder auf der Schneide
    let r = t.diameter / 2.0;
    let r_at = |z: f64| prof.windows(2).find(|w| z >= w[0].0 && z <= w[1].0 && w[1].0 > w[0].0).map_or(r, |w| w[0].1 + (w[1].1 - w[0].1) * (z - w[0].0) / (w[1].0 - w[0].0));
    let n = t.flutes.clamp(1, 6) as f64;
    for k in 0..n as usize {
        crate::view3d::flute(&mut m, &r_at, 0.0, fl, std::f64::consts::TAU * k as f64 / n, 2.6 / n.max(2.0), 6.2 * r.max(0.3), Color32::from_rgb(150, 104, 38));
    }
    // Spannmutter und Spindel darüber
    if holder {
        let top = prof.iter().map(|q| q.0).fold(0.0, f64::max);
        let b = (1.5 * t.diameter).clamp(8.0, 26.0);
        let nut = Color32::from_rgb(118, 130, 152);
        crate::view3d::revolve(&mut m, &[(top - 1.0, 0.0), (top - 1.0, b * 0.72), (top + b * 0.25, b), (top + b * 1.1, b), (top + b * 1.1, 0.0)], 0.0, std::f64::consts::TAU, 48, &|_| nut, nut);
        let body = Color32::from_rgb(84, 96, 116);
        crate::view3d::revolve(&mut m, &[(top + b * 1.1, 0.0), (top + b * 1.1, b * 1.25), (top + b * 3.2, b * 1.25), (top + b * 3.2, 0.0)], 0.0, std::f64::consts::TAU, 48, &|_| body, body);
    }
    // Achse X → Z drehen und an die Spitze setzen
    m.transform(|q| [p.x + q[1], p.y + q[2], p.z + q[0]], |n| [n[1], n[2], n[0]]);
    m
}
