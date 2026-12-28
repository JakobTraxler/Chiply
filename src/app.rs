//! DrehCAM-Oberfläche: Ribbon, Bearbeitungsbaum, CAD-Skizze, Werkzeugbibliothek, Simulation, Maschine.

use crate::geom::*;
use crate::lathe::*;
use crate::profile::{Corner, PSeg, Profile, SegKind};
use crate::sender::{self, Cmd, Sender};
use crate::simkit::{self, SimStep};
use crate::sim::{self, SKind, SimProgram, StockGrid};
use crate::sketch::{Con, SkEdge, SkPt, Sketch};
use egui::{Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[path = "cam_ui.rs"]
mod cam_ui;
use cam_ui::CamUi;

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Cam,
    Sim,
    Maschine,
}

#[derive(PartialEq, Clone, Copy)]
enum SkTool {
    Auswahl,
    Linie,
    Bemassung,
    Ecke,
    Bogen,
    /// Beziehung zwischen zwei Linien: 0 = rechtwinklig, 1 = parallel, 2 = gleich lang
    Bez(u8),
    /// Fräs-Skizze: Kreis (Mitte, dann Radius) und Rechteck (zwei Ecken)
    Kreis,
    Rechteck,
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum SkSel {
    Nichts,
    Punkt(usize),
    Kante(usize),
    Mass(usize),
}

/// Bemaßung wie in Onshape/Fusion: angeklickte Elemente
#[derive(PartialEq, Clone, Copy, Debug)]
enum DimRef {
    Pt(usize),
    Edge(usize),
    /// Kreis (Index der Kreis-Bedingung)
    Circle(usize),
    /// Nullpunkt (Fräsen X0 Y0, Drehen Z0 auf der Achse)
    Origin,
    /// waagrechte Achse (Drehachse bzw. X-Achse)
    AxisX,
    /// senkrechte Achse (Y-Achse bzw. Stirnfläche Z0)
    AxisY,
}

#[derive(PartialEq, Clone, Copy)]
enum DlgTab {
    Werkzeug,
    Schnittdaten,
    Bereich,
    Gewinde,
}

struct View {
    c: P,
    s: f64,
    fitted: bool,
    /// true: +r zeigt nach unten (Werkzeug vorne beim Bediener)
    flip: bool,
}

impl View {
    fn dir(&self) -> f64 {
        if self.flip {
            1.0
        } else {
            -1.0
        }
    }
    fn sc(&self, rect: Rect, p: P) -> Pos2 {
        let cen = rect.center();
        Pos2::new(cen.x + ((p.x - self.c.x) * self.s) as f32, cen.y + (self.dir() * (p.y - self.c.y) * self.s) as f32)
    }
    fn w(&self, rect: Rect, q: Pos2) -> P {
        let cen = rect.center();
        P::new(self.c.x + (q.x - cen.x) as f64 / self.s, self.c.y + self.dir() * (q.y - cen.y) as f64 / self.s)
    }
    fn fit(&mut self, bb: BBox, rect: Rect) {
        if !bb.is_valid() {
            return;
        }
        let w = (bb.max.x - bb.min.x).max(1.0);
        let h = (2.0 * bb.max.y.abs().max(bb.min.y.abs())).max(1.0);
        self.c = P::new((bb.min.x + bb.max.x) / 2.0, 0.0);
        self.s = ((rect.width() as f64 / w).min(rect.height() as f64 / h) * 0.82).clamp(0.05, 500.0);
        self.fitted = true;
    }
    fn zoom(&mut self, rect: Rect, pos: Pos2, f: f64) {
        let w = self.w(rect, pos);
        self.s = (self.s * f).clamp(0.05, 5000.0);
        let cen = rect.center();
        self.c = P::new(w.x - (pos.x - cen.x) as f64 / self.s, w.y - self.dir() * (pos.y - cen.y) as f64 / self.s);
    }
    fn pan(&mut self, d: Vec2) {
        self.c.x -= d.x as f64 / self.s;
        self.c.y -= self.dir() * d.y as f64 / self.s;
    }
}

struct Preview {
    /// stehengebliebenes Material nach dem Schlichten
    leftover: Vec<Vec<P>>,
    /// wirklich geschnittene Linien der Drehmeißel (mit Schneidenradius) je Schritt
    cuts: Vec<(Vec<P>, usize)>,
    segs: Vec<(P, P, bool, Option<usize>)>,
    code: String,
    /// für die Maschine: mit Werkzeugkorrekturen und eingestelltem Werkzeugwechsel
    code_machine: String,
    warnings: Vec<String>,
    errors: Vec<String>,
    time: f64,
    /// geschätzte Spindelleistung je Schritt (kW)
    power: Vec<(usize, f64)>,
    /// Durchgänge je Schritt: Anzahl, Zustellung, Abtrag gesamt
    passes: Vec<(usize, u32, f64, f64)>,
    /// verwendete Werte je Schritt: Drehzahl, Vorschub mm/U, vc, Zustellung
    vals: Vec<(usize, f64, f64, f64, f64)>,
}

struct SimState {
    setup: u8,
    prog: SimProgram,
    grid: StockGrid,
    mask: Vec<bool>,
    tex: Option<egui::TextureHandle>,
    t: f64,
    playing: bool,
    speed: f64,
    last: Instant,
    /// abgetragenes Volumen je Satzende (Leistungsabschätzung)
    vcum: Vec<f64>,
    /// höchste geschätzte Spindelleistung im Programm (kW)
    p_max: f64,
}

/// Bearbeitungs-Popup in der Skizze (Maß / Ecke / Bogen)
enum SkPopup {
    Mass { con: usize, value: f64, at: Pos2, fresh: bool },
    Ecke { pt: usize, kind: usize, value: f64, at: Pos2 },
    Bogen { edge: usize, value: f64, at: Pos2 },
}

#[path = "drehauto_ui.rs"]
mod autoui;
#[path = "drehblaetter.rs"]
mod blaetter;

pub struct App {
    auto: Option<autoui::AutoDreh>,
    auto_bericht: Option<(String, Vec<String>)>,
    /// Tabs: die nicht sichtbaren Projekte
    blaetter: blaetter::Blaetter,
    p: LProject,
    setup: u8,
    mode: Mode,
    sel_op: Option<usize>,
    dialog: Option<usize>,
    dlg_tab: DlgTab,
    sel_face: Option<(f64, f64, f64)>,
    /// mehrere gewählte Flächen (Strg/Umschalt+Klick), Teilekoordinaten (Anfang, Ende)
    sel_faces: Vec<(P, P)>,
    view: View,
    /// 3D-Ansicht statt 2D (CAM und Simulation)
    d3: bool,
    cam3: crate::view3d::Cam3,
    /// 3D: vordere Hälfte weggeschnitten (Innenkontur sichtbar)
    half3: bool,
    /// 3D: Werkzeugwege zeigen
    paths3d: bool,
    /// zwischengespeichertes Netz des Fertigteils (Schlüssel, Netz)
    mesh3: Option<(String, std::sync::Arc<crate::view3d::MeshData>)>,
    /// Netz der Simulation (Zeit, Aufspannung, Feinheit, Halbschnitt)
    sim_mesh3: Option<((u64, u8, usize, bool), std::sync::Arc<crate::view3d::MeshData>)>,
    /// 3D-Feinheit: Teilungen rundherum
    seg3: usize,
    prev_key: String,
    prev: [Option<Preview>; 2],
    status: String,
    error: Option<(String, String)>,
    drag_split: bool,
    sim: Option<SimState>,
    /// Fenster „Nullpunkt“
    zero_open: bool,
    // Rückgängig
    undo: Vec<String>,
    redo: Vec<String>,
    committed: String,
    // Skizze
    sk_mode: bool,
    /// Skizze bearbeitet gerade die Form eines Werkzeugs (Index in p.tools); Teileskizze ist geparkt
    sk_tool_target: Option<usize>,
    /// Skizze für den Fräsbereich (keine Drehachse, X/Y, Kreise und Rechtecke)
    pub sk_mill: bool,
    /// Frage nach dem Laden: erkannte Gewinde mit Haken
    gew_frage: Option<Vec<(crate::gewinde::Modelliert, bool)>>,
    /// Ergebnis der Fräs-Skizze für den Fräsbereich: Some(Some) übernommen, Some(None) abgebrochen
    pub mill_result: Option<Option<Sketch>>,
    /// Kreis/Rechteck: erster Klick
    sk_first: Option<P>,
    sk_popup_seq: u64,
    sk_stash: Option<Option<Sketch>>,
    /// Rückgängig-Schritte des Drehteils, solange eine Fräs-Skizze offen ist (die hat ihre eigenen)
    sk_undo: Option<(Vec<String>, Vec<String>)>,
    /// Werkzeug vorne (unten) zeichnen
    tool_front: bool,
    /// Rohteil bemaßen
    show_dims: bool,
    sk_tool: SkTool,
    sk_last: Option<usize>,
    sk_sel: SkSel,
    /// Mehrfachauswahl (Auswahlrahmen)
    sk_multi: Vec<SkSel>,
    /// Startpunkt des Auswahlrahmens
    sk_box: Option<Pos2>,
    sk_box_draw: Option<(Rect, bool)>,
    /// Bemaßen: erste angeklickte Linie (für Abstand zu einer zweiten Linie)
    sk_dim: Vec<DimRef>,
    sk_drag: Option<usize>,
    sk_popup: Option<SkPopup>,
    sk_labels: Vec<(Rect, usize)>,
    snap: f64,
    // Werkzeuge
    lib_open: bool,
    /// Shell soll die Seite „Werkzeugliste“ zeigen
    pub lib_page_req: bool,
    /// Reiter, der nur andere Knöpfe zeigt (Datei, Skizze, Ansicht)
    pub reiter: Option<crate::band::Reiter>,
    lib_cat: bool,
    lib_cat_filter: String,
    pub settings_page_req: bool,
    /// Maschinendaten (global, %APPDATA%/DrehCAM/maschine.json)
    machine: Machine,
    mach_open: bool,
    /// Werkstoffliste (global, werkstoffe.json)
    materials: Vec<Material>,
    mat_open: bool,
    /// zuletzt geöffnete/gespeicherte Projektdatei (für automatisches Speichern)
    proj_path: Option<std::path::PathBuf>,
    autosaved: String,
    last_autosave: std::time::Instant,
    /// Originalzeilen des Maschinenprogramms (für Hinweistexte bei Halt)
    mach_src: Vec<String>,
    meas_tool: u32,
    meas_d: f64,
    meas_soll_d: f64,
    meas_ist_d: f64,
    meas_soll_l: f64,
    meas_ist_l: f64,
    upd: crate::update::UpdateSettings,
    upd_state: crate::update::Shared,
    /// neuere Versionen für den Verlauf
    upd_neu: crate::update::Neuere,
    /// Update-Feld neben der Leiste offen (nach „Später“ zu)
    pub upd_open: bool,
    /// von Hand gesucht: auch „aktuell“ und Fehler melden, übersprungene Version zeigen
    upd_manual: bool,
    upd_notes: bool,
    pub about_open: bool,
    lib_sel: usize,
    lib_draw: bool,
    /// Reiter im Werkzeug-Editor: 0 Allgemein, 1 Platte, 2 Halter, 3 Schnittdaten
    lib_tab: u8,
    /// Override-Regler: Vorschub, Drehzahl (%) und Zeitpunkt der letzten Änderung
    ov_ui: [i32; 2],
    ov_touched: Option<Instant>,
    lib_msg: Option<(bool, String)>,
    /// Code-Eingabe Platte/Halter und Rückmeldung
    lib_code: (String, String, String),
    lib_draw_sketch: Option<()>,
    futter_open: bool,
    // Maschine
    sender: Sender,
    ports: Vec<String>,
    port: String,
    baud: u32,
    rx_buf: usize,
    mprog: Option<(String, Vec<(usize, String)>, SimProgram)>,
    mdi: String,
    jog_step: f64,
    jog_feed: f64,
    touch_d: f64,
    last_dir: Option<PathBuf>,
    show_rapids: bool,
    /// Bedienfelder auf der Seite Drehen
    cu: CamUi,
}

const ORANGE: Color32 = Color32::from_rgb(255, 150, 30);
const DIMCOL: Color32 = Color32::from_rgb(110, 190, 255);
const RED: Color32 = Color32::from_rgb(255, 90, 90);
const YELLOW: Color32 = Color32::from_rgb(240, 200, 80);

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn fmtn(v: f64) -> String {
    crate::sketch::fmt(v)
}

pub fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("DrehCAM"))
}

fn num(ui: &mut egui::Ui, label: &str, v: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>, suffix: &str) -> bool {
    ui.label(label);
    let r = ui.add(dv(v).speed(speed).range(range).suffix(suffix).max_decimals(3));
    ui.end_row();
    r.changed()
}

/// Zeile mit Erklärung (Tooltip)
fn numh(ui: &mut egui::Ui, label: &str, help: &str, v: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>, suffix: &str) -> bool {
    ui.label(label).on_hover_text(help);
    let r = ui.add(dv(v).speed(speed).range(range).suffix(suffix).max_decimals(3)).on_hover_text(help);
    ui.end_row();
    r.changed()
}

/// Metrische Gewinde (Regel + gängige Fein)
const CUSTOM_THREAD: &str = "Eigenes Gewinde";

/// Zoll- und Rohrgewinde: Name, Nenn-Ø, Gänge/Zoll, Flankenwinkel
const INCH_THREADS: &[(&str, f64, f64, f64)] = &[
    ("1/4\"-20 UNC", 6.35, 20.0, 60.0), ("5/16\"-18 UNC", 7.938, 18.0, 60.0), ("3/8\"-16 UNC", 9.525, 16.0, 60.0), ("1/2\"-13 UNC", 12.7, 13.0, 60.0),
    ("5/8\"-11 UNC", 15.875, 11.0, 60.0), ("3/4\"-10 UNC", 19.05, 10.0, 60.0), ("1/4\"-28 UNF", 6.35, 28.0, 60.0), ("3/8\"-24 UNF", 9.525, 24.0, 60.0),
    ("1/2\"-20 UNF", 12.7, 20.0, 60.0), ("G 1/8", 9.728, 28.0, 55.0), ("G 1/4", 13.157, 19.0, 55.0), ("G 3/8", 16.662, 19.0, 55.0),
    ("G 1/2", 20.955, 14.0, 55.0), ("G 3/4", 26.441, 14.0, 55.0), ("G 1", 33.249, 11.0, 55.0), ("G 1 1/4", 41.91, 11.0, 55.0),
    ("BSW 1/4\"", 6.35, 20.0, 55.0), ("BSW 3/8\"", 9.525, 16.0, 55.0), ("BSW 1/2\"", 12.7, 12.0, 55.0),
];

/// Kegelige Rohrgewinde 1:16: Name, Ø (Bezugsebene), Gänge/Zoll, Flankenwinkel
const TAPER_THREADS: &[(&str, f64, f64, f64)] = &[
    ("NPT 1/8", 10.287, 27.0, 60.0), ("NPT 1/4", 13.716, 18.0, 60.0), ("NPT 3/8", 17.145, 18.0, 60.0), ("NPT 1/2", 21.336, 14.0, 60.0),
    ("NPT 3/4", 26.67, 14.0, 60.0), ("NPT 1", 33.401, 11.5, 60.0), ("R 1/8", 9.728, 28.0, 55.0), ("R 1/4", 13.157, 19.0, 55.0),
    ("R 3/8", 16.662, 19.0, 55.0), ("R 1/2", 20.955, 14.0, 55.0), ("R 3/4", 26.441, 14.0, 55.0), ("R 1", 33.249, 11.0, 55.0),
];

const THREADS: &[(&str, f64, f64)] = &[
    ("M3", 3.0, 0.5), ("M4", 4.0, 0.7), ("M5", 5.0, 0.8), ("M6", 6.0, 1.0), ("M8", 8.0, 1.25), ("M10", 10.0, 1.5),
    ("M12", 12.0, 1.75), ("M14", 14.0, 2.0), ("M16", 16.0, 2.0), ("M18", 18.0, 2.5), ("M20", 20.0, 2.5), ("M22", 22.0, 2.5),
    ("M24", 24.0, 3.0), ("M27", 27.0, 3.0), ("M30", 30.0, 3.5), ("M33", 33.0, 3.5), ("M36", 36.0, 4.0), ("M42", 42.0, 4.5),
    ("M48", 48.0, 5.0), ("M8x1", 8.0, 1.0), ("M10x1", 10.0, 1.0), ("M10x1.25", 10.0, 1.25), ("M12x1", 12.0, 1.0),
    ("M12x1.25", 12.0, 1.25), ("M12x1.5", 12.0, 1.5), ("M14x1.5", 14.0, 1.5), ("M16x1.5", 16.0, 1.5), ("M18x1.5", 18.0, 1.5),
    ("M20x1.5", 20.0, 1.5), ("M22x1.5", 22.0, 1.5), ("M24x1.5", 24.0, 1.5), ("M24x2", 24.0, 2.0), ("M27x2", 27.0, 2.0),
    ("M30x1.5", 30.0, 1.5), ("M30x2", 30.0, 2.0), ("M36x1.5", 36.0, 1.5), ("M40x1.5", 40.0, 1.5), ("M42x2", 42.0, 2.0),
];

fn op_icon(k: LOpKind) -> &'static str {
    match k {
        LOpKind::Plandrehen => "⏸",
        LOpKind::SchruppenAussen => "☰",
        LOpKind::SchlichtenAussen => "〰",
        LOpKind::Einstechen => "⏷",
        LOpKind::Bohren => "➡",
        LOpKind::SchruppenInnen => "☰",
        LOpKind::SchlichtenInnen => "〰",
        LOpKind::GewindeAussen => "🔩",
        LOpKind::GewindeInnen => "🔩",
        LOpKind::Abstechen => "✂",
        LOpKind::Freistich => "⏷",
        LOpKind::Pause => "⏸",
    }
}


impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        cc.egui_ctx.style_mut(|s| {
            // Erklärungen erscheinen, wenn die Maus länger auf einem Element bleibt
            s.interaction.tooltip_delay = 2.0;
            s.interaction.show_tooltips_only_when_still = true;
        });
        // Strg +/− zoomt die Zeichnung, nicht die ganze Oberfläche
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let tools = config_path()
            .and_then(|p| std::fs::read_to_string(p.join("drehwerkzeuge.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(default_tools);
        let ports = sender::list_ports();
        let port = ports.first().cloned().unwrap_or_default();
        let mut p = LProject { tools, ..Default::default() };
        let mut sk = Sketch::example();
        sk.solve(None);
        p.base = sk.to_profile().unwrap_or_default();
        p.sketch = Some(sk);
        p.split = p.length();
        p.name = "Skizze".into();
        let mut app = App {
            p,
            setup: 1,
            mode: Mode::Cam,
            sel_op: None,
            dialog: None,
            dlg_tab: DlgTab::Werkzeug,
            sel_face: None,
            sel_faces: Vec::new(),
            view: View { c: P::new(-25.0, 0.0), s: 6.0, fitted: false, flip: true },
            tool_front: true,
            show_dims: true,
            prev_key: String::new(),
            prev: [None, None],
            status: "Teil laden (STEP/DXF) oder eine Skizze zeichnen. Maus länger über einem Element halten zeigt eine Erklärung.".into(),
            error: None,
            drag_split: false,
            zero_open: false,
            sim: None,
            auto: None,
            auto_bericht: None,
            blaetter: Default::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            committed: String::new(),
            sk_mode: false,
            sk_tool: SkTool::Auswahl,
            sk_last: None,
            sk_tool_target: None,
            sk_popup_seq: 0,
            sk_stash: None,
            sk_undo: None,
            sk_mill: false,
            gew_frage: None,
            mill_result: None,
            sk_first: None,
            sk_sel: SkSel::Nichts,
            sk_multi: Vec::new(),
            sk_box: None,
            sk_box_draw: None,
            sk_dim: Vec::new(),
            sk_drag: None,
            sk_popup: None,
            sk_labels: Vec::new(),
            snap: 0.5,
            lib_open: false,
            lib_page_req: false,
            reiter: None,
            lib_cat: false,
            lib_cat_filter: String::new(),
            settings_page_req: false,
            machine: config_path().and_then(|p| std::fs::read_to_string(p.join("maschine.json")).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(),
            mach_open: false,
            materials: config_path().and_then(|p| std::fs::read_to_string(p.join("werkstoffe.json")).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(default_materials),
            mat_open: false,
            proj_path: None,
            autosaved: String::new(),
            last_autosave: std::time::Instant::now(),
            mach_src: Vec::new(),
            meas_tool: 2,
            meas_d: 20.0,
            meas_soll_d: 0.0,
            meas_ist_d: 0.0,
            meas_soll_l: 0.0,
            meas_ist_l: 0.0,
            upd: config_path().and_then(|p| std::fs::read_to_string(p.join("update.json")).ok()).and_then(|s| serde_json::from_str::<crate::update::UpdateSettings>(&s).ok()).unwrap_or_default(),
            upd_state: Default::default(),
            upd_neu: Default::default(),
            upd_open: true,
            upd_manual: false,
            upd_notes: false,
            about_open: false,
            lib_sel: 0,
            lib_draw: false,
            lib_tab: 1,
            ov_ui: [100, 100],
            ov_touched: None,
            lib_msg: None,
            lib_code: (String::new(), String::new(), String::new()),
            lib_draw_sketch: None,
            futter_open: false,
            sender: Sender::new(),
            ports,
            port,
            baud: 115200,
            rx_buf: 1000,
            mprog: None,
            mdi: String::new(),
            jog_step: 1.0,
            jog_feed: 500.0,
            touch_d: 20.0,
            last_dir: None,
            show_rapids: true,
            cu: CamUi::default(),
            d3: false,
            cam3: crate::view3d::Cam3::default(),
            half3: false,
            paths3d: true,
            mesh3: None,
            sim_mesh3: None,
            seg3: 128,
        };
        if let Some(a) = crate::uikit::start_datei(".dcam", "drehen") {
            app.open_path(a);
        }
        app.committed = app.snapshot();
        crate::update::cleanup();
        if app.upd.auto_check {
            crate::update::check(app.upd_state.clone(), app.upd_neu.clone());
        }
        if let Ok(v) = std::env::var("DREHCAM_DEMO") {
            for part in v.split(',') {
                match part {
                    "sim" => app.mode = Mode::Sim,
                    "3d" => app.d3 = true,
                    "half" => app.half3 = true,
                    x if x.starts_with("simat") => {
                        app.mode = Mode::Sim;
                        app.start_sim(app.setup);
                        if let Some(s) = app.sim.as_mut() {
                            let f: f64 = x[5..].parse().unwrap_or(1.0);
                            s.t = s.prog.total * f;
                        }
                    }
                    "auto" => app.auto_oeffnen(),
                    "autog" => app.auto_demo(&cc.egui_ctx, true),
                    "machine" => app.mode = Mode::Maschine,
                    "s2" => app.setup = 2,
                    "lib" => app.lib_open = true,
                    "toolsketch" => app.edit_tool_in_sketch(1),
                    "upd" => app.search_updates(),
                    "mach" => app.mach_open = true,
                    "sketch" => app.sk_mode = true,
                    "newsketch" => {
                        app.p.sketch = Some(Sketch::default());
                        app.p.base = Profile::default();
                        app.sk_mode = true;
                        app.sk_tool = SkTool::Linie;
                        app.view.c = P::new(-30.0, 10.0);
                        app.view.s = 8.0;
                        app.view.fitted = true;
                    }
                    "futter" => app.futter_open = true,
                    "toolwin" => app.cu.tool_win = true,
                    "stech" => app.start_stech_rough(false),
"updnote" | "updload" => {
                        let rel = crate::update::Release { version: "0.9.0".into(), notes: "**Beispiel** (25.12.2026)\n\n### Fräsen\n- Neue Funktion, mit einer etwas längeren Beschreibung über zwei Zeilen\n- Kleine Verbesserung".into(), url: "x".into(), ..Default::default() };
                        app.upd_notes = part == "updnote";
                        app.upd_state = std::sync::Arc::new(std::sync::Mutex::new(if part == "updnote" { crate::update::State::Available(rel) } else { crate::update::State::Downloading(rel, 0.42) }));
                    }
                    "gew" => {
                        app.sel_op = app.p.ops.iter().position(|o| o.thread.is_some() && o.setup == app.setup);
                        app.dialog = app.sel_op;
                        app.dlg_tab = DlgTab::Gewinde;
                    }
                    "partwin" => app.cu.part_win = true,
                    "msgs" => app.cu.msg_open = true,
                    "fly" => {
                        app.cu.fun = cam_ui::Fun::Gewinde;
                        app.cu.fly = Some(cam_ui::Fun::Gewinde);
                        app.cu.pick = cam_ui::Pick::Schritt(LOpKind::GewindeAussen);
                    }
                    x if x.starts_with("dlg") => {
                        app.dialog = x[3..].parse().ok();
                        app.sel_op = app.dialog;
                    }
                    x if x.starts_with("tab") => {
                        app.dlg_tab = match &x[3..] {
                            "s" => DlgTab::Schnittdaten,
                            "b" => DlgTab::Bereich,
                            "g" => DlgTab::Gewinde,
                            _ => DlgTab::Werkzeug,
                        }
                    }
                    x if x.starts_with("sel") && !x.starts_with("self") => app.sel_op = x[3..].parse().ok(),
                    x if x.starts_with("libsel") => app.lib_sel = x[6..].parse().unwrap_or(0),
                    x if x.starts_with("ltab") => app.lib_tab = x[4..].parse().unwrap_or(1),
                    x if x.starts_with("icode=") => {
                        let i = app.lib_sel.min(app.p.tools.len() - 1);
                        let r = app.p.tools[i].apply_insert_code(&x[6..].replace('_', " "));
                        app.lib_msg = Some(match r { Ok(m) => (true, m), Err(e) => (false, e) });
                        app.lib_sel = i;
                        app.lib_code = (app.p.tools[i].insert_code.clone(), app.p.tools[i].holder_code.clone(), format!("#{}", i));
                    }
                    x if x.starts_with("hcode=") => {
                        let i = app.lib_sel.min(app.p.tools.len() - 1);
                        let r = app.p.tools[i].apply_holder_code(&x[6..].replace('_', " "));
                        app.lib_msg = Some(match r { Ok(m) => (true, m), Err(e) => (false, e) });
                        app.lib_sel = i;
                        app.lib_code = (app.p.tools[i].insert_code.clone(), app.p.tools[i].holder_code.clone(), format!("#{}", i));
                    }
                    x if x.starts_with("t=") => {
                        if let Ok(f) = x[2..].parse::<f64>() {
                            app.refresh();
                            app.start_sim(app.setup);
                            if let Some(s) = app.sim.as_mut() {
                                s.t = s.prog.total * f;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        app
    }

    // ------------------------------------------------------------- Rückgängig

    fn snapshot(&self) -> String {
        serde_json::to_string(&self.p).unwrap_or_default()
    }

    fn restore(&mut self, s: &str) {
        if let Ok(mut p) = serde_json::from_str::<LProject>(s) {
            p.base.rebuild();
            self.p = p;
            self.committed = s.to_string();
            self.sim = None;
            self.sk_popup = None;
            self.sk_drag = None;
            if self.sel_op.map_or(false, |i| i >= self.p.ops.len()) {
                self.sel_op = None;
                self.dialog = None;
            }
            if let SkSel::Punkt(_) | SkSel::Kante(_) | SkSel::Mass(_) = self.sk_sel {
                self.sk_sel = SkSel::Nichts;
            }
        }
    }

    fn do_undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let cur = self.snapshot();
            self.redo.push(cur);
            self.restore(&s);
            self.status = "Rückgängig".into();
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

    /// Änderungen am Projekt als Rückgängig-Schritt merken (wenn nichts mehr gezogen/getippt wird)
    fn track_changes(&mut self, ctx: &egui::Context) {
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input();
        if busy {
            return;
        }
        let now = self.snapshot();
        if now != self.committed {
            let old = std::mem::replace(&mut self.committed, now);
            self.undo.push(old);
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    // ------------------------------------------------------------- Dateien

    fn fail(&mut self, title: &str, msg: String) {
        self.status = format!("{}: {}", title, msg);
        self.error = Some((title.to_string(), msg));
    }

    pub fn open_path(&mut self, path: PathBuf) {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        self.last_dir = path.parent().map(|x| x.to_path_buf());
        let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let fname = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        match ext.as_str() {
            "step" | "stp" | "p21" => match std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).to_string()) {
                Ok(text) => match crate::step::import_step(&text) {
                    Ok(r) => {
                        self.set_profile(r.profile, name);
                        self.gew_frage = (!r.gewinde.is_empty()).then(|| r.gewinde.into_iter().map(|g| (g, true)).collect());
                        self.status = format!(
                            "{} – {}{}",
                            fname,
                            r.info,
                            if r.ignored_faces > 0 { format!(" · {} nicht rotationssymmetrische Flächen ignoriert (Schlüsselflächen, Querbohrungen …)", r.ignored_faces) } else { String::new() }
                        );
                    }
                    Err(e) => self.fail("STEP-Import", format!("{}\n\nDatei: {}\n\nWenn das Teil ein Drehteil ist, schick mir die Datei – dann passe ich den Import an.", e, fname)),
                },
                Err(e) => self.fail("Datei nicht lesbar", e.to_string()),
            },
            "dxf" => match std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).to_string()) {
                Ok(text) => match crate::profile::profile_from_dxf(&text) {
                    Ok(p) => {
                        let g = crate::gewinde::finden(&p);
                        self.set_profile(p, name);
                        self.gew_frage = (!g.is_empty()).then(|| g.into_iter().map(|g| (g, true)).collect());
                        self.status = "DXF-Profil geladen (X der Zeichnung = Drehachse Z, Y = Radius)".into();
                    }
                    Err(e) => self.fail("DXF-Import", e),
                },
                Err(e) => self.fail("Datei nicht lesbar", e.to_string()),
            },
            "dcam" => match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<LProject>(&s).map_err(|e| e.to_string())) {
                Ok(mut p) => {
                    p.base.rebuild();
                    // alte Dateien: im Gewinde eingebauter Freistich -> eigener Schritt
                    let mut i = 0;
                    while i < p.ops.len() {
                        let internal = p.ops[i].kind == LOpKind::GewindeInnen;
                        let conv = match p.ops[i].thread.as_mut() {
                            Some(t) if t.relief => {
                                if t.relief_kind != ReliefKind::Eigen {
                                    relief_defaults(t, internal);
                                }
                                t.relief = false;
                                let (a, b) = relief_range(t);
                                Some(ReliefOp {
                                    internal,
                                    surf_r: t.surf_r,
                                    surf_z1: t.surf_z1.min(t.surf_z2),
                                    surf_z2: t.surf_z1.max(t.surf_z2),
                                    z_shoulder: b,
                                    dir: (a - b).signum(),
                                    kind: t.relief_kind,
                                    pitch: t.pitch,
                                    d: t.relief_d,
                                    w: t.relief_w,
                                    r: t.relief_r,
                                    angle: t.relief_angle,
                                })
                            }
                            _ => None,
                        };
                        if let Some(rl) = conv {
                            let k = if internal { LToolKind::Innen } else { LToolKind::Aussen };
                            let tid = p.tools.iter().filter(|t| t.kind == k).max_by(|a, b| a.plunge().partial_cmp(&b.plunge()).unwrap()).map(|t| t.id).unwrap_or(1);
                            let mut op = LOp::new(LOpKind::Freistich, p.ops[i].setup, tid);
                            op.name = format!("Freistich {}", if internal { "C" } else { "A" });
                            op.relief = Some(rl);
                            p.ops.insert(i, op);
                            i += 1;
                        }
                        i += 1;
                    }
                    p.machine = self.machine.clone();
                    self.p = p;
                    self.sel_op = None;
                    self.dialog = None;
                    self.sel_face = None;
                    self.view.fitted = false;
                    self.sim = None;
                    self.sk_mode = false;
                    self.status = format!("Projekt geladen: {}", path.display());
                    self.proj_path = Some(path.clone());
                    self.autosaved = self.snapshot();
                }
                Err(e) => self.fail("Projekt nicht lesbar", e),
            },
            "nc" | "gcode" | "ngc" | "tap" | "txt" => {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    self.load_machine(name, &s);
                    self.mode = Mode::Maschine;
                }
            }
            _ => self.fail("Unbekannter Dateityp", path.display().to_string()),
        }
    }

    fn set_profile(&mut self, prof: Profile, name: String) {
        self.p.base = prof;
        self.p.sketch = None;
        self.p.gewinde.clear();
        self.gew_frage = None;
        self.p.ops.clear();
        self.p.name = name;
        self.p.flipped = false;
        self.p.split = self.p.length();
        let dmax = self.p.base.bbox().max.y * 2.0;
        self.p.stock.diameter = suggest_bar(dmax);
        self.p.stock.bore = 0.0;
        self.sel_op = None;
        self.dialog = None;
        self.sel_face = None;
        self.view.fitted = false;
        self.sim = None;
        self.sk_mode = false;
    }

    fn pick(&mut self, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new();
        for (n, e) in filters {
            d = d.add_filter(*n, &crate::uikit::endungen(e));
        }
        d = d.add_filter("Alle Dateien", &["*"]);
        if let Some(dir) = &self.last_dir {
            d = d.set_directory(dir);
        }
        d.pick_file()
    }

    fn save_as(&mut self, filter: (&str, &[&str]), name: String) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new().add_filter(filter.0, filter.1).set_file_name(name);
        if let Some(dir) = &self.last_dir {
            d = d.set_directory(dir);
        }
        d.save_file()
    }

    /// Drehteil, Projekt oder G-Code: alles Lesbare auf einmal zu sehen
    fn open_step_dialog(&mut self) {
        if let Some(p) = self.pick(&[
            ("Alle lesbaren Dateien", crate::uikit::DREH_ALLES),
            ("Drehteil (STEP, DXF)", crate::uikit::DREH_TEIL),
            ("Chiply-Drehprojekt", &["dcam"]),
            ("G-Code", &["nc", "gcode", "ngc", "tap", "txt"]),
        ]) {
            self.open_path(p);
        }
    }

    fn export_gcode(&mut self, setup: u8) {
        self.refresh();
        let Some(pv) = &self.prev[(setup - 1) as usize] else { return };
        if !pv.errors.is_empty() {
            let e = pv.errors.join("\n");
            self.fail("G-Code nicht erzeugt", format!("Aufspannung {} hat Fehler:\n{}", setup, e));
            return;
        }
        let code = pv.code_machine.clone();
        if let Some(path) = self.save_as(("G-Code", &["nc", "gcode", "ngc", "tap"]), format!("{}_A{}.nc", self.p.name, setup)) {
            match std::fs::write(&path, code) {
                Ok(_) => self.status = format!("G-Code gespeichert: {}", path.display()),
                Err(e) => self.fail("Speichern fehlgeschlagen", e.to_string()),
            }
        }
    }

    fn load_machine(&mut self, name: String, code: &str) {
        let sp = sim::parse(code, self.p.machine.rapid, P::new(5.0, self.p.stock.diameter / 2.0 + 5.0));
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
        self.mprog = Some((name, lines, sp));
        self.mach_src = code.lines().map(|l| l.to_string()).collect();
    }

    // ------------------------------------------------------------- Berechnung

    fn refresh(&mut self) {
        let key = serde_json::to_string(&(&self.p.ops, &self.p.tools, &self.p.stock, self.p.split, self.p.flipped, &self.p.settings, &self.p.base.segs, &self.p.chuck, self.p.stickout, &self.p.machine, (self.p.mat.vc, self.p.mat.f, self.p.edge_break, &self.p.ignored, &self.p.material))).unwrap_or_default();
        if key == self.prev_key {
            return;
        }
        self.prev_key = key;
        for s in [1u8, 2u8] {
            let prog = generate(&self.p, s);
            let code = write_gcode(&prog, &self.p.name);
            let mut segs = Vec::new();
            let mut pos = P::new(self.p.stock.face1 + 3.0, self.p.stock.diameter / 2.0 + 3.0);
            let mut op = None;
            for m in &prog.moves {
                match m {
                    LMv::Rapid(q) => {
                        segs.push((pos, *q, true, op));
                        pos = *q;
                    }
                    LMv::Feed(q, _) | LMv::Thread(q, _) => {
                        segs.push((pos, *q, false, op));
                        pos = *q;
                    }
                    LMv::OpStart(i) => op = Some(*i),
                    _ => {}
                }
            }
            // zusammenhängende Vorschubwege eines Drehmeißels -> Linie, die die runde Schneide schneidet
            let mut cuts: Vec<(Vec<P>, usize)> = Vec::new();
            let mut run: Vec<P> = Vec::new();
            for (k, (a, b, rapid, o)) in segs.iter().enumerate() {
                let Some(oi) = *o else { continue };
                let Some(t) = self.p.ops.get(oi).and_then(|q| self.p.tool(q.tool_id)).filter(|t| round_nose(t)) else { continue };
                if !*rapid {
                    if run.is_empty() {
                        run.push(*a);
                    }
                    run.push(*b);
                }
                let ends = segs.get(k + 1).map_or(true, |n| n.2 || n.3 != *o);
                if ends && run.len() > 1 {
                    cuts.push((cut_line(t, &run), oi));
                    run.clear();
                }
            }
            let sp = sim::parse(&code, self.p.machine.rapid, pos);
            let code_machine = write_gcode_ex(&prog, &self.p.name, Some(&self.p.machine));
            let warnings: Vec<String> = prog.warnings.into_iter().filter(|w| !self.p.ignored.contains(w)).collect();
            self.prev[(s - 1) as usize] = Some(Preview { leftover: prog.leftover.clone(), cuts, segs, code, code_machine, warnings, errors: prog.errors, time: sp.total, power: prog.op_power.clone(), passes: prog.passes.clone(), vals: prog.vals.clone() });
        }
    }

    fn start_sim(&mut self, setup: u8) {
        self.refresh();
        let Some(pv) = &self.prev[(setup - 1) as usize] else { return };
        let r_out = self.p.stock.diameter / 2.0;
        let start = P::new(self.p.stock.face1 + 3.0, r_out + 3.0);
        let prog = sim::parse(&pv.code, self.p.machine.rapid, start);
        let l = self.p.length();
        let face = if setup == 1 { self.p.stock.face1 } else { self.p.stock.face2 };
        let mut z_left = if setup == 1 { self.p.stock.face1 - self.p.stock_len() } else { -l - 2.0 };
        if let Some(j) = self.p.jaw_z(setup) {
            z_left = z_left.max(j - 2.0);
        }
        let (z0, z1) = (z_left, face.max(0.0) + 2.0);
        let mut grid = StockGrid::new(z0, z1, self.p.stock.bore / 2.0, r_out);
        for j in 0..grid.nr {
            for i in 0..grid.nz {
                let z = grid.z0 + (i as f64 + 0.5) * grid.cell;
                if z > face {
                    grid.cells[j * grid.nz + i] = 0;
                }
            }
        }
        let prof = self.p.machine_profile(setup);
        let idx = EdgeIndex::new(&prof.loops, 1.0);
        if setup == 2 {
            let zl = self.p.z_split(2);
            for j in 0..grid.nr {
                for i in 0..grid.nz {
                    let z = grid.z0 + (i as f64 + 0.5) * grid.cell;
                    let r = (j as f64 + 0.5) * grid.cell;
                    if z < zl && !idx.inside(P::new(z, r)) {
                        grid.cells[j * grid.nz + i] = 0;
                    }
                }
            }
        }
        let mask = grid.part_mask(&|q| idx.inside(q));
        let speed = self.sim.as_ref().map(|s| s.speed).unwrap_or(5.0);
        // Leistungsabschätzung: Programm einmal auf einem Höhenfeld (genau, ohne Raster) abtragen
        let mut coarse = sim::RadField::new(z0, z1, self.p.stock.bore / 2.0, r_out, face);
        if setup == 2 {
            // links der Trennlinie ist das in Aufspannung 1 fertige Teil
            let zl = self.p.z_split(2);
            for i in 0..coarse.outer.len() {
                let z = coarse.z(i);
                if z < zl {
                    let mut ro = 0.0;
                    let mut r = r_out;
                    while r > 0.0 {
                        if idx.inside(P::new(z, r)) {
                            ro = r;
                            break;
                        }
                        r -= 0.05;
                    }
                    let mut ri = ro;
                    let mut r = 0.0;
                    while r < ro {
                        if idx.inside(P::new(z, r)) {
                            ri = r;
                            break;
                        }
                        r += 0.05;
                    }
                    coarse.outer[i] = ro;
                    coarse.inner[i] = ri.min(ro);
                }
            }
        }
        let vcum = coarse.removal_profile(&prog, &self.p.tools);
        let kc = material_kc(&self.p.mat);
        let eta = self.p.machine.eta;
        let mut p_max: f64 = 0.0;
        let mut tt = 0.0;
        while tt < prog.total {
            p_max = p_max.max(sim::power_at(&prog, &vcum, tt, 1.0, kc, eta));
            tt += 0.25;
        }
        self.sim = Some(SimState { setup, prog, grid, mask, tex: None, t: 0.0, playing: false, speed, last: Instant::now(), vcum, p_max });
    }

    /// Werkzeug für Freistiche: Drehmeißel mit dem steilsten Abtauchwinkel bzw. Bohrstange
    fn relief_tool(&self, internal: bool) -> u32 {
        let k = if internal { LToolKind::Innen } else { LToolKind::Aussen };
        self.p
            .tools
            .iter()
            .filter(|t| t.kind == k)
            .max_by(|a, b| a.plunge().partial_cmp(&b.plunge()).unwrap())
            .or(self.p.tools.first())
            .map(|t| t.id)
            .unwrap_or(1)
    }

    /// Neuer Schritt „Freistich“ für ein vorhandenes Gewinde (vor dem Gewinde eingefügt)
    /// Freistich vor das Schlichten derselben Seite setzen – dann wird er beim Schlichten mitgenommen
    fn relief_pos(&self, setup: u8, internal: bool, pos: usize) -> usize {
        let fin = if internal { LOpKind::SchlichtenInnen } else { LOpKind::SchlichtenAussen };
        self.p.ops.iter().position(|o| o.enabled && o.setup == setup && o.kind == fin).map_or(pos, |f| f.min(pos))
    }

    fn add_relief_for_thread(&mut self, oi: usize) {
        let Some(t) = self.p.ops[oi].thread.clone() else { return };
        let internal = self.p.ops[oi].kind == LOpKind::GewindeInnen;
        let setup = self.p.ops[oi].setup;
        let mut rl = ReliefOp { internal, surf_r: t.surf_r, surf_z1: t.surf_z1, surf_z2: t.surf_z2, pitch: t.pitch, kind: if internal { ReliefKind::C } else { ReliefKind::A }, ..Default::default() };
        rl.apply_defaults();
        let away = (t.z_b - t.z_a).signum();
        let end = if away > 0.0 { t.surf_z1.max(t.surf_z2) } else { t.surf_z1.min(t.surf_z2) };
        let mut zs = t.z_b + away * rl.w;
        if (zs - end) * away > 0.0 {
            zs = end;
        }
        rl.z_shoulder = zs;
        rl.dir = -away;
        let mut op = LOp::new(LOpKind::Freistich, setup, self.relief_tool(internal));
        op.name = format!("Freistich {}", if internal { "C" } else { "A" });
        op.relief = Some(rl);
        let oi = self.relief_pos(setup, internal, oi);
        self.p.ops.insert(oi, op);
        self.sel_op = Some(oi);
        self.dlg_tab = DlgTab::Gewinde;
        self.status = "Freistich als eigener Schritt angelegt – das Gewinde läuft automatisch hinein".into();
    }

    /// Freistich auf der gewählten Fläche anlegen
    fn add_relief_on_face(&mut self) {
        let Some((r, z1, z2)) = self.sel_face else {
            self.fail("Freistich", "Zuerst die zylindrische Fläche anklicken (wird orange), an deren Ende der Freistich sitzen soll.".into());
            return;
        };
        let base = self.p.effective_with(false).0;
        let zm = (z1 + z2) / 2.0;
        // innen, wenn das Material über der Fläche liegt
        let internal = base.inside(P::new(zm, r + 0.05)) && !base.inside(P::new(zm, r - 0.05));
        let r_at = |z: f64| -> Option<f64> {
            let mut best: Option<f64> = None;
            for k in 0..200 {
                let rr = k as f64 * 0.5;
                if base.inside(P::new(z, rr)) {
                    best = Some(rr);
                }
            }
            best
        };
        // Bundseite: dort, wo der Nachbar-Ø größer (außen) bzw. kleiner (innen) ist
        let lo_sh = r_at(z1.min(z2) - 0.3).map_or(false, |x| if internal { x < r - 0.3 } else { x > r + 0.3 });
        let hi_sh = r_at(z1.max(z2) + 0.3).map_or(false, |x| if internal { x < r - 0.3 } else { x > r + 0.3 });
        let (zl, zh) = (z1.min(z2), z1.max(z2));
        let m_lo = self.p.to_machine(self.setup, zl);
        let m_hi = self.p.to_machine(self.setup, zh);
        let chuck_side = if m_lo < m_hi { zl } else { zh };
        let z_sh = match (lo_sh, hi_sh) {
            (true, false) => zl,
            (false, true) => zh,
            _ => chuck_side,
        };
        let other = if z_sh == zl { zh } else { zl };
        // Steigung: vorhandenes Gewinde auf dieser Fläche, sonst Regelgewinde zum Ø
        let d = 2.0 * r;
        let pitch = self
            .p
            .ops
            .iter()
            .filter_map(|o| o.thread.as_ref())
            .find(|t| (t.surf_r - r).abs() < 0.05)
            .map(|t| t.pitch)
            .unwrap_or_else(|| {
                THREADS
                    .iter()
                    .filter(|t| !t.0.contains('x'))
                    .min_by(|a, b| {
                        let ea = if internal { (a.1 - 1.0825 * a.2 - d).abs() } else { (a.1 - d).abs() };
                        let eb = if internal { (b.1 - 1.0825 * b.2 - d).abs() } else { (b.1 - d).abs() };
                        ea.partial_cmp(&eb).unwrap()
                    })
                    .map(|t| t.2)
                    .unwrap_or(1.5)
            });
        let mut rl = ReliefOp { internal, surf_r: r, surf_z1: zl, surf_z2: zh, z_shoulder: z_sh, dir: (other - z_sh).signum(), pitch, kind: if internal { ReliefKind::C } else { ReliefKind::A }, ..Default::default() };
        rl.apply_defaults();
        let mut op = LOp::new(LOpKind::Freistich, self.setup, self.relief_tool(internal));
        op.name = format!("Freistich {}", if internal { "C" } else { "A" });
        op.relief = Some(rl);
        // vor einem Gewinde auf dieser Fläche einsortieren, sonst ans Ende der Aufspannung
        let pos = self.p.ops.iter().position(|o| o.thread.as_ref().map_or(false, |t| (t.surf_r - r).abs() < 0.05)).unwrap_or(self.p.ops.len());
        let pos = self.relief_pos(self.setup, internal, pos);
        self.p.ops.insert(pos, op);
        self.sel_op = Some(pos);
        self.dlg_tab = DlgTab::Gewinde;
        self.sel_face = None;
    }

    fn add_op(&mut self, kind: LOpKind) {
        if kind == LOpKind::Freistich {
            self.add_relief_on_face();
            return;
        }
        let want = kind.default_tool_kind();
        let act = self.cu.act_tool.and_then(|id| self.p.tool(id)).filter(|t| t.kind == want);
        let tool_id = act.or(self.p.tools.iter().find(|t| t.kind == want)).or(self.p.tools.first()).map(|t| t.id).unwrap_or(1);
        let mut op = LOp::new(kind, self.setup, tool_id);
        if kind == LOpKind::Einstechen {
            if let Some(face) = self.sel_face {
                // Fläche gewählt -> Einstich von Hand auf dieser Fläche
                let w = self.p.tool(tool_id).map(|t| t.width).unwrap_or(2.0);
                op.groove = Some(default_groove(Some(face), w, &self.p.ref_faces()));
                op.name = "Einstich".into();
                self.dlg_tab = DlgTab::Bereich;
            }
        }
        if kind == LOpKind::Bohren {
            op.depth = 0.0; // automatisch aus der Bohrung im Teil
        }
        if matches!(kind, LOpKind::GewindeAussen | LOpKind::GewindeInnen) {
            let Some((r, z1, z2)) = self.sel_face else {
                self.fail("Gewinde", "Zuerst eine zylindrische Fläche im Profil anklicken (sie wird orange), dann „Gewinde“ wählen.".into());
                return;
            };
            let internal = kind == LOpKind::GewindeInnen;
            let d = 2.0 * r;
            let (m1, m2) = (self.p.to_machine(self.setup, z1), self.p.to_machine(self.setup, z2));
            let (za, zb) = if m1 > m2 { (z1, z2) } else { (z2, z1) };
            let guess = THREADS
                .iter()
                .filter(|t| !t.0.contains('x'))
                .min_by(|a, b| {
                    let ea = if internal { (a.1 - 1.0825 * a.2 - d).abs().min((a.1 - a.2 - d).abs()) } else { (a.1 - d).abs() };
                    let eb = if internal { (b.1 - 1.0825 * b.2 - d).abs().min((b.1 - b.2 - d).abs()) } else { (b.1 - d).abs() };
                    ea.partial_cmp(&eb).unwrap()
                })
                .copied()
                .unwrap_or(("M10", 10.0, 1.5));
            let h = 0.6134 * guess.2;
            let mut th = ThreadOp {
                name: guess.0.into(),
                major: guess.1,
                pitch: guess.2,
                angle: 60.0,
                right_hand: true,
                z_a: za,
                z_b: zb,
                surf_r: r,
                surf_z1: z1.min(z2),
                surf_z2: z1.max(z2),
                passes: ((h / 0.12).ceil() as u32).clamp(3, 30),
                spring: 1,
                flank: true,
                relief: false,
                relief_d: 0.0,
                relief_w: 0.0,
                relief_r: 0.0,
                run_in: (2.0 * guess.2 + 2.0).max(4.0),
                relief_kind: if internal { ReliefKind::C } else { ReliefKind::A },
                relief_angle: 30.0,
                tpi: 0.0,
                starts: 1,
                depth: 0.0,
                taper: 0.0, run_out: -1.0,
            };
            // passt der Flächen-Ø zu keinem Normgewinde (z. B. Ø27,5) → eigenes Gewinde mit diesem Ø
            if !internal && (guess.1 - d).abs() > 0.3 {
                th.name = CUSTOM_THREAD.into();
                th.major = (d * 100.0).round() / 100.0;
            }
            // aus dem Modell erkanntes Gewinde auf dieser Fläche: genau dieses
            let erkannt = self.p.gewinde.iter().find(|g| g.innen == internal && (g.glatt - d).abs() < 0.06 && g.z1 < z1.max(z2) - 0.1 && g.z2 > z1.min(z2) + 0.1).cloned();
            if let Some(g) = &erkannt {
                th.name = g.norm().filter(|n| THREADS.iter().any(|t| t.0 == n)).unwrap_or(CUSTOM_THREAD.into());
                (th.major, th.pitch, th.angle, th.starts, th.right_hand) = (if g.norm().is_some() { g.d.round() } else { g.d }, g.steigung, g.winkel, g.gaenge, !g.links);
                if g.norm().is_none() {
                    th.depth = g.tiefe;
                }
                (th.z_a, th.z_b) = if m1 > m2 && z1 > z2 || m1 <= m2 && z2 > z1 { (g.z2, g.z1) } else { (g.z1, g.z2) };
                th.passes = ((g.tiefe / 0.12).ceil() as u32).clamp(3, 30);
                th.run_in = (2.0 * g.steigung + 2.0).max(4.0);
            }
            relief_defaults(&mut th, internal);
            op.name = format!("{} {}", kind.label(), if let Some(g) = &erkannt { g.name() } else if th.name == CUSTOM_THREAD { "eigen".to_string() } else { guess.0.to_string() });
            op.thread = Some(th);
        }
        // Abstechen bleibt der letzte Schritt der Aufspannung
        let last = self.p.ops.iter().rposition(|o| o.setup == self.setup).filter(|&k| self.p.ops[k].kind == LOpKind::Abstechen && kind != LOpKind::Pause && kind != LOpKind::Abstechen);
        // Schruppen gehört vor das Schlichten derselben Aufspannung
        let before = (kind == LOpKind::SchruppenAussen).then(|| self.p.ops.iter().position(|o| o.setup == self.setup && o.kind == LOpKind::SchlichtenAussen)).flatten();
        let i = before.or(last).unwrap_or(self.p.ops.len());
        self.p.ops.insert(i, op);
        self.sel_op = Some(i);
        self.dialog = None;
        let manual_groove = self.p.ops[i].groove.is_some();
        self.dlg_tab = if matches!(kind, LOpKind::GewindeAussen | LOpKind::GewindeInnen | LOpKind::Freistich) {
            DlgTab::Gewinde
        } else if manual_groove || kind == LOpKind::Abstechen {
            DlgTab::Bereich
        } else {
            DlgTab::Werkzeug
        };
    }

    // ------------------------------------------------------------- Skizze

    fn sketch_rebuild(&mut self) {
        if self.sk_free() {
            return; // Werkzeugform / Fräs-Skizze: Drehteil bleibt unverändert
        }
        if let Some(sk) = &self.p.sketch {
            match sk.to_profile() {
                Ok(pr) => {
                    self.p.base = pr;
                    let l = self.p.length();
                    if self.p.split > l || self.p.split <= 0.0 || self.p.ops.is_empty() {
                        self.p.split = l;
                    }
                    let dmax = self.p.base.bbox().max.y * 2.0;
                    if self.p.stock.diameter < dmax {
                        self.p.stock.diameter = suggest_bar(dmax);
                    }
                }
                Err(_) => {
                    self.p.base = Profile::default();
                }
            }
        }
    }

    /// Freie Skizze ohne Drehachse (Werkzeugform oder Fräs-Skizze)
    fn sk_free(&self) -> bool {
        self.sk_tool_target.is_some() || self.sk_mill
    }

    /// Fräs-Skizze öffnen (aus dem Fräsbereich)
    pub fn begin_mill_sketch(&mut self, sk: Option<Sketch>) {
        if self.sk_tool_target.is_some() {
            self.leave_tool_sketch(false);
        }
        if self.sk_mill {
            return;
        }
        self.sk_stash = Some(self.p.sketch.take());
        let mut sk = sk.unwrap_or_default();
        sk.frei = true;
        let voll = !sk.edges.is_empty() || !sk.cons.is_empty();
        self.p.sketch = Some(sk);
        self.sk_mill = true;
        self.sk_mode = true;
        self.mode = Mode::Cam;
        self.sk_tool = if voll { SkTool::Auswahl } else { SkTool::Linie };
        self.sk_sel = SkSel::Nichts;
        self.sk_multi.clear();
        self.sk_last = None;
        self.sk_first = None;
        self.sk_popup = None;
        self.view.fitted = false;
        self.sk_undo = Some((std::mem::take(&mut self.undo), std::mem::take(&mut self.redo)));
        self.committed = self.snapshot();
        self.status = "Skizze: Linien, Bögen, Kreise, Rechtecke zeichnen und bemaßen. Der Nullpunkt ist der Werkstücknullpunkt (X/Y).".into();
    }

    /// Offene Skizze beiseitelegen, weil ein anderer Tab gezeigt wird. Bei einer Fräs-Skizze kommt sie als Wert zurück,
    /// eine Dreh-Skizze bleibt im Projekt liegen. Err = lässt sich nicht verlassen (Werkzeugform nicht geschlossen).
    pub fn skizze_parken(&mut self) -> Result<Option<Sketch>, ()> {
        if !self.sk_mode {
            return Ok(None);
        }
        if self.sk_tool_target.is_some() {
            self.finish_any_sketch();
            return if self.sk_mode { Err(()) } else { Ok(None) };
        }
        let raus = if self.sk_mill {
            let sk = self.p.sketch.clone();
            self.leave_mill_sketch(false);
            self.mill_result = None;
            sk
        } else {
            self.sk_mode = false;
            None
        };
        self.sk_popup = None;
        self.sk_last = None;
        self.sk_first = None;
        self.sk_sel = SkSel::Nichts;
        self.sk_multi.clear();
        Ok(raus)
    }

    pub fn ist_fraes_skizze(&self) -> bool {
        self.sk_mode && self.sk_mill
    }

    pub fn ist_werkzeug_skizze(&self) -> bool {
        self.sk_mode && self.sk_tool_target.is_some()
    }

    pub fn finish_mill_sketch(&mut self) {
        self.leave_mill_sketch(true);
    }

    /// Skizzen-Editor offen (Drehprofil, Fräs-Skizze oder Werkzeugform)
    pub fn in_sketch(&self) -> bool {
        self.sk_mode
    }

    /// Welche Skizze gerade bearbeitet wird (für die Kopfzeile der Skizzen-Seite)
    pub fn sketch_kind(&self) -> &'static str {
        if self.sk_tool_target.is_some() {
            "Werkzeugform"
        } else if self.sk_mill {
            "Fräs-Skizze"
        } else {
            "Drehprofil"
        }
    }

    /// Offene Skizze übernehmen (beim Wechsel über die linke Leiste)
    pub fn finish_any_sketch(&mut self) {
        if self.sk_mode {
            self.sketch_finish();
        }
    }

    /// Neue leere Dreh-Skizze (Halbprofil mit Drehachse)
    pub fn new_lathe_sketch(&mut self) {
        self.p.sketch = Some(Sketch::default());
        self.p.base = Profile::default();
        self.p.ops.clear();
        self.p.flipped = false;
        self.p.name = "Skizze".into();
        self.sk_mode = true;
        self.sk_tool = SkTool::Linie;
        self.view.fitted = false;
        self.mode = Mode::Cam;
    }

    /// Vorhandene Skizze bzw. das geladene Profil weiterbearbeiten
    pub fn edit_lathe_sketch(&mut self) -> bool {
        if self.p.sketch.is_none() && !self.p.base.loops.is_empty() {
            self.profile_to_sketch();
        }
        if self.p.sketch.is_some() {
            self.sk_mode = true;
            self.sk_tool = SkTool::Auswahl;
            self.mode = Mode::Cam;
            self.view.fitted = false;
            true
        } else {
            false
        }
    }

    pub fn has_part(&self) -> bool {
        self.p.sketch.is_some() || !self.p.base.loops.is_empty()
    }

    /// DXF-Halbprofil laden und als Skizze öffnen
    pub fn open_dxf_as_sketch(&mut self) {
        if let Some(p) = self.pick(&[("Drehteil (STEP, DXF)", crate::uikit::DREH_TEIL)]) {
            self.open_path(p);
            if !self.p.base.loops.is_empty() {
                self.profile_to_sketch();
                self.view.fitted = false;
            }
        }
    }

    /// Werkzeugform zeichnen (Reiter „Werkzeug erstellen“)
    pub fn new_tool_by_sketch(&mut self, base: Option<usize>) {
        let idx = match base {
            Some(i) if i < self.p.tools.len() => i,
            _ => {
                let mut t = self.p.tools.get(self.lib_sel).cloned().unwrap_or_default();
                t.id = self.p.tools.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                t.name = "Eigenes Werkzeug".into();
                t.custom.clear();
                self.p.tools.push(t);
                self.p.tools.len() - 1
            }
        };
        self.edit_tool_in_sketch(idx);
    }

    /// Aktuelles Projekt für die Sicherung (Dateiname, Inhalt, Pfad)
    pub fn backup_entry(&self) -> Option<(String, Vec<u8>, Option<PathBuf>)> {
        // das leere Beispielteil vom Programmstart ist nichts wert
        if self.p.name == "Skizze" && self.p.ops.is_empty() && self.undo.is_empty() && self.proj_path.is_none() {
            return None;
        }
        if self.p.ops.is_empty() && self.p.base.segs.is_empty() && self.p.sketch.is_none() {
            return None;
        }
        let name = self.proj_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| format!("{}.dcam", if self.p.name.is_empty() { "drehteil" } else { &self.p.name }));
        Some((name, self.snapshot().into_bytes(), self.proj_path.clone()))
    }

    /// Werkzeugliste als Standard für neue Projekte speichern (passiert automatisch bei Änderungen)
    fn save_tool_library(&mut self) {
        if let Some(dir) = config_path() {
            let _ = std::fs::create_dir_all(&dir);
            if let Err(e) = std::fs::write(dir.join("drehwerkzeuge.json"), serde_json::to_string_pretty(&self.p.tools).unwrap_or_default()) {
                self.status = format!("Werkzeugliste nicht gespeichert: {}", e);
            }
        }
    }

    pub fn lib_selected(&self) -> usize {
        self.lib_sel
    }

    pub fn status_text(&self) -> &str {
        &self.status
    }

    fn leave_mill_sketch(&mut self, apply: bool) {
        if !self.sk_mill {
            return;
        }
        if let Some(sk) = self.p.sketch.as_mut() {
            sk.cleanup();
        }
        let sk = self.p.sketch.take();
        self.mill_result = Some(if apply { sk } else { None });
        self.p.sketch = self.sk_stash.take().unwrap_or(None);
        self.sk_mill = false;
        self.sk_mode = false;
        self.sk_popup = None;
        self.sk_last = None;
        self.sk_first = None;
        self.sk_sel = SkSel::Nichts;
        self.sk_multi.clear();
        self.view.fitted = false;
        if let Some((u, r)) = self.sk_undo.take() {
            self.undo = u;
            self.redo = r;
        }
        self.committed = self.snapshot();
    }

    /// Form eines Werkzeugs in der Skizze bearbeiten (mit Maßen und Beziehungen)
    fn edit_tool_in_sketch(&mut self, idx: usize) {
        let Some(t) = self.p.tools.get(idx) else { return };
        let mut out = t.outline();
        if out.len() < 3 {
            out = vec![P::new(0.0, 0.0), P::new(3.0, 6.0), P::new(-3.0, 6.0)];
        }
        let pts: Vec<SkPt> = out.iter().map(|q| SkPt { z: (q.x * 1000.0).round() / 1000.0, r: (q.y * 1000.0).round() / 1000.0, corner: Corner::None }).collect();
        let n = pts.len();
        let mut sk = Sketch { pts, edges: (0..n).map(|i| SkEdge { a: i, b: (i + 1) % n, radius: 0.0 }).collect(), cons: vec![], frei: false };
        // Spitze bleibt im Nullpunkt
        let tip = sk.pts.iter().enumerate().min_by(|a, b| a.1.p().len().partial_cmp(&b.1.p().len()).unwrap()).map(|x| x.0).unwrap_or(0);
        if sk.pts[tip].p().len() < 1e-6 {
            sk.cons.push(Con::Axis(tip));
            sk.cons.push(Con::ZPos(tip, 0.0));
        }
        for (i, e) in sk.edges.clone().iter().enumerate() {
            let (a, b) = (sk.pts[e.a].p(), sk.pts[e.b].p());
            if (a.y - b.y).abs() < 1e-6 {
                sk.cons.push(Con::H(i));
            } else if (a.x - b.x).abs() < 1e-6 {
                sk.cons.push(Con::V(i));
            }
        }
        self.sk_stash = Some(self.p.sketch.take());
        self.p.sketch = Some(sk);
        self.sk_tool_target = Some(idx);
        self.sk_mode = true;
        self.mode = Mode::Cam;
        self.sk_tool = SkTool::Auswahl;
        self.sk_sel = SkSel::Nichts;
        self.sk_last = None;
        self.lib_open = false;
        self.view.fitted = false;
        self.status = format!("Form von „{}“ bearbeiten – roter Punkt = Spitze (Bezugspunkt). „Form übernehmen“, wenn fertig.", self.p.tools[idx].name);
    }

    fn leave_tool_sketch(&mut self, apply: bool) {
        let Some(idx) = self.sk_tool_target else { return };
        if apply {
            let poly = match self.p.sketch.as_ref().map(|s| s.closed_polygon()) {
                Some(Ok(p)) => p,
                Some(Err(e)) => {
                    self.fail("Werkzeugform", e);
                    return;
                }
                None => return,
            };
            // Polygon so drehen, dass es bei der Spitze beginnt
            let k = poly.iter().enumerate().min_by(|a, b| a.1.len().partial_cmp(&b.1.len()).unwrap()).map(|x| x.0).unwrap_or(0);
            let mut poly2 = poly[k..].to_vec();
            poly2.extend_from_slice(&poly[..k]);
            if let Some(t) = self.p.tools.get_mut(idx) {
                t.custom = poly2;
            }
            self.status = "Werkzeugform übernommen.".into();
        }
        self.p.sketch = self.sk_stash.take().unwrap_or(None);
        self.sk_tool_target = None;
        self.sk_mode = false;
        self.sk_popup = None;
        self.sk_last = None;
        self.sk_sel = SkSel::Nichts;
        self.view.fitted = false;
        self.lib_open = true;
        self.lib_sel = idx;
        self.lib_draw = false;
    }

    fn sketch_finish(&mut self) {
        if self.sk_tool_target.is_some() {
            self.leave_tool_sketch(true);
            return;
        }
        if self.sk_mill {
            self.leave_mill_sketch(true);
            return;
        }
        self.sk_last = None;
        self.sk_popup = None;
        if let Some(sk) = &mut self.p.sketch {
            sk.cleanup();
            match sk.to_profile() {
                Ok(_) => {
                    self.sketch_rebuild();
                    self.sk_mode = false;
                    self.view.fitted = false;
                    self.status = "Skizze übernommen.".into();
                }
                Err(e) => self.fail("Skizze", e),
            }
        } else {
            self.sk_mode = false;
        }
    }

    /// STEP/DXF-Profil in eine bearbeitbare Skizze umwandeln
    fn profile_to_sketch(&mut self) {
        let prof = &self.p.base;
        let (_, zmax) = self.p.part_range();
        let mut sk = Sketch::default();
        let find = |pts: &mut Vec<SkPt>, q: P| -> usize {
            if let Some(i) = pts.iter().position(|p| p.p().dist(q) < 1e-4) {
                i
            } else {
                pts.push(SkPt { z: q.x, r: q.y, corner: Corner::None });
                pts.len() - 1
            }
        };
        for s in prof.segs.iter().filter(|s| !s.axis) {
            let a = P::new(s.a.x - zmax, s.a.y);
            let b = P::new(s.b.x - zmax, s.b.y);
            let ia = find(&mut sk.pts, a);
            let ib = find(&mut sk.pts, b);
            let radius = match s.kind {
                SegKind::Line => 0.0,
                SegKind::Arc { c, .. } => {
                    let c = P::new(c.x - zmax, c.y);
                    let r = a.dist(c);
                    let side = b.sub(a).cross(c.sub(a));
                    if side > 0.0 {
                        r
                    } else {
                        -r
                    }
                }
            };
            sk.edges.push(SkEdge { a: ia, b: ib, radius });
        }
        for (i, p) in sk.pts.clone().iter().enumerate() {
            if p.r.abs() < 1e-6 {
                sk.cons.push(Con::Axis(i));
            }
        }
        for (i, e) in sk.edges.clone().iter().enumerate() {
            if e.radius != 0.0 {
                continue;
            }
            let (a, b) = (sk.pts[e.a].p(), sk.pts[e.b].p());
            if (a.y - b.y).abs() < 1e-6 {
                sk.cons.push(Con::H(i));
            } else if (a.x - b.x).abs() < 1e-6 {
                sk.cons.push(Con::V(i));
            }
        }
        self.p.sketch = Some(sk);
        self.p.flipped = false;
        self.sk_mode = true;
        self.sk_tool = SkTool::Auswahl;
        self.status = "Profil als Skizze geöffnet – Maße mit „Bemaßung“ hinzufügen, Punkte ziehen.".into();
    }

    fn sk_solve(&mut self, drag: Option<(usize, P)>) -> f64 {
        let err = self.p.sketch.as_mut().map(|s| s.solve(drag)).unwrap_or(0.0);
        self.sketch_rebuild();
        err
    }

    /// Maßwert setzen; bei Widerspruch zurücknehmen
    fn sk_set_dim(&mut self, con: usize, value: f64) {
        let Some(sk) = self.p.sketch.as_mut() else { return };
        let backup = sk.clone();
        if let Some(c) = sk.cons.get_mut(con) {
            c.set_value(value);
        }
        let err = self.sk_solve(None);
        if err > 1e-4 {
            self.p.sketch = Some(backup);
            self.sketch_rebuild();
            self.fail("Bemaßung", "Dieser Wert widerspricht anderen Bemaßungen oder Bedingungen (überbestimmt). Andere Maße prüfen oder eines löschen.".into());
        }
    }

    // ------------------------------------------------------------- Zeichnen allgemein

    fn set_flip(&mut self, f: bool) {
        if self.view.flip != f {
            self.view.flip = f;
            self.view.c.y = 0.0;
        }
    }

    fn view_input(&mut self, ui: &egui::Ui, resp: &egui::Response) {
        let rect = resp.rect;
        if resp.hovered() {
            // Mausrad (auch mit Strg) und Zwei-Finger-Zoom
            let (scroll, zd) = ui.input(|i| (i.smooth_scroll_delta.y + i.smooth_scroll_delta.x * 0.0, i.zoom_delta()));
            if let Some(pos) = resp.hover_pos() {
                if scroll != 0.0 {
                    self.view.zoom(rect, pos, (scroll as f64 * 0.0025).exp());
                }
                if (zd - 1.0).abs() > 1e-4 {
                    self.view.zoom(rect, pos, zd as f64);
                }
            }
        }
        // Strg + / Strg − (auch Ziffernblock), zoomt um die Bildmitte
        let (zin, zout) = ui.input_mut(|i| {
            let p = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Plus) | i.consume_key(egui::Modifiers::COMMAND, egui::Key::Equals);
            let m = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Minus);
            (p, m)
        });
        if zin {
            self.view.zoom(rect, rect.center(), 1.25);
        }
        if zout {
            self.view.zoom(rect, rect.center(), 0.8);
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            self.view.pan(resp.drag_delta());
        }
    }

    fn draw_axes(&self, painter: &egui::Painter, rect: Rect) {
        painter.rect_filled(rect, 0.0, Color32::from_rgb(24, 26, 30));
        let v = &self.view;
        let mut step = 1.0;
        while step * v.s < 25.0 {
            step *= if (step * 10.0).log10().fract().abs() < 1e-9 { 5.0 } else { 2.0 };
        }
        let tl = v.w(rect, rect.left_top());
        let br = v.w(rect, rect.right_bottom());
        let col = Color32::from_rgb(34, 37, 43);
        let mut x = (tl.x / step).floor() * step;
        let mut n = 0;
        while x <= br.x && n < 500 {
            let a = v.sc(rect, P::new(x, 0.0));
            painter.line_segment([Pos2::new(a.x, rect.top()), Pos2::new(a.x, rect.bottom())], Stroke::new(1.0f32, col));
            x += step;
            n += 1;
        }
        let (ylo, yhi) = (tl.y.min(br.y), tl.y.max(br.y));
        let mut y = (ylo / step).floor() * step;
        n = 0;
        while y <= yhi && n < 500 {
            let a = v.sc(rect, P::new(0.0, y));
            painter.line_segment([Pos2::new(rect.left(), a.y), Pos2::new(rect.right(), a.y)], Stroke::new(1.0f32, col));
            y += step;
            n += 1;
        }
        if self.sk_mill {
            // Fräs-Skizze: X- und Y-Achse als Linien, Nullpunkt X0 Y0
            let o = v.sc(rect, P::new(0.0, 0.0));
            painter.line_segment([Pos2::new(rect.left(), o.y), Pos2::new(rect.right(), o.y)], Stroke::new(1.0f32, Color32::from_rgb(150, 70, 70)));
            painter.line_segment([Pos2::new(o.x, rect.top()), Pos2::new(o.x, rect.bottom())], Stroke::new(1.0f32, Color32::from_rgb(70, 150, 80)));
            painter.text(rect.left_bottom() + Vec2::new(6.0, -6.0), egui::Align2::LEFT_BOTTOM, if self.mode == Mode::Sim { String::new() } else { format!("Raster {} mm", fmtn(step)) }, egui::FontId::proportional(11.0), Color32::GRAY);
            painter.circle_stroke(o, 5.0, Stroke::new(1.5f32, Color32::from_rgb(90, 200, 255)));
            painter.text(o + Vec2::new(6.0, 6.0), egui::Align2::LEFT_TOP, "X0 Y0", egui::FontId::proportional(11.0), Color32::from_rgb(90, 200, 255));
            painter.text(Pos2::new(rect.right() - 6.0, o.y - 4.0), egui::Align2::RIGHT_BOTTOM, "X", egui::FontId::proportional(12.0), Color32::from_rgb(220, 110, 110));
            painter.text(Pos2::new(o.x + 5.0, rect.top() + 4.0), egui::Align2::LEFT_TOP, "Y", egui::FontId::proportional(12.0), Color32::from_rgb(110, 210, 120));
            return;
        }
        let a = v.sc(rect, P::new(tl.x, 0.0));
        let b = v.sc(rect, P::new(br.x, 0.0));
        let mut xx = a.x;
        while xx < b.x {
            painter.line_segment([Pos2::new(xx, a.y), Pos2::new((xx + 18.0).min(b.x), a.y)], Stroke::new(1.2f32, Color32::from_rgb(220, 90, 90)));
            painter.line_segment([Pos2::new(xx + 22.0, a.y), Pos2::new((xx + 25.0).min(b.x), a.y)], Stroke::new(1.2f32, Color32::from_rgb(220, 90, 90)));
            xx += 29.0;
        }
        painter.text(rect.left_bottom() + Vec2::new(6.0, -6.0), egui::Align2::LEFT_BOTTOM, if self.mode == Mode::Sim { String::new() } else { format!("Raster {} mm", fmtn(step)) }, egui::FontId::proportional(11.0), Color32::GRAY);
        // Z0: im CAM und in der Simulation am gewählten Werkstück-Nullpunkt
        let zx = if !self.sk_mode && (self.mode == Mode::Cam || self.mode == Mode::Sim) {
            let su = if self.mode == Mode::Sim { self.sim.as_ref().map_or(self.setup, |s| s.setup) } else { self.setup };
            self.p.zero_z(su)
        } else {
            0.0
        };
        let o = v.sc(rect, P::new(zx, 0.0));
        painter.circle_stroke(o, 5.0, Stroke::new(1.5f32, Color32::from_rgb(90, 200, 255)));
        painter.text(o + Vec2::new(6.0, 6.0), egui::Align2::LEFT_TOP, "Z0", egui::FontId::proportional(11.0), Color32::from_rgb(90, 200, 255));
    }

    fn draw_part(&self, painter: &egui::Painter, rect: Rect, prof: &Profile, highlight: Option<(f64, f64, f64)>) {
        let v = &self.view;
        for l in &prof.loops {
            for sgn in [1.0, -1.0] {
                let mut pts: Vec<Pos2> = l.iter().map(|p| v.sc(rect, P::new(p.x, sgn * p.y))).collect();
                pts.push(pts[0]);
                painter.add(Shape::line(pts, Stroke::new(if sgn > 0.0 { 1.8f32 } else { 1.0f32 }, if sgn > 0.0 { Color32::from_rgb(220, 225, 235) } else { Color32::from_rgb(110, 115, 125) })));
            }
        }
        if let Some((r, z1, z2)) = highlight {
            painter.line_segment([v.sc(rect, P::new(z1, r)), v.sc(rect, P::new(z2, r))], Stroke::new(4.0f32, ORANGE));
        }
    }

    /// Rohteil, Futter mit Backen, Trennlinie
    fn draw_stock_and_chuck(&self, painter: &egui::Painter, rect: Rect, setup: u8) {
        let v = &self.view;
        let r = self.p.stock.diameter / 2.0;
        let face = if setup == 1 { self.p.stock.face1 } else { self.p.stock.face2 };
        let l = self.p.length();
        let zs = self.p.z_split(setup);
        let left = if setup == 1 { self.p.stock.face1 - self.p.stock_len() } else { -l - 2.0 };
        for sgn in [1.0, -1.0] {
            let a = v.sc(rect, P::new(left, sgn * r));
            let b = v.sc(rect, P::new(face, sgn * r));
            let c = v.sc(rect, P::new(face, sgn * self.p.stock.bore / 2.0));
            painter.add(Shape::dashed_line(&[a, b, c], Stroke::new(1.0f32, Color32::from_rgb(196, 150, 90)), 6.0, 4.0));
        }
        self.draw_chuck(painter, rect, setup);
        if self.show_dims && l > 0.0 {
            let dimc = Color32::from_rgb(120, 190, 255);
            let dim = Stroke::new(1.0f32, dimc);
            let font = egui::FontId::proportional(12.0);
            let arrow = |a: Pos2, b: Pos2| {
                painter.line_segment([a, b], dim);
                let d = (b - a).normalized() * 7.0;
                let n = Vec2::new(-d.y, d.x) * 0.4;
                painter.add(Shape::convex_polygon(vec![a, a + d + n, a + d - n], dimc, Stroke::NONE));
                painter.add(Shape::convex_polygon(vec![b, b - d + n, b - d - n], dimc, Stroke::NONE));
            };
            // Rohteil-Ø rechts neben der Stirnfläche
            let x1 = v.sc(rect, P::new(face, 0.0)).x + 34.0;
            let (ta, tb) = (v.sc(rect, P::new(face, r)), v.sc(rect, P::new(face, -r)));
            arrow(Pos2::new(x1, ta.y), Pos2::new(x1, tb.y));
            painter.line_segment([b_ext(ta, x1), Pos2::new(x1 + 4.0, ta.y)], Stroke::new(0.6f32, dimc));
            painter.line_segment([b_ext(tb, x1), Pos2::new(x1 + 4.0, tb.y)], Stroke::new(0.6f32, dimc));
            painter.text(Pos2::new(x1 + 5.0, (ta.y + tb.y) / 2.0), egui::Align2::LEFT_CENTER, format!("Ø{}", fmtn(self.p.stock.diameter)), font.clone(), dimc);
            // Rohteil-Länge auf der Seite ohne Werkzeug (auf der CAM-Seite steht dort das Maß der Ausspannung)
            if self.mode == Mode::Cam {
                painter.text(Pos2::new(x1 + 5.0, (ta.y + tb.y) / 2.0 + 15.0), egui::Align2::LEFT_CENTER, "Rohteil", egui::FontId::proportional(11.0), dimc);
            } else {
            let total = if setup == 1 { self.p.stock_len() } else { l + self.p.stock.face2 };
            let zl = face - total;
            let side = -r; // -r liegt gegenüber vom Werkzeug
            let pa = v.sc(rect, P::new(zl, side));
            let pb = v.sc(rect, P::new(face, side));
            let off = if pa.y < v.sc(rect, P::new(zl, 0.0)).y { -18.0 } else { 18.0 };
            arrow(Pos2::new(pa.x, pa.y + off), Pos2::new(pb.x, pb.y + off));
            painter.line_segment([pa, Pos2::new(pa.x, pa.y + off * 1.3)], Stroke::new(0.6f32, dimc));
            painter.line_segment([pb, Pos2::new(pb.x, pb.y + off * 1.3)], Stroke::new(0.6f32, dimc));
            painter.text(Pos2::new((pa.x + pb.x) / 2.0, pa.y + off * 1.75), egui::Align2::CENTER_CENTER, fmtn(total), font, dimc);
            }
        }
        let s0 = v.sc(rect, P::new(zs, -r - 6.0));
        let s1 = v.sc(rect, P::new(zs, r + 6.0));
        painter.add(Shape::dashed_line(&[s0, s1], Stroke::new(1.5f32, Color32::from_rgb(255, 210, 60)), 8.0, 5.0));
        let s1 = if s0.y > s1.y { s0 } else { s1 };
        painter.text(s1 + Vec2::new(4.0, 2.0), egui::Align2::LEFT_TOP, format!("Trennlinie (Aufspannung {})", setup), egui::FontId::proportional(11.0), Color32::from_rgb(255, 210, 60));
    }

    // ------------------------------------------------------------- Hauptansicht

    fn cam_canvas(&mut self, ui: &mut egui::Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        self.set_flip(!self.sk_mode && self.tool_front);
        if self.sk_mode {
            self.sketch_canvas(ui, &resp, &painter);
            return;
        }
        let prof = self.p.machine_profile(self.setup);
        if self.d3 {
            self.cam_canvas_3d(ui, &resp, &painter, &prof);
            return;
        }
        if !self.view.fitted {
            let mut bb = prof.bbox();
            if bb.is_valid() {
                bb.add(P::new(self.p.stock.face1 + 5.0, self.p.stock.diameter / 2.0));
                bb.add(P::new(bb.min.x - 15.0, -self.p.stock.diameter / 2.0));
                if let Some(j) = self.p.jaw_z(self.setup) {
                    bb.add(P::new(j - self.p.chuck.jaw_w - 5.0, 0.0));
                }
                if let Some(j) = self.p.jaw_z(self.setup) {
                    bb.add(P::new(j - self.p.chuck.jaw_w - self.p.chuck.body_len * 0.9, self.p.stock.diameter / 2.0 + self.p.chuck.jaw_h));
                }
                // zwischen die Bedienfelder einpassen
                let free = App::free_rect(rect);
                self.view.fit(bb, free);
                let d = free.center() - rect.center();
                self.view.c.x -= d.x as f64 / self.view.s;
                self.view.c.y -= self.view.dir() * d.y as f64 / self.view.s;
            }
        }
        self.view_input(ui, &resp);
        let hover_w = resp.hover_pos().map(|q| self.view.w(rect, q));
        let tol = 7.0 / self.view.s;

        // Trennlinie ziehen
        let zl = self.p.z_split(self.setup);
        let near_split = |q: Pos2| (self.view.w(rect, q).x - zl).abs() < 10.0 / self.view.s;
        if hover_w.is_some() && resp.hover_pos().map_or(false, near_split) && !self.sk_mode {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            // Startpunkt des Ziehens (nicht die Position nach der Ziehschwelle)
            let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
            if origin.map_or(false, near_split) {
                self.drag_split = true;
            }
        }
        if self.drag_split {
            if let Some(w) = resp.interact_pointer_pos().map(|q| self.view.w(rect, q)) {
                let l = self.p.length();
                let s = ((-w.x).clamp(0.0, l) / 0.5).round() * 0.5;
                self.p.split = if self.setup == 1 { s } else { l - s };
            }
            if !resp.dragged() {
                self.drag_split = false;
            }
        }
        if resp.clicked() {
            if let Some(w) = resp.interact_pointer_pos().map(|q| self.view.w(rect, q)) {
                let wq = P::new(w.x, w.y.abs());
                let mut best: Option<(f64, PSeg)> = None;
                for s in prof.segs.iter().filter(|s| !s.axis) {
                    let d = s.dist(wq);
                    if d < tol && best.map_or(true, |b| d < b.0) {
                        best = Some((d, *s));
                    }
                }
                let multi = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift || i.modifiers.command);
                // Strg/Umschalt: Flächen sammeln (auch Kegel), sonst Einzelwahl
                if let Some((_, sg)) = best.filter(|(_, sg)| (sg.a.x - sg.b.x).abs() > 0.01) {
                    let pa = P::new(self.p.to_part(self.setup, sg.a.x), sg.a.y);
                    let pb = P::new(self.p.to_part(self.setup, sg.b.x), sg.b.y);
                    let same = |f: &(P, P)| (f.0.dist(pa) < 1e-6 && f.1.dist(pb) < 1e-6) || (f.0.dist(pb) < 1e-6 && f.1.dist(pa) < 1e-6);
                    if multi {
                        if let Some(k) = self.sel_faces.iter().position(same) {
                            self.sel_faces.remove(k);
                        } else {
                            self.sel_faces.push((pa, pb));
                        }
                    } else {
                        self.sel_faces = vec![(pa, pb)];
                    }
                } else if !multi {
                    self.sel_faces.clear();
                }
                match best {
                    Some((_, s)) if s.is_horizontal() => {
                        let z1 = self.p.to_part(self.setup, s.a.x);
                        let z2 = self.p.to_part(self.setup, s.b.x);
                        self.sel_face = Some((s.a.y, z1.min(z2), z1.max(z2)));
                        self.status = if self.sel_faces.len() > 1 {
                            format!("{} Flächen gewählt (Strg+Klick: weitere dazu oder wieder weg)", self.sel_faces.len())
                        } else {
                            format!("Fläche Ø{} gewählt (Länge {}) – jetzt z. B. „Gewinde außen/innen“ · Strg+Klick wählt weitere", fmtn(2.0 * s.a.y), fmtn((s.a.x - s.b.x).abs()))
                        };
                    }
                    _ if multi => {}
                    _ => self.sel_face = None,
                }
            }
        }
        if resp.clicked() {
            self.pick_done();
        }
        self.cu.cursor = hover_w;
        self.draw_axes(&painter, rect);
        self.draw_solids(&painter, rect, self.setup, &prof);
        self.draw_stock_and_chuck(&painter, rect, self.setup);
        let hl = self.sel_face.map(|(r, z1, z2)| (r, self.p.to_machine(self.setup, z1), self.p.to_machine(self.setup, z2)));
        self.draw_part(&painter, rect, &prof, hl);
        for (a, b) in &self.sel_faces {
            let (ma, mb) = (P::new(self.p.to_machine(self.setup, a.x), a.y), P::new(self.p.to_machine(self.setup, b.x), b.y));
            painter.line_segment([self.view.sc(rect, ma), self.view.sc(rect, mb)], Stroke::new(4.0f32, ORANGE));
        }
        // ausgenommene Flächen des gewählten Schritts schraffiert zeigen
        if let Some(op) = self.sel_op.and_then(|i| self.p.ops.get(i)).filter(|o| o.setup == self.setup) {
            for (z1, z2) in &op.exclude {
                let (m1, m2) = (self.p.to_machine(self.setup, *z1), self.p.to_machine(self.setup, *z2));
                let r = self.p.stock.diameter / 2.0;
                let rr = Rect::from_two_pos(self.view.sc(rect, P::new(m1, r + 1.0)), self.view.sc(rect, P::new(m2, -(r + 1.0))));
                painter.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(255, 90, 90, 28));
                painter.rect_stroke(rr, 0.0, Stroke::new(1.0f32, Color32::from_rgba_unmultiplied(255, 120, 120, 140)), egui::StrokeKind::Middle);
                painter.text(rr.center_top() + Vec2::new(0.0, 4.0), egui::Align2::CENTER_TOP, "ausgenommen", egui::FontId::proportional(11.0), Color32::from_rgb(255, 150, 150));
            }
        }
        if let Some(w) = hover_w {
            let wq = P::new(w.x, w.y.abs());
            for s in prof.segs.iter().filter(|s| !s.axis) {
                if s.dist(wq) < tol {
                    let pts: Vec<Pos2> = s.points(0.01).iter().map(|p| self.view.sc(rect, *p)).collect();
                    painter.add(Shape::line(pts, Stroke::new(3.0f32, Color32::from_rgba_unmultiplied(255, 150, 30, 120))));
                    break;
                }
            }
        }
        if let Some(pv) = &self.prev[(self.setup - 1) as usize] {
            for (a, b, rapid, op) in &pv.segs {
                let pa = self.view.sc(rect, *a);
                let pb = self.view.sc(rect, *b);
                if *rapid {
                    if self.show_rapids {
                        painter.extend(Shape::dashed_line(&[pa, pb], Stroke::new(1.0f32, Color32::from_rgb(200, 80, 80)), 4.0, 4.0));
                    }
                } else if op.and_then(|i| self.p.ops.get(i)).and_then(|o| self.p.tool(o.tool_id)).map_or(true, |t| !round_nose(t)) {
                    let col = op.and_then(|i| self.p.ops.get(i)).map(|o| c32(o.kind.color())).unwrap_or(Color32::LIGHT_BLUE);
                    let (w, f) = self.betont(*op);
                    painter.line_segment([pa, pb], Stroke::new(w, col.gamma_multiply(f)));
                }
            }
            if !pv.leftover.is_empty() {
                // Hier kommt der Schlichtmeißel nicht hin: rot markieren
                let red = Color32::from_rgb(235, 60, 60);
                let mut biggest: (f32, Pos2) = (0.0, Pos2::ZERO);
                for poly in &pv.leftover {
                    let pts: Vec<Pos2> = poly.iter().map(|q| self.view.sc(rect, *q)).collect();
                    let n = pts.len() / 2;
                    let mut m = egui::Mesh::default();
                    for k in 0..n {
                        m.colored_vertex(pts[k], Color32::from_rgba_unmultiplied(235, 60, 60, 170));
                        m.colored_vertex(pts[2 * n - 1 - k], Color32::from_rgba_unmultiplied(235, 60, 60, 170));
                        if k > 0 {
                            let i = 2 * k as u32;
                            m.add_triangle(i - 2, i - 1, i);
                            m.add_triangle(i - 1, i + 1, i);
                        }
                    }
                    painter.add(Shape::mesh(m));
                    painter.add(Shape::closed_line(pts.clone(), Stroke::new(1.2f32, red)));
                    let w = (pts[0].x - pts[n - 1].x).abs();
                    if w > biggest.0 {
                        let mid = pts[n + n / 2];
                        biggest = (w, mid);
                    }
                }
                if biggest.0 > 6.0 {
                    let edge = self.view.sc(rect, P::new(0.0, self.p.stock.diameter / 2.0)).y;
                    let q = Pos2::new(biggest.1.x, edge + self.view.dir() as f32 * 48.0);
                    painter.line_segment([biggest.1, q], Stroke::new(1.0f32, red));
                    painter.text(q, if self.view.dir() > 0.0 { egui::Align2::CENTER_TOP } else { egui::Align2::CENTER_BOTTOM }, "bleibt stehen", egui::FontId::proportional(12.0), red);
                }
            }
            for (l, oi) in &pv.cuts {
                let col = self.p.ops.get(*oi).map(|o| c32(o.kind.color())).unwrap_or(Color32::LIGHT_BLUE);
                let (w, f) = self.betont(Some(*oi));
                painter.add(Shape::line(l.iter().map(|q| self.view.sc(rect, *q)).collect(), Stroke::new(w, col.gamma_multiply(f))));
            }
        }
        self.draw_stech_marker(&painter, rect);
        self.draw_op_tool(&painter, rect);
        self.chuck_drag(ui, rect);
        if self.p.base.loops.is_empty() {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Kein Teil – links STEP laden (oder Datei hineinziehen) oder Skizze zeichnen", egui::FontId::proportional(18.0), Color32::from_gray(130));
        }
    }

    // ------------------------------------------------------------- 3D

    /// Strichstärke und Helligkeit der Bahnen: der gewählte Schritt sticht heraus, die anderen treten zurück
    fn betont(&self, op: Option<usize>) -> (f32, f32) {
        match self.sel_op.filter(|&i| self.p.ops.get(i).map_or(false, |o| o.setup == self.setup)) {
            None => (1.2, 1.0),
            s if s == op => (3.0, 1.0),
            _ => (1.0, 0.35),
        }
    }

    /// Winkelbereich des Rotationskörpers (Halbschnitt: vordere Hälfte weg)
    fn rev_range(&self) -> (f64, f64) {
        use std::f64::consts::{FRAC_PI_2, TAU};
        if self.half3 {
            (-FRAC_PI_2, FRAC_PI_2)
        } else {
            (0.0, TAU)
        }
    }

    /// Futter (Körper und drei Backen) als Netz
    fn chuck_mesh(&self, setup: u8, clamp_r: f64) -> crate::view3d::MeshData {
        use crate::view3d::*;
        let mut out = MeshData::default();
        let Some(jz) = self.p.jaw_z(setup) else { return out };
        let ch = &self.p.chuck;
        let (a0, a1) = self.rev_range();
        let body = [(jz - ch.jaw_w - ch.body_len, 0.0), (jz - ch.jaw_w, 0.0), (jz - ch.jaw_w, ch.diameter / 2.0), (jz - ch.jaw_w - ch.body_len, ch.diameter / 2.0)];
        let (z0, z1, r) = (body[0].0, body[1].0, ch.diameter / 2.0);
        let (f, sp) = (r * 0.05, r * 0.72);
        // Futterkörper mit Fasen, dahinter die Spindelnase
        let body = [(z0, 0.0), (z1, 0.0), (z1, r - f), (z1 - f, r), (z0 + f, r), (z0, r - f)];
        revolve(&mut out, &body, a0, a1, self.seg3, &|_| Color32::from_rgb(96, 108, 128), Color32::from_rgb(78, 88, 106));
        revolve(&mut out, &[(z0 - r * 0.6, 0.0), (z0, 0.0), (z0, sp), (z0 - r * 0.6, sp)], a0, a1, self.seg3, &|_| Color32::from_rgb(72, 82, 99), Color32::from_rgb(60, 69, 84));
        for k in 0..3 {
            let th = std::f64::consts::FRAC_PI_2 + k as f64 * std::f64::consts::TAU / 3.0;
            if self.half3 && th.cos() < -1e-6 {
                continue;
            }
            let jc = Color32::from_rgb(158, 172, 196);
            boxed_rot(&mut out, [jz - ch.jaw_w, -ch.jaw_w * 0.4, clamp_r], [jz, ch.jaw_w * 0.4, clamp_r + ch.jaw_h * 0.5], th - std::f64::consts::FRAC_PI_2, jc);
            boxed_rot(&mut out, [jz - ch.jaw_w, -ch.jaw_w * 0.4, clamp_r + ch.jaw_h * 0.5], [jz - ch.jaw_w * 0.45, ch.jaw_w * 0.4, clamp_r + ch.jaw_h], th - std::f64::consts::FRAC_PI_2, jc);
        }
        out
    }

    fn fit_cam3(&mut self, rect: Rect, setup: u8) {
        let r = self.p.stock.diameter / 2.0;
        let face = if setup == 1 { self.p.stock.face1 } else { self.p.stock.face2 };
        let left = self.p.jaw_z(setup).map(|j| j - self.p.chuck.jaw_w).unwrap_or(-self.p.length());
        self.cam3.fit([left, -r, -r], [face + 2.0, r, r], rect);
    }

    /// Gewinde dieser Aufspannung in Maschinen-Z: (z1, z2, r Spitze, Tiefe, Steigung, Gewindesteigung, rechts, innen)
    fn thread_zones(&self, setup: u8) -> Vec<(f64, f64, f64, f64, f64, f64, bool, bool)> {
        let mut v = Vec::new();
        for op in self.p.ops.iter().filter(|o| o.enabled && matches!(o.kind, LOpKind::GewindeAussen | LOpKind::GewindeInnen)) {
            let Some(t) = &op.thread else { continue };
            let internal = op.kind == LOpKind::GewindeInnen;
            let (za, zb) = (self.p.to_machine(setup, t.z_a), self.p.to_machine(setup, t.z_b));
            let h = thread_depth(t, internal);
            let r_crest = if internal { t.surf_r } else { t.major / 2.0 };
            v.push((za, zb, r_crest, h, t.pitch, thread_lead(t), t.right_hand, internal));
        }
        v
    }

    /// Fertigteil als Netz: Rotationskörper, Gewinde als Schraubenfläche (andere Farbe)
    fn part_mesh(&self, prof: &Profile, setup: u8) -> crate::view3d::MeshData {
        use crate::view3d::*;
        let (a0, a1) = self.rev_range();
        let zones = self.thread_zones(setup);
        let mut out = MeshData::default();
        let body = simkit::FERTIG3;
        let cut = Color32::from_rgb(120, 170, 220);
        let thr = Color32::from_rgb(120, 215, 225);
        for l in &prof.loops {
            let mut pts: Vec<(f64, f64)> = Vec::new();
            let mut thread_edge: Vec<bool> = Vec::new();
            // Kanten auf Gewindeflächen aufteilen: der Gewindeabschnitt wird extra als Schraubenfläche gebaut
            let n = l.len();
            for i in 0..n {
                let (a, b) = (l[i], l[(i + 1) % n]);
                let (a, b) = ((a.x, a.y.max(0.0)), (b.x, b.y.max(0.0)));
                let mut cuts: Vec<f64> = vec![a.0, b.0];
                let horiz = (a.1 - b.1).abs() < 1e-6;
                if horiz {
                    for z in &zones {
                        let surf = if z.7 { z.2 } else { z.2 };
                        if (a.1 - surf).abs() < 0.05 {
                            for zz in [z.0, z.1] {
                                if zz > a.0.min(b.0) + 1e-6 && zz < a.0.max(b.0) - 1e-6 {
                                    cuts.push(zz);
                                }
                            }
                        }
                    }
                }
                let dir = (b.0 - a.0).signum();
                cuts.sort_by(|x, y| (x * dir).partial_cmp(&(y * dir)).unwrap());
                cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
                for w in cuts.windows(2) {
                    let mid = 0.5 * (w[0] + w[1]);
                    let in_thr = horiz && zones.iter().any(|z| (a.1 - z.2).abs() < 0.05 && mid > z.0.min(z.1) && mid < z.0.max(z.1));
                    let y = if horiz { a.1 } else { a.1 + (b.1 - a.1) * ((w[0] - a.0) / (b.0 - a.0)) };
                    pts.push((w[0], y));
                    thread_edge.push(in_thr);
                }
                if cuts.len() < 2 {
                    pts.push(a);
                    thread_edge.push(false);
                }
            }
            // Gewindeabschnitte nicht als Zylinder drehen (Kantenfarbe transparent → später übersprungen)
            let te = thread_edge.clone();
            let mut tmp = MeshData::default();
            revolve(&mut tmp, &pts, a0, a1, self.seg3, &|k| if te.get(k).copied().unwrap_or(false) { Color32::TRANSPARENT } else { body }, cut);
            // transparente Dreiecke entfernen
            let mut keep = MeshData::default();
            for t in tmp.idx.chunks(3) {
                if tmp.v[t[0] as usize * 10 + 9] > 0.0 {
                    let a = keep.vertex(vert(&tmp, t[0]).0, vert(&tmp, t[0]).1, vert(&tmp, t[0]).2);
                    let b = keep.vertex(vert(&tmp, t[1]).0, vert(&tmp, t[1]).1, vert(&tmp, t[1]).2);
                    let c = keep.vertex(vert(&tmp, t[2]).0, vert(&tmp, t[2]).1, vert(&tmp, t[2]).2);
                    keep.tri(a, b, c);
                }
            }
            out.append(&keep);
        }
        for z in &zones {
            thread_mesh(&mut out, z.0, z.1, z.2, z.3, z.4, z.5, z.6, z.7, a0, a1, self.seg3.max(48), thr);
        }
        out
    }

    /// Drehmeißel/Bohrer/Bohrstange als 3D-Körper in der senkrechten Mittelebene (θ = 90°)
    fn tool_mesh(&self, t: &LTool, pos: P) -> crate::view3d::MeshData {
        use crate::view3d::*;
        let mut out = MeshData::default();
        // Werkzeugkoordinaten (z, r) → Welt (x = z, z = r); w = Tiefe hinter der Spanfläche (Spitze auf Mitte)
        let map = |u: f64, v: f64, w: f64| -> [f64; 3] { [pos.x + u, w, pos.y + v] };
        let steel = Color32::from_rgb(112, 126, 150);
        let dark = Color32::from_rgb(82, 94, 116);
        if t.kind == LToolKind::Bohrer {
            let rr = (t.diameter / 2.0).max(0.2);
            let tip_len = if t.tip_angle > 1.0 && t.tip_angle < 179.0 { rr / (t.tip_angle / 2.0).to_radians().tan() } else { 0.0 };
            let len = t.max_depth.max(t.diameter * 4.0) + 10.0;
            let body = Color32::from_rgb(206, 214, 226);
            let mut d = MeshData::default();
            revolve(&mut d, &[(0.0, 0.0), (tip_len, rr), (len, rr), (len, 0.0)], 0.0, std::f64::consts::TAU, 48, &|k| if k == 0 { Color32::from_rgb(240, 184, 72) } else { body }, body);
            for k in 0..2 {
                flute(&mut d, &|z| if z < tip_len { rr * z / tip_len.max(1e-9) } else { rr }, tip_len * 0.15, len * 0.82, k as f64 * std::f64::consts::PI, 1.35, 6.5 * rr.max(0.5) * 1.9, Color32::from_rgb(120, 134, 158));
            }
            // Bohrfutter dahinter
            let b = (2.2 * rr).max(9.0);
            revolve(&mut d, &[(len - 2.0, 0.0), (len - 2.0, rr * 1.25), (len + b * 0.7, b), (len + b * 2.0, b), (len + b * 2.0, 0.0)], 0.0, std::f64::consts::TAU, 48, &|_| dark, dark);
            d.transform(|q| [q[0] + pos.x, q[1], q[2]], |n| n);
            return d;
        }
        let ins: Vec<(f64, f64)> = t.shape().iter().map(|q| (q.x, q.y)).collect();
        if ins.len() < 3 {
            return out;
        }
        let th = if t.thick > 0.0 { t.thick } else { 4.76 };
        let n = ins.len() as f64;
        let c = (ins.iter().map(|q| q.0).sum::<f64>() / n, ins.iter().map(|q| q.1).sum::<f64>() / n);
        let size = ins.iter().map(|q| (q.0 - c.0).hypot(q.1 - c.1)).fold(0.0, f64::max).max(0.5);
        let scaled = |k: f64| -> Vec<(f64, f64)> { ins.iter().map(|q| (c.0 + (q.0 - c.0) * k, c.1 + (q.1 - c.1) * k)).collect() };
        // Platte: nach unten mit Freiwinkel schmäler, oben Spanbrecher als abgesetzte Mulde
        let taper = (1.0 - th * t.clearance.clamp(0.0, 30.0).to_radians().tan() / size * 1.3).clamp(0.6, 1.0);
        prism(&mut out, &ins, &scaled(taper), 0.0, th, INSERT_COL, &map);
        let inner = scaled(0.76);
        for [a, b, d] in triangulate(&inner) {
            out.flat_tri([a, b, d].map(|k| map(inner[k].0, inner[k].1, -0.02)), [0.0, -1.0, 0.0], rgba(Color32::from_rgb(214, 118, 30)));
        }
        for k in 0..inner.len() {
            let (a, b) = (inner[k], inner[(k + 1) % inner.len()]);
            out.edge(map(a.0, a.1, -0.03), map(b.0, b.1, -0.03), rgba(INSERT_COL));
        }
        // Schraubenkopf mit Innenstern
        let screw = |out: &mut MeshData, z: f64, r: f64, rad: f64, w: f64| {
            let ring = |k: f64, m: usize| -> Vec<(f64, f64)> { (0..m).map(|i| i as f64 / m as f64 * std::f64::consts::TAU).map(|a| (z + rad * k * a.cos(), r + rad * k * a.sin())).collect() };
            prism(out, &ring(0.86, 24), &ring(1.0, 24), w, w + rad * 0.35, Color32::from_rgb(176, 188, 206), &map);
            let star: Vec<(f64, f64)> = (0..12).map(|i| (i as f64 / 12.0 * std::f64::consts::TAU, if i % 2 == 0 { 0.56 } else { 0.34 })).map(|(a, k)| (z + rad * k * a.cos(), r + rad * k * a.sin())).collect();
            for [a, b, d] in triangulate(&star) {
                out.flat_tri([a, b, d].map(|k| map(star[k].0, star[k].1, w - 0.03)), [0.0, -1.0, 0.0], rgba(Color32::from_rgb(40, 46, 58)));
            }
        };
        let hole = t.insert_hole();
        if let Some((h, rad)) = hole {
            screw(&mut out, h.x, h.y, rad.max(0.6) * 0.95, -0.12 * th);
        }
        let inside = matches!(t.kind, LToolKind::Innen | LToolKind::GewindeInnen);
        let hw = if t.shank_h > 0.0 { t.shank_h } else if t.shank > 0.0 { t.shank } else { 16.0 };
        let bodies = t.holder();
        for (k, h) in bodies.iter().enumerate() {
            let poly: Vec<(f64, f64)> = h.iter().map(|q| (q.x, q.y)).collect();
            let (x0, x1) = (poly.iter().map(|q| q.0).fold(f64::INFINITY, f64::min), poly.iter().map(|q| q.0).fold(f64::NEG_INFINITY, f64::max));
            let (y0, y1) = (poly.iter().map(|q| q.1).fold(f64::INFINITY, f64::min), poly.iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max));
            if inside {
                let rr = bodies.last().map_or(4.0, |b| {
                    let ys = b.iter().map(|q| q.y);
                    (ys.clone().fold(f64::NEG_INFINITY, f64::max) - ys.fold(f64::INFINITY, f64::min)) / 2.0
                });
                if k == 0 {
                    // Kopf: unter der Platte, oben auf Mitte abgefräst
                    prism(&mut out, &poly, &poly, 0.35 * th, rr.max(th + 1.0), steel, &map);
                } else {
                    // runde Bohrstange
                    let mut b = MeshData::default();
                    revolve(&mut b, &[(x0, 0.0), (x0, rr * 0.92), (x0 + 0.12 * rr, rr), (x1, rr), (x1, 0.0)], 0.0, std::f64::consts::TAU, 48, &|_| steel, dark);
                    let ym = (y0 + y1) / 2.0;
                    b.transform(|q| [q[0] + pos.x, q[1], q[2] + pos.y + ym], |n| n);
                    out.append(&b);
                }
            } else {
                // Kopf und Schaft: Oberseite etwas unter der Spanfläche, damit die Platte sitzt wie im echten Halter
                let w0 = if k == 0 { 0.4 * th } else { 0.4 * th - 0.01 };
                prism(&mut out, &poly, &poly, w0, w0 + hw, if k == 0 { steel } else { dark }, &map);
                if k == 1 && t.kind == LToolKind::Aussen && !matches!(t.insert, Insert::V35 | Insert::R) && t.clearance < 1.0 {
                    if let Some((h, rad)) = hole {
                        // Spannfinger für negative Platten: vom Halter bis zur Plattenmitte
                        let (cx, cy) = ((x0 + x1) / 2.0, y0 + 0.28 * (x1 - x0));
                        let (dx, dy) = (cx - h.x, cy - h.y);
                        let l = dx.hypot(dy).max(1e-6);
                        let (ux, uy) = (dx / l, dy / l);
                        let (a, b) = (1.05 * rad.max(0.8), 2.0 * rad.max(0.8));
                        let f = [(h.x - uy * a, h.y + ux * a), (h.x - ux * a, h.y - uy * a), (h.x + uy * a, h.y - ux * a), (cx + uy * b, cy - ux * b), (cx + ux * b, cy + uy * b), (cx - uy * b, cy + ux * b)];
                        prism(&mut out, &f, &f, -0.55 * th, 0.41 * th, Color32::from_rgb(150, 163, 186), &map);
                        screw(&mut out, cx, cy, 1.5 * rad.max(0.8), -0.75 * th);
                    }
                }
            }
        }
        out
    }

    fn cam_canvas_3d(&mut self, ui: &mut egui::Ui, resp: &egui::Response, painter: &egui::Painter, prof: &Profile) {
        use crate::view3d::*;
        let rect = resp.rect;
        painter.rect_filled(rect, 0.0, crate::view3d::BG3);
        if !self.cam3.fitted {
            self.fit_cam3(rect, self.setup);
        }
        self.cam3.input(ui, resp);
        let (a0, a1) = self.rev_range();
        // Fertigteil (zwischengespeichert)
        let key = format!("{}|{}|{}|{:?}|{:?}", self.setup, self.half3, self.seg3, self.thread_zones(self.setup).iter().map(|z| (z.0, z.1, z.2)).collect::<Vec<_>>(), prof.loops.iter().map(|l| (l.len(), l.iter().map(|q| q.x * 1.37 + q.y).sum::<f64>())).collect::<Vec<_>>());
        if self.mesh3.as_ref().map_or(true, |m| m.0 != key) {
            let m = self.part_mesh(prof, self.setup);
            self.mesh3 = Some((key, std::sync::Arc::new(m)));
        }
        let part = self.mesh3.as_ref().unwrap().1.clone();
        let r = self.p.stock.diameter / 2.0;
        let chuck = std::sync::Arc::new(self.chuck_mesh(self.setup, r));
        crate::gl3d::paint(painter, rect, &self.cam3, vec![chuck, part]);
        // Rohteil als Umriss (Kreise an den Enden und Mantellinien)
        let face = if self.setup == 1 { self.p.stock.face1 } else { self.p.stock.face2 };
        let left = self.p.jaw_z(self.setup).unwrap_or(face - self.p.stock_len());
        let stock_col = Stroke::new(1.0f32, Color32::from_rgba_unmultiplied(196, 150, 90, 150));
        for z in [face, left] {
            for k in 0..48 {
                let t0 = a0 + (a1 - a0) * k as f64 / 48.0;
                let t1 = a0 + (a1 - a0) * (k + 1) as f64 / 48.0;
                line(painter, rect, &self.cam3, rev_pt(z, r, t0), rev_pt(z, r, t1), stock_col);
            }
        }
        for k in 0..4 {
            let t = a0 + (a1 - a0) * k as f64 / 4.0;
            line(painter, rect, &self.cam3, rev_pt(face, r, t), rev_pt(left, r, t), stock_col);
        }
        // Werkzeugwege in der senkrechten Mittelebene (oben)
        let th = std::f64::consts::FRAC_PI_2;
        if let Some(pv) = self.prev[(self.setup - 1) as usize].as_ref().filter(|_| self.paths3d) {
            for (a, b, rapid, op) in &pv.segs {
                if *rapid {
                    if self.show_rapids {
                        line(painter, rect, &self.cam3, rev_pt(a.x, a.y, th), rev_pt(b.x, b.y, th), Stroke::new(0.8f32, Color32::from_rgba_unmultiplied(200, 80, 80, 120)));
                    }
                } else {
                    let col = op.and_then(|i| self.p.ops.get(i)).map(|o| c32(o.kind.color())).unwrap_or(Color32::LIGHT_BLUE);
                    let (w, f) = self.betont(*op);
                    line(painter, rect, &self.cam3, rev_pt(a.x, a.y, th), rev_pt(b.x, b.y, th), Stroke::new(w, col.gamma_multiply(f)));
                }
            }
        }
        let l = self.p.length();
        line(painter, rect, &self.cam3, [face + 8.0, 0.0, 0.0], [-l - 8.0, 0.0, 0.0], Stroke::new(1.0f32, Color32::from_rgba_unmultiplied(220, 90, 90, 140)));
        if self.p.base.loops.is_empty() {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Kein Teil – STEP öffnen oder „Neue Skizze“", egui::FontId::proportional(18.0), Color32::from_gray(130));
        }
        painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, format!("3D · Aufspannung {} · {} · Gewinde türkis", self.setup, crate::bedienung::hilfe()), egui::FontId::proportional(11.5), Color32::from_gray(140));
    }

    #[allow(clippy::too_many_arguments)]
    fn sim_canvas_3d(&mut self, ui: &mut egui::Ui, resp: &egui::Response, painter: &egui::Painter, prof: &Profile, setup: u8, cur: Option<(usize, P)>, tools: &[LTool]) {
        use crate::view3d::*;
        let rect = resp.rect;
        painter.rect_filled(rect, 0.0, crate::view3d::BG3);
        if !self.cam3.fitted {
            self.fit_cam3(rect, setup);
        }
        self.cam3.input(ui, resp);
        let (a0, a1) = self.rev_range();
        let s = self.sim.as_ref().unwrap();
        let key = (s.t.to_bits(), setup, self.seg3, self.half3);
        if self.sim_mesh3.as_ref().map_or(true, |m| m.0 != key) {
            let g = &s.grid;
            // Material je Spalte: äußerer und innerer Radius (Spalten zusammengefasst, höchstens ~500)
            let k = (g.nz / 500).max(1);
            let mut cols: Vec<Option<(f64, f64, bool)>> = Vec::new();
            let mut i = 0;
            while i < g.nz {
                let mut ro: Option<usize> = None;
                let mut ri: Option<usize> = None;
                let mut part = false;
                for ii in i..(i + k).min(g.nz) {
                    for j in 0..g.nr {
                        if g.cells[j * g.nz + ii] != 0 {
                            ri = Some(ri.map_or(j, |x: usize| x.min(j)));
                            if ro.map_or(true, |x| j >= x) {
                                ro = Some(j);
                                part = s.mask.get(j * g.nz + ii).copied().unwrap_or(false);
                            }
                        }
                    }
                }
                cols.push(match (ri, ro) {
                    (Some(a), Some(b)) => Some((a as f64 * g.cell, (b + 1) as f64 * g.cell, part)),
                    _ => None,
                });
                i += k;
            }
            // Gewinde dieser Aufspannung, sobald geschnitten: andere Farbe
            let done_threads: Vec<(f64, f64)> = {
                let zones = self.thread_zones(setup);
                let first_thread_t = s.prog.segs.iter().find(|g| g.kind == SKind::Thread).map(|g| g.t0).unwrap_or(f64::INFINITY);
                if s.t > first_thread_t { zones.iter().map(|z| (z.0.min(z.1), z.0.max(z.1))).collect() } else { Vec::new() }
            };
            let gray = simkit::FERTIG3;
            let brown = simkit::ROH3;
            let thr = Color32::from_rgb(120, 215, 225);
            let mut mesh = MeshData::default();
            let mut c = 0;
            while c < cols.len() {
                if cols[c].is_none() {
                    c += 1;
                    continue;
                }
                let c0 = c;
                while c < cols.len() && cols[c].is_some() {
                    c += 1;
                }
                let z_at = |ci: usize| g.z0 + (ci * k) as f64 * g.cell;
                let z_end = |ci: usize| z_at(ci + 1).min(g.z0 + g.nz as f64 * g.cell);
                let z_mid = |ci: usize| (z_at(ci) + z_end(ci)) / 2.0;
                let mut pts: Vec<(f64, f64)> = Vec::new();
                let mut colv: Vec<Color32> = Vec::new();
                let col_for = |z: f64, part: bool| if done_threads.iter().any(|(a, b)| z > *a && z < *b) { thr } else if part { gray } else { brown };
                pts.push((z_at(c0), cols[c0].unwrap().0));
                colv.push(gray);
                pts.push((z_at(c0), cols[c0].unwrap().1));
                colv.push(col_for(z_at(c0), cols[c0].unwrap().2));
                for ci in c0..c {
                    let (_, ro, part) = cols[ci].unwrap();
                    pts.push((z_mid(ci), ro));
                    colv.push(col_for(z_mid(ci), part));
                }
                pts.push((z_end(c - 1), cols[c - 1].unwrap().1));
                colv.push(gray);
                for ci in (c0..c).rev() {
                    let (ri, _, _) = cols[ci].unwrap();
                    pts.push((if ci == c - 1 { z_end(ci) } else { z_mid(ci) }, ri));
                    colv.push(gray);
                }
                let (pts, cv) = smooth_profile(&pts, &colv, 1.2 * g.cell);
                revolve(&mut mesh, &pts, a0, a1, self.seg3, &|e| cv.get(e).copied().unwrap_or(gray), Color32::from_rgb(160, 135, 105));
            }
            self.sim_mesh3 = Some((key, std::sync::Arc::new(mesh)));
        }
        let s = self.sim.as_ref().unwrap();
        let part = self.sim_mesh3.as_ref().unwrap().1.clone();
        let chuck = std::sync::Arc::new(self.chuck_mesh(setup, self.p.stock.diameter / 2.0));
        let mut meshes = vec![chuck, part];
        let th = std::f64::consts::FRAC_PI_2;
        if let Some((ci, pos)) = cur {
            if let Some(t) = tools.iter().find(|t| t.id == s.prog.segs[ci].tool) {
                meshes.push(std::sync::Arc::new(self.tool_mesh(t, pos)));
            }
        }
        crate::gl3d::paint(painter, rect, &self.cam3, meshes);
        let _ = prof;
        if let Some((_, pos)) = cur {
            painter.circle_filled(self.cam3.screen(rect, rev_pt(pos.x, pos.y, th)), 2.5, Color32::RED);
        }
        painter.text(rect.left_bottom() + Vec2::new(10.0, -24.0), egui::Align2::LEFT_BOTTOM, "", egui::FontId::proportional(11.5), Color32::from_gray(150));
        if self.sim.as_ref().map(|s| s.playing).unwrap_or(false) {
            ui.ctx().request_repaint();
        }
    }

    /// Gewählter Einstich/Abstich: Stechmeißel in echter Breite und Bemaßung zur Bezugsfläche zeigen
    fn draw_stech_marker(&self, painter: &egui::Painter, rect: Rect) {
        let Some(op) = self.sel_op.and_then(|i| self.p.ops.get(i)) else { return };
        if op.setup != self.setup || !matches!(op.kind, LOpKind::Abstechen | LOpKind::Einstechen) {
            return;
        }
        let Some(tool) = self.p.tool(op.tool_id) else { return };
        let v = &self.view;
        let w = tool.width.max(0.1);
        let su = self.setup;
        let stock_r = self.p.stock.diameter / 2.0;
        // (rechte Kante des Meißels in Maschinen-Z, Tiefe r, Bemaßung (Bezug, Kante, Text))
        let (edge, depth_r, dim): (f64, f64, Option<(f64, f64, String)>) = match op.kind {
            LOpKind::Abstechen => {
                let e = self.p.part_off_edge(op, su);
                let d = op.part_pos.map(|pr| (self.p.to_machine(su, pr.z_ref), e, format!("{}", fmtn(pr.dist))));
                (e, 0.0, d.or(Some((0.0, e, format!("{} (auto)", fmtn((-e * 100.0).round() / 100.0))))))
            }
            _ => match &op.groove {
                Some(g) => {
                    let near = self.p.to_machine(su, g.pos.z());
                    let (a, b) = g.range();
                    let hi = self.p.to_machine(su, a).max(self.p.to_machine(su, b));
                    (hi, g.d / 2.0, Some((self.p.to_machine(su, g.pos.z_ref), near, fmtn(g.pos.dist))))
                }
                None => return,
            },
        };
        // Einstich von Hand: ganze Einstich-Fläche zeigen (Breite und Grund), Breite bemaßen
        if let (LOpKind::Einstechen, Some(g)) = (op.kind, op.groove.as_ref()) {
            let (a, b) = g.range();
            let (ma, mb) = (self.p.to_machine(su, a), self.p.to_machine(su, b));
            let (lo, hi) = (ma.min(mb), ma.max(mb));
            for sgn in [1.0, -1.0] {
                let r0 = v.sc(rect, P::new(lo, sgn * g.d / 2.0));
                let r1 = v.sc(rect, P::new(hi, sgn * g.surf_r));
                let rr = Rect::from_two_pos(r0, r1);
                painter.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(255, 120, 60, 70));
                painter.rect_stroke(rr, 0.0, Stroke::new(1.5f32, Color32::from_rgb(255, 150, 80)), egui::StrokeKind::Middle);
            }
            // Breite über dem Einstich (Seite ohne Werkzeug)
            let y = -(g.surf_r + 18.0 / v.s);
            let (pa, pb) = (v.sc(rect, P::new(lo, y)), v.sc(rect, P::new(hi, y)));
            let c = Color32::from_rgb(255, 170, 100);
            painter.line_segment([pa, pb], Stroke::new(1.0f32, c));
            for (x, y2) in [(lo, -g.surf_r), (hi, -g.surf_r)] {
                painter.line_segment([v.sc(rect, P::new(x, y2)), v.sc(rect, P::new(x, y))], Stroke::new(0.6f32, c));
            }
            painter.text(Pos2::new((pa.x + pb.x) / 2.0, pa.y + if v.flip { -3.0 } else { 3.0 }), if v.flip { egui::Align2::CENTER_BOTTOM } else { egui::Align2::CENTER_TOP }, format!("Breite {} · Ø{}", fmtn(g.width), fmtn(g.d)), egui::FontId::proportional(12.0), c);
            if g.width + 1e-6 < w {
                painter.text(Pos2::new((pa.x + pb.x) / 2.0, pa.y + if v.flip { -18.0 } else { 18.0 }), egui::Align2::CENTER_CENTER, "schmaler als der Stechmeißel!", egui::FontId::proportional(12.0), Color32::from_rgb(255, 110, 90));
            }
        }
        // Stechmeißel: Klinge von der Kante Richtung Futter, Spitze auf Einstich-Grund
        let top = stock_r + 12.0;
        let p0 = v.sc(rect, P::new(edge - w, depth_r));
        let p1 = v.sc(rect, P::new(edge, top));
        let blade = Rect::from_two_pos(p0, p1);
        painter.rect_filled(blade, 1.0, Color32::from_rgba_unmultiplied(240, 200, 60, 150));
        painter.rect_stroke(blade, 1.0, Stroke::new(1.5f32, Color32::from_rgb(255, 230, 120)), egui::StrokeKind::Inside);
        // Schneidenkanten beschriften
        let tip_l = v.sc(rect, P::new(edge - w, depth_r));
        let tip_r = v.sc(rect, P::new(edge, depth_r));
        painter.circle_filled(tip_l, 3.0, Color32::RED);
        let lab = v.sc(rect, P::new(edge - w / 2.0, top));
        painter.text(lab + Vec2::new(0.0, if v.flip { 4.0 } else { -4.0 }), if v.flip { egui::Align2::CENTER_TOP } else { egui::Align2::CENTER_BOTTOM }, format!("Stechmeißel {} mm", fmtn(w)), egui::FontId::proportional(11.5), Color32::from_rgb(255, 230, 120));
        let _ = tip_r;
        // Bemaßung: Bezugsfläche bis zur Kante, auf der Seite ohne Werkzeug
        if let Some((zref, zedge, txt)) = dim {
            let dimc = Color32::from_rgb(120, 190, 255);
            let st = Stroke::new(1.0f32, dimc);
            let y = -(stock_r + 42.0 / v.s);
            let a = v.sc(rect, P::new(zref, y));
            let b = v.sc(rect, P::new(zedge, y));
            let ra = v.sc(rect, P::new(zref, 0.0));
            let rb = v.sc(rect, P::new(zedge, 0.0));
            painter.line_segment([ra, a], Stroke::new(0.6f32, dimc));
            painter.line_segment([rb, b], Stroke::new(0.6f32, dimc));
            painter.line_segment([a, b], st);
            for (p, q) in [(a, b), (b, a)] {
                let d = (q - p).normalized() * 7.0;
                let n = Vec2::new(-d.y, d.x) * 0.4;
                painter.add(Shape::convex_polygon(vec![p, p + d + n, p + d - n], dimc, Stroke::NONE));
            }
            let m = Pos2::new((a.x + b.x) / 2.0, a.y);
            painter.text(m + Vec2::new(0.0, if v.flip { -3.0 } else { 3.0 }), if v.flip { egui::Align2::CENTER_BOTTOM } else { egui::Align2::CENTER_TOP }, txt, egui::FontId::proportional(13.0), dimc);
        }
    }

    // ------------------------------------------------------------- Skizze zeichnen

    fn sk_hover(&self, rect: Rect, pos: Pos2) -> SkSel {
        let Some(sk) = &self.p.sketch else { return SkSel::Nichts };
        let v = &self.view;
        for (r, ci) in &self.sk_labels {
            if r.expand(3.0).contains(pos) {
                return SkSel::Mass(*ci);
            }
        }
        let mut best: Option<(f32, usize)> = None;
        for (i, p) in sk.pts.iter().enumerate() {
            let d = v.sc(rect, p.p()).distance(pos);
            if d < 9.0 && best.map_or(true, |b| d < b.0) {
                best = Some((d, i));
            }
        }
        if let Some((_, i)) = best {
            return SkSel::Punkt(i);
        }
        let w = v.w(rect, pos);
        let tol = 7.0 / v.s;
        let mut be: Option<(f64, usize)> = None;
        for (i, e) in sk.edges.iter().enumerate() {
            let d = dist_point_seg(w, sk.pts[e.a].p(), sk.pts[e.b].p());
            if d < tol && be.map_or(true, |b| d < b.0) {
                be = Some((d, i));
            }
        }
        if let Some((_, i)) = be {
            return SkSel::Kante(i);
        }
        // Kreise (Fräs-Skizze): Klick auf den Kreisrand
        for (ci, c) in sk.cons.iter().enumerate() {
            if let Con::Circle(p, d) = *c {
                if let Some(pt) = sk.pts.get(p) {
                    if (w.dist(pt.p()) - d / 2.0).abs() < tol {
                        return SkSel::Mass(ci);
                    }
                }
            }
        }
        SkSel::Nichts
    }

    /// Fangen: vorhandener Punkt, Achse, Raster, waagrecht/senkrecht
    fn sk_snap(&self, rect: Rect, pos: Pos2, from: Option<P>) -> (P, Option<usize>, bool, Option<char>) {
        if let SkSel::Punkt(i) = self.sk_hover(rect, pos) {
            let p = self.p.sketch.as_ref().unwrap().pts[i].p();
            return (p, Some(i), p.y.abs() < 1e-9, None);
        }
        let w = self.view.w(rect, pos);
        let tol = 9.0 / self.view.s;
        let g = self.snap.max(0.001);
        let free = self.sk_free();
        let mut q = P::new((w.x / g).round() * g, if free { (w.y / g).round() * g } else { ((w.y / g).round() * g).max(0.0) });
        let mut axis = false;
        if w.y.abs() < tol && !free {
            q.y = 0.0;
            axis = true;
        }
        let mut hv = None;
        if let Some(f) = from {
            if (w.y - f.y).abs() < tol && !axis {
                q.y = f.y;
                hv = Some('H');
            } else if (w.x - f.x).abs() < tol {
                q.x = f.x;
                hv = Some('V');
            }
            if axis && f.y.abs() < 1e-9 {
                hv = Some('H');
            }
        }
        (q, None, axis, hv)
    }

    fn sketch_canvas(&mut self, ui: &mut egui::Ui, resp: &egui::Response, painter: &egui::Painter) {
        let rect = resp.rect;
        if self.p.sketch.is_none() {
            self.p.sketch = Some(Sketch::default());
        }
        if self.sk_mill {
            // Draufsicht: Y zeigt immer nach oben
            self.view.flip = false;
        }
        if !self.view.fitted && self.sk_mill {
            let sk = self.p.sketch.as_ref().unwrap();
            let mut bb = BBox::empty();
            for p in &sk.pts {
                bb.add(p.p());
            }
            for c in &sk.cons {
                if let Con::Circle(ci, d) = c {
                    if let Some(pt) = sk.pts.get(*ci) {
                        bb.add(P::new(pt.p().x - d / 2.0, pt.p().y - d / 2.0));
                        bb.add(P::new(pt.p().x + d / 2.0, pt.p().y + d / 2.0));
                    }
                }
            }
            if bb.is_valid() {
                bb.add(P::new(0.0, 0.0));
                let w = (bb.max.x - bb.min.x).max(10.0) + 20.0;
                let h = (bb.max.y - bb.min.y).max(10.0) + 20.0;
                self.view.c = P::new((bb.min.x + bb.max.x) / 2.0, (bb.min.y + bb.max.y) / 2.0);
                self.view.s = ((rect.width() as f64 / w).min(rect.height() as f64 / h) * 0.85).clamp(0.05, 500.0);
            } else {
                // leer: Nullpunkt links unten, ca. 100 x 70 mm sichtbar
                self.view.s = ((rect.width() as f64 / 120.0).min(rect.height() as f64 / 90.0)).clamp(0.5, 50.0);
                self.view.c = P::new(rect.width() as f64 / self.view.s / 2.0 - 10.0, rect.height() as f64 / self.view.s / 2.0 - 10.0);
            }
            self.view.fitted = true;
        }
        if !self.view.fitted {
            let sk = self.p.sketch.as_ref().unwrap();
            let mut bb = BBox::empty();
            for p in &sk.pts {
                bb.add(p.p());
            }
            if bb.is_valid() {
                bb.add(P::new(bb.min.x, -bb.max.y));
                bb.min.x -= 10.0;
                bb.max.x += 10.0;
                self.view.fit(bb, rect);
            } else {
                self.view.c = P::new(-30.0, 10.0);
                self.view.s = 8.0;
                self.view.fitted = true;
            }
        }
        self.view_input(ui, resp);
        // Hintergrund zuerst – Vorschauen der Werkzeuge liegen darüber
        self.draw_axes(painter, rect);
        let hover_pos = resp.hover_pos();
        let hover = hover_pos.map(|p| self.sk_hover(rect, p)).unwrap_or(SkSel::Nichts);
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let del = !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace));

        match self.sk_tool {
            SkTool::Linie => {
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let from = self.sk_last.map(|i| self.p.sketch.as_ref().unwrap().pts[i].p());
                        let (q, hit, axis, hv) = self.sk_snap(rect, pos, from);
                        let sk = self.p.sketch.as_mut().unwrap();
                        let idx = match hit {
                            Some(i) => i,
                            None => {
                                sk.pts.push(SkPt { z: q.x, r: q.y, corner: Corner::None });
                                let i = sk.pts.len() - 1;
                                if axis {
                                    sk.cons.push(Con::Axis(i));
                                }
                                i
                            }
                        };
                        match self.sk_last {
                            None => self.sk_last = Some(idx),
                            Some(last) if last != idx => {
                                sk.edges.push(SkEdge { a: last, b: idx, radius: 0.0 });
                                let e = sk.edges.len() - 1;
                                match hv {
                                    Some('H') => sk.cons.push(Con::H(e)),
                                    Some('V') => sk.cons.push(Con::V(e)),
                                    _ => {}
                                }
                                self.sk_last = if hit.is_some() { None } else { Some(idx) };
                                self.sk_solve(None);
                            }
                            _ => {}
                        }
                    }
                }
                if resp.secondary_clicked() || esc {
                    self.sk_last = None;
                }
            }
            SkTool::Kreis | SkTool::Rechteck => {
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let (q, hit, _, _) = self.sk_snap(rect, pos, self.sk_first);
                        let q = hit.map(|i| self.p.sketch.as_ref().unwrap().pts[i].p()).unwrap_or(q);
                        match self.sk_first {
                            None => self.sk_first = Some(q),
                            Some(a) => {
                                let sk = self.p.sketch.as_mut().unwrap();
                                if self.sk_tool == SkTool::Kreis {
                                    let d = 2.0 * a.dist(q);
                                    if d > 1e-3 {
                                        let c = sk.pts.iter().position(|p| p.p().dist(a) < 1e-9).unwrap_or_else(|| {
                                            sk.pts.push(SkPt { z: a.x, r: a.y, corner: Corner::None });
                                            sk.pts.len() - 1
                                        });
                                        sk.cons.push(Con::Circle(c, (d * 1000.0).round() / 1000.0));
                                    }
                                } else if (q.x - a.x).abs() > 1e-3 && (q.y - a.y).abs() > 1e-3 {
                                    let n0 = sk.pts.len();
                                    for (x, y) in [(a.x, a.y), (q.x, a.y), (q.x, q.y), (a.x, q.y)] {
                                        sk.pts.push(SkPt { z: x, r: y, corner: Corner::None });
                                    }
                                    let e0 = sk.edges.len();
                                    for k in 0..4 {
                                        sk.edges.push(SkEdge { a: n0 + k, b: n0 + (k + 1) % 4, radius: 0.0 });
                                    }
                                    sk.cons.extend([Con::H(e0), Con::V(e0 + 1), Con::H(e0 + 2), Con::V(e0 + 3)]);
                                }
                                self.sk_first = None;
                                self.sk_solve(None);
                            }
                        }
                    }
                }
                if resp.secondary_clicked() || esc {
                    self.sk_first = None;
                }
                // Vorschau
                if let (Some(a), Some(hp)) = (self.sk_first, hover_pos) {
                    let (q, _, _, _) = self.sk_snap(rect, hp, Some(a));
                    let v = &self.view;
                    let col = Color32::from_rgb(255, 200, 120);
                    if self.sk_tool == SkTool::Kreis {
                        let r = (a.dist(q) * v.s) as f32;
                        painter.circle_stroke(v.sc(rect, a), r, Stroke::new(1.5f32, col));
                        painter.text(hp + Vec2::new(14.0, -14.0), egui::Align2::LEFT_BOTTOM, format!("Ø {}", fmtn(2.0 * a.dist(q))), egui::FontId::proportional(13.0), col);
                    } else {
                        painter.rect_stroke(Rect::from_two_pos(v.sc(rect, a), v.sc(rect, q)), 0.0, Stroke::new(1.5f32, col), egui::StrokeKind::Middle);
                        painter.text(hp + Vec2::new(14.0, -14.0), egui::Align2::LEFT_BOTTOM, format!("{} × {}", fmtn((q.x - a.x).abs()), fmtn((q.y - a.y).abs())), egui::FontId::proportional(13.0), col);
                    }
                }
            }
            SkTool::Auswahl => {
                let shift = ui.input(|i| i.modifiers.shift || i.modifiers.ctrl);
                if resp.drag_started_by(egui::PointerButton::Primary) {
                    if let SkSel::Punkt(i) = hover {
                        self.sk_drag = Some(i);
                        if !self.sk_multi.contains(&SkSel::Punkt(i)) {
                            self.sk_multi.clear();
                        }
                        self.sk_sel = SkSel::Punkt(i);
                    } else if hover == SkSel::Nichts || matches!(hover, SkSel::Kante(_)) {
                        // Auswahlrahmen aufziehen
                        self.sk_box = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                        if !shift {
                            self.sk_multi.clear();
                        }
                    }
                }
                if let Some(i) = self.sk_drag {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let w = self.view.w(rect, pos);
                        let g = self.snap.max(0.001);
                        let free = self.sk_free();
                        let q = P::new((w.x / g).round() * g, if free { (w.y / g).round() * g } else { ((w.y / g).round() * g).max(0.0) });
                        // ausgewählte Punkte mitnehmen
                        let group: Vec<usize> = self.sk_multi.iter().filter_map(|x| if let SkSel::Punkt(k) = x { Some(*k) } else { None }).filter(|k| *k != i).collect();
                        if !group.is_empty() {
                            if let Some(sk) = self.p.sketch.as_mut() {
                                let d = q.sub(sk.pts[i].p());
                                for k in group {
                                    if let Some(pt) = sk.pts.get_mut(k) {
                                        pt.z += d.x;
                                        pt.r = if free { pt.r + d.y } else { (pt.r + d.y).max(0.0) };
                                    }
                                }
                            }
                        }
                        self.sk_solve(Some((i, q)));
                    }
                    if !resp.dragged() {
                        self.sk_drag = None;
                        self.sk_solve(None);
                    }
                }
                if let Some(start) = self.sk_box {
                    if let Some(cur) = ui.input(|i| i.pointer.interact_pos()) {
                        let r = Rect::from_two_pos(start, cur);
                        // links -> rechts: nur ganz innen liegende Elemente; rechts -> links: alles, was der Rahmen berührt
                        let crossing = cur.x < start.x;
                        self.sk_box_draw = Some((r, crossing));
                        if !ui.input(|i| i.pointer.primary_down()) {
                            self.sk_box_draw = None;
                            self.sk_box = None;
                            if r.width() > 4.0 || r.height() > 4.0 {
                                let sk = self.p.sketch.as_ref().unwrap();
                                let v = &self.view;
                                let inside = |q: P| r.contains(v.sc(rect, q));
                                let mut sel: Vec<SkSel> = Vec::new();
                                for (i, pt) in sk.pts.iter().enumerate() {
                                    if inside(pt.p()) {
                                        sel.push(SkSel::Punkt(i));
                                    }
                                }
                                for (i, e) in sk.edges.iter().enumerate() {
                                    let (a, b) = (sk.pts[e.a].p(), sk.pts[e.b].p());
                                    let n = 16;
                                    let samples: Vec<P> = (0..=n).map(|k| a.lerp(b, k as f64 / n as f64)).collect();
                                    let hit = if crossing { samples.iter().any(|q| inside(*q)) } else { inside(a) && inside(b) };
                                    if hit {
                                        sel.push(SkSel::Kante(i));
                                        if crossing {
                                            for q in [e.a, e.b] {
                                                if !sel.contains(&SkSel::Punkt(q)) {
                                                    sel.push(SkSel::Punkt(q));
                                                }
                                            }
                                        }
                                    }
                                }
                                for x in sel {
                                    if !self.sk_multi.contains(&x) {
                                        self.sk_multi.push(x);
                                    }
                                }
                                self.sk_sel = SkSel::Nichts;
                                let (np, ne) = (
                                    self.sk_multi.iter().filter(|x| matches!(x, SkSel::Punkt(_))).count(),
                                    self.sk_multi.iter().filter(|x| matches!(x, SkSel::Kante(_))).count(),
                                );
                                self.status = format!("{} Punkte, {} Linien ausgewählt – Entf löscht, Punkt ziehen verschiebt alle", np, ne);
                            }
                        }
                    }
                }
                if resp.clicked() {
                    if shift && hover != SkSel::Nichts {
                        if let Some(k) = self.sk_multi.iter().position(|x| *x == hover) {
                            self.sk_multi.remove(k);
                        } else {
                            self.sk_multi.push(hover);
                        }
                    } else {
                        self.sk_multi.clear();
                        self.sk_sel = hover;
                    }
                }
                if resp.double_clicked() {
                    match hover {
                        SkSel::Mass(ci) => self.open_dim_popup(ci, hover_pos.unwrap_or_default(), false),
                        SkSel::Punkt(i) => self.dim_point(i, hover_pos.unwrap_or_default()),
                        SkSel::Kante(e) => self.dim_edge(e, hover_pos.unwrap_or_default()),
                        _ => {}
                    }
                }
                if del {
                    self.sk_delete_selection();
                }
                if esc {
                    self.sk_sel = SkSel::Nichts;
                    self.sk_multi.clear();
                }
            }
            SkTool::Bemassung => {
                let dref = hover_pos.and_then(|hp| self.dim_hover(rect, hp, hover));
                if resp.clicked() {
                    let at = resp.interact_pointer_pos().unwrap_or_default();
                    let mw = self.view.w(rect, at);
                    match (self.sk_dim.len(), dref, hover) {
                        // vorhandenes Maß anklicken = ändern
                        (0, None, SkSel::Mass(ci)) => self.open_dim_popup(ci, at, false),
                        (0, Some(d), _) => {
                            self.sk_dim.push(d);
                            self.status = "Zweites Element anklicken (Punkt, Linie, Kreis, Nullpunkt, Achse) – oder ins Leere klicken, um das Maß zu setzen".into();
                        }
                        (1, Some(d), _) if d != self.sk_dim[0] => self.sk_dim.push(d),
                        (0, None, _) => {}
                        _ => {
                            let picks = std::mem::take(&mut self.sk_dim);
                            self.dim_place(&picks, mw, at);
                        }
                    }
                }
                if esc || resp.secondary_clicked() {
                    self.sk_dim.clear();
                }
                // Vorschau des Maßes an der Maus
                if let Some(hp) = hover_pos {
                    if !self.sk_dim.is_empty() {
                        let mw = self.view.w(rect, hp);
                        let mut picks = self.sk_dim.clone();
                        // über einem zweiten Element: Maß mit diesem zeigen
                        if picks.len() == 1 {
                            if let Some(d) = dref.filter(|d| *d != picks[0]) {
                                picks.push(d);
                            }
                        }
                        match self.dim_candidate(&picks, mw) {
                            Ok(c) => self.draw_dim_preview(painter, rect, &c, hp),
                            Err(msg) => {
                                painter.text(hp + Vec2::new(14.0, -14.0), egui::Align2::LEFT_BOTTOM, msg, egui::FontId::proportional(12.5), Color32::from_rgb(255, 150, 120));
                            }
                        }
                    }
                }
                // gewählte Bezüge markieren
                for d in self.sk_dim.clone() {
                    self.mark_dimref(painter, rect, d, ORANGE);
                }
                if let Some(d) = dref {
                    if !self.sk_dim.contains(&d) {
                        self.mark_dimref(painter, rect, d, Color32::from_rgb(255, 200, 120));
                    }
                }
            }
            SkTool::Ecke => {
                if resp.clicked() {
                    if let SkSel::Punkt(i) = hover {
                        let sk = self.p.sketch.as_ref().unwrap();
                        if sk.degree(i) == 2 {
                            let (kind, value) = match sk.pts[i].corner {
                                Corner::None => (1, 1.0),
                                Corner::Radius(v) => (1, v),
                                Corner::Fase(v) => (2, v),
                            };
                            self.sk_popup = Some(SkPopup::Ecke { pt: i, kind, value, at: resp.interact_pointer_pos().unwrap_or_default() });
                        } else {
                            self.status = "Rundung/Fase geht nur an Ecken mit genau zwei Linien.".into();
                        }
                    }
                }
            }
            SkTool::Bez(kind) => {
                if resp.clicked() {
                    if let SkSel::Kante(e) = hover {
                        let straight = self.p.sketch.as_ref().map_or(false, |sk| sk.edges[e].radius == 0.0);
                        let shares = |sk: &Sketch, a: usize, b: usize| {
                            let (x, y) = (sk.edges[a], sk.edges[b]);
                            x.a == y.a || x.a == y.b || x.b == y.a || x.b == y.b
                        };
                        let tan_bad = kind == 3
                            && self.sk_last.map_or(false, |f| {
                                let sk = self.p.sketch.as_ref().unwrap();
                                f != e && (!shares(sk, f, e) || (sk.edges[f].radius == 0.0 && sk.edges[e].radius == 0.0))
                            });
                        if !straight && kind != 3 {
                            self.status = "Diese Beziehung geht nur zwischen geraden Linien".into();
                        } else if tan_bad {
                            self.status = "Tangential: Linie und Bogen (oder zwei Bögen) müssen sich in einem Punkt treffen".into();
                            self.sk_last = None;
                        } else {
                            match self.sk_last {
                                None => {
                                    self.sk_last = Some(e);
                                    self.sk_sel = SkSel::Kante(e);
                                }
                                Some(first) if first != e => {
                                    let c = match kind {
                                        0 => Con::Perp(first, e),
                                        1 => Con::Par(first, e),
                                        3 => Con::Tan(first, e),
                                        _ => Con::Equal(first, e),
                                    };
                                    if let Some(sk) = self.p.sketch.as_mut() {
                                        // H/V der zweiten Linie würde sich widersprechen
                                        if kind < 2 {
                                            sk.cons.retain(|x| *x != Con::H(e) && *x != Con::V(e));
                                        }
                                        sk.cons.push(c);
                                    }
                                    let err = self.sk_solve(None);
                                    if err > 1e-4 {
                                        if let Some(sk) = self.p.sketch.as_mut() {
                                            sk.cons.pop();
                                        }
                                        self.sk_solve(None);
                                        self.status = "Diese Beziehung widerspricht den vorhandenen Maßen/Bedingungen".into();
                                    }
                                    self.sk_last = None;
                                    self.sk_sel = SkSel::Nichts;
                                }
                                _ => {}
                            }
                        }
                    } else {
                        self.sk_last = None;
                    }
                }
            }
            SkTool::Bogen => {
                if resp.clicked() {
                    if let SkSel::Kante(e) = hover {
                        let sk = self.p.sketch.as_ref().unwrap();
                        let (a, b) = sk.edge_line(e);
                        let cur = sk.edges[e].radius;
                        let value = if cur != 0.0 { cur } else { a.dist(b) * 0.8 };
                        self.sk_popup = Some(SkPopup::Bogen { edge: e, value, at: resp.interact_pointer_pos().unwrap_or_default() });
                    }
                }
            }
        }

        // --- Zeichnen
        let v = &self.view;
        let sk = self.p.sketch.as_ref().unwrap();
        // Werkzeugform: Umriss füllen und Spitze markieren
        if self.sk_tool_target.is_some() {
            if let Ok(poly) = sk.closed_polygon() {
                let pts: Vec<Pos2> = poly.iter().map(|p| v.sc(rect, *p)).collect();
                painter.add(Shape::Path(egui::epaint::PathShape::closed_line(pts.clone(), Stroke::new(5.0f32, Color32::from_rgba_unmultiplied(240, 200, 60, 60)))));
            }
            let o = v.sc(rect, P::new(0.0, 0.0));
            painter.circle_filled(o, 5.0, Color32::RED);
            painter.text(o + Vec2::new(8.0, 8.0), egui::Align2::LEFT_TOP, "Spitze (Bezugspunkt)", egui::FontId::proportional(12.0), Color32::from_rgb(255, 130, 130));
        }
        // fertiges Profil (inkl. Ecken) leicht gefüllt
        for l in self.p.base.loops.iter().filter(|_| !self.sk_free()) {
            let mut pts: Vec<Pos2> = l.iter().map(|p| v.sc(rect, *p)).collect();
            pts.push(pts[0]);
            painter.add(Shape::line(pts.clone(), Stroke::new(5.0f32, Color32::from_rgba_unmultiplied(120, 140, 170, 50))));
            let mirror: Vec<Pos2> = l.iter().map(|p| v.sc(rect, P::new(p.x, -p.y))).collect();
            painter.add(Shape::closed_line(mirror, Stroke::new(1.0f32, Color32::from_rgb(90, 95, 105))));
        }
        let (gekuerzt, ecken) = sk.corner_cuts();
        for (i, e) in sk.edges.iter().enumerate() {
            let (a, b) = (sk.pts[e.a].p(), sk.pts[e.b].p());
            let sel = self.sk_sel == SkSel::Kante(i) || self.sk_multi.contains(&SkSel::Kante(i)) || self.sk_dim.contains(&DimRef::Edge(i));
            let hov = hover == SkSel::Kante(i);
            let col = if sel { ORANGE } else if hov { Color32::from_rgb(255, 200, 120) } else { Color32::from_rgb(235, 238, 245) };
            if e.radius != 0.0 {
                let chord = a.dist(b);
                let rad = e.radius.abs().max(chord / 2.0 + 1e-9);
                let h = (rad * rad - chord * chord / 4.0).max(0.0).sqrt();
                let dir = b.sub(a).norm();
                let side = if e.radius > 0.0 { 1.0 } else { -1.0 };
                let c = a.lerp(b, 0.5).add(dir.left().mul(h * side));
                let seg = PSeg::arc_minor(a, b, c);
                let pts: Vec<Pos2> = seg.points(0.01).iter().map(|p| v.sc(rect, *p)).collect();
                painter.add(Shape::line(pts, Stroke::new(2.0f32, col)));
            } else {
                // an Rundungen und Fasen endet die Linie, bis zur gedachten Ecke geht es nur dünn weiter
                let (p, q) = gekuerzt[i];
                for (x, y) in [(a, p), (q, b)] {
                    if x.dist(y) > 1e-9 {
                        painter.line_segment([v.sc(rect, x), v.sc(rect, y)], Stroke::new(1.0f32, Color32::from_rgba_unmultiplied(120, 140, 170, 110)));
                    }
                }
                painter.line_segment([v.sc(rect, p), v.sc(rect, q)], Stroke::new(2.0f32, col));
            }
        }
        for s in ecken.iter().flatten() {
            let pts: Vec<Pos2> = s.points(0.01).iter().map(|p| v.sc(rect, *p)).collect();
            painter.add(Shape::line(pts, Stroke::new(2.0f32, Color32::from_rgb(235, 238, 245))));
        }
        // Bedingungs-Symbole
        for c in &sk.cons {
            match *c {
                Con::H(e) | Con::V(e) => {
                    if let Some(ed) = sk.edges.get(e) {
                        let m = sk.pts[ed.a].p().lerp(sk.pts[ed.b].p(), 0.5);
                        let txt = if matches!(c, Con::H(_)) { "H" } else { "V" };
                        let off = if matches!(c, Con::H(_)) { Vec2::new(0.0, 9.0) } else { Vec2::new(-9.0, 0.0) };
                        painter.text(v.sc(rect, m) + off, egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(10.0), Color32::from_rgb(120, 200, 120));
                    }
                }
                Con::Axis(p) => {
                    if let Some(pt) = sk.pts.get(p) {
                        painter.circle_stroke(v.sc(rect, pt.p()), 6.0, Stroke::new(1.0f32, Color32::from_rgb(120, 200, 120)));
                    }
                }
                Con::Perp(e1, e2) | Con::Par(e1, e2) | Con::Equal(e1, e2) | Con::Tan(e1, e2) => {
                    let g = Color32::from_rgb(120, 200, 120);
                    let st = Stroke::new(1.3f32, g);
                    for e in [e1, e2] {
                        let Some(ed) = sk.edges.get(e) else { continue };
                        let (a, b) = (v.sc(rect, sk.pts[ed.a].p()), v.sc(rect, sk.pts[ed.b].p()));
                        let d = (b - a).normalized();
                        let n = Vec2::new(-d.y, d.x);
                        let m = a + (b - a) * 0.5 + n * 12.0 + d * 10.0;
                        painter.rect_filled(Rect::from_center_size(m, Vec2::splat(13.0)), 2.0, Color32::from_rgb(30, 40, 32));
                        match c {
                            Con::Perp(..) => {
                                painter.line_segment([m + Vec2::new(-4.5, 4.5), m + Vec2::new(4.5, 4.5)], st);
                                painter.line_segment([m + Vec2::new(0.0, 4.5), m + Vec2::new(0.0, -4.5)], st);
                            }
                            Con::Par(..) => {
                                painter.line_segment([m + Vec2::new(-3.5, 4.5), m + Vec2::new(-0.5, -4.5)], st);
                                painter.line_segment([m + Vec2::new(0.5, 4.5), m + Vec2::new(3.5, -4.5)], st);
                            }
                            Con::Tan(..) => {
                                painter.circle_stroke(m + Vec2::new(0.0, 1.5), 3.2, st);
                                painter.line_segment([m + Vec2::new(-5.0, -2.2), m + Vec2::new(5.0, -2.2)], st);
                            }
                            _ => {
                                painter.line_segment([m + Vec2::new(-4.0, -2.0), m + Vec2::new(4.0, -2.0)], st);
                                painter.line_segment([m + Vec2::new(-4.0, 2.0), m + Vec2::new(4.0, 2.0)], st);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // Punkte
        for (i, p) in sk.pts.iter().enumerate() {
            let sel = self.sk_sel == SkSel::Punkt(i) || self.sk_multi.contains(&SkSel::Punkt(i));
            let hov = hover == SkSel::Punkt(i);
            let q = v.sc(rect, p.p());
            let col = if sel { ORANGE } else if hov { Color32::from_rgb(255, 200, 120) } else { Color32::from_rgb(120, 200, 255) };
            painter.rect_filled(Rect::from_center_size(q, Vec2::splat(if sel || hov { 8.0 } else { 6.0 })), 1.0, col);
            match p.corner {
                Corner::Radius(r) => {
                    painter.text(q + Vec2::new(8.0, -10.0), egui::Align2::LEFT_BOTTOM, format!("R{}", fmtn(r)), egui::FontId::proportional(11.0), DIMCOL);
                }
                Corner::Fase(f) => {
                    painter.text(q + Vec2::new(8.0, -10.0), egui::Align2::LEFT_BOTTOM, format!("{}×45°", fmtn(f)), egui::FontId::proportional(11.0), DIMCOL);
                }
                Corner::None => {}
            }
        }
        // Bemaßungen
        let labels = self.draw_dims(painter, rect, hover);
        // Gummiband
        if self.sk_tool == SkTool::Linie {
            if let Some(pos) = hover_pos {
                let from = self.sk_last.map(|i| sk.pts[i].p());
                let (q, _, axis, hv) = self.sk_snap(rect, pos, from);
                if let Some(f) = from {
                    painter.line_segment([v.sc(rect, f), v.sc(rect, q)], Stroke::new(2.0f32, ORANGE));
                    let mut t = format!("L {}", fmtn(f.dist(q)));
                    if let Some(c) = hv {
                        t += &format!("  {}", if c == 'H' { "waagrecht" } else { "senkrecht" });
                    }
                    painter.text(v.sc(rect, q) + Vec2::new(12.0, -12.0), egui::Align2::LEFT_BOTTOM, t, egui::FontId::proportional(13.0), ORANGE);
                }
                painter.circle_filled(v.sc(rect, q), 4.0, ORANGE);
                let txt = if self.sk_mill { format!("X {}  Y {}", fmtn(q.x), fmtn(q.y)) } else { format!("Z {}  Ø {}{}", fmtn(q.x), fmtn(2.0 * q.y), if axis { "  (Achse)" } else { "" }) };
                painter.text(v.sc(rect, q) + Vec2::new(12.0, 6.0), egui::Align2::LEFT_TOP, txt, egui::FontId::monospace(11.0), Color32::from_gray(200));
            }
        }
        let hint = match self.sk_tool {
            SkTool::Linie => "LINIE: Startpunkt klicken, dann jeden weiteren Punkt. Rechtsklick/Esc beendet den Linienzug. Fängt an Punkten, an der Achse, waagrecht/senkrecht.",
            SkTool::Auswahl => "AUSWAHL: Punkt ziehen · Rahmen aufziehen = mehrere auswählen (nach rechts: ganz innen, nach links: berührt) · Umschalt+Klick = dazu · Entf = löschen",
            SkTool::Bemassung => match self.sk_dim.len() {
                0 => "BEMASSUNG: Element anklicken (Linie, Kreis, Bogen, Punkt, Nullpunkt, Achse) · vorhandenes Maß anklicken = ändern",
                _ => "BEMASSUNG: zweites Element anklicken oder ins Leere klicken = Maß setzen · zwei Punkte: Maus darüber/darunter = waagrecht, links/rechts = senkrecht, schräg = direkt · Esc = abbrechen",
            },
            SkTool::Ecke => "RUNDUNG/FASE: Ecke anklicken und Radius oder Fase eintragen",
            SkTool::Bogen => "BOGEN: Linie anklicken und Radius eintragen (0 = wieder Linie)",
            SkTool::Bez(0) => if self.sk_last.is_some() { "RECHTWINKLIG: jetzt die zweite Linie anklicken" } else { "RECHTWINKLIG: erste Linie anklicken" },
            SkTool::Bez(1) => if self.sk_last.is_some() { "PARALLEL: jetzt die zweite Linie anklicken" } else { "PARALLEL: erste Linie anklicken" },
            SkTool::Bez(3) => if self.sk_last.is_some() { "TANGENTIAL: jetzt den anschließenden Bogen bzw. die Linie anklicken" } else { "TANGENTIAL: Linie oder Bogen anklicken" },
            SkTool::Bez(_) => if self.sk_last.is_some() { "GLEICH LANG: jetzt die zweite Linie anklicken" } else { "GLEICH LANG: erste Linie anklicken" },
            SkTool::Kreis => if self.sk_first.is_some() { "KREIS: Radius aufziehen und klicken – Ø danach mit Bemaßung genau einstellen" } else { "KREIS: Mittelpunkt klicken" },
            SkTool::Rechteck => if self.sk_first.is_some() { "RECHTECK: zweite Ecke klicken" } else { "RECHTECK: erste Ecke klicken" },
        };
        painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, hint, egui::FontId::proportional(13.0), ORANGE);
        if let Some((r, crossing)) = self.sk_box_draw.filter(|_| self.sk_box.is_some()) {
            let col = if crossing { Color32::from_rgb(120, 230, 140) } else { Color32::from_rgb(110, 170, 255) };
            painter.rect_filled(r, 0.0, col.gamma_multiply(0.12));
            painter.rect_stroke(r, 0.0, Stroke::new(1.2f32, col), egui::StrokeKind::Inside);
        }
        if let Some(w) = hover_pos.map(|p| v.w(rect, p)) {
            let txt = if self.sk_mill { format!("X {:.2}  Y {:.2}", w.x, w.y) } else if self.sk_tool_target.is_some() { format!("Z {:.2}  H {:.2}", w.x, w.y) } else { format!("Z {:.2}  Ø {:.2}", w.x, 2.0 * w.y.abs()) };
            painter.text(rect.right_bottom() + Vec2::new(-8.0, -6.0), egui::Align2::RIGHT_BOTTOM, txt, egui::FontId::monospace(12.0), Color32::GRAY);
        }
        self.sk_labels = labels;
    }

    /// Bemaßungen zeichnen; liefert Klickflächen der Maßzahlen
    fn draw_dims(&self, painter: &egui::Painter, rect: Rect, hover: SkSel) -> Vec<(Rect, usize)> {
        let v = &self.view;
        let sk = self.p.sketch.as_ref().unwrap();
        let mut out = Vec::new();
        let rmax = sk.pts.iter().map(|p| p.r).fold(0.0, f64::max);
        let font = egui::FontId::proportional(13.0);
        let mut row_below = 0;
        let mut row_above = 0;
        let label = |out: &mut Vec<(Rect, usize)>, at: Pos2, txt: String, ci: usize, align: egui::Align2| {
            let hl = self.sk_sel == SkSel::Mass(ci) || hover == SkSel::Mass(ci);
            let col = if hl { ORANGE } else { DIMCOL };
            let galley = painter.layout_no_wrap(txt, font.clone(), col);
            let r = align.anchor_size(at, galley.size());
            painter.rect_filled(r.expand(2.0), 2.0, Color32::from_rgba_unmultiplied(24, 26, 30, 220));
            painter.galley(r.min, galley, col);
            out.push((r, ci));
        };
        let arrow = |a: Pos2, b: Pos2, col: Color32| {
            painter.line_segment([a, b], Stroke::new(1.0f32, col));
            let d = (b - a).normalized();
            let n = Vec2::new(-d.y, d.x);
            for (tip, dir) in [(a, d), (b, -d)] {
                painter.line_segment([tip, tip + dir * 7.0 + n * 3.0], Stroke::new(1.0f32, col));
                painter.line_segment([tip, tip + dir * 7.0 - n * 3.0], Stroke::new(1.0f32, col));
            }
        };
        for (ci, c) in sk.cons.iter().enumerate() {
            let col = if self.sk_sel == SkSel::Mass(ci) || hover == SkSel::Mass(ci) { ORANGE } else { DIMCOL };
            if self.sk_mill {
                // Fräs-Skizze: Lage-Maße von den Achsen aus, Kreise mit Ø
                match *c {
                    Con::Dia(p, d) => {
                        let Some(pt) = sk.pts.get(p) else { continue };
                        let a = v.sc(rect, P::new(pt.z, 0.0));
                        let b = v.sc(rect, pt.p());
                        let x = a.x - 10.0;
                        painter.line_segment([b, Pos2::new(x - 4.0, b.y)], Stroke::new(0.6f32, col));
                        if (a.y - b.y).abs() > 1.0 {
                            arrow(Pos2::new(x, a.y), Pos2::new(x, b.y), col);
                        }
                        label(&mut out, Pos2::new(x - 3.0, (a.y + b.y) / 2.0), format!("Y{}", fmtn(d / 2.0)), ci, egui::Align2::RIGHT_CENTER);
                        continue;
                    }
                    Con::DistZ(a, b, d) => {
                        // waagrechter Abstand knapp über dem höheren Punkt
                        let (Some(pa), Some(pb)) = (sk.pts.get(a), sk.pts.get(b)) else { continue };
                        let (sa, sb) = (v.sc(rect, pa.p()), v.sc(rect, pb.p()));
                        let y = sa.y.min(sb.y) - 18.0;
                        painter.line_segment([sa, Pos2::new(sa.x, y - 4.0)], Stroke::new(0.6f32, col));
                        painter.line_segment([sb, Pos2::new(sb.x, y - 4.0)], Stroke::new(0.6f32, col));
                        arrow(Pos2::new(sa.x, y), Pos2::new(sb.x, y), col);
                        label(&mut out, Pos2::new((sa.x + sb.x) / 2.0, y - 2.0), fmtn(d.abs()), ci, egui::Align2::CENTER_BOTTOM);
                        continue;
                    }
                    Con::ZPos(p, z) => {
                        let Some(pt) = sk.pts.get(p) else { continue };
                        let a = v.sc(rect, P::new(0.0, pt.r));
                        let b = v.sc(rect, pt.p());
                        let y = a.y + 12.0;
                        painter.line_segment([b, Pos2::new(b.x, y + 4.0)], Stroke::new(0.6f32, col));
                        if (a.x - b.x).abs() > 1.0 {
                            arrow(Pos2::new(a.x, y), Pos2::new(b.x, y), col);
                        }
                        label(&mut out, Pos2::new((a.x + b.x) / 2.0, y + 2.0), format!("X{}", fmtn(z)), ci, egui::Align2::CENTER_TOP);
                        continue;
                    }
                    _ => {}
                }
            }
            match *c {
                Con::Circle(p, d) => {
                    let Some(pt) = sk.pts.get(p) else { continue };
                    let cpos = v.sc(rect, pt.p());
                    let r = (d / 2.0 * v.s) as f32;
                    let sel = self.sk_sel == SkSel::Mass(ci) || hover == SkSel::Mass(ci);
                    painter.circle_stroke(cpos, r, Stroke::new(2.0f32, if sel { ORANGE } else { Color32::from_rgb(235, 238, 245) }));
                    let dir = Vec2::new(0.7071, -0.7071);
                    arrow(cpos - dir * r, cpos + dir * r, col);
                    label(&mut out, cpos + dir * (r + 4.0), format!("Ø{}", fmtn(d)), ci, egui::Align2::LEFT_BOTTOM);
                }
                Con::Dia(p, d) => {
                    let Some(pt) = sk.pts.get(p) else { continue };
                    let x = v.sc(rect, pt.p()).x + 14.0;
                    let top = v.sc(rect, P::new(pt.z, pt.r)).y;
                    let bot = v.sc(rect, P::new(pt.z, -pt.r)).y;
                    painter.line_segment([v.sc(rect, pt.p()), Pos2::new(x + 4.0, top)], Stroke::new(0.6f32, col));
                    arrow(Pos2::new(x, top), Pos2::new(x, bot), col);
                    label(&mut out, Pos2::new(x + 3.0, (top * 0.6 + bot * 0.4).min(top + 30.0)), format!("Ø{}", fmtn(d)), ci, egui::Align2::LEFT_CENTER);
                }
                Con::ZPos(p, z) => {
                    let Some(pt) = sk.pts.get(p) else { continue };
                    if z.abs() < 1e-9 {
                        // Bezug Z0 nur als kleines Zeichen
                        let t = if self.sk_mill { "X0" } else { "Z0" };
                        label(&mut out, v.sc(rect, pt.p()) + Vec2::new(-6.0, 14.0), t.into(), ci, egui::Align2::RIGHT_TOP);
                        continue;
                    }
                    let y = v.sc(rect, P::new(0.0, -rmax)).y + 26.0 + 20.0 * row_below as f32;
                    row_below += 1;
                    let x0 = v.sc(rect, P::new(0.0, 0.0)).x;
                    let x1 = v.sc(rect, P::new(z, 0.0)).x;
                    painter.line_segment([Pos2::new(x1, v.sc(rect, P::new(pt.z, -pt.r)).y), Pos2::new(x1, y + 4.0)], Stroke::new(0.6f32, col));
                    painter.line_segment([Pos2::new(x0, v.sc(rect, P::new(0.0, 0.0)).y), Pos2::new(x0, y + 4.0)], Stroke::new(0.6f32, col));
                    if (x1 - x0).abs() > 1.0 {
                        arrow(Pos2::new(x0, y), Pos2::new(x1, y), col);
                    }
                    label(&mut out, Pos2::new((x0 + x1) / 2.0, y - 2.0), fmtn(-z), ci, egui::Align2::CENTER_BOTTOM);
                }
                Con::DistZ(a, b, d) => {
                    let (Some(pa), Some(pb)) = (sk.pts.get(a), sk.pts.get(b)) else { continue };
                    let y = v.sc(rect, P::new(0.0, rmax)).y - 26.0 - 20.0 * row_above as f32;
                    row_above += 1;
                    let x0 = v.sc(rect, pa.p()).x;
                    let x1 = v.sc(rect, pb.p()).x;
                    painter.line_segment([v.sc(rect, pa.p()), Pos2::new(x0, y - 4.0)], Stroke::new(0.6f32, col));
                    painter.line_segment([v.sc(rect, pb.p()), Pos2::new(x1, y - 4.0)], Stroke::new(0.6f32, col));
                    arrow(Pos2::new(x0, y), Pos2::new(x1, y), col);
                    label(&mut out, Pos2::new((x0 + x1) / 2.0, y - 2.0), fmtn(d.abs()), ci, egui::Align2::CENTER_BOTTOM);
                }
                Con::Len(e, l) => {
                    let Some(ed) = sk.edges.get(e) else { continue };
                    let (a, b) = (v.sc(rect, sk.pts[ed.a].p()), v.sc(rect, sk.pts[ed.b].p()));
                    let d = (b - a).normalized();
                    let mut n = Vec2::new(-d.y, d.x);
                    if n.y > 0.0 {
                        n = -n;
                    }
                    let (a2, b2) = (a + n * 16.0, b + n * 16.0);
                    painter.line_segment([a, a2 + n * 3.0], Stroke::new(0.6f32, col));
                    painter.line_segment([b, b2 + n * 3.0], Stroke::new(0.6f32, col));
                    arrow(a2, b2, col);
                    label(&mut out, a2.lerp(b2, 0.5) + n * 4.0, fmtn(l), ci, egui::Align2::CENTER_CENTER);
                }
                Con::Ang(e, deg) => {
                    let Some(ed) = sk.edges.get(e) else { continue };
                    let m = sk.pts[ed.a].p().lerp(sk.pts[ed.b].p(), 0.5);
                    label(&mut out, v.sc(rect, m) + Vec2::new(10.0, -14.0), format!("∠{}°", fmtn(deg)), ci, egui::Align2::LEFT_BOTTOM);
                }
                Con::Dist(e1, e2, d) => {
                    if e1 >= sk.edges.len() || e2 >= sk.edges.len() {
                        continue;
                    }
                    let (a1, b1) = sk.edge_line(e1);
                    let (a2, b2) = sk.edge_line(e2);
                    // Maßlinie senkrecht zu Linie 1, durch die Mitte des Überlappungsbereichs
                    let dir = b1.sub(a1).norm();
                    let n = dir.left();
                    let t = |q: P| (q.x - a1.x) * dir.x + (q.y - a1.y) * dir.y;
                    let (s1, s2) = (t(a1).min(t(b1)), t(a1).max(t(b1)));
                    let (u1, u2) = (t(a2).min(t(b2)), t(a2).max(t(b2)));
                    let lo = s1.max(u1);
                    let hi = s2.min(u2);
                    let tm = if lo <= hi { 0.5 * (lo + hi) } else { 0.5 * (u1 + u2) };
                    let p1 = a1.add(dir.mul(tm));
                    let p2 = p1.add(n.mul(d));
                    let (q1, q2) = (v.sc(rect, p1), v.sc(rect, p2));
                    // Hilfslinien, wenn die Maßlinie außerhalb einer Linie liegt
                    for (seg_a, seg_b, q) in [(a1, b1, p1), (a2, b2, p2)] {
                        let tq = t(q);
                        let (ta, tb) = (t(seg_a), t(seg_b));
                        if tq < ta.min(tb) - 1e-6 || tq > ta.max(tb) + 1e-6 {
                            let near = if (tq - ta).abs() < (tq - tb).abs() { seg_a } else { seg_b };
                            painter.line_segment([v.sc(rect, near), v.sc(rect, q)], Stroke::new(0.6f32, col));
                        }
                    }
                    arrow(q1, q2, col);
                    label(&mut out, q1.lerp(q2, 0.5) + Vec2::new(6.0, 0.0), fmtn(d.abs()), ci, egui::Align2::LEFT_CENTER);
                }
                Con::DistR(a, b, d) => {
                    // senkrechter Abstand rechts neben dem weiter rechts liegenden Punkt
                    let (Some(pa), Some(pb)) = (sk.pts.get(a), sk.pts.get(b)) else { continue };
                    let (sa, sb) = (v.sc(rect, pa.p()), v.sc(rect, pb.p()));
                    let x = sa.x.max(sb.x) + 18.0;
                    painter.line_segment([sa, Pos2::new(x + 4.0, sa.y)], Stroke::new(0.6f32, col));
                    painter.line_segment([sb, Pos2::new(x + 4.0, sb.y)], Stroke::new(0.6f32, col));
                    arrow(Pos2::new(x, sa.y), Pos2::new(x, sb.y), col);
                    label(&mut out, Pos2::new(x + 4.0, (sa.y + sb.y) / 2.0), fmtn(d.abs()), ci, egui::Align2::LEFT_CENTER);
                }
                Con::DistP(a, b, d) => {
                    let (Some(pa), Some(pb)) = (sk.pts.get(a), sk.pts.get(b)) else { continue };
                    let (sa, sb) = (v.sc(rect, pa.p()), v.sc(rect, pb.p()));
                    let dd = (sb - sa).normalized();
                    let mut n = Vec2::new(-dd.y, dd.x);
                    if n.y > 0.0 {
                        n = -n;
                    }
                    let (a2, b2) = (sa + n * 16.0, sb + n * 16.0);
                    painter.line_segment([sa, a2 + n * 3.0], Stroke::new(0.6f32, col));
                    painter.line_segment([sb, b2 + n * 3.0], Stroke::new(0.6f32, col));
                    arrow(a2, b2, col);
                    label(&mut out, a2.lerp(b2, 0.5) + n * 4.0, fmtn(d), ci, egui::Align2::CENTER_CENTER);
                }
                Con::PtLine(p, e, d) => {
                    if e >= sk.edges.len() {
                        continue;
                    }
                    let Some(pp) = sk.pts.get(p) else { continue };
                    let (l1, l2) = sk.edge_line(e);
                    let q = pp.p();
                    let dir = l2.sub(l1).norm();
                    let t = (q.x - l1.x) * dir.x + (q.y - l1.y) * dir.y;
                    let foot = l1.add(dir.mul(t));
                    let (sq, sf) = (v.sc(rect, q), v.sc(rect, foot));
                    // Hilfslinie, wenn der Fußpunkt außerhalb der Linie liegt
                    let (ta, tb) = (0.0, l2.sub(l1).len());
                    if t < ta - 1e-6 || t > tb + 1e-6 {
                        let near = if t < ta { l1 } else { l2 };
                        painter.line_segment([v.sc(rect, near), sf], Stroke::new(0.6f32, col));
                    }
                    if (sq - sf).length() > 1.0 {
                        arrow(sq, sf, col);
                    }
                    label(&mut out, sq.lerp(sf, 0.5) + Vec2::new(6.0, 0.0), fmtn(d.abs()), ci, egui::Align2::LEFT_CENTER);
                }
                Con::Ang2(e1, e2, d) => {
                    if e1 >= sk.edges.len() || e2 >= sk.edges.len() {
                        continue;
                    }
                    let (a1, b1) = sk.edge_line(e1);
                    let (a2, b2) = sk.edge_line(e2);
                    // Schnittpunkt der Geraden (sonst Mitte zwischen den Linien)
                    let (d1, d2) = (b1.sub(a1), b2.sub(a2));
                    let den = d1.x * d2.y - d1.y * d2.x;
                    let x = if den.abs() > 1e-9 {
                        let t = ((a2.x - a1.x) * d2.y - (a2.y - a1.y) * d2.x) / den;
                        a1.add(d1.mul(t))
                    } else {
                        a1.lerp(a2, 0.5)
                    };
                    let sx = v.sc(rect, x);
                    // kleiner Bogen zwischen den Richtungen zu den Linienmitten
                    let m1 = v.sc(rect, a1.lerp(b1, 0.5)) - sx;
                    let m2 = v.sc(rect, a2.lerp(b2, 0.5)) - sx;
                    let (t1, t2) = (m1.y.atan2(m1.x), m2.y.atan2(m2.x));
                    let mut dt = t2 - t1;
                    while dt > std::f32::consts::PI {
                        dt -= std::f32::consts::TAU;
                    }
                    while dt < -std::f32::consts::PI {
                        dt += std::f32::consts::TAU;
                    }
                    let rr = 26.0f32;
                    let arc: Vec<Pos2> = (0..=16).map(|k| {
                        let t = t1 + dt * k as f32 / 16.0;
                        sx + Vec2::new(t.cos(), t.sin()) * rr
                    }).collect();
                    painter.add(Shape::line(arc, Stroke::new(1.0f32, col)));
                    let tm = t1 + dt / 2.0;
                    label(&mut out, sx + Vec2::new(tm.cos(), tm.sin()) * (rr + 10.0), format!("{}°", fmtn(d.abs())), ci, egui::Align2::CENTER_CENTER);
                }
                _ => {}
            }
        }
        out
    }

    /// Element unter der Maus für die Bemaßung (inkl. Nullpunkt und Achsen)
    fn dim_hover(&self, rect: Rect, hp: Pos2, hover: SkSel) -> Option<DimRef> {
        let sk = self.p.sketch.as_ref()?;
        match hover {
            SkSel::Punkt(i) => return Some(DimRef::Pt(i)),
            SkSel::Kante(e) => return Some(DimRef::Edge(e)),
            SkSel::Mass(ci) => {
                return if matches!(sk.cons.get(ci), Some(Con::Circle(..))) { Some(DimRef::Circle(ci)) } else { None };
            }
            SkSel::Nichts => {}
        }
        if self.sk_tool_target.is_some() {
            return None;
        }
        let o = self.view.sc(rect, P::new(0.0, 0.0));
        if (hp - o).length() < 10.0 {
            return Some(DimRef::Origin);
        }
        if (hp.y - o.y).abs() < 5.0 {
            return Some(DimRef::AxisX);
        }
        if (hp.x - o.x).abs() < 5.0 {
            return Some(DimRef::AxisY);
        }
        None
    }

    fn mark_dimref(&self, painter: &egui::Painter, rect: Rect, d: DimRef, col: Color32) {
        let Some(sk) = self.p.sketch.as_ref() else { return };
        let v = &self.view;
        match d {
            DimRef::Pt(i) => {
                if let Some(p) = sk.pts.get(i) {
                    painter.circle_stroke(v.sc(rect, p.p()), 7.0, Stroke::new(2.0f32, col));
                }
            }
            DimRef::Origin => {
                painter.circle_stroke(v.sc(rect, P::new(0.0, 0.0)), 9.0, Stroke::new(2.0f32, col));
            }
            DimRef::AxisX => {
                let y = v.sc(rect, P::new(0.0, 0.0)).y;
                painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(2.5f32, col.gamma_multiply(0.7)));
            }
            DimRef::AxisY => {
                let x = v.sc(rect, P::new(0.0, 0.0)).x;
                painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.5f32, col.gamma_multiply(0.7)));
            }
            DimRef::Circle(ci) => {
                if let Some(Con::Circle(c, dd)) = sk.cons.get(ci) {
                    if let Some(p) = sk.pts.get(*c) {
                        painter.circle_stroke(v.sc(rect, p.p()), (dd / 2.0 * v.s) as f32, Stroke::new(3.0f32, col));
                    }
                }
            }
            DimRef::Edge(e) => {
                if e < sk.edges.len() {
                    let pts: Vec<Pos2> = sk.edge_points(e, 0.05).iter().map(|q| v.sc(rect, *q)).collect();
                    painter.add(Shape::line(pts, Stroke::new(3.0f32, col)));
                }
            }
        }
    }

    /// Punkt eines Bezugs (Punkt selbst, Kreismittelpunkt)
    fn dimref_point(&self, d: DimRef) -> Option<usize> {
        let sk = self.p.sketch.as_ref()?;
        match d {
            DimRef::Pt(i) => Some(i),
            DimRef::Circle(ci) => match sk.cons.get(ci) {
                Some(Con::Circle(c, _)) => Some(*c),
                _ => None,
            },
            _ => None,
        }
    }

    /// Welches Maß würde entstehen? (wie Onshape: bei zwei Punkten entscheidet die Mauslage)
    fn dim_candidate(&self, picks: &[DimRef], m: P) -> Result<Con, String> {
        let sk = self.p.sketch.as_ref().ok_or_else(String::new)?;
        let mill = self.sk_mill;
        let is_line = |e: usize| sk.edges.get(e).map_or(false, |x| x.radius == 0.0);
        let dir_of = |e: usize| {
            let (a, b) = sk.edge_line(e);
            b.sub(a)
        };
        // waagrecht / senkrecht / direkt nach Mauslage zwischen zwei Punkten
        let hva = |a: P, b: P, allow_a: bool| -> u8 {
            let tol = 2.0 / self.view.s;
            let inx = m.x > a.x.min(b.x) - tol && m.x < a.x.max(b.x) + tol;
            let iny = m.y > a.y.min(b.y) - tol && m.y < a.y.max(b.y) + tol;
            let flat_x = (a.x - b.x).abs() < 1e-6;
            let flat_y = (a.y - b.y).abs() < 1e-6;
            if flat_x {
                return 1;
            }
            if flat_y {
                return 0;
            }
            if inx && !iny {
                0
            } else if iny && !inx {
                1
            } else if allow_a {
                2
            } else {
                let mid = a.lerp(b, 0.5);
                if (m.y - mid.y).abs() > (m.x - mid.x).abs() {
                    0
                } else {
                    1
                }
            }
        };
        match picks {
            [] => Err(String::new()),
            [one] => match *one {
                DimRef::Edge(e) if is_line(e) => {
                    let (a, b) = sk.edge_line(e);
                    let ed = sk.edges[e];
                    if !mill && (a.y - b.y).abs() < 1e-9 {
                        Ok(Con::DistZ(ed.a, ed.b, a.x - b.x))
                    } else {
                        Ok(Con::Len(e, a.dist(b)))
                    }
                }
                DimRef::Edge(_) => Err("Bogen: Klick setzt den Radius".into()),
                DimRef::Circle(ci) => match sk.cons.get(ci) {
                    Some(c @ Con::Circle(..)) => Ok(*c),
                    _ => Err(String::new()),
                },
                DimRef::Pt(i) if !mill => Ok(Con::Dia(i, 2.0 * sk.pts[i].r)),
                DimRef::Pt(_) => Err("zweites Element wählen (Punkt, Linie, Nullpunkt, Achse)".into()),
                _ => Err("ein Element der Skizze dazu wählen".into()),
            },
            [a, b] => {
                let (a, b) = (*a, *b);
                let pa = self.dimref_point(a);
                let pb = self.dimref_point(b);
                match (a, b, pa, pb) {
                    // Punkt – Punkt
                    (_, _, Some(i), Some(j)) => {
                        let (qa, qb) = (sk.pts[i].p(), sk.pts[j].p());
                        Ok(match hva(qa, qb, true) {
                            0 => Con::DistZ(i, j, qa.x - qb.x),
                            1 => Con::DistR(i, j, qa.y - qb.y),
                            _ => Con::DistP(i, j, qa.dist(qb)),
                        })
                    }
                    // Punkt – Nullpunkt / Achse
                    (_, DimRef::Origin, Some(i), None) | (DimRef::Origin, _, None, Some(i)) => {
                        let q = sk.pts[i].p();
                        Ok(match hva(q, P::new(0.0, 0.0), false) {
                            0 => Con::ZPos(i, q.x),
                            _ => Con::Dia(i, 2.0 * q.y),
                        })
                    }
                    (_, DimRef::AxisX, Some(i), None) | (DimRef::AxisX, _, None, Some(i)) => Ok(Con::Dia(i, 2.0 * sk.pts[i].r)),
                    (_, DimRef::AxisY, Some(i), None) | (DimRef::AxisY, _, None, Some(i)) => Ok(Con::ZPos(i, sk.pts[i].z)),
                    // Punkt – Linie
                    (DimRef::Edge(e), _, None, Some(i)) | (_, DimRef::Edge(e), Some(i), None) => {
                        if !is_line(e) {
                            return Err("Abstand nur zu geraden Linien".into());
                        }
                        let (l1, l2) = sk.edge_line(e);
                        Ok(Con::PtLine(i, e, crate::sketch::line_dist(l1, l2, sk.pts[i].p())))
                    }
                    // Linie – Linie
                    (DimRef::Edge(e1), DimRef::Edge(e2), None, None) => {
                        if !is_line(e1) || !is_line(e2) {
                            return Err("Bogen: Radius einzeln bemaßen".into());
                        }
                        let (d1, d2) = (dir_of(e1), dir_of(e2));
                        let sin = (d1.x * d2.y - d1.y * d2.x) / (d1.len() * d2.len()).max(1e-9);
                        if sin.abs() < 0.02 {
                            let (a1, b1) = sk.edge_line(e1);
                            let (a2, b2) = sk.edge_line(e2);
                            let v = crate::sketch::line_dist(a1, b1, a2.lerp(b2, 0.5));
                            if v.abs() < 1e-6 {
                                return Err("Linien liegen aufeinander".into());
                            }
                            Ok(Con::Dist(e1, e2, v))
                        } else {
                            let ang = (d1.x * d2.y - d1.y * d2.x).atan2(d1.x * d2.x + d1.y * d2.y).to_degrees();
                            Ok(Con::Ang2(e1, e2, ang))
                        }
                    }
                    // Linie – Achse / Nullpunkt
                    (DimRef::Edge(e), r, None, None) | (r, DimRef::Edge(e), None, None) if matches!(r, DimRef::AxisX | DimRef::AxisY | DimRef::Origin) => {
                        if !is_line(e) {
                            return Err("Bogen: Radius einzeln bemaßen".into());
                        }
                        let (l1, l2) = sk.edge_line(e);
                        let ed = sk.edges[e];
                        let horiz = (l1.y - l2.y).abs() < 1e-9;
                        let vert = (l1.x - l2.x).abs() < 1e-9;
                        match r {
                            DimRef::AxisX if !horiz => Ok(Con::Ang(e, {
                                let ang = (l2.y - l1.y).atan2(l2.x - l1.x).to_degrees().abs();
                                if ang > 90.0 { 180.0 - ang } else { ang }
                            })),
                            DimRef::AxisY if !vert => Err("Linie ist nicht parallel zur Achse".into()),
                            DimRef::AxisX => Ok(Con::Dia(ed.a, 2.0 * l1.y)),
                            DimRef::AxisY => Ok(Con::ZPos(ed.a, l1.x)),
                            _ if horiz => Ok(Con::Dia(ed.a, 2.0 * l1.y)),
                            _ if vert => Ok(Con::ZPos(ed.a, l1.x)),
                            _ => Err("schräge Linie: Abstand zu einem Punkt bemaßen".into()),
                        }
                    }
                    _ => Err("diese Kombination geht nicht".into()),
                }
            }
            _ => Err(String::new()),
        }
    }

    /// Maß anlegen (oder vorhandenes gleiches Maß öffnen) und Wert abfragen
    fn dim_place(&mut self, picks: &[DimRef], m: P, at: Pos2) {
        // Bogen allein: Radius-Fenster
        if let [DimRef::Edge(e)] = picks {
            if let Some(ed) = self.p.sketch.as_ref().and_then(|sk| sk.edges.get(*e)).copied() {
                if ed.radius != 0.0 {
                    self.sk_popup = Some(SkPopup::Bogen { edge: *e, value: ed.radius.abs(), at });
                    return;
                }
            }
        }
        let c = match self.dim_candidate(picks, m) {
            Ok(c) => c,
            Err(msg) => {
                if !msg.is_empty() {
                    self.status = msg;
                }
                return;
            }
        };
        let sk = self.p.sketch.as_mut().unwrap();
        // gleiches Maß schon da?
        let same = |x: &Con| -> bool {
            use std::mem::discriminant;
            if discriminant(x) != discriminant(&c) {
                return false;
            }
            match (*x, c) {
                (Con::Circle(a, _), Con::Circle(b, _)) | (Con::Dia(a, _), Con::Dia(b, _)) | (Con::ZPos(a, _), Con::ZPos(b, _)) | (Con::Len(a, _), Con::Len(b, _)) | (Con::Ang(a, _), Con::Ang(b, _)) => a == b,
                (Con::DistZ(a, b, _), Con::DistZ(c1, d, _)) | (Con::DistR(a, b, _), Con::DistR(c1, d, _)) | (Con::DistP(a, b, _), Con::DistP(c1, d, _)) | (Con::Dist(a, b, _), Con::Dist(c1, d, _)) | (Con::Ang2(a, b, _), Con::Ang2(c1, d, _)) => (a == c1 && b == d) || (a == d && b == c1),
                (Con::PtLine(a, b, _), Con::PtLine(c1, d, _)) => a == c1 && b == d,
                _ => false,
            }
        };
        if let Some(ci) = sk.cons.iter().position(same) {
            self.open_dim_popup(ci, at, false);
            return;
        }
        sk.cons.push(c);
        let ci = sk.cons.len() - 1;
        self.open_dim_popup(ci, at, true);
    }

    /// Vorschau: Maßlinie gestrichelt und Wert an der Maus
    fn draw_dim_preview(&self, painter: &egui::Painter, rect: Rect, c: &Con, hp: Pos2) {
        let Some(sk) = self.p.sketch.as_ref() else { return };
        let v = &self.view;
        let col = Color32::from_rgb(255, 200, 120);
        let st = Stroke::new(1.2f32, col);
        let pt = |i: usize| sk.pts.get(i).map(|p| p.p()).unwrap_or(P::new(0.0, 0.0));
        let dash = |a: P, b: P| {
            painter.extend(Shape::dashed_line(&[v.sc(rect, a), v.sc(rect, b)], st, 5.0, 3.0));
        };
        let txt = match *c {
            Con::DistZ(a, b, d) => {
                let (pa, pb) = (pt(a), pt(b));
                let y = self.view.w(rect, hp).y;
                dash(P::new(pa.x, y), P::new(pb.x, y));
                dash(pa, P::new(pa.x, y));
                dash(pb, P::new(pb.x, y));
                format!("{} {}", if self.sk_mill { "waagrecht X" } else { "Länge Z" }, fmtn(d.abs()))
            }
            Con::DistR(a, b, d) => {
                let (pa, pb) = (pt(a), pt(b));
                let x = self.view.w(rect, hp).x;
                dash(P::new(x, pa.y), P::new(x, pb.y));
                dash(pa, P::new(x, pa.y));
                dash(pb, P::new(x, pb.y));
                format!("senkrecht {}", fmtn(d.abs()))
            }
            Con::DistP(a, b, d) => {
                dash(pt(a), pt(b));
                format!("direkt {}", fmtn(d))
            }
            Con::ZPos(a, z) => {
                let q = pt(a);
                dash(P::new(0.0, q.y), q);
                if self.sk_mill { format!("X {}", fmtn(z)) } else { format!("Z {}", fmtn(-z)) }
            }
            Con::Dia(a, d) => {
                let q = pt(a);
                dash(P::new(q.x, 0.0), q);
                if self.sk_mill { format!("Y {}", fmtn(d / 2.0)) } else { format!("Ø {}", fmtn(d)) }
            }
            Con::PtLine(p, e, d) => {
                let (l1, l2) = sk.edge_line(e);
                let q = pt(p);
                let dir = l2.sub(l1).norm();
                let t = (q.x - l1.x) * dir.x + (q.y - l1.y) * dir.y;
                dash(q, l1.add(dir.mul(t)));
                format!("Abstand {}", fmtn(d.abs()))
            }
            Con::Ang2(_, _, d) => format!("∠ {}°", fmtn(d.abs())),
            Con::Ang(_, d) => format!("∠ {}° zur Achse", fmtn(d)),
            Con::Len(_, l) => format!("Länge {}", fmtn(l)),
            Con::Dist(_, _, d) => format!("Abstand {}", fmtn(d.abs())),
            Con::Circle(_, d) => format!("Ø {}", fmtn(d)),
            _ => String::new(),
        };
        let galley = painter.layout_no_wrap(txt, egui::FontId::proportional(13.5), col);
        let r = egui::Align2::LEFT_BOTTOM.anchor_size(hp + Vec2::new(14.0, -12.0), galley.size());
        painter.rect_filled(r.expand(3.0), 3.0, Color32::from_rgba_unmultiplied(24, 26, 30, 230));
        painter.galley(r.min, galley, col);
    }

    fn dim_point(&mut self, i: usize, at: Pos2) {
        let sk = self.p.sketch.as_mut().unwrap();
        if let Some(ci) = sk.cons.iter().position(|c| matches!(c, Con::Dia(p, _) if *p == i)) {
            self.open_dim_popup(ci, at, false);
            return;
        }
        let d = 2.0 * sk.pts[i].r;
        sk.cons.push(Con::Dia(i, d));
        let ci = sk.cons.len() - 1;
        self.open_dim_popup(ci, at, true);
    }

    fn dim_edge(&mut self, e: usize, at: Pos2) {
        let sk = self.p.sketch.as_mut().unwrap();
        if let Some(ci) = sk.cons.iter().position(|c| matches!(c, Con::Len(x, _) | Con::Ang(x, _) if *x == e)) {
            self.open_dim_popup(ci, at, false);
            return;
        }
        let ed = sk.edges[e];
        let (a, b) = (sk.pts[ed.a].p(), sk.pts[ed.b].p());
        let horizontal = (a.y - b.y).abs() < 1e-9;
        if horizontal {
            if let Some(ci) = sk.cons.iter().position(|c| matches!(c, Con::DistZ(x, y, _) if (*x == ed.a && *y == ed.b) || (*x == ed.b && *y == ed.a))) {
                self.open_dim_popup(ci, at, false);
                return;
            }
            sk.cons.push(Con::DistZ(ed.a, ed.b, a.x - b.x));
        } else {
            sk.cons.push(Con::Len(e, a.dist(b)));
        }
        let ci = sk.cons.len() - 1;
        self.open_dim_popup(ci, at, true);
    }

    /// Abstand zweier paralleler Linien bemaßen
    fn dim_two_edges(&mut self, e1: usize, e2: usize, at: Pos2) {
        let sk = self.p.sketch.as_mut().unwrap();
        if sk.edges[e1].radius != 0.0 || sk.edges[e2].radius != 0.0 {
            self.status = "Abstand geht nur zwischen geraden Linien".into();
            return;
        }
        if let Some(ci) = sk.cons.iter().position(|c| matches!(c, Con::Dist(x, y, _) if (*x == e1 && *y == e2) || (*x == e2 && *y == e1))) {
            self.open_dim_popup(ci, at, false);
            return;
        }
        let (a1, b1) = sk.edge_line(e1);
        let (a2, b2) = sk.edge_line(e2);
        let d1 = b1.sub(a1);
        let d2 = b2.sub(a2);
        let sin = (d1.x * d2.y - d1.y * d2.x) / (d1.len() * d2.len()).max(1e-9);
        if sin.abs() > 0.02 {
            self.status = "Die beiden Linien sind nicht parallel – zuerst „Parallel“ setzen (oder Länge/Winkel bemaßen)".into();
            return;
        }
        let v = crate::sketch::line_dist(a1, b1, a2.lerp(b2, 0.5));
        if v.abs() < 1e-6 {
            self.status = "Die Linien liegen aufeinander".into();
            return;
        }
        sk.cons.push(Con::Dist(e1, e2, v));
        let ci = sk.cons.len() - 1;
        self.open_dim_popup(ci, at, true);
    }

    /// Fräs-Skizze: Ø-Maß eines Punkts ist dort die Y-Lage, Z-Lage die X-Lage
    fn dim_to_ui(&self, c: &Con, v: f64) -> f64 {
        match (self.sk_mill, c) {
            (true, Con::Dia(..)) => v / 2.0,
            (true, Con::ZPos(..)) => -v,
            _ => v,
        }
    }
    fn dim_from_ui(&self, c: &Con, u: f64) -> f64 {
        match (self.sk_mill, c) {
            (true, Con::Dia(..)) => 2.0 * u,
            (true, Con::ZPos(..)) => -u,
            _ => u,
        }
    }

    fn open_dim_popup(&mut self, ci: usize, at: Pos2, fresh: bool) {
        let Some(c) = self.p.sketch.as_ref().and_then(|s| s.cons.get(ci)).copied() else { return };
        let value = self.dim_to_ui(&c, c.value().unwrap_or(0.0));
        self.sk_sel = SkSel::Mass(ci);
        self.sk_popup_seq += 1;
        self.sk_popup = Some(SkPopup::Mass { con: ci, value, at, fresh });
    }

    fn sk_delete_selection(&mut self) {
        let Some(sk) = self.p.sketch.as_mut() else { return };
        if !self.sk_multi.is_empty() {
            let mut edges: Vec<usize> = self.sk_multi.iter().filter_map(|x| if let SkSel::Kante(e) = x { Some(*e) } else { None }).collect();
            let mut pts: Vec<usize> = self.sk_multi.iter().filter_map(|x| if let SkSel::Punkt(i) = x { Some(*i) } else { None }).collect();
            edges.sort_unstable();
            edges.dedup();
            pts.sort_unstable();
            pts.dedup();
            for e in edges.into_iter().rev() {
                if e < sk.edges.len() {
                    sk.remove_edge(e);
                }
            }
            for i in pts.into_iter().rev() {
                if i < sk.pts.len() {
                    sk.remove_point(i);
                }
            }
            sk.cleanup();
            self.sk_multi.clear();
            self.sk_sel = SkSel::Nichts;
            self.sk_last = None;
            self.sk_solve(None);
            return;
        }
        match self.sk_sel {
            SkSel::Punkt(i) if i < sk.pts.len() => sk.remove_point(i),
            SkSel::Kante(e) if e < sk.edges.len() => {
                sk.remove_edge(e);
                sk.cleanup();
            }
            SkSel::Mass(ci) if ci < sk.cons.len() => {
                sk.cons.remove(ci);
            }
            _ => return,
        }
        self.sk_sel = SkSel::Nichts;
        self.sk_last = None;
        self.sk_solve(None);
    }

    fn sketch_popups(&mut self, ctx: &egui::Context) {
        let Some(pp) = self.sk_popup.take() else { return };
        let mut keep = true;
        match pp {
            SkPopup::Mass { con, mut value, at, fresh } => {
                let Some(c) = self.p.sketch.as_ref().and_then(|s| s.cons.get(con)).copied() else { return };
                let mut apply = false;
                let mut cancel = false;
                let mut switch: Option<Con> = None;
                egui::Window::new("Maß").fixed_pos(at + Vec2::new(12.0, 12.0)).collapsible(false).resizable(false).title_bar(false).show(ctx, |ui| {
                    let mill = self.sk_mill;
                    let (title, unit) = match c {
                        Con::Dia(..) if mill => ("Y-Lage (Abstand zur X-Achse)", " mm"),
                        Con::ZPos(..) if mill => ("X-Lage (Abstand zur Y-Achse)", " mm"),
                        Con::Ang(..) if mill => ("Winkel zur X-Achse", "°"),
                        Con::Circle(..) => ("Kreis-Durchmesser", " mm"),
                        Con::Dia(..) => ("Durchmesser", " mm"),
                        Con::ZPos(..) => ("Abstand zur Stirnfläche Z0", " mm"),
                        Con::DistZ(..) if mill => ("Abstand in X (waagrecht)", " mm"),
                        Con::DistZ(..) => ("Länge in Z", " mm"),
                        Con::Len(..) => ("Länge", " mm"),
                        Con::Ang(..) => ("Winkel zur Drehachse", "°"),
                        Con::Dist(..) => ("Abstand der Linien", " mm"),
                        Con::DistR(..) if mill => ("Abstand in Y (senkrecht)", " mm"),
                        Con::DistR(..) => ("Abstand radial", " mm"),
                        Con::DistP(..) => ("Abstand (direkt)", " mm"),
                        Con::PtLine(..) => ("Abstand Punkt – Linie", " mm"),
                        Con::Ang2(..) => ("Winkel zwischen den Linien", "°"),
                        _ => ("Maß", ""),
                    };
                    ui.label(RichText::new(title).strong());
                    // eigene Id je Maß-Fenster, sonst zeigt das Feld noch den zuletzt getippten Text
                    let seq = self.sk_popup_seq;
                    let lo = if mill && matches!(c, Con::Dia(..) | Con::ZPos(..)) { -10000.0 } else { 0.0 };
                    // Textfeld wie in Onshape: Wert ist markiert, Tippen ersetzt ihn, Enter übernimmt
                    let id = egui::Id::new(("dimval", con, seq));
                    let first = ui.data(|d| d.get_temp::<String>(id)).is_none();
                    let mut txt = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| fmtn(value).replace('.', ","));
                    let r = ui.horizontal(|ui| {
                        let out = egui::TextEdit::singleline(&mut txt).id(id).desired_width(110.0).font(egui::TextStyle::Monospace).show(ui);
                        ui.label(unit.trim());
                        out
                    }).inner;
                    if first {
                        let mut st = r.state.clone();
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(txt.chars().count()))));
                        st.store(ui.ctx(), id);
                        r.response.request_focus();
                    }
                    ui.data_mut(|d| d.insert_temp(id, txt.clone()));
                    // Eingabe lesen: Komma oder Punkt, einfache Rechnung mit + − * /
                    let parsed = eval_num(&txt.replace(',', "."));
                    match parsed {
                        Some(x) => value = x.clamp(lo, 10000.0),
                        None => {
                            ui.label(RichText::new("Zahl eingeben").small().color(Color32::from_rgb(255, 150, 120)));
                        }
                    }
                    if r.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && parsed.is_some() {
                        apply = true;
                    }
                    let _ = fresh;
                    ui.horizontal(|ui| match c {
                        Con::Dia(p, _) => {
                            if ui.small_button(if mill { "stattdessen X-Lage" } else { "stattdessen Z-Abstand" }).on_hover_text(if mill { "Abstand dieses Punkts zur Y-Achse bemaßen" } else { "Abstand dieses Punkts zur Stirnfläche (Z0) bemaßen" }).clicked() {
                                let z = self.p.sketch.as_ref().unwrap().pts[p].z;
                                switch = Some(Con::ZPos(p, z));
                            }
                        }
                        Con::ZPos(p, _) => {
                            if ui.small_button(if mill { "stattdessen Y-Lage" } else { "stattdessen Ø" }).clicked() {
                                let r = self.p.sketch.as_ref().unwrap().pts[p].r;
                                switch = Some(Con::Dia(p, 2.0 * r));
                            }
                        }
                        Con::Len(e, _) => {
                            if ui.small_button("stattdessen Winkel").on_hover_text("Winkel der Linie zur Drehachse bemaßen (Kegel)").clicked() {
                                let (a, b) = self.p.sketch.as_ref().unwrap().edge_line(e);
                                let ang = (b.y - a.y).atan2(b.x - a.x).to_degrees().abs();
                                let ang = if ang > 90.0 { 180.0 - ang } else { ang };
                                switch = Some(Con::Ang(e, ang));
                            }
                        }
                        Con::Ang(e, _) => {
                            if ui.small_button("stattdessen Länge").clicked() {
                                let (a, b) = self.p.sketch.as_ref().unwrap().edge_line(e);
                                switch = Some(Con::Len(e, a.dist(b)));
                            }
                        }
                        _ => {}
                    });
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("✔ OK").strong()).clicked() {
                            apply = true;
                        }
                        if ui.button("Abbrechen").clicked() {
                            cancel = true;
                        }
                        if ui.button(if matches!(c, Con::Circle(..)) { "🗑 Kreis löschen" } else { "🗑 Maß löschen" }).clicked() {
                            if let Some(sk) = self.p.sketch.as_mut() {
                                sk.cons.remove(con);
                            }
                            keep = false;
                        }
                    });
                });
                if let Some(nc) = switch {
                    if let Some(sk) = self.p.sketch.as_mut() {
                        sk.cons[con] = nc;
                    }
                    let v = self.dim_to_ui(&nc, nc.value().unwrap_or(0.0));
                    self.sk_popup = Some(SkPopup::Mass { con, value: v, at, fresh: true });
                    return;
                }
                if apply {
                    let v = self.dim_from_ui(&c, value);
                    self.sk_set_dim(con, v);
                    keep = false;
                } else if cancel {
                    if fresh && !matches!(c, Con::Circle(..)) {
                        if let Some(sk) = self.p.sketch.as_mut() {
                            sk.cons.remove(con);
                        }
                    }
                    keep = false;
                }
                if keep {
                    self.sk_popup = Some(SkPopup::Mass { con, value, at, fresh: false });
                }
            }
            SkPopup::Ecke { pt, mut kind, mut value, at } => {
                let mut done = false;
                egui::Window::new("Ecke").fixed_pos(at + Vec2::new(12.0, 12.0)).collapsible(false).resizable(false).title_bar(false).show(ctx, |ui| {
                    ui.label(RichText::new("Ecke").strong());
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut kind, 0, "keine");
                        ui.radio_value(&mut kind, 1, "Radius");
                        ui.radio_value(&mut kind, 2, "Fase 45°");
                    });
                    if kind > 0 {
                        ui.add(dv(&mut value).speed(0.05).range(0.01..=1000.0).suffix(" mm"));
                    }
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("✔ OK").strong()).clicked() {
                            done = true;
                        }
                        if ui.button("Abbrechen").clicked() {
                            keep = false;
                        }
                    });
                });
                if done {
                    if let Some(sk) = self.p.sketch.as_mut() {
                        sk.pts[pt].corner = match kind {
                            1 => Corner::Radius(value),
                            2 => Corner::Fase(value),
                            _ => Corner::None,
                        };
                    }
                    self.sketch_rebuild();
                    keep = false;
                }
                if keep {
                    self.sk_popup = Some(SkPopup::Ecke { pt, kind, value, at });
                }
            }
            SkPopup::Bogen { edge, mut value, at } => {
                let mut done = false;
                egui::Window::new("Bogen").fixed_pos(at + Vec2::new(12.0, 12.0)).collapsible(false).resizable(false).title_bar(false).show(ctx, |ui| {
                    ui.label(RichText::new("Linie als Bogen").strong());
                    let mut r = value.abs();
                    ui.add(dv(&mut r).speed(0.1).range(0.0..=10000.0).prefix("R ").suffix(" mm"));
                    value = if value < 0.0 { -r } else { r };
                    if ui.button("⇅ Seite wechseln").clicked() {
                        value = -value;
                    }
                    ui.label(RichText::new("R 0 = wieder gerade Linie").small().color(Color32::GRAY));
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("✔ OK").strong()).clicked() {
                            done = true;
                        }
                        if ui.button("Abbrechen").clicked() {
                            keep = false;
                        }
                    });
                });
                if let Some(sk) = self.p.sketch.as_mut() {
                    if done || keep {
                        let (a, b) = sk.edge_line(edge);
                        let minr = a.dist(b) / 2.0;
                        let v = if value.abs() > 1e-9 && value.abs() < minr { minr * value.signum() } else { value };
                        sk.edges[edge].radius = v;
                    }
                }
                self.sketch_rebuild();
                if done {
                    keep = false;
                }
                if keep {
                    self.sk_popup = Some(SkPopup::Bogen { edge, value, at });
                }
            }
        }
    }

    // ------------------------------------------------------------- Ribbon

    fn ribbon(&mut self, ui: &mut egui::Ui) {
        use crate::icons::Icon;
        let group = |ui: &mut egui::Ui, title: &str, add: &mut dyn FnMut(&mut egui::Ui)| crate::band::gruppe(ui, title, |ui| add(ui));
        let neutral = Color32::from_rgb(200, 210, 225);
        let big_button = |ui: &mut egui::Ui, ic: Icon, t: &str, _c: Color32, geht: bool, an: bool| crate::band::gross_resp(ui, ic, t, an, geht);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if self.sk_mode {
                let mut tool = self.sk_tool;
                let accent = Color32::from_rgb(120, 190, 255);
                // Reihenfolge wie beim Arbeiten: zeichnen → ändern → Beziehungen → Bemaßung
                let mill = self.sk_mill;
                group(ui, "Zeichnen", &mut |ui| {
                    if big_button(ui, Icon::Select, "Auswahl", accent, true, tool == SkTool::Auswahl).on_hover_text("Punkte anklicken und ziehen, Rahmen aufziehen = mehrere wählen. Maß anklicken = ändern. Entf löscht das Gewählte.").clicked() {
                        tool = SkTool::Auswahl;
                    }
                    if big_button(ui, Icon::Line, "Linie", accent, true, tool == SkTool::Linie).on_hover_text("Linienzug: erster Klick = Startpunkt, jeder weitere Klick = nächster Punkt. Rechtsklick oder Esc beendet den Zug.").clicked() {
                        tool = SkTool::Linie;
                    }
                    if mill {
                        if big_button(ui, Icon::Rect, "Rechteck", accent, true, tool == SkTool::Rechteck).on_hover_text("Rechteck: erste Ecke klicken, aufziehen, zweite Ecke klicken. Seiten bleiben waagrecht/senkrecht.").clicked() {
                            tool = SkTool::Rechteck;
                        }
                        if big_button(ui, Icon::Circle, "Kreis", accent, true, tool == SkTool::Kreis).on_hover_text("Kreis: Mittelpunkt klicken, Radius aufziehen, klicken.").clicked() {
                            tool = SkTool::Kreis;
                        }
                    }
                });
                group(ui, "Ändern", &mut |ui| {
                    if big_button(ui, Icon::Arc, "Bogen", accent, true, tool == SkTool::Bogen).on_hover_text("Eine Linie anklicken und zu einem Bogen mit Radius machen (z. B. Kugelkopf, Hohlkehle, Langloch).").clicked() {
                        tool = SkTool::Bogen;
                    }
                    if big_button(ui, Icon::Corner, "Rundung /\nFase", accent, true, tool == SkTool::Ecke).on_hover_text("Eine Ecke anklicken und Radius oder 45°-Fase eintragen.").clicked() {
                        tool = SkTool::Ecke;
                    }
                });
                group(ui, "Beziehungen", &mut |ui| {
                    for (k, ic, lbl, tip) in [
                        (0u8, Icon::Perp, "Recht-\nwinklig", "Zwei Linien stehen rechtwinklig zueinander: erste Linie anklicken, dann die zweite."),
                        (1u8, Icon::Parallel, "Parallel", "Zwei Linien laufen parallel: erste Linie anklicken, dann die zweite."),
                        (2u8, Icon::Equal, "Gleich\nlang", "Zwei Linien sind gleich lang: erste Linie anklicken, dann die zweite."),
                        (3u8, Icon::Tangent, "Tangen-\ntial", "Linie und Bogen (oder zwei Bögen) gehen ohne Knick ineinander über: beide nacheinander anklicken. Sie müssen sich in einem Punkt treffen."),
                    ] {
                        if big_button(ui, ic, lbl, accent, true, tool == SkTool::Bez(k)).on_hover_text(tip).clicked() {
                            tool = SkTool::Bez(k);
                        }
                    }
                });
                group(ui, "Bemaßung", &mut |ui| {
                    let tip = if mill {
                        "Wie in Onshape/Fusion: Element anklicken (Linie = Länge, Kreis = Ø, Bogen = Radius), oder zwei Elemente nacheinander (Punkt–Punkt, Punkt–Linie, Linie–Linie, Punkt–Nullpunkt/Achse). Dann ins Leere klicken und den Wert eintippen. Bei zwei Punkten entscheidet die Mauslage: darüber/darunter = waagrecht, links/rechts = senkrecht, schräg = direkter Abstand."
                    } else {
                        "Wie in Onshape/Fusion: Element anklicken (Punkt = Ø, Linie = Länge, Bogen = Radius) oder zwei Elemente nacheinander (Punkt–Punkt, Punkt–Linie, Linie–Linie, Punkt–Stirnfläche/Achse). Dann ins Leere klicken und den Wert eintippen."
                    };
                    if big_button(ui, Icon::Dimension, "Bemaßung", accent, true, tool == SkTool::Bemassung).on_hover_text(tip).clicked() {
                        tool = SkTool::Bemassung;
                    }
                });
                if tool != self.sk_tool {
                    self.sk_tool = tool;
                    self.sk_last = None;
                    self.sk_first = None;
                    self.sk_dim.clear();
                }
                group(ui, "Raster", &mut |ui| {
                    ui.vertical(|ui| {
                        ui.add_space(14.0);
                        egui::ComboBox::from_id_salt("snap").selected_text(format!("{} mm", fmtn(self.snap))).width(70.0).show_ui(ui, |ui| {
                            for s in [0.1, 0.5, 1.0, 5.0] {
                                ui.selectable_value(&mut self.snap, s, format!("{} mm", fmtn(s)));
                            }
                        }).response.on_hover_text("Fangraster beim Zeichnen und Ziehen");
                    });
                });
                let mut finish = false;
                let mut clear = false;
                let mut dxf_out = false;
                let tool_mode = self.sk_tool_target.is_some();
                let mill = self.sk_mill;
                let mut cancel = false;
                group(ui, "Fertig", &mut |ui| {
                    let (lbl, tip) = if tool_mode {
                        ("Form über-\nnehmen", "Form ins Werkzeug übernehmen und zurück zur Werkzeugbibliothek")
                    } else if mill {
                        ("In CAM\nübernehmen", "Konturen ins CAM übernehmen, dort anklicken und Bearbeitungen zuweisen")
                    } else {
                        ("In CAM\nübernehmen", "Skizze übernehmen und zurück ins Drehen-CAM")
                    };
                    if big_button(ui, Icon::Done, lbl, Color32::from_rgb(90, 220, 120), true, false).on_hover_text(tip).clicked() {
                        finish = true;
                    }
                    if !tool_mode && !mill && big_button(ui, Icon::Dxf, "Als DXF\nexportieren", neutral, true, false).on_hover_text("Skizze als DXF-Profil mit Drehachse speichern").clicked() {
                        dxf_out = true;
                    }
                    if (tool_mode || mill) && big_button(ui, Icon::Trash, "Abbrechen", Color32::from_rgb(230, 110, 100), true, false).on_hover_text("Ohne Änderung zurück").clicked() {
                        cancel = true;
                    }
                    if !tool_mode && big_button(ui, Icon::Trash, "Alles löschen", Color32::from_rgb(230, 110, 100), true, false).on_hover_text("Skizze leeren (Strg+Z macht es rückgängig)").clicked() {
                        clear = true;
                    }
                });
                if cancel {
                    if self.sk_mill {
                        self.leave_mill_sketch(false);
                    } else {
                        self.leave_tool_sketch(false);
                    }
                    return;
                }
                if finish {
                    self.sketch_finish();
                }
                if dxf_out {
                    self.sketch_rebuild();
                    let dxf = self.p.effective().0.to_dxf();
                    if let Some(path) = self.save_as(("DXF", &["dxf"]), format!("{}_profil.dxf", self.p.name)) {
                        self.status = match std::fs::write(&path, dxf) {
                            Ok(_) => format!("DXF gespeichert: {}", path.display()),
                            Err(e) => format!("Fehler: {}", e),
                        };
                    }
                }
                if clear {
                    self.p.sketch = Some(Sketch::default());
                    self.sk_last = None;
                    self.sketch_rebuild();
                }
                return;
            }
        });
    }

    /// G-Code der gewählten Aufspannung an die Steuerung übergeben
    fn to_machine(&mut self) {
        self.refresh();
        if let Some(pv) = &self.prev[(self.setup - 1) as usize] {
            let code = pv.code_machine.clone();
            self.load_machine(format!("{} A{}", self.p.name, self.setup), &code);
            self.mode = Mode::Maschine;
        }
    }

    // ------------------------------------------------------------- Bearbeitungsbaum

    fn move_op(&mut self, src: usize, dst: usize, setup: u8) {
        if src >= self.p.ops.len() {
            return;
        }
        let mut op = self.p.ops.remove(src);
        op.setup = setup;
        let dst = if dst > src { dst - 1 } else { dst };
        let dst = dst.min(self.p.ops.len());
        self.p.ops.insert(dst, op);
        self.sel_op = Some(dst);
        if self.dialog.is_some() {
            self.dialog = Some(dst);
        }
    }

    /// Aktion auf einen Schritt (Leiste „Reihenfolge“, Kontextmenü)
    fn op_action(&mut self, i: usize, a: &str) {
        if i >= self.p.ops.len() {
            return;
        }
        {
            match a {
                "select" => {
                    self.sel_op = Some(i);
                    self.setup = self.p.ops[i].setup;
                }
                "open" => {
                    self.sel_op = Some(i);
                    self.setup = self.p.ops[i].setup;
                    self.dialog = Some(i);
                    self.dlg_tab = if self.p.ops[i].thread.is_some() || self.p.ops[i].relief.is_some() { DlgTab::Gewinde } else { DlgTab::Werkzeug };
                }
                "dup" => {
                    let mut op = self.p.ops[i].clone();
                    op.name = format!("{} (Kopie)", op.name);
                    self.p.ops.insert(i + 1, op);
                    self.sel_op = Some(i + 1);
                }
                "toggle" => self.p.ops[i].enabled = !self.p.ops[i].enabled,
                "other" => {
                    let s = 3 - self.p.ops[i].setup;
                    self.p.ops[i].setup = s;
                }
                "sim" => {
                    let s = self.p.ops[i].setup;
                    self.start_sim(s);
                    self.mode = Mode::Sim;
                }
                "del" => {
                    self.p.ops.remove(i);
                    self.sel_op = None;
                    self.dialog = None;
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------- Eigenschaften rechts

    fn measure_ui(&mut self, ui: &mut egui::Ui, oi: usize) {
        let t = self.p.ops[oi].tool_id;
        let inner = matches!(self.p.ops[oi].kind, LOpKind::SchruppenInnen | LOpKind::SchlichtenInnen | LOpKind::GewindeInnen | LOpKind::Bohren);
        egui::CollapsingHeader::new(RichText::new(format!("📏 Nachmessen & korrigieren (T{})", t)).strong()).id_salt("measure").default_open(false).show(ui, |ui| {
            ui.label(RichText::new("Teil nach dem Schritt messen, Soll und Ist eintragen. Die Korrektur gilt ab dem nächsten Programmstart für dieses Werkzeug (in allen Projekten).").small().color(Color32::GRAY));
            // Soll-Durchmesser aus dem Profil zur Auswahl
            let mut ds: Vec<f64> = self.p.effective().0.segs.iter().filter(|s| s.is_horizontal() && s.a.y > 0.01).map(|s| (2.0 * s.a.y * 1000.0).round() / 1000.0).collect();
            ds.sort_by(|a, b| a.partial_cmp(b).unwrap());
            ds.dedup();
            egui::Grid::new("meas").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                ui.label("Soll Ø");
                ui.horizontal(|ui| {
                    ui.add(dv(&mut self.meas_soll_d).speed(0.01).range(0.0..=2000.0).suffix(" mm"));
                    egui::ComboBox::from_id_salt("solld").selected_text("aus Zeichnung").width(90.0).show_ui(ui, |ui| {
                        for d in &ds {
                            if ui.selectable_label(false, format!("Ø{}", fmtn(*d))).clicked() {
                                self.meas_soll_d = *d;
                                self.meas_ist_d = *d;
                            }
                        }
                    });
                });
                ui.end_row();
                ui.label("Ist Ø (gemessen)");
                ui.add(dv(&mut self.meas_ist_d).speed(0.005).range(0.0..=2000.0).suffix(" mm"));
                ui.end_row();
            });
            let dd = self.meas_soll_d - self.meas_ist_d;
            if self.meas_soll_d > 0.0 && self.meas_ist_d > 0.0 && dd.abs() > 1e-6 {
                let txt = if (dd < 0.0) != inner { format!("zu groß um {:.3}: Werkzeug fährt {:.3} mm (Ø) tiefer", dd.abs(), dd.abs()) } else { format!("zu klein um {:.3}: Werkzeug fährt {:.3} mm (Ø) weniger tief", dd.abs(), dd.abs()) };
                ui.label(RichText::new(txt).small().color(YELLOW));
                if ui.button("Ø-Korrektur übernehmen").clicked() {
                    let o = self.machine.offset_mut(t);
                    o.wear_x += dd;
                    self.meas_ist_d = self.meas_soll_d;
                    self.save_machine();
                }
            }
            ui.add_space(4.0);
            egui::Grid::new("measl").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                ui.label("Soll Länge").on_hover_text("Abstand Stirnfläche bis zum Absatz");
                ui.add(dv(&mut self.meas_soll_l).speed(0.01).range(0.0..=5000.0).suffix(" mm"));
                ui.end_row();
                ui.label("Ist Länge");
                ui.add(dv(&mut self.meas_ist_l).speed(0.005).range(0.0..=5000.0).suffix(" mm"));
                ui.end_row();
            });
            let dl = self.meas_ist_l - self.meas_soll_l;
            if self.meas_soll_l > 0.0 && self.meas_ist_l > 0.0 && dl.abs() > 1e-6 {
                if ui.button("Längen-Korrektur übernehmen").on_hover_text(if dl > 0.0 { "Absatz liegt zu weit hinten – Werkzeug fährt weniger weit" } else { "Absatz liegt zu weit vorne – Werkzeug fährt weiter" }).clicked() {
                    let o = self.machine.offset_mut(t);
                    o.wear_z += dl;
                    self.meas_ist_l = self.meas_soll_l;
                    self.save_machine();
                }
            }
            if let Some(o) = self.machine.offset(t).cloned() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Aktuelle Korrektur T{}: X {:+.3}  Z {:+.3}", t, o.wear_x, o.wear_z)).small());
                    if ui.small_button("zurücksetzen").clicked() {
                        let o = self.machine.offset_mut(t);
                        o.wear_x = 0.0;
                        o.wear_z = 0.0;
                        self.save_machine();
                    }
                });
            }
        });
    }

    fn part_props(&mut self, ui: &mut egui::Ui) {
        let l = self.p.length();
        let dmax = self.p.base.bbox().max.y * 2.0;
        ui.label(RichText::new("Rohteil").strong().size(15.0));
        egui::Grid::new("st").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            numh(ui, "Durchmesser", "Durchmesser des Rundmaterials", &mut self.p.stock.diameter, 0.5, 1.0..=5000.0, " mm");
            numh(ui, "Aufmaß Stirn A1", "So viel steht das Rohteil in Aufspannung 1 über die fertige Stirnfläche – wird plangedreht", &mut self.p.stock.face1, 0.1, 0.0..=50.0, " mm");
            numh(ui, "Aufmaß Stirn A2", "Aufmaß der zweiten Stirnfläche (nach dem Abstechen)", &mut self.p.stock.face2, 0.1, 0.0..=500.0, " mm");
            ui.label("Werkstoff").on_hover_text("Passt Drehzahl und Vorschub aller Werkzeuge an (Werkzeugwerte gelten für Baustahl)");
            ui.horizontal(|ui| {
                let cur = if self.p.material.is_empty() { "Baustahl".to_string() } else { self.p.material.clone() };
                egui::ComboBox::from_id_salt("mat").selected_text(&cur).width(130.0).show_ui(ui, |ui| {
                    for m in &self.materials {
                        ui.selectable_value(&mut self.p.material, m.name.clone(), &m.name).on_hover_text(format!("{} · Drehzahl ×{} · Vorschub ×{}", m.note, fmtn(m.vc), fmtn(m.f)));
                    }
                });
                if ui.small_button("…").on_hover_text("Werkstoffe und Faktoren bearbeiten").clicked() {
                    self.mat_open = true;
                }
            });
            ui.end_row();
            ui.label("Kanten brechen").on_hover_text("Alle scharfen Außenkanten bekommen eine kleine 45°-Fase (auch Gewindeanfang, Bunde, Stirnseiten). Ecken auf der Achse und Hohlkehlen bleiben.");
            ui.horizontal(|ui| {
                let mut on = self.p.edge_break > 0.0;
                if ui.checkbox(&mut on, "").changed() {
                    self.p.edge_break = if on { 0.3 } else { 0.0 };
                }
                if on {
                    ui.add(dv(&mut self.p.edge_break).speed(0.05).range(0.05..=5.0).suffix(" mm × 45°"));
                }
            });
            ui.end_row();
            ui.label("Rohteil-Länge").on_hover_text("Gesägte Länge des Rohteils bzw. der Stange (z. B. 300 mm). Automatisch: Teil + Aufmaße + Platz zum Spannen.");
            ui.horizontal(|ui| {
                let mut auto = self.p.stock.length <= 0.0;
                if ui.checkbox(&mut auto, "auto").changed() {
                    self.p.stock.length = if auto { 0.0 } else { self.p.stock_len().round() };
                }
                if auto {
                    ui.label(RichText::new(format!("{} mm", fmtn((self.p.stock_len() * 10.0).round() / 10.0))).color(Color32::GRAY));
                } else {
                    ui.add(dv(&mut self.p.stock.length).speed(0.5).range(1.0..=10000.0).suffix(" mm"));
                }
            });
            ui.end_row();
            numh(ui, "Innen-Ø (Rohr)", "Bei Rohr: Innendurchmesser. 0 = Vollmaterial", &mut self.p.stock.bore, 0.5, 0.0..=5000.0, " mm");
        });
        ui.label(RichText::new(format!("Vorschlag Stange Ø{} · Sägelänge ≥ {} mm + Einspannung", fmtn(suggest_bar(dmax)), fmtn(l + self.p.stock.face1 + self.p.stock.face2 + 3.0))).small().color(Color32::GRAY));
        ui.separator();
        ui.label(RichText::new("Aufspannungen").strong().size(15.0));
        ui.horizontal(|ui| {
            ui.label("Trennlinie").on_hover_text("Abstand von der Stirnfläche der Aufspannung 1. Links davon wird in Aufspannung 2 (Teil gedreht) gearbeitet. Ganz rechts = alles in einer Aufspannung. In der Ansicht mit der Maus ziehbar (gelbe Linie).");
            ui.add(egui::Slider::new(&mut self.p.split, 0.0..=l.max(0.1)).suffix(" mm").step_by(0.5));
        });
        ui.horizontal(|ui| {
            if ui.small_button("alles in A1").on_hover_text("Ganzes Teil in einer Aufspannung").clicked() {
                self.p.split = l;
            }
            if ui.small_button("Mitte").clicked() {
                self.p.split = (l / 2.0 * 2.0).round() / 2.0;
            }
            if ui.checkbox(&mut self.p.flipped, "Teil gedreht").on_hover_text("Die andere Seite des Teils zuerst bearbeiten").changed() {
                self.p.split = l - self.p.split;
            }
        });
        ui.separator();
        ui.label(RichText::new("Nullpunkt").strong().size(15.0));
        self.zero_ui(ui);
        ui.separator();
        ui.label(RichText::new("Futter").strong().size(15.0)).on_hover_text("Dreibackenfutter grob einzeichnen. Schruppen/Schlichten fahren nur bis zum Sicherheitsabstand vor die Backen.");
        egui::Grid::new("fut").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            for su in [1u8, 2] {
                let i = (su - 1) as usize;
                ui.label(format!("Ausspannlänge A{}", su)).on_hover_text("Abstand Planfläche bis Backen-Stirnseite. Automatisch: so kurz wie möglich, aber mit Platz für Abstechen bzw. bis zur Trennlinie. Bei einer langen Stange einfach den echten Wert eintragen (z. B. 120 mm).");
                ui.horizontal(|ui| {
                    let mut auto = self.p.stickout[i] <= 0.0;
                    if ui.checkbox(&mut auto, "auto").changed() {
                        self.p.stickout[i] = if auto { 0.0 } else { (self.p.stickout_eff(su)).round() };
                    }
                    if auto {
                        ui.label(RichText::new(format!("{} mm", fmtn((self.p.stickout_eff(su) * 10.0).round() / 10.0))).color(Color32::GRAY));
                    } else {
                        ui.add(dv(&mut self.p.stickout[i]).speed(1.0).range(1.0..=20000.0).suffix(" mm"));
                    }
                });
                ui.end_row();
            }
            numh(ui, "Abstand zum Futter", "Sicherheitsabstand: So weit bleibt die Schneide vor den Backen stehen (rote Linie in der Ansicht)", &mut self.p.chuck.clearance, 0.5, 0.0..=50.0, " mm");
        });
        egui::CollapsingHeader::new("Futtermaße").default_open(self.futter_open).show(ui, |ui| {
            egui::Grid::new("futm").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                numh(ui, "Futter-Ø", "Außendurchmesser des Futterkörpers", &mut self.p.chuck.diameter, 1.0, 20.0..=5000.0, " mm");
                numh(ui, "Backenhöhe", "Wie weit die Backen radial über das Werkstück ragen", &mut self.p.chuck.jaw_h, 0.5, 1.0..=200.0, " mm");
                numh(ui, "Backenbreite", "Spannlänge der Backen in Z", &mut self.p.chuck.jaw_w, 0.5, 1.0..=200.0, " mm");
                numh(ui, "Körperlänge", "Länge des Futterkörpers (nur Darstellung)", &mut self.p.chuck.body_len, 1.0, 1.0..=500.0, " mm");
            });
        });
        ui.separator();
        ui.label(RichText::new("Sicherheit / Eilgang").strong());
        egui::Grid::new("saf").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            numh(ui, "Abstand X", "Radialer Sicherheitsabstand für Eilgänge", &mut self.p.settings.safe_x, 0.5, 0.5..=50.0, " mm");
            numh(ui, "Abstand Z", "Abstand vor der Stirnfläche für Eilgänge", &mut self.p.settings.safe_z, 0.5, 0.5..=50.0, " mm");
        });
    }

    fn sketch_props(&mut self, ui: &mut egui::Ui) {
        if let Some(i) = self.sk_tool_target {
            egui::Frame::new().fill(Color32::from_rgb(50, 42, 24)).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
                ui.label(RichText::new(format!("Werkzeugform: {}", self.p.tools.get(i).map(|t| t.name.clone()).unwrap_or_default())).strong().color(ORANGE));
                ui.label(RichText::new("Geschlossenen Umriss zeichnen. Der rote Punkt im Nullpunkt ist die Spitze (Bezugspunkt). Oben = vom Werkstück weg. Längen, Winkel und Beziehungen wie bei der Teileskizze.").small());
            });
            ui.add_space(6.0);
        }
        ui.label(RichText::new("Skizze").strong().size(15.0));
        let Some(sk) = self.p.sketch.as_mut() else { return };
        let ndim = sk.cons.iter().filter(|c| c.is_dim()).count();
        ui.label(format!("{} Punkte · {} Linien · {} Maße", sk.pts.len(), sk.edges.len(), ndim));
        ui.separator();
        let mut resolve = false;
        let mut rebuild = false;
        let mut del_multi = false;
        match self.sk_sel {
            SkSel::Punkt(i) if i < sk.pts.len() => {
                ui.label(RichText::new(format!("Punkt {}", i + 1)).strong());
                let mut z = sk.pts[i].z;
                let mut d = 2.0 * sk.pts[i].r;
                egui::Grid::new("pt").num_columns(2).show(ui, |ui| {
                    if numh(ui, "Z", "Position auf der Drehachse (0 = Stirnfläche, links negativ). Ändern verschiebt den Punkt (Bemaßungen haben Vorrang).", &mut z, 0.1, -10000.0..=10000.0, " mm") {
                        sk.pts[i].z = z;
                        resolve = true;
                    }
                    if numh(ui, "Ø", "Durchmesser an diesem Punkt", &mut d, 0.1, 0.0..=10000.0, " mm") {
                        sk.pts[i].r = d / 2.0;
                        resolve = true;
                    }
                });
                if sk.degree(i) == 2 {
                    ui.horizontal(|ui| {
                        ui.label("Ecke:");
                        let mut kind = match sk.pts[i].corner {
                            Corner::None => 0,
                            Corner::Radius(_) => 1,
                            Corner::Fase(_) => 2,
                        };
                        let mut val = match sk.pts[i].corner {
                            Corner::Radius(v) | Corner::Fase(v) => v,
                            Corner::None => 1.0,
                        };
                        let a = ui.radio_value(&mut kind, 0, "–").changed();
                        let b = ui.radio_value(&mut kind, 1, "R").changed();
                        let c = ui.radio_value(&mut kind, 2, "Fase").changed();
                        let dch = kind > 0 && ui.add(dv(&mut val).speed(0.05).range(0.01..=1000.0)).changed();
                        if a || b || c || dch {
                            sk.pts[i].corner = match kind {
                                1 => Corner::Radius(val),
                                2 => Corner::Fase(val),
                                _ => Corner::None,
                            };
                            rebuild = true;
                        }
                    });
                }
                let has_axis = sk.cons.contains(&Con::Axis(i));
                let mut ax = has_axis;
                if ui.checkbox(&mut ax, "liegt auf der Drehachse").changed() {
                    if ax {
                        sk.cons.push(Con::Axis(i));
                    } else {
                        sk.cons.retain(|c| *c != Con::Axis(i));
                    }
                    resolve = true;
                }
            }
            SkSel::Kante(e) if e < sk.edges.len() => {
                let (a, b) = sk.edge_line(e);
                ui.label(RichText::new(format!("Linie {}", e + 1)).strong());
                ui.label(format!("Länge {} · ΔZ {} · ΔØ {}", fmtn(a.dist(b)), fmtn((a.x - b.x).abs()), fmtn(2.0 * (a.y - b.y).abs())));
                let mut h = sk.cons.contains(&Con::H(e));
                let mut v = sk.cons.contains(&Con::V(e));
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut h, "waagrecht").on_hover_text("Linie bleibt parallel zur Drehachse").changed() {
                        sk.cons.retain(|c| *c != Con::H(e) && *c != Con::V(e));
                        if h {
                            sk.cons.push(Con::H(e));
                        }
                        resolve = true;
                    }
                    if ui.checkbox(&mut v, "senkrecht").on_hover_text("Linie steht senkrecht zur Drehachse (Planfläche/Absatz)").changed() {
                        sk.cons.retain(|c| *c != Con::H(e) && *c != Con::V(e));
                        if v {
                            sk.cons.push(Con::V(e));
                        }
                        resolve = true;
                    }
                });
                let mut r = sk.edges[e].radius;
                ui.horizontal(|ui| {
                    ui.label("Bogen R").on_hover_text("0 = gerade Linie; Vorzeichen bestimmt die Seite");
                    if ui.add(dv(&mut r).speed(0.1)).changed() {
                        let minr = a.dist(b) / 2.0;
                        sk.edges[e].radius = if r.abs() > 1e-9 && r.abs() < minr { minr * r.signum() } else { r };
                        rebuild = true;
                    }
                });
                // Beziehungen dieser Linie
                let rel: Vec<usize> = (0..sk.cons.len()).filter(|&i| matches!(sk.cons[i], Con::Perp(a, b) | Con::Par(a, b) | Con::Equal(a, b) | Con::Tan(a, b) if a == e || b == e)).collect();
                if !rel.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Beziehungen").strong());
                    let mut del = None;
                    for i in rel {
                        let (name, a, b) = match sk.cons[i] {
                            Con::Perp(a, b) => ("rechtwinklig zu", a, b),
                            Con::Par(a, b) => ("parallel zu", a, b),
                            Con::Equal(a, b) => ("gleich lang wie", a, b),
                            Con::Tan(a, b) => ("tangential zu", a, b),
                            _ => continue,
                        };
                        let other = if a == e { b } else { a };
                        ui.horizontal(|ui| {
                            ui.label(format!("{} Linie {}", name, other + 1));
                            if ui.small_button("entfernen").clicked() {
                                del = Some(i);
                            }
                        });
                    }
                    if let Some(i) = del {
                        sk.cons.remove(i);
                        resolve = true;
                    }
                }
            }
            SkSel::Mass(ci) if ci < sk.cons.len() => {
                let shown = {
                    let c = sk.cons[ci];
                    let v = c.value().unwrap_or(0.0);
                    match (self.sk_mill, c) {
                        (true, Con::Dia(..)) => v / 2.0,
                        (true, Con::ZPos(..)) => -v,
                        _ => v,
                    }
                };
                ui.label(RichText::new(format!("Maß {}", fmtn(shown))).strong());
                ui.label(RichText::new("Doppelklick auf das Maß in der Zeichnung zum Ändern, Entf zum Löschen.").small().color(Color32::GRAY));
            }
            _ if !self.sk_multi.is_empty() => {
                let np = self.sk_multi.iter().filter(|x| matches!(x, SkSel::Punkt(_))).count();
                let ne = self.sk_multi.iter().filter(|x| matches!(x, SkSel::Kante(_))).count();
                ui.label(RichText::new(format!("{} Punkte · {} Linien ausgewählt", np, ne)).strong());
                ui.label(RichText::new("Einen ausgewählten Punkt ziehen verschiebt alle. Entf löscht, Esc hebt die Auswahl auf.").small().color(Color32::GRAY));
                if ui.button("🗑 Auswahl löschen").clicked() {
                    del_multi = true;
                }
            }
            _ => {
                ui.label(RichText::new("Nichts gewählt").italics().color(Color32::GRAY));
            }
        }
        if resolve {
            self.sk_solve(None);
        } else if rebuild {
            self.sketch_rebuild();
        }
        if del_multi {
            self.sk_delete_selection();
        }
        if self.sk_tool_target.is_some() {
            return;
        }
        if self.sk_mill {
            ui.separator();
            ui.label(RichText::new("So geht's (Fräsen)").strong());
            ui.label(RichText::new(
                "1. „Linie“, „Rechteck“ oder „Kreis“: Kontur grob zeichnen.\n\
2. „Bogen“ und „Rundung/Fase“ für Radien und Fasen.\n\
3. Beziehungen, wo nötig (rechtwinklig, parallel …).\n\
4. „Bemaßung“: Element(e) anklicken, ins Leere klicken, Wert tippen, Enter.\n\
5. „In CAM übernehmen“ – jede geschlossene Kontur und jeder Kreis wird eine Fräskontur, die Bearbeitungen bleiben erhalten.\n\nStrg+Z macht jeden Schritt rückgängig.",
            )
            .small());
            return;
        }
        ui.separator();
        ui.label(RichText::new("So geht's").strong());
        ui.label(RichText::new(
            "1. „Linie“: rechts an der Stirnfläche auf der Achse beginnen, die Kontur nach links klicken und wieder auf der Achse enden.\n\
2. „Bemaßung“ (wie Onshape): Punkt und ins Leere = Ø, Linie und ins Leere = Länge, zwei Elemente (Punkt, Linie, Stirnfläche, Achse) = Abstand. Wert tippen, Enter – das Teil passt sich an.\n\
3. „Rundung/Fase“: Ecken anklicken.\n\
4. „Skizze fertig“.\n\nStrg+Z macht jeden Schritt rückgängig.",
        )
        .small());
        if self.p.base.loops.is_empty() && !self.p.sketch.as_ref().map_or(true, |s| s.edges.is_empty()) {
            ui.label(RichText::new("⚠ Kontur noch nicht geschlossen (Anfang und Ende müssen auf der Achse liegen oder sich treffen).").color(YELLOW));
        }
    }

    // ------------------------------------------------------------- Schritt-Dialog

    pub fn machine_connected(&self) -> bool {
        self.sender.snapshot().connected
    }

    /// Neue Version, die gemeldet werden soll (für den Knopf in der linken Leiste)
    pub fn update_version(&self) -> Option<String> {
        use crate::update::State;
        match &*self.upd_state.lock().unwrap() {
            State::Available(r) if self.upd_manual || r.version != self.upd.skipped => Some(r.version.clone()),
            State::Downloading(r, _) | State::Ready(r, _) => Some(r.version.clone()),
            _ => None,
        }
    }

    /// Von Hand suchen: immer mit Rückmeldung
    pub fn search_updates(&mut self) {
        use crate::update::State;
        self.upd_open = true;
        self.upd_manual = true;
        if !matches!(&*self.upd_state.lock().unwrap(), State::Checking | State::Downloading(..) | State::Ready(..)) {
            crate::update::check(self.upd_state.clone(), self.upd_neu.clone());
        }
    }

    /// Update-Bereich auf der Seite Einstellungen
    pub fn update_settings_ui(&mut self, ui: &mut egui::Ui) {
        use crate::update::{self, State};
        if ui.checkbox(&mut self.upd.auto_check, "Beim Start automatisch nach Updates suchen").changed() {
            self.save_update_settings();
        }
        ui.add_space(6.0);
        let state = self.upd_state.lock().unwrap().clone();
        ui.horizontal(|ui| {
            if ui.button("Jetzt suchen").clicked() {
                self.search_updates();
            }
            ui.label(match &state {
                State::Checking => "Suche …".into(),
                State::UpToDate(_) => format!("Du hast die neueste Version ({}).", update::VERSION),
                State::Available(r) => format!("Version {} ist da. Du hast {}.", r.version, update::VERSION),
                State::Downloading(r, _) | State::Ready(r, _) => format!("Version {} wird geladen …", r.version),
                _ => format!("Installiert: Version {}", update::VERSION),
            });
        });
        if cfg!(windows) && !update::installed() {
            if let State::UpToDate(r) = &state {
                if !r.url.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Chiply läuft gerade als einzelne Datei. Mit dem Installer bekommst du ein Symbol im Startmenü, und Updates laufen von selbst durch.").color(crate::uikit::MUTED));
                    if ui.button("Chiply installieren").clicked() {
                        self.upd_open = true;
                        update::download(self.upd_state.clone(), r.clone());
                    }
                }
            }
        }
    }

    /// Versionsverlauf zum Auf- und Zuklappen, mit Suche nach neueren Versionen
    pub fn versionsverlauf(&mut self, ui: &mut egui::Ui) {
        use crate::uikit::{LINE, MUTED, TXT};
        use crate::update::{self, State};
        let accent = crate::theme::accent();
        let offen = std::env::var_os("CHIPLY_VERLAUF").is_some(); // nur für Bildschirmfotos
        egui::CollapsingHeader::new(RichText::new("Versionsverlauf").size(14.5).strong().color(TXT)).id_salt("verlauf").default_open(offen).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let state = self.upd_state.lock().unwrap().clone();
            ui.horizontal(|ui| {
                if ui.add_enabled(!matches!(state, State::Checking | State::Downloading(..)), egui::Button::new("Nach neuen Versionen suchen")).clicked() {
                    update::check(self.upd_state.clone(), self.upd_neu.clone());
                }
                match &state {
                    State::Checking => {
                        ui.spinner();
                    }
                    State::UpToDate(_) => {
                        ui.label(RichText::new("Es gibt keine neuere Version.").color(MUTED));
                    }
                    State::Error(e) => {
                        ui.label(RichText::new(e).color(YELLOW));
                    }
                    State::Downloading(_, p) => {
                        ui.label(RichText::new(format!("Wird geladen … {:.0} %", p * 100.0)).color(MUTED));
                    }
                    _ => {}
                }
            });
            ui.add_space(4.0);
            let text = |ui: &mut egui::Ui, t: &[String]| {
                for l in t {
                    ui.label(RichText::new(l).size(13.0).color(TXT));
                }
            };
            let neu = self.upd_neu.lock().unwrap().clone();
            for (i, r) in neu.iter().enumerate() {
                egui::CollapsingHeader::new(RichText::new(format!("Version {}  ·  neu", r.version)).strong().color(accent)).id_salt(("neu", &r.version)).default_open(i == 0).show(ui, |ui| {
                    text(ui, &update::plain_notes(&r.notes));
                    // installiert wird immer die neueste, sie enthält alle Änderungen dazwischen
                    if i == 0 && matches!(state, State::Available(_)) {
                        let direct = !r.url.is_empty();
                        if ui.add(egui::Button::new(RichText::new(if direct { "Jetzt aktualisieren" } else { "Zum Download" }).strong().color(crate::theme::ON_ACCENT)).fill(accent)).clicked() {
                            if direct {
                                self.upd_open = true;
                                self.upd_manual = true;
                                update::download(self.upd_state.clone(), r.clone());
                            } else {
                                update::open_web(&r.page);
                            }
                        }
                    }
                });
            }
            for e in update::verlauf() {
                let hier = e.version == update::VERSION;
                let datum = if e.datum.is_empty() { String::new() } else { format!("  ·  {}", e.datum) };
                let kopf = RichText::new(format!("Version {}{}{}", e.version, datum, if hier { "  ·  installiert" } else { "" })).color(TXT);
                egui::CollapsingHeader::new(if hier { kopf.strong() } else { kopf }).id_salt(("alt", &e.version)).default_open(hier && neu.is_empty()).show(ui, |ui| text(ui, &e.text));
            }
            ui.add_space(4.0);
            if ui.add(egui::Button::new(RichText::new("Alle Versionen auf GitHub").size(12.5).color(MUTED)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0f32, LINE))).clicked() {
                update::open_web(update::RELEASES);
            }
        });
    }

    fn save_update_settings(&self) {
        if let Some(dir) = config_path() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("update.json"), serde_json::to_string_pretty(&self.upd).unwrap());
        }
    }

    /// Nach einem Update: Projekt aus der Sicherungskopie öffnen, Speicherort bleibt der ursprüngliche
    pub fn reopen(&mut self, copy: PathBuf, original: Option<PathBuf>) {
        self.open_path(copy);
        self.proj_path = original;
        self.status = "Update fertig – dein Projekt ist wieder offen".into();
    }

    /// Installer liegt bereit und kann starten?
    pub fn update_ready(&self) -> bool {
        matches!(&*self.upd_state.lock().unwrap(), crate::update::State::Ready(..))
    }

    /// Update-Feld neben der linken Leiste und Info-Fenster. `machine` = Maschine verbunden (dann nicht beenden),
    /// `open_projects` werden vorher gesichert und nach dem Neustart wieder geöffnet.
    pub fn update_card(&mut self, ctx: &egui::Context, machine: bool, open_projects: &[(String, Vec<u8>, Option<PathBuf>)]) {
        use crate::uikit::{card, LINE, MUTED, TXT};
        use crate::update::{self, State};
        if self.about_open {
            let mut open = true;
            egui::Window::new("Über Chiply").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(RichText::new("Chiply").strong().size(18.0));
                ui.label(format!("Version {}", update::VERSION));
                ui.label("CAM für Drehen (grblHAL) und Fräsen (grblHAL / Estlcam)");
            });
            self.about_open = open;
        }
        let state = self.upd_state.lock().unwrap().clone();
        if matches!(state, State::Checking | State::Downloading(..)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        if let State::Ready(_, setup) = &state {
            if !machine {
                let saved = config_path().map_or(false, |d| update::save_open(&d, open_projects).is_ok());
                let r = if saved { update::run_setup(setup) } else { Err("Dein offenes Projekt ließ sich nicht sichern. Bitte zuerst speichern und dann nochmal suchen.".into()) };
                match r {
                    Ok(()) => {
                        *self.upd_state.lock().unwrap() = State::Idle;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(e) => {
                        self.upd_manual = true;
                        *self.upd_state.lock().unwrap() = State::Error(e);
                    }
                }
                return;
            }
        }
        // Von selbst meldet sich nur eine neue Version, alles andere nur nach „Suchen“
        let show = self.upd_open && (self.update_version().is_some() || self.upd_manual && !matches!(state, State::Idle));
        if !show {
            return;
        }
        let accent = crate::theme::accent();
        let mut close = false;
        egui::Area::new(egui::Id::new("upd_card")).order(egui::Order::Foreground).anchor(egui::Align2::LEFT_BOTTOM, Vec2::new(106.0, -150.0)).show(ctx, |ui| {
            card().stroke(Stroke::new(1.5f32, accent)).inner_margin(14).show(ui, |ui| {
                ui.set_width(if self.upd_notes { 400.0 } else { 270.0 });
                let title = |ui: &mut egui::Ui, t: String| ui.label(RichText::new(t).size(15.0).strong().color(TXT));
                let small = |ui: &mut egui::Ui, t: &str| ui.add(egui::Button::new(RichText::new(t).size(12.5).color(MUTED)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE));
                match &state {
                    State::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Suche nach Updates …");
                        });
                    }
                    State::UpToDate(_) => {
                        title(ui, "Chiply ist aktuell".into());
                        ui.label(format!("Du hast die neueste Version ({}).", update::VERSION));
                        close = small(ui, "Schließen").clicked();
                    }
                    State::Error(e) => {
                        title(ui, "Update nicht möglich".into());
                        ui.label(e);
                        ui.horizontal(|ui| {
                            if small(ui, "Nochmal versuchen").clicked() {
                                update::check(self.upd_state.clone(), self.upd_neu.clone());
                            }
                            if small(ui, "Zur Webseite").clicked() {
                                update::open_web(update::RELEASES);
                            }
                            close = small(ui, "Schließen").clicked();
                        });
                    }
                    State::Available(rel) | State::Downloading(rel, _) | State::Ready(rel, _) => {
                        title(ui, format!("Chiply {} ist da", rel.version));
                        ui.label(RichText::new(format!("Du hast Version {}. Deine Projekte und Einstellungen bleiben erhalten.", update::VERSION)).size(12.5).color(MUTED));
                        if self.upd_notes {
                            ui.add_space(4.0);
                            egui::Frame::new().fill(crate::uikit::BTN).stroke(Stroke::new(1.0f32, LINE)).corner_radius(crate::theme::rounding()).inner_margin(10).show(ui, |ui| {
                                egui::ScrollArea::vertical().max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
                                    for l in update::plain_notes(&rel.notes) {
                                        let head = !l.starts_with('•');
                                        let t = RichText::new(l).size(13.0).color(TXT);
                                        ui.label(if head { t.strong() } else { t });
                                    }
                                });
                            });
                        }
                        ui.add_space(8.0);
                        let w = ui.available_width();
                        match &state {
                            State::Downloading(_, p) => {
                                ui.add(egui::ProgressBar::new(*p).desired_width(w).desired_height(32.0).corner_radius(crate::theme::rounding()).fill(accent.gamma_multiply(0.7)).text(RichText::new(format!("Wird geladen … {:.0} %", p * 100.0)).color(TXT)));
                                ui.label(RichText::new("Danach startet Chiply neu. Offene Projekte werden wieder geöffnet.").size(12.0).color(MUTED));
                            }
                            State::Ready(..) => {
                                ui.label(RichText::new("Fertig geladen. Trenne zuerst die Maschine (Steuerung), dann wird installiert.").color(YELLOW));
                            }
                            _ => {
                                let direct = !rel.url.is_empty();
                                let b = egui::Button::new(RichText::new(if direct { "Jetzt aktualisieren" } else { "Zum Download" }).size(14.0).strong().color(crate::theme::ON_ACCENT)).fill(accent);
                                if ui.add_enabled_ui(!machine || !direct, |ui| ui.add_sized([w, 32.0], b)).inner.on_hover_text("Lädt den Installer von GitHub, prüft ihn und startet Chiply neu").on_disabled_hover_text("Zuerst die Maschine trennen (Steuerung)").clicked() {
                                    if direct {
                                        update::download(self.upd_state.clone(), rel.clone());
                                    } else {
                                        update::open_web(&rel.page);
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if small(ui, if self.upd_notes { "Weniger" } else { "Was ist neu?" }).clicked() {
                                        self.upd_notes = !self.upd_notes;
                                    }
                                    if small(ui, "Überspringen").on_hover_text("Diese Version nicht mehr melden. Suchen geht jederzeit in den Einstellungen.").clicked() {
                                        self.upd.skipped = rel.version.clone();
                                        self.upd_manual = false;
                                        self.save_update_settings();
                                        close = true;
                                    }
                                    close |= small(ui, "Später").clicked();
                                });
                            }
                        }
                    }
                    State::Idle => {}
                }
            });
        });
        if close {
            self.upd_open = false;
        }
    }

    fn material_window(&mut self, ctx: &egui::Context) {
        if !self.mat_open {
            return;
        }
        let mut open = true;
        let before = self.materials.clone();
        egui::Window::new("Werkstoffe").id(egui::Id::new("matwin")).open(&mut open).default_width(520.0).show(ctx, |ui| {
            ui.label(RichText::new("Faktoren auf Drehzahl und Vorschub der Werkzeuge. Die Werkzeugwerte gelten für Baustahl (= 1,0). Richtwerte – je nach Maschine und Platte anpassen.").small().color(Color32::GRAY));
            let mut del = None;
            egui::Grid::new("mats").num_columns(6).striped(true).spacing([8.0, 4.0]).show(ui, |ui| {
                ui.label(RichText::new("Name").strong());
                ui.label(RichText::new("Drehzahl ×").strong());
                ui.label(RichText::new("Vorschub ×").strong());
                ui.label(RichText::new("kc N/mm²").strong()).on_hover_text("Spezifische Schnittkraft – für die Abschätzung der Spindelleistung. Richtwerte: Baustahl 2000, Edelstahl 2500, Alu 750, Messing 750, Kunststoff 250.");
                ui.label(RichText::new("Hinweis").strong());
                ui.label("");
                ui.end_row();
                for (i, m) in self.materials.iter_mut().enumerate() {
                    ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(120.0));
                    ui.add(dv(&mut m.vc).speed(0.01).range(0.1..=10.0));
                    ui.add(dv(&mut m.f).speed(0.01).range(0.1..=5.0));
                    let mut kc = material_kc(m);
                    if ui.add(dv(&mut kc).speed(10.0).range(50.0..=6000.0)).changed() {
                        m.kc = kc;
                    }
                    ui.add(egui::TextEdit::singleline(&mut m.note).desired_width(200.0));
                    if ui.small_button("löschen").clicked() {
                        del = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = del {
                self.materials.remove(i);
            }
            ui.horizontal(|ui| {
                if ui.button("+ Werkstoff").clicked() {
                    self.materials.push(Material { name: "Neu".into(), ..Default::default() });
                }
                if ui.button("Standardwerte").clicked() {
                    self.materials = default_materials();
                }
            });
        });
        if self.materials != before {
            if let Some(dir) = config_path() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("werkstoffe.json"), serde_json::to_string_pretty(&self.materials).unwrap());
            }
        }
        if !open {
            self.mat_open = false;
        }
    }

    fn save_machine(&self) {
        if let Some(dir) = config_path() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("maschine.json"), serde_json::to_string_pretty(&self.machine).unwrap());
        }
    }

    fn zero_window(&mut self, ctx: &egui::Context) {
        if !self.zero_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Nullpunkt (Z0)").id(egui::Id::new("zerowin")).open(&mut open).default_width(330.0).resizable(false).show(ctx, |ui| self.zero_ui(ui));
        if !open {
            self.zero_open = false;
        }
    }

    /// Z0 wählen (X0 ist immer die Drehachse)
    fn zero_ui(&mut self, ui: &mut egui::Ui) {
        for m in [LZeroMode::Fertigteil, LZeroMode::Rohteil, LZeroMode::Futter, LZeroMode::Frei] {
            ui.radio_value(&mut self.p.zero.mode, m, m.label()).on_hover_text(match m {
                LZeroMode::Fertigteil => "Standard: Z0 an der rechten Stirnfläche des fertigen Teils. Beim Einrichten die Rohteil-Stirnfläche ankratzen und dort Z = Stirnaufmaß setzen.",
                LZeroMode::Rohteil => "Z0 an der Stirnfläche des Rohteils: Stirnfläche ankratzen und Z0 setzen – das Plandrehen nimmt dann das Stirnaufmaß ab.",
                LZeroMode::Futter => "Z0 an der Stirnseite der Futterbacken – praktisch, wenn immer gleich weit ausgespannt wird.",
                LZeroMode::Frei => "Z0 beliebig: Abstand ab der Stirnfläche des Fertigteils (+ = nach rechts, vom Futter weg).",
            });
        }
        if self.p.zero.mode == LZeroMode::Frei {
            ui.horizontal(|ui| {
                ui.label("  Abstand ab Stirnfläche");
                ui.add(dv(&mut self.p.zero.shift).speed(0.1).range(-20000.0..=20000.0).suffix(" mm"));
            });
        }
        let txt = (1u8..=2)
            .filter(|&su| su == 1 || self.p.split < self.p.length() - 1e-6)
            .map(|su| {
                let z = self.p.zero_z(su);
                if z.abs() < 1e-9 {
                    format!("A{}: Z0 an der Stirnfläche", su)
                } else {
                    format!("A{}: Z0 {} mm {} der Stirnfläche", su, fmtn((z.abs() * 100.0).round() / 100.0), if z > 0.0 { "rechts" } else { "links" })
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        ui.label(RichText::new(format!("{}. X0 bleibt die Drehachse (X = Durchmesser).", txt)).small().color(Color32::GRAY));
    }

    fn machine_window(&mut self, ctx: &egui::Context) {
        if !self.mach_open {
            return;
        }
        // Maschinendaten stehen jetzt unter Einstellungen → Drehmaschine
        self.mach_open = false;
        self.settings_page_req = true;
        let _ = ctx;
    }

    /// Maschinendaten der Drehmaschine (Einstellungen → Drehmaschine)
    pub fn machine_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.machine.clone();
        {
            let m = &mut self.machine;
            ui.label(RichText::new("Gilt für alle Projekte. Wird automatisch gespeichert.").small().color(Color32::GRAY));
            ui.add_space(4.0);
            egui::Grid::new("mach").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut m.name);
                ui.end_row();
                ui.label(RichText::new("Spindel").strong());
                ui.end_row();
                numh(ui, "Höchstdrehzahl", "Mehr gibt das Programm nie aus. Höhere Werte aus Werkzeug oder Schritt werden begrenzt (mit Hinweis).", &mut m.max_rpm, 10.0, 10.0..=20000.0, " U/min");
                numh(ui, "Mindestdrehzahl", "Kleinste Drehzahl, die die Spindel sauber hält", &mut m.min_rpm, 10.0, 0.0..=5000.0, " U/min");
                numh(ui, "Motorleistung", "Leistung des Spindelmotors (Typenschild). Liegt die geschätzte Schnittleistung eines Schritts darüber, gibt es einen Hinweis mit der möglichen Zustellung. 0 = keine Prüfung.", &mut m.spindle_kw, 0.1, 0.0..=100.0, " kW");
                let mut eta = m.eta * 100.0;
                if numh(ui, "Wirkungsgrad", "Verluste in Riemen und Getriebe: Riemen ~85–90 %, Zahnradgetriebe ~75–80 %", &mut eta, 1.0, 30.0..=100.0, " %") {
                    m.eta = eta / 100.0;
                }
                ui.label("Spindel-Encoder").on_hover_text("Nötig für Gewindeschneiden mit G33 (spindelsynchron)");
                ui.checkbox(&mut m.encoder, "vorhanden");
                ui.end_row();
                ui.label("Kühlmittel").on_hover_text("Aus: M8 wird nie ausgegeben");
                ui.checkbox(&mut m.coolant, "vorhanden (M8/M9)");
                ui.end_row();
                ui.label(RichText::new("Arbeitsraum").strong());
                ui.end_row();
                numh(ui, "Umlauf-Ø", "Größter Durchmesser, der sich drehen lässt (über Bett bzw. Schlitten). Größere Rohteile ergeben einen Fehler", &mut m.max_d, 1.0, 1.0..=2000.0, " mm");
                numh(ui, "Drehlänge", "Größte bearbeitbare Länge (Z-Weg). Längere Teile ergeben einen Hinweis", &mut m.max_len, 1.0, 1.0..=20000.0, " mm");
                numh(ui, "X-Verfahrweg", "Weg des Querschlittens (Radius) – nur Hinweis", &mut m.x_travel, 1.0, 1.0..=2000.0, " mm");
                ui.label(RichText::new("Vorschübe").strong());
                ui.end_row();
                numh(ui, "Eilgang", "Für die Zeitschätzung und Simulation", &mut m.rapid, 100.0, 100.0..=30000.0, " mm/min");
                numh(ui, "max. Vorschub", "Höchster Arbeitsvorschub – größere Werte werden begrenzt", &mut m.max_feed, 10.0, 10.0..=20000.0, " mm/min");
                ui.label(RichText::new("Konstante Schnittgeschw.").strong()).on_hover_text("Beim Plandrehen steigt die Drehzahl, je näher der Meißel zur Mitte kommt");
                ui.end_row();
                ui.label("Ausgabe");
                ui.vertical(|ui| {
                    ui.radio_value(&mut m.css_g96, false, "Drehzahlstufen (S-Wörter)").on_hover_text("Funktioniert mit jeder Steuerung: Das Programm erhöht die Drehzahl in Stufen. Bei jeder Stufe hält grbl kurz an.");
                    ui.radio_value(&mut m.css_g96, true, "G96 / G97 (Steuerung regelt)").on_hover_text("grblHAL im Drehmodus mit passendem Treiber: G96 S<vc> D<max. Drehzahl>. Stufenlos, aber nur wenn die Steuerung es kann.");
                });
                ui.end_row();
                if !m.css_g96 {
                    numh(ui, "Stufe alle", "Drehzahl wird jeweils um so viel Prozent erhöht", &mut m.css_step, 1.0, 2.0..=100.0, " %");
                }
                ui.label(RichText::new("Werkzeugwechsel").strong()).on_hover_text("Werkzeuge werden von Hand gewechselt – das Programm hält dafür immer an");
                ui.end_row();
                ui.label("Ausgabe");
                ui.vertical(|ui| {
                    ui.radio_value(&mut m.tc_m0, false, "M6 (Chiply-Sender)").on_hover_text("Der eingebaute Sender hält bei M6 an und zeigt, welches Werkzeug kommt");
                    ui.radio_value(&mut m.tc_m0, true, "M0-Pause mit Text (jeder Sender)").on_hover_text("Für ioSender, UGS & Co.: Das Programm hält mit M0 an, weiter mit Zyklusstart");
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            if ui.small_button("Standardwerte").clicked() {
                *m = Machine::default();
            }
        }
        if self.machine != before {
            self.save_machine();
        }
    }

    fn op_dialog(&mut self, ctx: &egui::Context) {
        let Some(oi) = self.dialog.filter(|&i| i < self.p.ops.len()) else {
            self.dialog = None;
            return;
        };
        let mut open = true;
        let title = format!("{} {} – Schritt {}", op_icon(self.p.ops[oi].kind), self.p.ops[oi].name, oi + 1);
        egui::Window::new(title).id(egui::Id::new("opdlg")).open(&mut open).default_width(if self.dlg_tab == DlgTab::Gewinde { 580.0 } else { 440.0 }).resizable(true).show(ctx, |ui| {
            self.op_dialog_ui(ui, oi);
            if self.p.ops[oi].kind != LOpKind::Pause {
                ui.add_space(6.0);
                let op = &mut self.p.ops[oi];
                ui.checkbox(&mut op.pause_after, "Danach anhalten (z. B. zum Messen)").on_hover_text("Nach diesem Schritt: Spindel aus, Werkzeug frei, Hinweis anzeigen. Weiter mit „Weiter“.");
                if op.pause_after {
                    ui.add(egui::TextEdit::singleline(&mut op.msg).hint_text("Hinweis, z. B. Ø 20 messen").desired_width(f32::INFINITY));
                }
                self.measure_ui(ui, oi);
            }
        });
        if !open {
            self.dialog = None;
        }
    }

    fn op_dialog_ui(&mut self, ui: &mut egui::Ui, oi: usize) {
        if self.p.ops[oi].kind == LOpKind::Pause {
            let op = &mut self.p.ops[oi];
            ui.label(RichText::new(op.kind.help()).small().color(Color32::from_gray(185)));
            ui.add_space(6.0);
            ui.label("Hinweistext");
            ui.add(egui::TextEdit::multiline(&mut op.msg).desired_rows(2).desired_width(f32::INFINITY).hint_text("z. B. Ø 20 h7 messen"));
            ui.horizontal_wrapped(|ui| {
                for t in ["Maße prüfen", "Rändeln", "Reitstock anstellen", "Reitstock zurück", "Späne entfernen", "Grat entfernen"] {
                    if ui.small_button(t).clicked() {
                        op.msg = t.into();
                    }
                }
            });
            return;
        }
        let length = self.p.length();
        let setup = self.p.ops[oi].setup;
        let tools = self.p.tools.clone();
        let stock_d = self.p.stock.diameter;
        let mat = self.p.mat.clone();
        let mat_name = if self.p.material.is_empty() { BASE_MATERIAL.to_string() } else { self.p.material.clone() };
        let op_kw = self.prev[(setup.clamp(1, 2) - 1) as usize].as_ref().and_then(|pv| pv.power.iter().find(|x| x.0 == oi).map(|x| x.1));
        let mach_kw = self.p.machine.spindle_kw;
        let xf = self.p.setup_xf(setup);
        let to_m = |z: f64| xf.1 * (z - xf.0);
        let to_p = |zm: f64| zm / xf.1 + xf.0;
        let mut open_lib = false;
        let relief_at_end = self.p.ops[oi]
            .thread
            .as_ref()
            .map(|t| self.p.ops.iter().any(|o| o.enabled && o.relief.as_ref().map_or(false, |rl| relief_matches(rl, t))))
            .unwrap_or(false);
        let mut add_relief = false;
        let ref_faces = self.p.ref_faces();
        let face_sel = self.sel_face;
        let faces_sel = self.sel_faces.clone();
        let tool_w = self.p.tool(self.p.ops[oi].tool_id).map(|t| t.width).unwrap_or(2.0);
        let stock_face2 = self.p.stock.face2;
        let auto_depth = {
            let op = &self.p.ops[oi];
            let (r, tip) = self.p.tool(op.tool_id).map(|t| {
                let r = t.diameter / 2.0;
                (r, if t.tip_angle > 0.0 { r / (t.tip_angle.to_radians() / 2.0).tan() } else { 0.0 })
            }).unwrap_or((2.5, 1.5));
            self.p.auto_drill_depth_for(op.setup, r, tip, op.drill_over).map(|d| (d, d + tip))
        };
        let op = &mut self.p.ops[oi];
        egui::CollapsingHeader::new(RichText::new("Was macht dieser Schritt?").small().color(Color32::from_gray(160))).id_salt("ophelp").default_open(false).show(ui, |ui| {
            ui.label(RichText::new(op.kind.help()).small().color(Color32::from_gray(185)));
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.dlg_tab, DlgTab::Werkzeug, "Werkzeug").on_hover_text("Name, Aufspannung, Werkzeug");
            ui.selectable_value(&mut self.dlg_tab, DlgTab::Schnittdaten, "Schnittdaten").on_hover_text("Drehzahl, Vorschub, Schnitttiefe, Drehrichtung, Kühlung");
            ui.selectable_value(&mut self.dlg_tab, DlgTab::Bereich, "Bereich / Strategie").on_hover_text("Aufmaß, Grenzen, Bohrtiefe, Entspanen …");
            if op.thread.is_some() {
                ui.selectable_value(&mut self.dlg_tab, DlgTab::Gewinde, "Gewinde").on_hover_text("Größe, Länge, Zustellung");
            }
            if op.relief.is_some() {
                ui.selectable_value(&mut self.dlg_tab, DlgTab::Gewinde, "Freistich").on_hover_text("Form (DIN 76), Maße, Lage");
            }
        });
        ui.separator();
        let tool = tools.iter().find(|t| t.id == op.tool_id).cloned();
        match self.dlg_tab {
            DlgTab::Werkzeug => {
                egui::Grid::new("dw").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut op.name);
                    ui.end_row();
                    ui.label("Aufspannung").on_hover_text("In welcher Aufspannung dieser Schritt läuft");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut op.setup, 1, "1");
                        ui.radio_value(&mut op.setup, 2, "2");
                    });
                    ui.end_row();
                    ui.label("Werkzeug").on_hover_text("Werkzeug aus der Bibliothek. Passend zur Bearbeitung werden die richtigen Typen oben angezeigt.");
                    let want = op.kind.default_tool_kind();
                    let cur = tool.as_ref().map(|t| t.label()).unwrap_or("— fehlt —".into());
                    egui::ComboBox::from_id_salt("dtool").selected_text(cur).width(240.0).show_ui(ui, |ui| {
                        for t in tools.iter().filter(|t| t.kind == want) {
                            ui.selectable_value(&mut op.tool_id, t.id, t.label());
                        }
                        ui.separator();
                        for t in tools.iter().filter(|t| t.kind != want) {
                            ui.selectable_value(&mut op.tool_id, t.id, RichText::new(format!("{} ({})", t.label(), t.kind.short())).color(Color32::GRAY));
                        }
                    });
                    ui.end_row();
                });
                if let Some(t) = &tool {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t.kind.label()).strong());
                        if ui.small_button("🔧 In der Bibliothek ändern").clicked() {
                            open_lib = true;
                        }
                    });
                    tool_dims_drawing(ui, t, self.tool_front);
                    ui.label(RichText::new(tool_summary(t)).small().color(Color32::GRAY));
                }
            }
            DlgTab::Schnittdaten => {
                // Werte des Werkzeugs für den Werkstoff des Rohteils (wie bei der Berechnung)
                let cut = tool.as_ref().and_then(|t| t.cut_for(&mat_name));
                let d_ref = match (op.kind, tool.as_ref()) {
                    (LOpKind::Bohren, Some(t)) => t.diameter.max(1.0),
                    _ => stock_d,
                };
                let t_vc = cut.as_ref().map(|c| c.vc).unwrap_or(tool.as_ref().map(|t| t.vc * mat.vc).unwrap_or(0.0));
                let t_rpm = (t_vc * 1000.0 / (std::f64::consts::PI * d_ref.max(0.5))).round().min(self.machine.max_rpm);
                let t_f = cut.as_ref().map(|c| c.f).unwrap_or(tool.as_ref().map(|t| t.f_rev() * mat.f).unwrap_or(0.0));
                let t_doc = cut.as_ref().map(|c| c.ap).filter(|a| *a > 0.0).unwrap_or(tool.as_ref().map(|t| t.doc).unwrap_or(0.0));
                ui.label(RichText::new(format!("Werkstoff {}: vc {} m/min = {} U/min bei Ø{}", mat_name, fmtn(t_vc), fmtn(t_rpm), fmtn(d_ref))).small().color(Color32::from_rgb(120, 190, 255)));
                let mut own = op.rpm > 0.0 || op.feed > 0.0;
                if ui.checkbox(&mut own, "eigene Schnittdaten für diesen Schritt").on_hover_text("Aus: Werte des Werkzeugs verwenden").changed() {
                    if own {
                        op.rpm = t_rpm;
                        op.feed = t_f;
                    } else {
                        op.rpm = 0.0;
                        op.feed = 0.0;
                    }
                }
                egui::Grid::new("ds").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    if own {
                        numh(ui, "Drehzahl n", "Spindeldrehzahl in U/min", &mut op.rpm, 10.0, 10.0..=10000.0, " U/min");
                        numh(ui, "Vorschub f", "Vorschub je Umdrehung", &mut op.feed, 0.005, 0.001..=5.0, " mm/U");
                    } else {
                        ui.label("Drehzahl n");
                        ui.label(format!("{} U/min (Werkzeug)", fmtn(t_rpm)));
                        ui.end_row();
                        ui.label("Vorschub f");
                        ui.label(format!("{} mm/U (Werkzeug)", fmtn(t_f)));
                        ui.end_row();
                    }
                    if !matches!(op.kind, LOpKind::GewindeAussen | LOpKind::GewindeInnen | LOpKind::Bohren) {
                        numh(ui, "Schnitttiefe ap", &format!("Zustellung je Schnitt (radial). 0 = vom Werkzeug ({} mm)", fmtn(t_doc)), &mut op.doc, 0.05, 0.0..=20.0, " mm");
                    }
                    ui.label("Drehrichtung").on_hover_text("M3 = Rechtslauf (Standard, Werkzeug vorne), M4 = Linkslauf");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut op.ccw, false, "M3 rechts");
                        ui.radio_value(&mut op.ccw, true, "M4 links");
                    });
                    ui.end_row();
                    ui.label("Kühlung").on_hover_text("M8 Kühlmittel ein / M9 aus");
                    ui.checkbox(&mut op.coolant, "M8");
                    ui.end_row();
                });
                if op.kind.follows_diameter() {
                    ui.add_space(4.0);
                    ui.add_enabled(op.rpm <= 0.0, egui::Checkbox::new(&mut op.rpm_follow, "Drehzahl dem Ø nachführen"))
                        .on_hover_text("Bei jedem Schnitt wird die Drehzahl an den aktuellen Durchmesser angepasst (gleiche Schnittgeschwindigkeit vc), der Vorschub je Umdrehung bleibt gleich. Kleinerer Ø = höhere Drehzahl, bis zur Höchstdrehzahl der Maschine.\nIn den Maschinendaten kann stattdessen G96 gewählt werden.\nAus, wenn oben eine feste Drehzahl eingetragen ist.");
                    if op.rpm_follow && op.rpm <= 0.0 {
                        ui.label(RichText::new(format!("vc {} m/min bleibt gleich, Drehzahl höchstens {:.0} U/min", fmtn(t_vc), self.machine.max_rpm)).small().color(Color32::GRAY));
                    }
                }
                if op.kind == LOpKind::Plandrehen {
                    ui.add_space(4.0);
                    ui.checkbox(&mut op.css, "Konstante Schnittgeschwindigkeit").on_hover_text("Die Drehzahl steigt, je näher der Meißel zur Mitte kommt – bis zur Höchstdrehzahl der Maschine. Gleichmäßigere Oberfläche.");
                    if op.css {
                        let t_vc = tool.as_ref().map(|t| t.vc).unwrap_or(0.0);
                        egui::Grid::new("dcss").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                            numh(ui, "vc", &format!("Schnittgeschwindigkeit. 0 = vom Werkzeug ({} m/min) bzw. aus eigener Drehzahl am Rohteil-Ø", fmtn(t_vc)), &mut op.vc, 1.0, 0.0..=2000.0, " m/min");
                        });
                        let vc = if op.vc > 0.0 { op.vc } else if op.rpm > 0.0 { std::f64::consts::PI * stock_d * op.rpm / 1000.0 } else { t_vc };
                        let n0 = (vc * 1000.0 / (std::f64::consts::PI * stock_d.max(0.1))).min(self.machine.max_rpm);
                        ui.label(RichText::new(format!("Außen Ø{} mit {:.0} U/min, steigt bis {:.0} U/min (Höchstdrehzahl ab Ø{:.1})", fmtn(stock_d), n0, self.machine.max_rpm, vc * 1000.0 / (std::f64::consts::PI * self.machine.max_rpm.max(1.0)))).small().color(Color32::GRAY));
                    }
                }
                let rpm = if op.rpm > 0.0 { op.rpm } else { t_rpm };
                let f = if op.feed > 0.0 { op.feed } else { t_f };
                if let Some(kw) = op_kw {
                    ui.add_space(4.0);
                    let over = mach_kw > 0.0 && kw > mach_kw;
                    let txt = if mach_kw > 0.0 { format!("Spindelleistung ≈ {:.2} kW von {} kW", kw, fmtn(mach_kw)) } else { format!("Spindelleistung ≈ {:.2} kW", kw) };
                    ui.label(RichText::new(txt).strong().color(if over { RED } else { Color32::from_rgb(120, 230, 140) }))
                        .on_hover_text("Abschätzung: Pc = vc · ap · f · kc / 60 000, geteilt durch den Wirkungsgrad. Größte Belastung im Schritt (größter Ø, volle Zustellung). Die Simulation zeigt den Verlauf.");
                    if mach_kw > 0.0 {
                        ui.add(egui::ProgressBar::new((kw / mach_kw).clamp(0.0, 1.0) as f32).desired_height(6.0).fill(if over { RED } else { Color32::from_rgb(120, 230, 140) }));
                    }
                    if over {
                        ui.label(RichText::new("Zu viel für die Maschine – Zustellung ap oder Vorschub verringern.").small().color(RED));
                    }
                }
                if let Some(t) = &tool {
                    let vc = std::f64::consts::PI * stock_d * rpm / 1000.0;
                    ui.label(RichText::new(format!("Vorschub {:.0} mm/min · vc am Rohteil-Ø{} ≈ {:.0} m/min (Werkzeug: {} m/min)", f * rpm, fmtn(stock_d), vc, fmtn(t.vc))).small().color(Color32::GRAY));
                    if ui.small_button(format!("n aus vc berechnen ({} U/min bei Ø{})", fmtn(t.rpm_for(stock_d)), fmtn(stock_d))).on_hover_text("n = vc·1000 / (π·D)").clicked() {
                        op.rpm = t.rpm_for(stock_d);
                        if op.feed <= 0.0 {
                            op.feed = t_f;
                        }
                    }
                }
            }
            DlgTab::Bereich => {
                egui::Grid::new("db").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    match op.kind {
                        LOpKind::SchruppenAussen | LOpKind::SchruppenInnen => {
                            numh(ui, "Schlichtaufmaß", "Material, das beim Schruppen für den Schlichtschnitt stehen bleibt (radial und axial), z. B. 0,2 mm", &mut op.allowance, 0.01, 0.0..=5.0, " mm");
                            ui.label("Konturschnitt").on_hover_text("Am Ende einmal entlang der Kontur fahren, damit keine Treppenstufen stehen bleiben");
                            ui.checkbox(&mut op.contour_pass, "am Ende");
                            ui.end_row();
                        }
                        LOpKind::Plandrehen => {
                            ui.label("Schlichtschnitt").on_hover_text("Zum Schluss ein eigener Schnitt auf Z0 mit kleinem Vorschub – saubere Planfläche");
                            ui.checkbox(&mut op.face_finish, "am Ende");
                            ui.end_row();
                            if op.face_finish {
                                numh(ui, "Schlichtaufmaß Z", "So viel bleibt nach dem Schruppen für den Schlichtschnitt stehen", &mut op.face_fin_allow, 0.01, 0.0..=2.0, " mm");
                                numh(ui, "Vorschub Schlichten", "Vorschub je Umdrehung für den Schlichtschnitt. 0 = halber Schruppvorschub", &mut op.face_fin_feed, 0.005, 0.0..=1.0, " mm/U");
                            }
                        }
                        LOpKind::Bohren => {
                            ui.label("Tiefe (voller Ø)").on_hover_text("Automatisch: so tief, wie die Bohrung in der Zeichnung mindestens den Bohrer-Ø hat, und die Bohrerspitze bleibt in der Bohrung (durchgehend: bis zur Trennlinie + 1 mm). Von Hand: eigener Wert – die Spitze kommt dazu.");
                            ui.horizontal(|ui| {
                                let mut auto = op.depth <= 0.0;
                                if ui.checkbox(&mut auto, "auto").changed() {
                                    op.depth = if auto { 0.0 } else { auto_depth.map(|x| x.0).unwrap_or(10.0) };
                                }
                                if auto {
                                    ui.label(RichText::new(match auto_depth {
                                        Some((d, t)) => format!("{} mm (Spitze bis {} mm)", fmtn(d), fmtn((t * 100.0).round() / 100.0)),
                                        None => "keine passende Bohrung im Teil".into(),
                                    }).color(if auto_depth.is_some() { Color32::GRAY } else { YELLOW }));
                                } else {
                                    ui.add(dv(&mut op.depth).speed(0.1).range(0.1..=1000.0).suffix(" mm"));
                                }
                            });
                            ui.end_row();
                            if op.depth <= 0.0 {
                                ui.label("");
                                ui.checkbox(&mut op.drill_over, "Spitze darf über den Grund").on_hover_text("Aus: die Bohrerspitze bleibt in der gezeichneten Bohrung.\nEin: voller Ø bis zum Bohrungsgrund, die Spitze bohrt darüber hinaus – nötig, wenn danach die Bohrstange einen flachen Grund bis ganz unten ausdrehen soll.");
                                ui.end_row();
                            }
                            numh(ui, "Entspanen alle", "Bohrer alle x mm ganz herausziehen (0 = durchbohren)", &mut op.peck, 0.1, 0.0..=100.0, " mm");
                        }
                        LOpKind::Einstechen => {
                            ui.label("Art").on_hover_text("Automatisch: alle Stellen, an die der Drehmeißel nicht hinkommt (Einstiche, die schon im Profil sind). Von Hand: Einstich mit Lage, Breite und Tiefe hier festlegen.");
                            ui.vertical(|ui| {
                                let mut manual = op.groove.is_some();
                                ui.radio_value(&mut manual, false, "automatisch (aus der Kontur)");
                                ui.radio_value(&mut manual, true, "Einstich von Hand");
                                if manual != op.groove.is_some() {
                                    op.groove = if manual { Some(default_groove(face_sel, tool_w, &ref_faces)) } else { None };
                                }
                            });
                            ui.end_row();
                            if let Some(g) = op.groove.as_mut() {
                                ui.label("Fläche");
                                ui.horizontal(|ui| {
                                    ui.label(format!("Ø{} · {} bis {} mm", fmtn(2.0 * g.surf_r), fmtn(-g.surf_z2), fmtn(-g.surf_z1)));
                                    if let Some((r, z1, z2)) = face_sel {
                                        if ui.small_button("gewählte übernehmen").on_hover_text("Die in der Ansicht angeklickte (orange) Fläche verwenden").clicked() {
                                            g.surf_r = r;
                                            g.surf_z1 = z1;
                                            g.surf_z2 = z2;
                                            g.d = (2.0 * r - 2.0).max(0.5);
                                        }
                                    }
                                });
                                ui.end_row();
                                pos_ref_ui(ui, &mut g.pos, &ref_faces, "Abstand der nächsten Einstichkante zur Bezugsfläche");
                                numh(ui, "Breite", "Breite des Einstichs. Ist er breiter als der Stechmeißel, wird mehrmals nebeneinander gestochen.", &mut g.width, 0.05, 0.1..=200.0, " mm");
                                numh(ui, "Ø Grund", "Durchmesser im Einstichgrund", &mut g.d, 0.05, 0.1..=2000.0, " mm");
                                ui.label("Tiefe");
                                ui.label(RichText::new(format!("{} mm (radial)", fmtn(((g.surf_r - g.d / 2.0) * 1000.0).round() / 1000.0))).color(Color32::from_gray(190)));
                                ui.end_row();
                                if tool_w > g.width + 1e-6 {
                                    ui.label("");
                                    ui.label(RichText::new(format!("Stechmeißel ({} mm) ist breiter als der Einstich!", fmtn(tool_w))).color(YELLOW));
                                    ui.end_row();
                                }
                            }
                            numh(ui, "Rückzug alle", "Nach x mm kurz zurückziehen, um den Span zu brechen (0 = aus)", &mut op.peck, 0.1, 0.0..=100.0, " mm");
                        }
                        LOpKind::Abstechen => {
                            ui.label("Lage").on_hover_text("Wo abgestochen wird. Bemaßt wird die rechte Schneidenkante – das ist die Seite zum fertigen Teil.");
                            ui.vertical(|ui| {
                                let mut manual = op.part_pos.is_some();
                                ui.radio_value(&mut manual, false, "automatisch (Teilende + Aufmaß)");
                                ui.radio_value(&mut manual, true, "von Hand bemaßen");
                                if manual != op.part_pos.is_some() {
                                    op.part_pos = if manual { Some(PosRef { z_ref: 0.0, dist: length + stock_face2, dir: -1.0 }) } else { None };
                                }
                            });
                            ui.end_row();
                            if let Some(pr) = op.part_pos.as_mut() {
                                pos_ref_ui(ui, pr, &ref_faces, "Abstand der rechten Schneidenkante (Teileseite) zur Bezugsfläche");
                                ui.label("Teil wird");
                                ui.label(RichText::new(format!("{} mm lang (ab Stirnfläche)", fmtn((-pr.z() * 1000.0).round() / 1000.0))).color(Color32::from_gray(190)));
                                ui.end_row();
                            }
                            numh(ui, "Rückzug alle", "Nach x mm kurz zurückziehen, um den Span zu brechen (0 = aus)", &mut op.peck, 0.1, 0.0..=100.0, " mm");
                        }
                        _ => {}
                    }
                    if !matches!(op.kind, LOpKind::Bohren | LOpKind::Abstechen | LOpKind::GewindeAussen | LOpKind::GewindeInnen) {
                        numh(ui, if op.past_split { "bis Länge" } else { "nur bis Länge" }, "Diesen Schritt nur bis zu dieser Länge ab Stirnfläche ausführen (0 = automatisch: Trennlinie bzw. Futter). Mit „über die Trennlinie hinaus“ auch weiter als die Trennlinie – z. B. um eine Fläche, die über der Trennlinie liegt, in einem Zug fertig zu schlichten.", &mut op.z_stop, 0.5, 0.0..=10000.0, " mm");
                        ui.label("Trennlinie");
                        ui.checkbox(&mut op.past_split, "über die Trennlinie hinaus").on_hover_text("Dieser Schritt darf über die Trennlinie hinaus arbeiten – bis „bis Länge“ bzw. bis zum Futter. Die automatische Ausspannlänge wird dafür verlängert. Typisch: eine wichtige Fläche, die von der Trennlinie geteilt würde, in der zweiten Aufspannung komplett schlichten und in der ersten ausnehmen.");
                        ui.end_row();
                    }
                });
                if matches!(op.kind, LOpKind::SchlichtenAussen | LOpKind::SchlichtenInnen | LOpKind::SchruppenAussen) {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Flächen ausnehmen").strong()).on_hover_text("Diese Flächen bearbeitet der Schritt nicht (z. B. weil sie in der anderen Aufspannung in einem Zug bearbeitet werden). Beim Schruppen bleibt dort das Rohteil stehen.");
                    let mut del: Option<usize> = None;
                    for (k, (a, b)) in op.exclude.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("Z {} bis {}", fmtn((-a.max(*b) * 100.0).round() / 100.0), fmtn((-a.min(*b) * 100.0).round() / 100.0)));
                            if ui.small_button("entfernen").on_hover_text("wieder schlichten").clicked() {
                                del = Some(k);
                            }
                        });
                    }
                    if let Some(k) = del {
                        op.exclude.remove(k);
                    }
                    let can = !faces_sel.is_empty();
                    let lbl = if faces_sel.len() > 1 { format!("+ {} gewählte Flächen ausnehmen", faces_sel.len()) } else { "+ gewählte Fläche ausnehmen".to_string() };
                    if ui.add_enabled(can, egui::Button::new(lbl)).on_hover_text("Flächen im Profil anklicken (Strg+Klick für mehrere) – sie werden orange").on_disabled_hover_text("Zuerst Flächen im Profil anklicken (Strg+Klick für mehrere) – sie werden orange").clicked() {
                        for (a, b) in &faces_sel {
                            let (z1, z2) = (a.x.min(b.x), a.x.max(b.x));
                            if !op.exclude.iter().any(|(x, y)| (x - z1).abs() < 1e-6 && (y - z2).abs() < 1e-6) {
                                op.exclude.push((z1, z2));
                            }
                        }
                    }
                }
                if matches!(op.kind, LOpKind::SchlichtenAussen | LOpKind::SchlichtenInnen) {
                    ui.checkbox(&mut op.finish_faces, "Planflächen (Absätze) mitschlichten").on_hover_text("Aus: Nur die Durchmesser und Schrägen werden geschlichtet. Die Planflächen behalten 0,3 mm Abstand (z. B. wenn sie später mit einem anderen Werkzeug oder gar nicht geschlichtet werden sollen).");
                    if op.kind == LOpKind::SchlichtenAussen {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Materialabtrag").strong()).on_hover_text("Was passiert, wenn mehr Material auf der Kontur liegt als die max. Schnitttiefe (z. B. in Hohlkehlen, in die der Schruppmeißel nicht kam). Die Kontur wird immer zum Schluss geschlichtet.");
                        ui.horizontal(|ui| {
                            for st in FinStrategy::ALL {
                                if fin_strategy_card(ui, st, op.fin_strategy == st).on_hover_text(st.hint()).clicked() {
                                    op.fin_strategy = st;
                                }
                            }
                        });
                        if op.fin_strategy != FinStrategy::NurKontur {
                            egui::Grid::new("finmax").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                                numh(ui, "max. Schnitttiefe", "Größte Spandicke je Stufe. 0 = kein Vorabtrag.", &mut op.fin_max, 0.05, 0.0..=10.0, " mm");
                            });
                        }
                    }
                    egui::CollapsingHeader::new("Erweitert").id_salt("finadv").default_open(op.allowance > 0.0).show(ui, |ui| {
                        egui::Grid::new("dbx").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                            numh(ui, "Restaufmaß", "Normalerweise 0. Nur wenn danach noch geschliffen oder poliert wird: so viel Material bleibt auf der Kontur stehen (z. B. 0,05 mm).", &mut op.allowance, 0.01, 0.0..=2.0, " mm");
                        });
                    });
                }
            }
            DlgTab::Gewinde if op.relief.is_some() => {
                let rl = op.relief.as_mut().unwrap();
                egui::Grid::new("dfr").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Fläche");
                    ui.label(format!("{} Ø{} · {} bis {} mm ab Stirn", if rl.internal { "Bohrung" } else { "Welle" }, fmtn(2.0 * rl.surf_r), fmtn((-to_m(rl.surf_z1)).min(-to_m(rl.surf_z2)) * 100.0f64.round() / 100.0), fmtn((-to_m(rl.surf_z1)).max(-to_m(rl.surf_z2)))));
                    ui.end_row();
                    ui.label("Bund-Seite").on_hover_text("An welchem Ende der Fläche der Freistich liegt (neben dem Bund). Die schräge Flanke zeigt zur Gewindeseite.");
                    ui.horizontal(|ui| {
                        for (z, other) in [(rl.surf_z1, rl.surf_z2), (rl.surf_z2, rl.surf_z1)] {
                            let sel = (rl.z_shoulder - z).abs() < 1e-6;
                            if ui.selectable_label(sel, format!("bei {} mm", fmtn((-to_m(z) * 100.0).round() / 100.0))).clicked() && !sel {
                                rl.z_shoulder = z;
                                rl.dir = (other - z).signum();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Passend zu").on_hover_text("Gewinde, nach dessen Steigung die DIN-Maße gewählt werden");
                    ui.horizontal(|ui| {
                        let d = rl.major();
                        let cand: Vec<&(&str, f64, f64)> = THREADS.iter().filter(|t| (t.1 - d).abs() < 0.6).collect();
                        let cur = cand.iter().find(|t| (t.2 - rl.pitch).abs() < 1e-6).map(|t| t.0.to_string()).unwrap_or_else(|| format!("P {}", fmtn(rl.pitch)));
                        egui::ComboBox::from_id_salt("frthr").selected_text(cur).width(110.0).show_ui(ui, |ui| {
                            for t in &cand {
                                ui.selectable_value(&mut rl.pitch, t.2, format!("{} (P {})", t.0, fmtn(t.2)));
                            }
                        });
                        ui.label("Steigung");
                        ui.add(dv(&mut rl.pitch).speed(0.01).range(0.2..=12.0).suffix(" mm"));
                    });
                    ui.end_row();
                    ui.label("Form").on_hover_text("DIN 76-1: A/C = Regelfall, B/D = kurz (wenn wenig Platz). Richtwerte – im Zweifel mit der Norm vergleichen.");
                    let before = rl.kind;
                    egui::ComboBox::from_id_salt("frk").selected_text(rl.kind.label()).width(200.0).show_ui(ui, |ui| {
                        for k in ReliefKind::for_side(rl.internal) {
                            ui.selectable_value(&mut rl.kind, k, k.label());
                        }
                    });
                    ui.end_row();
                    if rl.kind != before && rl.kind == ReliefKind::Eigen {
                        // eigene Maße: mit den bisherigen Werten weitermachen
                    }
                    if rl.kind == ReliefKind::Eigen {
                        numh(ui, "Freistich-Ø dg", "Durchmesser im Nutgrund", &mut rl.d, 0.05, 0.5..=2000.0, " mm");
                        numh(ui, "Breite g2", "Gesamtbreite am Flächen-Ø", &mut rl.w, 0.1, 0.2..=100.0, " mm");
                        numh(ui, "Radius r", "Rundung im Grund (Bundseite)", &mut rl.r, 0.05, 0.0..=20.0, " mm");
                        numh(ui, "Flanke", "Winkel der Wand zur Gewindeseite gegen die Achse: 30° wie DIN 76, 90° = gerade Wand", &mut rl.angle, 1.0, 10.0..=90.0, "°");
                    }
                });
                if rl.kind != ReliefKind::Eigen {
                    rl.apply_defaults();
                }
                // Zustellung / Durchgänge
                let depth = rl.depth();
                let t_doc = tool.as_ref().map(|t| t.doc).unwrap_or(1.0).max(0.01);
                let is_stech = tool.as_ref().map_or(false, |t| t.kind == LToolKind::Stech);
                ui.add_space(4.0);
                egui::Grid::new("frdoc").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    if is_stech {
                        numh(ui, "Rückzug alle", "Spanbrechen beim Stechen: nach so viel mm kurz zurückziehen. 0 = in einem Zug", &mut op.peck, 0.1, 0.0..=20.0, " mm");
                    } else {
                        let cur = if op.doc > 0.0 { op.doc } else { t_doc };
                        let mut passes = ((depth / cur).ceil() as i64).max(1);
                        ui.label("Zustellung").on_hover_text("Schnitttiefe je Schruppschnitt (radial). 0 = vom Werkzeug. Danach folgt immer ein Schlichtschnitt.");
                        ui.horizontal(|ui| {
                            ui.add(dv(&mut op.doc).speed(0.05).range(0.0..=20.0).suffix(" mm"));
                            if op.doc <= 0.0 {
                                ui.label(RichText::new(format!("(Werkzeug: {})", fmtn(t_doc))).small().color(Color32::GRAY));
                            }
                        });
                        ui.end_row();
                        ui.label("Durchgänge").on_hover_text("Anzahl Schruppschnitte bis zum Grund (Tiefe ÷ Zustellung). Ändern setzt die Zustellung passend.");
                        ui.horizontal(|ui| {
                            if ui.add(dv(&mut passes).range(1..=50)).changed() {
                                op.doc = ((depth / passes.max(1) as f64) * 1000.0).ceil() / 1000.0;
                            }
                            ui.label(RichText::new(format!("+ Schlichtschnitt · Tiefe {:.2} mm", depth)).small().color(Color32::GRAY));
                        });
                        ui.end_row();
                        numh(ui, "Schlichtaufmaß", "Bleibt beim Schruppen stehen und wird im Schlichtschnitt abgenommen", &mut op.allowance, 0.01, 0.0..=1.0, " mm");
                    }
                });
                ui.add_space(4.0);
                let tv = relief_as_thread(rl);
                relief_sketch(ui, &tv, rl.internal);
                ui.label(RichText::new("Bearbeitet wird mit dem Werkzeug aus dem Reiter „Werkzeug“: Drehmeißel (schruppt mit Schlichtaufmaß, dann ein Schlichtschnitt) oder Stechmeißel (sticht in kleinen Schritten).").small().color(Color32::GRAY));
            }
            DlgTab::Gewinde => {
                let internal = op.kind == LOpKind::GewindeInnen;
                if let Some(t) = op.thread.as_mut() {
                    let (a, b) = (to_m(t.surf_z1), to_m(t.surf_z2));
                    let mut m = (0.0 - to_m(t.z_a), 0.0 - to_m(t.z_b));
                    if cam_ui::thread_sketch(ui, t, internal, &mut m, (-a.max(b), -a.min(b))) {
                        t.z_a = to_p(-m.0);
                        t.z_b = to_p(-m.1);
                        op.name = format!("{} {}", op.kind.label(), if t.name == CUSTOM_THREAD { "eigen" } else { &t.name });
                    }
                    ui.add_space(6.0);
                    egui::Grid::new("dg").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label("Größe").on_hover_text("Metrische Regel- und Feingewinde, Zoll-/Rohrgewinde oder ein eigenes Gewinde mit allen Werten von Hand");
                        egui::ComboBox::from_id_salt("thrsel").selected_text(t.name.clone()).height(380.0).show_ui(ui, |ui| {
                            if ui.selectable_label(t.name == CUSTOM_THREAD, RichText::new(format!("✏ {}", CUSTOM_THREAD)).strong()).on_hover_text("Alle Werte selbst eingeben – z. B. ein Sondergewinde auf einer Ø27,5-Welle").clicked() {
                                t.name = CUSTOM_THREAD.into();
                                op.name = format!("{} {}", op.kind.label(), "eigen");
                            }
                            ui.separator();
                            ui.label(RichText::new("Metrisch (60°)").small().color(Color32::GRAY));
                            for (n, d, pch) in THREADS {
                                if ui.selectable_label(t.name == *n, format!("{}  (P {})", n, fmtn(*pch))).clicked() {
                                    t.name = n.to_string();
                                    t.major = *d;
                                    t.pitch = *pch;
                                    t.tpi = 0.0;
                                    t.angle = 60.0;
                                    t.starts = 1;
                                    t.depth = 0.0;
                                    t.taper = 0.0;
                                    relief_defaults(t, internal);
                                    op.name = format!("{} {}", op.kind.label(), n);
                                }
                            }
                            ui.separator();
                            ui.label(RichText::new("Zoll / Rohr").small().color(Color32::GRAY));
                            for (n, d, tpi, ang) in INCH_THREADS {
                                if ui.selectable_label(t.name == *n, format!("{}  ({} G/Zoll, {}°)", n, fmtn(*tpi), fmtn(*ang))).clicked() {
                                    t.name = n.to_string();
                                    t.major = *d;
                                    t.tpi = *tpi;
                                    t.pitch = 25.4 / tpi;
                                    t.angle = *ang;
                                    t.starts = 1;
                                    t.depth = 0.0;
                                    t.taper = 0.0;
                                    relief_defaults(t, internal);
                                    op.name = format!("{} {}", op.kind.label(), n);
                                }
                            }
                            ui.separator();
                            ui.label(RichText::new("Kegelig 1:16 (Rohr, dichtend)").small().color(Color32::GRAY));
                            for (n, d, tpi, ang) in TAPER_THREADS {
                                if ui.selectable_label(t.name == *n, format!("{}  ({} G/Zoll, {}°, Kegel 1:16)", n, fmtn(*tpi), fmtn(*ang))).on_hover_text("Großes Ende am Gewindeende (Richtung Bund). Die Fläche wird im Profil zum Kegel. Richtwerte – mit Gegenstück oder Lehre prüfen.").clicked() {
                                    t.name = n.to_string();
                                    t.major = *d;
                                    t.tpi = *tpi;
                                    t.pitch = 25.4 / tpi;
                                    t.angle = *ang;
                                    t.starts = 1;
                                    t.depth = 0.0;
                                    t.taper = 1.0 / 16.0;
                                    relief_defaults(t, internal);
                                    op.name = format!("{} {}", op.kind.label(), n);
                                }
                            }
                        });
                        ui.end_row();
                        let custom = t.name == CUSTOM_THREAD;
                        if custom {
                            let p0 = t.pitch;
                            ui.label("Steigung").on_hover_text("In mm oder als Gänge pro Zoll (TPI)");
                            ui.horizontal(|ui| {
                                let mut inch = t.tpi > 0.0;
                                if ui.radio_value(&mut inch, false, "mm").changed() || ui.radio_value(&mut inch, true, "G/Zoll").changed() {
                                    t.tpi = if inch { (25.4 / t.pitch.max(0.01)).round().max(1.0) } else { 0.0 };
                                    if inch {
                                        t.pitch = 25.4 / t.tpi;
                                    }
                                }
                                if inch {
                                    if ui.add(dv(&mut t.tpi).speed(0.5).range(1.0..=80.0)).changed() {
                                        t.pitch = 25.4 / t.tpi.max(1.0);
                                    }
                                    ui.label(RichText::new(format!("= P {:.4}", t.pitch)).small().color(Color32::GRAY));
                                } else {
                                    ui.add(dv(&mut t.pitch).speed(0.01).range(0.1..=20.0).suffix(" mm"));
                                }
                            });
                            keep_depth(t, internal, p0);
                            ui.end_row();
                            ui.label("Gänge").on_hover_text("Mehrgängiges Gewinde: Jeder Gang wird einzeln geschnitten, um eine Teilung versetzt. Weg je Umdrehung = Steigung × Gänge.");
                            ui.horizontal(|ui| {
                                ui.add(dv(&mut t.starts).range(1..=8));
                                if t.starts > 1 {
                                    ui.label(RichText::new(format!("Weg/Umdr. {} mm", fmtn(thread_lead(t)))).small().color(Color32::GRAY));
                                }
                            });
                            ui.end_row();
                            ui.label("Kegel").on_hover_text("Kegeliges Gewinde: Durchmesser ändert sich entlang der Länge (NPT/R: 1:16). Großes Ende am Gewindeende.");
                            ui.horizontal(|ui| {
                                let mut k = t.taper > 0.0;
                                if ui.checkbox(&mut k, "kegelig").changed() {
                                    t.taper = if k { 1.0 / 16.0 } else { 0.0 };
                                }
                                if k {
                                    let mut ratio = 1.0 / t.taper.max(1e-6);
                                    ui.label("1 :");
                                    if ui.add(dv(&mut ratio).speed(0.5).range(2.0..=200.0)).changed() {
                                        t.taper = 1.0 / ratio.max(2.0);
                                    }
                                }
                            });
                            ui.end_row();
                        }
                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Gewindelänge {} mm", fmtn((t.z_a - t.z_b).abs()))).small());
                            if ui.small_button("ganze Fläche").on_hover_text("Start/Ende auf die ganze gewählte Fläche setzen").clicked() {
                                let (m1, m2) = (to_m(t.surf_z1), to_m(t.surf_z2));
                                if m1 > m2 {
                                    t.z_a = t.surf_z1;
                                    t.z_b = t.surf_z2;
                                } else {
                                    t.z_a = t.surf_z2;
                                    t.z_b = t.surf_z1;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Richtung");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut t.right_hand, true, "Rechtsgewinde");
                            ui.radio_value(&mut t.right_hand, false, "Linksgewinde");
                        });
                        ui.end_row();
                        ui.label("Zustellungen").on_hover_text("Anzahl der Schnitte bis zur vollen Tiefe (degressiv: erst tief, dann immer weniger)");
                        ui.add(dv(&mut t.passes).range(1..=60));
                        ui.end_row();
                        ui.label("Leerschnitte").on_hover_text("Zusätzliche Schnitte auf voller Tiefe ohne Zustellung – für saubere Flanken");
                        ui.add(dv(&mut t.spring).range(0..=5));
                        ui.end_row();
                        ui.label("Zustellart").on_hover_text("Flanke 29,5°: wie mit dem Oberschlitten – schneidet nur mit einer Flanke, ruhiger. Radial: gerade rein.");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut t.flank, true, "Flanke 29,5°");
                            ui.radio_value(&mut t.flank, false, "radial");
                        });
                        ui.end_row();
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Freistich:").strong());
                        if t.relief {
                            ui.label("im Gewinde eingebaut (alte Datei)");
                        } else if relief_at_end {
                            ui.label(RichText::new("✔ vorhanden – das Gewinde läuft in den Freistich aus").color(Color32::from_rgb(90, 220, 120)));
                        } else {
                            ui.label(RichText::new("keiner").color(Color32::GRAY));
                            if ui.button("＋ Freistich am Gewindeende").on_hover_text("Legt einen eigenen Schritt „Freistich“ (DIN 76, passend zur Steigung) vor dem Gewinde an").clicked() {
                                add_relief = true;
                            }
                        }
                    });
                    let h = thread_depth(t, internal);
                    ui.add_space(4.0);
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.label(format!("Gewindetiefe {:.3} mm (radial)", h));
                        if internal {
                            ui.label(RichText::new(format!("Kernloch auf Ø {:.2} vordrehen", thread_core_d(t, true))).strong());
                        } else {
                            ui.label(format!("Kern-Ø d3 = {:.3}", t.major - 2.0 * h));
                        }
                        if let Some(tl) = &tool {
                            let rpm = if op.rpm > 0.0 { op.rpm } else { self.prev[(op.setup.clamp(1, 2) - 1) as usize].as_ref().and_then(|p| p.vals.iter().find(|v| v.0 == oi)).map_or(tl.rpm, |v| v.1.round()) };
                            ui.label(format!("{} U/min = {:.0} mm/min (spindelsynchron G33)", fmtn(rpm), rpm * thread_lead(t)));
                            if t.pitch < tl.pitch_min - 1e-9 || t.pitch > tl.pitch_max + 1e-9 {
                                ui.label(RichText::new(format!("⚠ Platte für P {}–{} mm, Gewinde hat P {}", fmtn(tl.pitch_min), fmtn(tl.pitch_max), fmtn(t.pitch))).color(YELLOW));
                            }
                        }
                        ui.label(RichText::new("Braucht grblHAL mit Spindel-Encoder.").small().color(Color32::GRAY));
                    });
                }
            }
        }
        if add_relief {
            self.add_relief_for_thread(oi);
        }
        if open_lib {
            if let Some(i) = self.p.tools.iter().position(|t| Some(t.id) == tool.as_ref().map(|x| x.id)) {
                self.lib_sel = i;
            }
            self.lib_open = true;
        }
    }

    // ------------------------------------------------------------- Werkzeugbibliothek

    fn tool_library(&mut self, ctx: &egui::Context) {
        // Die Werkzeugliste ist jetzt eine eigene Seite (linke Leiste); das Fenster öffnet die Seite
        if self.lib_open {
            self.lib_page_req = true;
            self.lib_open = false;
        }
        let _ = ctx;
    }

    /// Werkzeugliste Drehen als Seite (Liste | Editor mit bemaßter Plattenvorschau)
    pub fn tool_library_ui(&mut self, ui: &mut egui::Ui) {
        let before = serde_json::to_string(&self.p.tools).unwrap_or_default();
        self.tool_library_inner(ui);
        if serde_json::to_string(&self.p.tools).unwrap_or_default() != before {
            self.save_tool_library();
        }
    }

    fn tool_library_inner(&mut self, ui: &mut egui::Ui) {
        let mut sketch_req = false;
        let mats = self.materials.clone();
        let proj_mat = if self.p.material.is_empty() { BASE_MATERIAL.to_string() } else { self.p.material.clone() };
        {
            ui.horizontal_top(|ui| {
                // Liste
                ui.vertical(|ui| {
                    ui.set_width(270.0);
                    let list_h = (ui.available_height() - 90.0).max(260.0);
                    ui.horizontal(|ui| {
                        if ui.selectable_label(!self.lib_cat, "Meine Werkzeuge").clicked() {
                            self.lib_cat = false;
                        }
                        if ui.selectable_label(self.lib_cat, "📦 ISO-Katalog").on_hover_text("Gängige Wendeschneidplatten mit passendem Halter – anklicken legt das Werkzeug an").clicked() {
                            self.lib_cat = true;
                        }
                    });
                    ui.add_space(2.0);
                    if self.lib_cat {
                        ui.add(egui::TextEdit::singleline(&mut self.lib_cat_filter).hint_text("Suchen, z. B. CNMG oder 0408").desired_width(258.0));
                        let f = self.lib_cat_filter.to_uppercase().replace(' ', "");
                        let mut add: Option<usize> = None;
                        egui::ScrollArea::vertical().id_salt("libcat").max_height(list_h).show(ui, |ui| {
                            let mut last = "";
                            for (i, (g, code, _, holder, note)) in ISO_CATALOG.iter().enumerate() {
                                if !f.is_empty() && !code.to_uppercase().replace(' ', "").contains(&f) && !g.to_uppercase().contains(&f) {
                                    continue;
                                }
                                if *g != last {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(*g).strong().color(Color32::from_gray(200)));
                                    last = g;
                                }
                                let have = self.p.tools.iter().any(|t| t.insert_code.eq_ignore_ascii_case(code.trim_end_matches(" innen")));
                                let txt = format!("   {}{}  ·  {}", code, if have { "  ✔" } else { "" }, note);
                                if ui.selectable_label(false, txt).on_hover_text(format!("Halter {}\nKlicken: als neues Werkzeug anlegen", holder)).clicked() {
                                    add = Some(i);
                                }
                            }
                        });
                        if let Some(i) = add {
                            let (_, code, kind, holder, note) = ISO_CATALOG[i];
                            let pure = code.trim_end_matches(" innen");
                            let id = self.p.tools.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                            let mut t = self.p.tools.iter().find(|t| t.kind == kind).cloned().unwrap_or_default();
                            t.kind = kind;
                            t.id = id;
                            t.custom.clear();
                            let r = t.apply_insert_code(pure);
                            t.kind = kind;
                            let _ = t.apply_holder_code(holder);
                            t.kind = kind;
                            t.name = format!("{} {}", note.split(',').next().unwrap_or("").trim(), pure);
                            self.p.tools.push(t);
                            self.lib_sel = self.p.tools.len() - 1;
                            self.lib_tab = 1;
                            self.lib_cat = false;
                            self.status = match r {
                                Ok(m) => format!("T{} angelegt: {}", id, m),
                                Err(e) => format!("T{} angelegt, Platte bitte prüfen: {}", id, e),
                            };
                        }
                        return;
                    }
                    egui::ScrollArea::vertical().id_salt("liblist").max_height(list_h).show(ui, |ui| {
                        for k in LToolKind::ALL {
                            ui.label(RichText::new(k.label()).strong().color(Color32::from_gray(200)));
                            let idxs: Vec<usize> = (0..self.p.tools.len()).filter(|&i| self.p.tools[i].kind == k).collect();
                            for i in idxs {
                                let t = &self.p.tools[i];
                                if ui.selectable_label(self.lib_sel == i, format!("   {}", t.label())).on_hover_text(tool_summary(t)).clicked() {
                                    self.lib_sel = i;
                                    self.lib_draw = false;
                                }
                            }
                            if ui.small_button(format!("   + {} anlegen", k.short())).clicked() {
                                let id = self.p.tools.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                                let mut t = self.p.tools.iter().find(|t| t.kind == k).cloned().unwrap_or_default();
                                t.kind = k;
                                t.id = id;
                                t.name = format!("Neu: {}", k.short());
                                t.custom.clear();
                                self.p.tools.push(t);
                                self.lib_sel = self.p.tools.len() - 1;
                            }
                            if k == LToolKind::Aussen
                                && ui
                                    .small_button(RichText::new("   + Formdrehmeißel (selbst zeichnen)").color(ORANGE))
                                    .on_hover_text("Neuen Meißel mit eigener Schneidenform anlegen – z. B. Formdrehmeißel oder selbst geschliffener HSS-Meißel. Danach die Form im Vorschaufeld anklicken.")
                                    .clicked()
                            {
                                let id = self.p.tools.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                                let mut t = self.p.tools.iter().find(|t| t.kind == k).cloned().unwrap_or_default();
                                t.kind = k;
                                t.id = id;
                                t.name = "Formdrehmeißel".into();
                                t.custom = vec![P::new(0.0, 0.0), P::new(2.0, 1.0), P::new(3.0, 8.0), P::new(-3.0, 8.0), P::new(-2.0, 1.0)];
                                t.hand = Hand::N;
                                self.p.tools.push(t);
                                self.lib_sel = self.p.tools.len() - 1;
                                self.lib_draw_sketch = Some(());
                            }
                            ui.add_space(4.0);
                        }
                    });
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Duplizieren").clicked() && self.lib_sel < self.p.tools.len() {
                            let id = self.p.tools.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                            let mut t = self.p.tools[self.lib_sel].clone();
                            t.id = id;
                            t.name = format!("{} (Kopie)", t.name);
                            self.p.tools.push(t);
                            self.lib_sel = self.p.tools.len() - 1;
                        }
                        if ui.button(RichText::new("🗑 Löschen").color(RED)).clicked() && self.p.tools.len() > 1 && self.lib_sel < self.p.tools.len() {
                            self.p.tools.remove(self.lib_sel);
                            self.lib_sel = 0;
                        }
                        if ui.button("💾 Als Standard").on_hover_text("Diese Werkzeugliste für neue Projekte speichern").clicked() {
                            if let Some(dir) = config_path() {
                                let _ = std::fs::create_dir_all(&dir);
                                match std::fs::write(dir.join("drehwerkzeuge.json"), serde_json::to_string_pretty(&self.p.tools).unwrap()) {
                                    Ok(_) => self.status = "Werkzeugliste als Standard gespeichert.".into(),
                                    Err(e) => self.status = format!("Fehler: {}", e),
                                }
                            }
                        }
                    });
                });
                ui.separator();
                // Details: Editor mit Reitern wie im CAM-Programm
                ui.vertical(|ui| {
                    if self.lib_sel >= self.p.tools.len() {
                        return;
                    }
                    let sel_changed = self.lib_code.2 != format!("#{}", self.lib_sel);
                    let t = &mut self.p.tools[self.lib_sel];
                    if sel_changed {
                        self.lib_code = (t.insert_code.clone(), t.holder_code.clone(), format!("#{}", self.lib_sel));
                        self.lib_msg = None;
                    }
                    tool_editor(ui, t, &mut self.lib_tab, &mut self.lib_code, &mut self.lib_msg, &mut self.lib_draw, &mut sketch_req, &mats, &proj_mat);
                });
            });
        }
        if self.lib_draw_sketch.take().is_some() {
            sketch_req = true;
        }
        if sketch_req && self.lib_sel < self.p.tools.len() {
            self.edit_tool_in_sketch(self.lib_sel);
        }
    }

    // ------------------------------------------------------------- Simulation

    /// Anzeige, Schild und Legende über der Simulation (2D und 3D)
    fn sim_overlay(&self, painter: &egui::Painter, rect: Rect, cur: Option<(usize, P)>, steps: &[SimStep], cur_step: Option<usize>) {
        {
            let s = self.sim.as_ref().unwrap();
            let zz = self.p.zero_z(s.setup);
            let (pos, sg) = match cur {
                Some((i, p)) => (P::new(p.x - zz, p.y), Some(&s.prog.segs[i])),
                None => (P::new(0.0, 0.0), None),
            };
            let rpm = sg.map(|g| g.rpm_at(P::new(pos.x + zz, pos.y))).unwrap_or(0.0);
            let vc = std::f64::consts::PI * 2.0 * pos.y.abs() * rpm / 1000.0;
            let feed_txt = match sg {
                Some(g) if g.kind == SKind::Rapid => "Eilgang".to_string(),
                Some(g) if rpm > 0.0 => format!("{:.2} mm/U", g.feed / rpm),
                Some(g) => format!("{:.0} mm/min", g.feed),
                None => "–".into(),
            };
            let s_txt = if rpm > 0.0 { format!("{:.0}", rpm) } else { "aus".into() };
            let v_txt = if rpm > 0.0 { format!("{:.0}", vc) } else { "–".into() };
            simkit::dro_tile(painter, rect, &[("X", 2.0 * pos.y), ("Z", pos.x)], [("S", s_txt), ("Vc", v_txt), ("F", feed_txt)]);
            if let Some(st) = cur_step.and_then(|k| steps.get(k)) {
                simkit::step_pill(painter, rect, &st.name.to_uppercase(), st.color, &st.code);
            }
            // Legende, Teil und Werkstoff
            let name = if self.p.name.is_empty() { "Drehteil".to_string() } else { self.p.name.clone() };
            let desc = format!("Ø{} × {} mm · {}", fmtn(self.p.stock.diameter), fmtn(self.p.stock_len()), if self.p.material.is_empty() { BASE_MATERIAL } else { &self.p.material });
            simkit::footer(painter, rect, "DREHEN · grblHAL", &name, &desc, self.d3);
        }
    }

    fn sim_view(&mut self, ui: &mut egui::Ui) {
        self.set_flip(self.tool_front);
        if self.sim.is_none() {
            ui.horizontal(|ui| {
                ui.label("Simulation starten:");
                for s in [1u8, 2] {
                    if ui.button(format!("Aufspannung {}", s)).clicked() {
                        self.start_sim(s);
                    }
                }
            });
            return;
        }
        let dt = {
            let s = self.sim.as_mut().unwrap();
            let now = Instant::now();
            let dt = now.duration_since(s.last).as_secs_f64().min(0.1);
            s.last = now;
            dt
        };
        let mut restart: Option<u8> = None;
        // Bedienleiste
        {
            let s = self.sim.as_mut().unwrap();
            if s.playing {
                s.t = (s.t + dt * s.speed).min(s.prog.total);
                if s.t >= s.prog.total {
                    s.playing = false;
                }
            }
            let mut tt = s.t;
            ui.horizontal(|ui| {
                ui.label(format!("{}:{:02} / {}:{:02}", (s.t / 60.0) as i64, (s.t % 60.0) as i64, (s.prog.total / 60.0) as i64, (s.prog.total % 60.0) as i64));
                let w = ui.available_width() - 10.0;
                ui.spacing_mut().slider_width = w;
                if ui.add(egui::Slider::new(&mut tt, 0.0..=s.prog.total.max(0.001)).show_value(false)).changed() {
                    s.playing = false;
                }
            });
            if tt < s.t - 1e-9 {
                // zurückspulen -> neu aufbauen
                let target = tt;
                restart = None;
                let setup = s.setup;
                let speed = s.speed;
                self.start_sim(setup);
                let s2 = self.sim.as_mut().unwrap();
                s2.t = target;
                s2.speed = speed;
            } else {
                s.t = tt;
            }
        }
        if let Some(su) = restart {
            let speed = self.sim.as_ref().map(|s| s.speed).unwrap_or(5.0);
            self.start_sim(su);
            if let Some(s) = self.sim.as_mut() {
                s.speed = speed;
                s.playing = true;
            }
        }
        let tools = self.p.tools.clone();
        let setup = self.sim.as_ref().unwrap().setup;
        let prof = self.p.machine_profile(setup);
        // Material abtragen bis t
        {
            let s = self.sim.as_mut().unwrap();
            let t = s.t;
            s.grid.advance(&s.prog, &tools, t);
            if s.grid.dirty || s.tex.is_none() {
                let img = s.grid.image(&s.mask);
                match s.tex.as_mut() {
                    Some(tex) => tex.set(img, egui::TextureOptions::NEAREST),
                    None => s.tex = Some(ui.ctx().load_texture("stock", img, egui::TextureOptions::NEAREST)),
                }
                s.grid.dirty = false;
            }
        }
        // rechts G-Code-Liste
        let cur = self.sim.as_ref().unwrap().prog.at(self.sim.as_ref().unwrap().t);
        // Arbeitsschritte aus den Kommentaren „(--- Name mit Werkzeug ---)“ im G-Code
        let steps: Vec<SimStep> = {
            let s = self.sim.as_ref().unwrap();
            let mut ops = self.p.ops.iter().enumerate().filter(|(_, o)| o.enabled && o.setup == setup && o.kind != LOpKind::Pause);
            let mut v: Vec<SimStep> = Vec::new();
            for (li, l) in s.prog.lines.iter().enumerate() {
                if l.trim_start().starts_with("(---") {
                    if let Some((oi, op)) = ops.next() {
                        let k = s.prog.segs.partition_point(|g| g.line < li);
                        let t0 = s.prog.segs.get(k).map(|g| g.t0).unwrap_or(s.prog.total);
                        let tool = tools.iter().find(|t| t.id == op.tool_id);
                        let label = tool.map(|t| if t.insert_code.is_empty() { format!("T{}", t.id) } else { format!("T{} · {}", t.id, t.insert_code) }).unwrap_or_default();
                        let code = tool.map(|t| {
                            let mut v = vec![format!("T{:02}{:02}", t.id, t.id)];
                            if !t.insert_code.is_empty() {
                                v.push(t.insert_code.clone());
                            }
                            if !t.holder_code.is_empty() {
                                v.push(t.holder_code.split_whitespace().next().unwrap_or("").to_string());
                            }
                            v.join(" · ")
                        }).unwrap_or_default();
                        v.push(SimStep { op: oi, line: li, name: op.name.clone(), color: c32(op.kind.color()), tool: label, code, t0, t1: s.prog.total });
                    }
                }
            }
            for i in 1..v.len() {
                v[i - 1].t1 = v[i].t0;
            }
            v
        };
        let cur_line = cur.map(|(i, _)| self.sim.as_ref().unwrap().prog.segs[i].line).unwrap_or(0);
        let cur_step = steps.iter().rposition(|st| st.line <= cur_line);
        let mut jump: Option<f64> = None;
        // links: Arbeitsschritte als Karten (aktiver Schritt gefüllt)
        egui::SidePanel::left("sim_steps").resizable(false).exact_width(248.0).show_inside(ui, |ui| {
            let s = self.sim.as_ref().unwrap();
            let sub = format!("Aufspannung {} · {} Schritte · {} min", s.setup, steps.len(), simkit::min_sec(s.prog.total));
            jump = simkit::step_list(ui, &sub, &steps, cur_step, s.t, 96.0);
            // geschätzte Spindelleistung
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                let kw = sim::power_at(&s.prog, &s.vcum, s.t, 1.0, material_kc(&self.p.mat), self.p.machine.eta);
                let maxkw = self.p.machine.spindle_kw;
                let over = maxkw > 0.0 && kw > maxkw;
                let col = if over { RED } else { Color32::from_rgb(90, 210, 120) };
                if maxkw > 0.0 {
                    ui.label(RichText::new(format!("von {} kW · Spitze {:.2} kW", fmtn(maxkw), s.p_max)).small().color(Color32::GRAY));
                    let frac = (kw / maxkw).clamp(0.0, 1.0) as f32;
                    ui.add(egui::ProgressBar::new(frac).desired_width(ui.available_width()).desired_height(8.0).fill(col).corner_radius(4.0));
                } else {
                    ui.label(RichText::new(format!("Spitze im Programm {:.2} kW", s.p_max)).small().color(Color32::GRAY));
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Spindelleistung").color(Color32::from_gray(170)));
                    ui.label(RichText::new(format!("≈ {:.2} kW", kw)).monospace().size(16.0).color(col))
                        .on_hover_text("Geschätzte Leistung an der Spindel: kc × abgetragenes Volumen pro Sekunde ÷ Wirkungsgrad (gemittelt über 1 s). kc kommt vom Werkstoff, Wirkungsgrad und Motorleistung aus den Maschinendaten.");
                });
                ui.separator();
            });
        });
        egui::SidePanel::right("gcode_list").resizable(true).default_width(290.0).show_inside(ui, |ui| {
            let s = self.sim.as_ref().unwrap();
            if let Some(i) = simkit::code_list(ui, &s.prog.lines, cur_line, s.playing) {
                // Ende der Bewegung dieser Zeile, sonst Anfang der nächsten Bewegung
                let last = s.prog.segs.iter().filter(|g| g.line == i).last().map(|g| g.t0 + g.dur);
                let next = s.prog.segs.iter().find(|g| g.line >= i).map(|g| g.t0 + 1e-6);
                jump = last.or(next).or(Some(s.prog.total));
            }
        });
        if let Some(tj) = jump {
            let s = self.sim.as_mut().unwrap();
            s.playing = false;
            if tj < s.t {
                let (setup, speed) = (s.setup, s.speed);
                self.start_sim(setup);
                if let Some(s2) = self.sim.as_mut() {
                    s2.t = tj;
                    s2.speed = speed;
                }
            } else {
                s.t = tj;
            }
            ui.ctx().request_repaint();
        }
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        if self.d3 {
            self.sim_canvas_3d(ui, &resp, &painter, &prof, setup, cur, &tools);
            self.sim_overlay(&painter, rect, cur, &steps, cur_step);
            return;
        }
        if !self.view.fitted {
            let mut bb = prof.bbox();
            bb.add(P::new(self.p.stock.face1 + 5.0, self.p.stock.diameter / 2.0));
            if let Some(j) = self.p.jaw_z(setup) {
                bb.add(P::new(j - self.p.chuck.jaw_w - 5.0, 0.0));
            }
            self.view.fit(bb, rect);
        }
        self.view_input(ui, &resp);
        if resp.dragged_by(egui::PointerButton::Primary) {
            self.view.pan(resp.drag_delta());
        }
        self.draw_axes(&painter, rect);
        let s = self.sim.as_ref().unwrap();
        if let Some(tex) = &s.tex {
            let g = &s.grid;
            let (z0, z1, rm) = (g.z0, g.z0 + g.cell * g.nz as f64, g.cell * g.nr as f64);
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let tint = Color32::from_rgba_unmultiplied(255, 255, 255, 140);
            let v = &self.view;
            // Textur: Zeile 0 = Außenradius, letzte Zeile = Achse
            for (sgn, col) in [(1.0, Color32::WHITE), (-1.0, tint)] {
                let b = mesh.vertices.len() as u32;
                for (p, uv) in [(P::new(z0, sgn * rm), (0.0, 0.0)), (P::new(z1, sgn * rm), (1.0, 0.0)), (P::new(z1, 0.0), (1.0, 1.0)), (P::new(z0, 0.0), (0.0, 1.0))] {
                    mesh.vertices.push(egui::epaint::Vertex { pos: v.sc(rect, p), uv: Pos2::new(uv.0, uv.1), color: col });
                }
                mesh.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            }
            painter.add(Shape::mesh(mesh));
        }
        self.draw_stock_and_chuck(&painter, rect, s.setup);
        self.draw_part(&painter, rect, &prof, None);
        // gefahrene Bahn bis t
        if let Some((ci, pos)) = cur {
            let mut si = 0;
            for (i, sg) in s.prog.segs.iter().enumerate() {
                if i > ci {
                    break;
                }
                let b = if i == ci { pos } else { sg.b };
                while steps.get(si + 1).map_or(false, |n| n.line <= sg.line) {
                    si += 1;
                }
                let col = match sg.kind {
                    SKind::Rapid => Color32::from_rgba_unmultiplied(200, 80, 80, 90),
                    _ => steps.get(si).map_or(Color32::LIGHT_BLUE, |s| s.color).gamma_multiply(0.75),
                };
                painter.line_segment([self.view.sc(rect, sg.a), self.view.sc(rect, b)], Stroke::new(1.0f32, col));
            }
            // Werkzeug zeichnen
            let tool = tools.iter().find(|t| t.id == s.prog.segs[ci].tool);
            draw_tool(&painter, &self.view, rect, tool, pos);

        }
        self.sim_overlay(&painter, rect, cur, &steps, cur_step);
        if self.sim.as_ref().map(|s| s.playing).unwrap_or(false) {
            ui.ctx().request_repaint();
        }
    }

    // ------------------------------------------------------------- Maschine

    fn machine_left(&mut self, ui: &mut egui::Ui, st: &sender::Shared) {
        ui.add_space(4.0);
        ui.label(RichText::new("Verbindung").strong().size(15.0));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("port").selected_text(if self.port.is_empty() { "—".to_string() } else { self.port.clone() }).width(130.0).show_ui(ui, |ui| {
                for p in &self.ports {
                    ui.selectable_value(&mut self.port, p.clone(), p);
                }
            });
            if ui.small_button("⟳").clicked() {
                self.ports = sender::list_ports();
                if !self.ports.contains(&self.port) {
                    self.port = self.ports.first().cloned().unwrap_or_default();
                }
            }
            egui::ComboBox::from_id_salt("baud").selected_text(self.baud.to_string()).width(80.0).show_ui(ui, |ui| {
                for b in [115200u32, 250000, 921600] {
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
            if ui.add(dv(&mut self.rx_buf).range(64..=16384)).changed() {
                self.sender.send(Cmd::SetRxBuffer(self.rx_buf));
            }
        });
        if !st.version.is_empty() {
            ui.label(RichText::new(&st.version).small().color(Color32::GRAY));
        }
        ui.separator();
        let col = if st.state.starts_with("Idle") {
            Color32::from_rgb(90, 220, 120)
        } else if st.state.starts_with("Run") || st.state.starts_with("Jog") {
            Color32::from_rgb(110, 170, 255)
        } else if st.state.starts_with("Alarm") {
            Color32::from_rgb(255, 80, 80)
        } else {
            Color32::from_rgb(240, 200, 80)
        };
        ui.label(RichText::new(&st.state).size(22.0).strong().color(col));
        let w = st.wpos();
        for (i, ax, lab) in [(0usize, "X", "X (Ø)"), (2, "Z", "Z")] {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(lab).size(20.0).strong()).wrap_mode(egui::TextWrapMode::Extend));
                ui.add(egui::Label::new(RichText::new(format!("{:>9.3}", w[i])).monospace().size(24.0)).wrap_mode(egui::TextWrapMode::Extend));
                if ax == "Z" && ui.button("Z0").on_hover_text("Stirnfläche angekratzt: hier Z = 0").clicked() {
                    self.sender.line("G10 L20 P0 Z0");
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Ø gemessen");
            ui.add(dv(&mut self.touch_d).speed(0.01).range(0.0..=1000.0).suffix(" mm"));
            if ui.button("X setzen").on_hover_text("Probedurchmesser drehen, messen, hier eintragen").clicked() {
                self.sender.line("G7");
                self.sender.line(&format!("G10 L20 P0 X{}", fmtn(self.touch_d)));
            }
        });
        ui.label(RichText::new(format!("S {:.0} U/min   F {:.0}", st.rpm, st.feed)).monospace());
        ui.separator();
        let mut changed = false;
        egui::CollapsingHeader::new(RichText::new("📏 Werkzeuge einmessen").strong()).id_salt("einmessen").default_open(false).show(ui, |ui| {
            let tools: Vec<(u32, String)> = self.p.tools.iter().map(|t| (t.id, t.label())).collect();
            let name = |id: u32| tools.iter().find(|t| t.0 == id).map(|t| t.1.clone()).unwrap_or_else(|| format!("T{}", id));
            ui.horizontal(|ui| {
                ui.label("Bezugswerkzeug").on_hover_text("Mit diesem Werkzeug werden Z0 und X wie gewohnt angekratzt. Alle anderen werden dagegen eingemessen.");
                egui::ComboBox::from_id_salt("reft").selected_text(name(self.machine.ref_tool)).width(150.0).show_ui(ui, |ui| {
                    for (id, n) in &tools {
                        if ui.selectable_value(&mut self.machine.ref_tool, *id, n).changed() {
                            changed = true;
                        }
                    }
                });
            });
            ui.label(RichText::new("1. Bezugswerkzeug einsetzen: Stirn ankratzen und „Z0“, Ø drehen, messen, „X setzen“ (oben).").small());
            ui.label(RichText::new("2. Anderes Werkzeug einsetzen und hier wählen:").small());
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("meast").selected_text(name(self.meas_tool)).width(190.0).show_ui(ui, |ui| {
                    for (id, n) in &tools {
                        ui.selectable_value(&mut self.meas_tool, *id, n);
                    }
                });
            });
            let t = self.meas_tool;
            let is_ref = t == self.machine.ref_tool;
            if is_ref {
                ui.label(RichText::new("Das ist das Bezugswerkzeug – Korrektur 0.").small().color(Color32::GRAY));
            } else {
                ui.label(RichText::new("3. Mit diesem Werkzeug dieselbe Stirnfläche ankratzen:").small());
                if ui.add_enabled(st.connected, egui::Button::new(format!("Z übernehmen (jetzt Z {:.3})", w[2]))).clicked() {
                    let o = self.machine.offset_mut(t);
                    o.z = w[2];
                    o.has_z = true;
                    changed = true;
                }
                ui.label(RichText::new("4. Einen bekannten Ø ankratzen (z. B. den gemessenen):").small());
                ui.horizontal(|ui| {
                    ui.add(dv(&mut self.meas_d).speed(0.01).range(0.0..=1000.0).prefix("Ø ").suffix(" mm"));
                    if ui.add_enabled(st.connected, egui::Button::new("X übernehmen")).clicked() {
                        let o = self.machine.offset_mut(t);
                        o.x = w[0] - self.meas_d;
                        o.has_x = true;
                        changed = true;
                    }
                });
                ui.label(RichText::new("Wichtig: Mit diesem Werkzeug nicht „Z0“ oder „X setzen“ drücken – das verschiebt den Nullpunkt für alle.").small().color(YELLOW));
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Korrekturtabelle").strong());
            let mut del = None;
            egui::Grid::new("offs").num_columns(5).spacing([6.0, 3.0]).striped(true).show(ui, |ui| {
                ui.label(RichText::new("T").small());
                ui.label(RichText::new("X (Ø)").small());
                ui.label(RichText::new("Z").small());
                ui.label(RichText::new("Verschl. X / Z").small()).on_hover_text("Maßkorrektur aus dem Nachmessen (CAM: Schritt wählen > Nachmessen)");
                ui.label("");
                ui.end_row();
                let ref_t = self.machine.ref_tool;
                for (i, o) in self.machine.offsets.iter_mut().enumerate() {
                    ui.label(format!("T{}{}", o.t, if o.t == ref_t { " (Bezug)" } else { "" }));
                    if o.t == ref_t {
                        ui.label("0");
                        ui.label("0");
                    } else {
                        ui.label(if o.has_x { format!("{:+.3}", o.x) } else { "–".into() });
                        ui.label(if o.has_z { format!("{:+.3}", o.z) } else { "–".into() });
                    }
                    ui.horizontal(|ui| {
                        changed |= ui.add(dv(&mut o.wear_x).speed(0.005).range(-5.0..=5.0)).changed();
                        changed |= ui.add(dv(&mut o.wear_z).speed(0.005).range(-5.0..=5.0)).changed();
                    });
                    if ui.small_button("löschen").clicked() {
                        del = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = del {
                self.machine.offsets.remove(i);
                changed = true;
            }
            if self.machine.offsets.is_empty() {
                ui.label(RichText::new("Noch nichts eingemessen.").small().italics().color(Color32::GRAY));
            }
        });
        if changed {
            self.save_machine();
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("🏠 Referenzfahrt").clicked() {
                self.sender.line("$H");
            }
            if ui.button("🔓 Entsperren").clicked() {
                self.sender.line("$X");
            }
            if ui.button(RichText::new("Reset").color(Color32::from_rgb(255, 120, 120))).clicked() {
                self.sender.rt(0x18);
            }
        });
        ui.separator();
        ui.label(RichText::new("Verfahren").strong());
        ui.horizontal(|ui| {
            for s in [0.01, 0.1, 1.0, 10.0] {
                ui.selectable_value(&mut self.jog_step, s, fmtn(s));
            }
            ui.label("mm");
        });
        ui.horizontal(|ui| {
            ui.label("Vorschub");
            ui.add(dv(&mut self.jog_feed).range(10.0..=5000.0).suffix(" mm/min"));
        });
        let mut jog: Option<(char, f64)> = None;
        let bs = Vec2::new(52.0, 34.0);
        egui::Grid::new("jog").spacing([4.0, 4.0]).show(ui, |ui| {
            ui.label("");
            if ui.add(egui::Button::new("X+").min_size(bs)).on_hover_text("weg von der Mitte").clicked() {
                jog = Some(('X', 1.0));
            }
            ui.label("");
            ui.end_row();
            if ui.add(egui::Button::new("Z−").min_size(bs)).on_hover_text("Richtung Futter").clicked() {
                jog = Some(('Z', -1.0));
            }
            ui.label("");
            if ui.add(egui::Button::new("Z+").min_size(bs)).clicked() {
                jog = Some(('Z', 1.0));
            }
            ui.end_row();
            ui.label("");
            if ui.add(egui::Button::new("X−").min_size(bs)).clicked() {
                jog = Some(('X', -1.0));
            }
            ui.label("");
            ui.end_row();
        });
        if !ui.ctx().wants_keyboard_input() {
            ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowLeft) {
                    jog = Some(('Z', -1.0));
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    jog = Some(('Z', 1.0));
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    jog = Some(('X', 1.0));
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    jog = Some(('X', -1.0));
                }
            });
        }
        if let Some((ax, dir)) = jog {
            // im Durchmessermodus ist X-Weg = Durchmesser; Schritt als Radius gemeint -> x2
            let d = if ax == 'X' { 2.0 * dir * self.jog_step } else { dir * self.jog_step };
            self.sender.line(&format!("$J=G91 G21 {}{} F{}", ax, fmtn(d), fmtn(self.jog_feed)));
        }
        ui.label(RichText::new("Pfeiltasten: links/rechts = Z, auf/ab = X. X-Schritt ist radial.").small().color(Color32::GRAY));
        ui.separator();
        self.override_ui(ui, st);
    }

    /// Korrektur von Vorschub und Drehzahl während des Laufs (grblHAL-Echtzeitbefehle)
    fn override_ui(&mut self, ui: &mut egui::Ui, st: &sender::Shared) {
        // Anzeige folgt der Steuerung, solange niemand am Regler zieht
        let now = Instant::now();
        let idle = self.ov_touched.map(|t| now.duration_since(t).as_secs_f32() > 1.5).unwrap_or(true);
        if idle && st.connected {
            self.ov_ui = [st.ov[0] as i32, st.ov[2] as i32];
        }
        egui::Frame::new().fill(Color32::from_rgb(30, 33, 38)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
            ui.label(RichText::new("Korrektur (Override)").strong()).on_hover_text("Ändert Vorschub und Drehzahl sofort, auch mitten im Programm. Das Programm selbst bleibt unverändert.\nStrg + Mausrad geht nicht – mit dem Regler oder den Knöpfen einstellen.");
            let rows: [(&str, usize, i32, i32, [u8; 5]); 2] = [
                // Name, Index, min, max, [100 %, +10, −10, +1, −1]
                ("Vorschub", 0, 10, 200, [0x90, 0x91, 0x92, 0x93, 0x94]),
                ("Drehzahl", 1, 10, 200, [0x99, 0x9A, 0x9B, 0x9C, 0x9D]),
            ];
            for (name, k, lo, hi, codes) in rows {
                let cur = self.ov_ui[k];
                let col = if cur == 100 { Color32::from_rgb(120, 230, 140) } else { YELLOW };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{:<8}", name)).monospace());
                    ui.label(RichText::new(format!("{:>3} %", cur)).monospace().size(20.0).color(col));
                    if k == 0 && st.feed > 0.0 {
                        ui.label(RichText::new(format!("{:.0} mm/min", st.feed)).small().color(Color32::GRAY));
                    }
                    if k == 1 && st.rpm > 0.0 {
                        ui.label(RichText::new(format!("{:.0} U/min", st.rpm)).small().color(Color32::GRAY));
                    }
                });
                let mut v = cur;
                let r = ui.add(egui::Slider::new(&mut v, lo..=hi).suffix(" %").step_by(1.0).show_value(false).trailing_fill(true));
                ui.horizontal(|ui| {
                    for (txt, d) in [("−10", -10), ("−1", -1), ("100 %", 0), ("+1", 1), ("+10", 10)] {
                        if ui.add(egui::Button::new(txt).min_size(Vec2::new(44.0, 24.0))).clicked() {
                            v = if d == 0 { 100 } else { (cur + d).clamp(lo, hi) };
                        }
                    }
                });
                if v != cur || r.changed() {
                    let v = v.clamp(lo, hi);
                    if v == 100 {
                        self.sender.rt(codes[0]);
                    } else {
                        let mut d = v - cur;
                        while d >= 10 {
                            self.sender.rt(codes[1]);
                            d -= 10;
                        }
                        while d <= -10 {
                            self.sender.rt(codes[2]);
                            d += 10;
                        }
                        while d > 0 {
                            self.sender.rt(codes[3]);
                            d -= 1;
                        }
                        while d < 0 {
                            self.sender.rt(codes[4]);
                            d += 1;
                        }
                    }
                    self.ov_ui[k] = v;
                    self.ov_touched = Some(now);
                }
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Eilgang {:>3} %", st.ov[1])).monospace());
                for (txt, c) in [("25 %", 0x97u8), ("50 %", 0x96), ("100 %", 0x95)] {
                    if ui.add(egui::Button::new(txt).selected(st.ov[1] == txt.trim_end_matches(" %").parse::<u32>().unwrap_or(0)).min_size(Vec2::new(48.0, 24.0))).clicked() {
                        self.sender.rt(c);
                    }
                }
            })
            .response
            .on_hover_text("Eilgänge langsamer – praktisch beim Einfahren eines neuen Programms");
        });
    }

    fn machine_center(&mut self, ui: &mut egui::Ui, st: &sender::Shared) {
        self.set_flip(self.tool_front);
        ui.horizontal(|ui| {
            if ui.button("📂 G-Code laden").clicked() {
                if let Some(p) = self.pick(&[("G-Code", &["nc", "gcode", "ngc", "tap", "txt"])]) {
                    self.open_path(p);
                }
            }
            for s in [1u8, 2] {
                if ui.small_button(format!("A{} aus CAM", s)).clicked() {
                    self.refresh();
                    if let Some(pv) = &self.prev[(s - 1) as usize] {
                        let code = pv.code_machine.clone();
                        self.load_machine(format!("{} A{}", self.p.name, s), &code);
                    }
                }
            }
            let running = st.stream.running;
            let can = st.connected && !running && self.mprog.is_some() && st.state.starts_with("Idle");
            if ui.add_enabled(can, egui::Button::new(RichText::new("▶ Start").strong())).clicked() {
                if let Some((_, lines, _)) = &self.mprog {
                    self.sender.send(Cmd::Start(lines.clone()));
                }
            }
            if ui.add_enabled(st.connected, egui::Button::new("⏸ Pause")).clicked() {
                self.sender.rt(b'!');
            }
            if ui.add_enabled(st.connected, egui::Button::new("⏵ Weiter")).clicked() {
                self.sender.rt(b'~');
            }
            if ui.add_enabled(running, egui::Button::new(RichText::new("⏹ Stopp").color(Color32::from_rgb(255, 120, 120)))).clicked() {
                self.sender.send(Cmd::Stop);
            }
        });
        if let Some((name, lines, _)) = &self.mprog {
            let s = &st.stream;
            let frac = if s.total > 0 { s.acked as f32 / s.total as f32 } else { 0.0 };
            ui.horizontal(|ui| {
                ui.label(format!("{} · {} Zeilen", name, lines.len()));
                ui.add(egui::ProgressBar::new(frac).show_percentage().desired_width(240.0));
                if s.done {
                    ui.label(RichText::new("✔ fertig").color(Color32::from_rgb(90, 220, 120)));
                }
            });
            if let Some(e) = &s.error {
                ui.label(RichText::new(format!("⛔ {}", e)).color(Color32::from_rgb(255, 90, 90)));
            }
        }
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        self.view_input(ui, &resp);
        if resp.dragged_by(egui::PointerButton::Primary) {
            self.view.pan(resp.drag_delta());
        }
        self.draw_axes(&painter, rect);
        if let Some((_, _, sp)) = &self.mprog {
            let done = if st.stream.acked > 0 { st.stream.last_line } else { 0 };
            for sg in &sp.segs {
                let col = match sg.kind {
                    SKind::Rapid => Color32::from_rgba_unmultiplied(200, 80, 80, 120),
                    _ if sg.line <= done && st.stream.acked > 0 => Color32::from_rgb(90, 220, 120),
                    _ => Color32::from_rgb(110, 160, 230),
                };
                for sgn in [1.0, -1.0] {
                    painter.line_segment([self.view.sc(rect, P::new(sg.a.x, sgn * sg.a.y)), self.view.sc(rect, P::new(sg.b.x, sgn * sg.b.y))], Stroke::new(if sgn > 0.0 { 1.2f32 } else { 0.6f32 }, col));
                }
            }
        }
        if st.connected {
            let w = st.wpos();
            let p = self.view.sc(rect, P::new(w[2], w[0] / 2.0));
            painter.circle_stroke(p, 7.0, Stroke::new(2.0f32, Color32::from_rgb(255, 80, 80)));
        }
    }

    fn console(&mut self, ui: &mut egui::Ui, st: &sender::Shared) {
        ui.horizontal(|ui| {
            ui.label("Befehl:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.mdi).desired_width(300.0).hint_text("z. B. G0 X20 Z2 oder $$"));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Senden").clicked() || enter) && !self.mdi.trim().is_empty() {
                self.sender.line(self.mdi.trim());
                self.mdi.clear();
                r.request_focus();
            }
            if ui.button("$$").clicked() {
                self.sender.line("$$");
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


fn short_label(k: LOpKind) -> &'static str {
    match k {
        LOpKind::Plandrehen => "Plan",
        LOpKind::SchruppenAussen => "Schruppen",
        LOpKind::SchlichtenAussen => "Schlichten",
        LOpKind::Einstechen => "Einstechen",
        LOpKind::Bohren => "Bohren",
        LOpKind::SchruppenInnen => "Innen schruppen",
        LOpKind::SchlichtenInnen => "Innen schlichten",
        LOpKind::GewindeAussen => "Außen",
        LOpKind::GewindeInnen => "Innen",
        LOpKind::Abstechen => "Abstechen",
        LOpKind::Freistich => "Freistich",
        LOpKind::Pause => "Pause",
    }
}

fn tool_summary(t: &LTool) -> String {
    let cut = match t.kind {
        LToolKind::GewindeAussen | LToolKind::GewindeInnen => format!("vc {} m/min · n {} U/min", fmtn(t.vc), fmtn(t.rpm)),
        _ => format!("vc {} m/min · n {} U/min · f {} mm/U", fmtn(t.vc), fmtn(t.rpm), fmtn(t.f_rev())),
    };
    let dims = match t.kind {
        LToolKind::Aussen | LToolKind::Innen if t.insert == Insert::R => format!("Rundplatte Ø{} · neutral{}", fmtn(t.nose_r * 2.0), if t.custom.is_empty() { String::new() } else { " · eigene Form".into() }),
        LToolKind::Aussen | LToolKind::Innen => format!("{} · rε {} · κr {}° · {}{}", t.insert.label().split(' ').next().unwrap_or(""), fmtn(t.nose_r), fmtn(t.kappa), match t.hand { Hand::R => "R", Hand::L => "L", Hand::N => "N" }, if t.custom.is_empty() { String::new() } else { " · eigene Form".into() }),
        LToolKind::Stech => format!("Breite {} · Tiefe max {}", fmtn(t.width), fmtn(t.max_depth)),
        LToolKind::GewindeAussen | LToolKind::GewindeInnen => format!("{}° · P {}–{}", fmtn(t.flank_angle), fmtn(t.pitch_min), fmtn(t.pitch_max)),
        LToolKind::Bohrer => format!("Ø{} · {}° · z={}", fmtn(t.diameter), fmtn(t.tip_angle), t.flutes),
    };
    format!("{}\n{}", dims, cut)
}

/// Werkzeug-Vorschau; im Zeichenmodus liefert sie den angeklickten Punkt (NaN = letzten löschen)
fn draw_tool_preview(painter: &egui::Painter, rect: Rect, t: &LTool, interactive: Option<&egui::Response>) -> Option<P> {
    painter.rect_filled(rect, 4.0, Color32::from_rgb(28, 30, 35));
    let outline = t.outline();
    let mut bb = BBox::empty();
    bb.add(P::new(0.0, 0.0));
    for p in &outline {
        bb.add(*p);
    }
    if interactive.is_some() {
        bb.add(P::new(-6.0, -6.0));
        bb.add(P::new(14.0, 14.0));
    }
    let w = (bb.max.x - bb.min.x).max(1.0);
    let h = (bb.max.y - bb.min.y).max(1.0);
    let s = ((rect.width() as f64 - 30.0) / w).min((rect.height() as f64 - 30.0) / h).max(1.0);
    let c = bb.center();
    let sc = |p: P| Pos2::new(rect.center().x + ((p.x - c.x) * s) as f32, rect.center().y - ((p.y - c.y) * s) as f32);
    let ws = |q: Pos2| P::new(c.x + (q.x - rect.center().x) as f64 / s, c.y - (q.y - rect.center().y) as f64 / s);
    if interactive.is_some() {
        let mut x = (bb.min.x - 2.0).floor();
        while x < bb.max.x + 2.0 {
            painter.line_segment([sc(P::new(x, bb.min.y - 2.0)), sc(P::new(x, bb.max.y + 2.0))], Stroke::new(1.0f32, Color32::from_rgb(40, 44, 52)));
            x += 1.0;
        }
        let mut y = (bb.min.y - 2.0).floor();
        while y < bb.max.y + 2.0 {
            painter.line_segment([sc(P::new(bb.min.x - 2.0, y)), sc(P::new(bb.max.x + 2.0, y))], Stroke::new(1.0f32, Color32::from_rgb(40, 44, 52)));
            y += 1.0;
        }
    }
    // Werkstück andeuten
    let inner = matches!(t.kind, LToolKind::Innen | LToolKind::GewindeInnen);
    let work = if inner { Rect::from_two_pos(sc(P::new(bb.min.x - 3.0, 0.0)), sc(P::new(-0.0, bb.max.y + 3.0))) } else { Rect::from_two_pos(sc(P::new(bb.min.x - 3.0, 0.0)), sc(P::new(-0.0, bb.min.y - 3.0))) };
    if !matches!(t.kind, LToolKind::Bohrer) {
        painter.rect_filled(work.intersect(rect), 0.0, Color32::from_rgba_unmultiplied(150, 156, 166, 40));
    }
    let pts: Vec<Pos2> = outline.iter().map(|p| sc(*p)).collect();
    if pts.len() >= 3 {
        if t.custom.is_empty() {
            painter.add(Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(240, 200, 60, 170), Stroke::new(1.5f32, Color32::from_rgb(255, 230, 120))));
        } else {
            painter.add(Shape::closed_line(pts.clone(), Stroke::new(2.0f32, Color32::from_rgb(255, 230, 120))));
        }
    } else if pts.len() == 2 {
        painter.line_segment([pts[0], pts[1]], Stroke::new(2.0f32, Color32::from_rgb(255, 230, 120)));
    }
    for q in &pts {
        if interactive.is_some() {
            painter.circle_filled(*q, 3.0, ORANGE);
        }
    }
    if t.nose_r > 0.0 && matches!(t.kind, LToolKind::Aussen | LToolKind::Innen) {
        let cn = if inner { P::new(t.nose_r, -t.nose_r) } else { P::new(t.nose_r, t.nose_r) };
        painter.circle_stroke(sc(cn), (t.nose_r * s) as f32, Stroke::new(1.0f32, Color32::from_rgb(90, 200, 255)));
    }
    let o = sc(P::new(0.0, 0.0));
    painter.line_segment([o - Vec2::new(8.0, 0.0), o + Vec2::new(8.0, 0.0)], Stroke::new(1.5f32, RED));
    painter.line_segment([o - Vec2::new(0.0, 8.0), o + Vec2::new(0.0, 8.0)], Stroke::new(1.5f32, RED));
    painter.text(rect.left_bottom() + Vec2::new(6.0, -4.0), egui::Align2::LEFT_BOTTOM, "rotes Kreuz = Bezugspunkt (Schneidenspitze)", egui::FontId::proportional(10.0), Color32::GRAY);
    if let Some(r) = interactive {
        if r.clicked() {
            if let Some(q) = r.interact_pointer_pos() {
                let w = ws(q);
                return Some(P::new((w.x * 2.0).round() / 2.0, (w.y * 2.0).round() / 2.0));
            }
        }
        if r.secondary_clicked() {
            return Some(P::new(f64::NAN, f64::NAN));
        }
    }
    None
}

/// Werkzeug in der Simulation zeichnen (Umriss an der Spitzenposition)
fn draw_tool(painter: &egui::Painter, v: &View, rect: Rect, tool: Option<&LTool>, p: P) {
    if let Some(t) = tool {
        paint_tool(painter, |q: P| v.sc(rect, P::new(p.x + q.x, p.y + q.y)), t, 1.0);
    }
    painter.circle_filled(v.sc(rect, p), 2.5, Color32::RED);
}

/// Werkzeug mit Halter, Wendeplatte und Befestigungsbohrung zeichnen. `to`: Werkzeugkoordinate -> Bildschirm
fn paint_tool(painter: &egui::Painter, to: impl Fn(P) -> Pos2, t: &LTool, alpha: f32) {
    let a = |c: Color32| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * alpha) as u8);
    // Halter dunkel, Platte orange (Gestaltung wie in der Simulation)
    let holder_fill = a(Color32::from_rgba_unmultiplied(50, 55, 64, 245));
    let holder_edge = Stroke::new(1.2f32, a(Color32::from_rgb(110, 118, 132)));
    for poly in t.holder() {
        let pts: Vec<Pos2> = poly.iter().map(|q| to(*q)).collect();
        if pts.len() >= 3 {
            painter.add(Shape::convex_polygon(pts, holder_fill, holder_edge));
        }
    }
    let out = t.shape();
    let pts: Vec<Pos2> = out.iter().map(|q| to(*q)).collect();
    let drill = t.kind == LToolKind::Bohrer;
    // Hartmetallplatte orange, Bohrer stahlgrau
    let gold = if drill { a(Color32::from_rgb(150, 158, 172)) } else { a(Color32::from_rgba_unmultiplied(INSERT_COL.r(), INSERT_COL.g(), INSERT_COL.b(), 250)) };
    let edge = Stroke::new(1.5f32, if drill { a(Color32::from_rgb(214, 220, 230)) } else { a(Color32::from_rgb(255, 196, 120)) });
    if pts.len() >= 3 {
        fill_shape(painter, &pts, gold, edge);
    }
    if let Some((c, r)) = t.insert_hole() {
        let cc = to(c);
        let rr = (to(P::new(c.x + r, c.y)).x - cc.x).abs();
        if rr > 1.5 {
            painter.circle_filled(cc, rr, a(Color32::from_rgb(40, 28, 18)));
            painter.circle_stroke(cc, rr * 0.6, Stroke::new(1.0f32, a(Color32::from_rgb(180, 100, 30))));
        }
    }
    if drill && pts.len() >= 3 && t.custom.is_empty() {
        // Spannuten als schräge Bänder andeuten
        let d = t.diameter.max(0.5);
        let len = t.max_depth.max(20.0);
        let tip_len = if t.tip_angle > 0.0 { d / 2.0 / (t.tip_angle.to_radians() / 2.0).tan() } else { 0.0 };
        let mut z = tip_len + d * 0.15;
        while z + d * 1.1 < len * 0.85 {
            let q = [P::new(z, -d / 2.0), P::new(z + d * 0.45, -d / 2.0), P::new(z + d * 1.1, d / 2.0), P::new(z + d * 0.65, d / 2.0)];
            painter.add(Shape::convex_polygon(q.iter().map(|k| to(*k)).collect(), a(Color32::from_rgb(84, 92, 106)), Stroke::NONE));
            z += d * 1.35;
        }
    }
}

/// Fläche füllen, die von ihrer Mitte aus überall sichtbar ist (auch leicht konkav), mit Umriss
fn fill_shape(painter: &egui::Painter, pts: &[Pos2], fill: Color32, edge: Stroke) {
    let c = (pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / pts.len() as f32).to_pos2();
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, fill);
    for p in pts {
        m.colored_vertex(*p, fill);
    }
    let n = pts.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(m));
    painter.add(Shape::closed_line(pts.to_vec(), edge));
}

fn suggest_bar(dmax: f64) -> f64 {
    let sizes = [6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 28.0, 30.0, 32.0, 35.0, 36.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0, 180.0, 200.0];
    sizes.iter().copied().find(|s| *s >= dmax + 1.0).unwrap_or((dmax + 5.0).ceil())
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for p in dropped {
            self.open_path(p);
        }
        if !ctx.wants_keyboard_input() {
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
            // Entf: gewählten Bearbeitungsschritt löschen (in der Skizze löscht Entf Skizzenelemente)
            let del = ctx.input(|i| i.key_pressed(egui::Key::Delete));
            if del && self.mode == Mode::Cam && !self.sk_mode {
                if let Some(i) = self.sel_op.filter(|&i| i < self.p.ops.len()) {
                    let name = self.p.ops[i].name.clone();
                    self.p.ops.remove(i);
                    self.sel_op = None;
                    self.dialog = None;
                    self.status = format!("„{}“ gelöscht – Strg+Z holt den Schritt zurück", name);
                }
            }
        }
        if self.p.machine != self.machine {
            self.p.machine = self.machine.clone();
        }
        // Werkstoff-Faktoren
        let mat = self.materials.iter().find(|m| m.name == self.p.material).cloned().unwrap_or_default();
        if self.p.mat != mat {
            self.p.mat = mat;
        }
        // automatisch speichern (alle 30 s, wenn sich etwas geändert hat)
        if self.last_autosave.elapsed().as_secs() >= 30 {
            self.last_autosave = std::time::Instant::now();
            let snap = self.snapshot();
            if snap != self.autosaved && (!self.p.ops.is_empty() || !self.p.base.segs.is_empty()) {
                if let Some(dir) = config_path() {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(dir.join("autosave.dcam"), &snap);
                }
                if let Some(pp) = &self.proj_path {
                    if std::fs::write(pp, &snap).is_ok() {
                        self.status = format!("Automatisch gespeichert: {}", pp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                    }
                }
                self.autosaved = snap;
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(5));
        if self.mode == Mode::Cam || self.mode == Mode::Sim {
            self.refresh();
        }
        let st = self.sender.snapshot();
        self.band(ctx, &st);
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| self.fusszeile(ui));
        match self.mode {
            Mode::Cam if !self.sk_mode => {
                crate::band::baum(ctx, "cam_baum", |ui| self.baum(ui));
                self.feld_rechts(ctx);
                let r = egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let r = ui.max_rect();
                    self.cam_canvas(ui);
                    r
                });
                if !self.sk_mode && self.mode == Mode::Cam {
                    self.cam_overlays(ctx, r.inner);
                }
                self.op_dialog(ctx);
            }
            Mode::Cam => {
                egui::SidePanel::left("tree").resizable(true).default_width(270.0).show(ctx, |ui| {
                    if self.sk_mill {
                        ui.add_space(6.0);
                        ui.label(RichText::new("Skizze").strong().size(16.0).color(Color32::from_rgb(255, 170, 60)));
                        ui.add_space(4.0);
                        ui.label("Draufsicht: X nach rechts, Y nach oben. Arbeitsweise von links nach rechts im Menü:");
                        ui.label("1. Zeichnen: Linie, Rechteck, Kreis (jeweils mit Vorschau)\n2. Ändern: Bogen, Rundung/Fase\n3. Beziehungen: rechtwinklig, parallel, gleich lang, tangential\n4. Bemaßung wie in Onshape/Fusion:\n   • Linie, dann ins Leere klicken = Länge\n   • Kreis, dann ins Leere = Ø, Bogen = Radius\n   • Punkt + Nullpunkt (blauer Kreis) = X- oder Y-Lage\n   • Punkt + Punkt: Maus darüber/darunter = waagrecht, links/rechts = senkrecht, schräg = direkt\n   • Punkt + Linie = Abstand, Linie + Linie = Abstand oder Winkel\n   • Wert eintippen (auch 40/2 oder 10+2,5), Enter");
                        ui.add_space(6.0);
                        ui.label(RichText::new("Der blaue Kreis (X0 Y0) ist der Werkstücknullpunkt (X0 Y0). Jede geschlossene Kontur und jeder Kreis wird im Fräsbereich eine eigene Kontur, offene Linienzüge eignen sich zum Gravieren.").small().color(Color32::GRAY));
                        ui.add_space(6.0);
                        ui.label(RichText::new("Fertig? Oben „In CAM übernehmen“.").strong());
                    } else {
                        ui.add_space(6.0);
                        ui.label(RichText::new("Skizze").strong().size(16.0).color(Color32::from_rgb(255, 170, 60)));
                        ui.add_space(4.0);
                        ui.label("Halbprofil zeichnen: Z nach rechts (Drehachse), Radius nach oben.");
                        ui.label("1. Linienzug zeichnen, dabei an der Achse beginnen und enden\n2. Bemaßen: Element und danach die Lage anklicken\n3. Rundungen, Fasen und Bögen setzen\n4. Oben „In CAM übernehmen“");
                    }
                });
                egui::SidePanel::right("props").resizable(true).default_width(320.0).show(ctx, |ui| {
                    egui::ScrollArea::vertical().id_salt("propscroll").show(ui, |ui| self.sketch_props(ui));
                });
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.cam_canvas(ui));
                self.sketch_popups(ctx);
                self.op_dialog(ctx);
            }
            Mode::Sim => {
                egui::CentralPanel::default().show(ctx, |ui| self.sim_view(ui));
            }
            Mode::Maschine => {
                egui::SidePanel::left("mleft").resizable(true).default_width(300.0).show(ctx, |ui| {
                    egui::ScrollArea::vertical().id_salt("ml").show(ui, |ui| self.machine_left(ui, &st));
                });
                egui::TopBottomPanel::bottom("console").resizable(true).default_height(160.0).show(ctx, |ui| self.console(ui, &st));
                egui::CentralPanel::default().show(ctx, |ui| self.machine_center(ui, &st));
            }
        }
        if self.lib_open {
            self.tool_library(ctx);
        }
        self.machine_window(ctx);
        self.zero_window(ctx);
        self.auto_fenster(ctx);
        self.material_window(ctx);
        if let Some((title, msg)) = self.error.clone() {
            let mut close = false;
            egui::Window::new(format!("⚠ {}", title)).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(msg);
                ui.add_space(6.0);
                if ui.button("OK").clicked() {
                    close = true;
                }
            });
            if close {
                self.error = None;
            }
        }
        if let Some(tc) = &st.stream.tool_change {
            // Hinweistext aus der (MSG, …)-Zeile davor
            let line = st.stream.stop_line;
            let msg = self.mach_src.iter().take(line + 1).rev().take(6).find_map(|l| {
                let t = l.trim();
                t.strip_prefix("(MSG,").map(|m| m.trim_end_matches(')').trim().to_string())
            });
            let src = self.mach_src.get(line).map(|l| sender::clean_line(l)).unwrap_or_default();
            let is_tc = sender::is_tool_change(&src) || msg.as_deref().map_or(false, |m| m.starts_with("Werkzeug"));
            let tnum: Option<u32> = if is_tc {
                msg.as_deref().and_then(|m| m.split_whitespace().nth(1)).and_then(|w| w.trim_start_matches('T').parse().ok())
            } else {
                None
            };
            egui::Window::new(if is_tc { "Werkzeugwechsel" } else { "Pause" }).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
                ui.label(RichText::new(msg.clone().unwrap_or_else(|| tc.clone())).strong().size(16.0));
                ui.label(RichText::new(tc).small().color(Color32::GRAY));
                ui.add_space(4.0);
                if is_tc {
                    let measured = tnum.map_or(false, |t| self.machine.measured(t));
                    if measured {
                        ui.label("Spindel ist aus.\n\n1. Werkzeug einsetzen\n2. Es ist eingemessen – NICHT neu ankratzen, die Korrektur ist im Programm\n3. „Weiter“");
                    } else {
                        ui.label(RichText::new("Dieses Werkzeug ist nicht eingemessen.").color(YELLOW));
                        ui.label("1. Werkzeug einsetzen\n2. Neu ankratzen: Z an der Stirn (Z0), X über gemessenen Ø („X setzen“)\n3. Werkzeug frei fahren\n4. „Weiter“\n\nTipp: Einmal unter „Werkzeuge einmessen“ einmessen, dann entfällt das Ankratzen.");
                    }
                } else {
                    ui.label("Spindel ist aus, das Werkzeug steht frei. Wenn alles erledigt ist: „Weiter“.");
                }
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("✔ Weiter").strong()).clicked() {
                        self.sender.send(Cmd::ToolChangeDone);
                    }
                    if ui.button("Abbrechen").clicked() {
                        self.sender.send(Cmd::Stop);
                    }
                });
            });
            self.mode = Mode::Maschine;
        }
        self.track_changes(ctx);
        if st.connected {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl App {
    /// Menüband oben
    fn band(&mut self, ctx: &egui::Context, st: &sender::Shared) {
        use crate::band::{gross, gruppe, klein, leiste, stapel, verbindung, Reiter};
        use crate::icons::Icon;
        use crate::uikit::{tbtn, umschalter};
        let seite = |a: &App| if a.sk_mode && a.mode == Mode::Cam { Reiter::Skizze } else { match a.mode { Mode::Cam => Reiter::Cam, Mode::Sim => Reiter::Simulation, Mode::Maschine => Reiter::Maschine } };
        let vorher = seite(self);
        let skizze = vorher == Reiter::Skizze;
        let jetzt = if skizze { Reiter::Skizze } else { self.reiter.unwrap_or(vorher) };
        let (mut undo, mut redo, mut d3, mut fit) = (false, false, None, false);
        let (hu, hr, ist3) = (!self.undo.is_empty(), !self.redo.is_empty(), self.d3);
        let zeichnung = self.mode != Mode::Maschine;
        let verb = if st.connected { (Color32::from_rgb(70, 200, 120), format!("{} {}", st.port, st.state)) } else { (Color32::from_rgb(110, 116, 128), "Nicht verbunden".to_string()) };
        crate::band::bereich(if self.sk_mode && self.sk_mill { "Zeichnen" } else { "Drehen" });
        let neu = leiste(ctx, jetzt, |ui| {
            if !skizze {
                verbindung(ui, verb.0, &verb.1);
                ui.add_space(6.0);
            }
            if zeichnung {
                if tbtn(ui, Icon::Fit, "", false, true).on_hover_text("Alles ins Bild holen").clicked() {
                    fit = true;
                }
                if !skizze {
                    if umschalter(ui, "3D", ist3).on_hover_text(format!("Drehteil räumlich: {} (änderbar in Einstellungen › Bedienung)", crate::bedienung::hilfe())).clicked() {
                        d3 = Some(true);
                    }
                    if umschalter(ui, "2D", !ist3).on_hover_text("Ansicht als Zeichnung (Schnitt)").clicked() {
                        d3 = Some(false);
                    }
                }
                ui.add_space(6.0);
            }
            redo = tbtn(ui, Icon::Redo, "", false, hr).on_hover_text("Wiederholen (Strg+Y)").clicked();
            undo = tbtn(ui, Icon::Undo, "", false, hu).on_hover_text("Rückgängig (Strg+Z)").clicked();
        }, |ui| match jetzt {
            Reiter::Skizze if skizze => self.ribbon(ui),
            Reiter::Skizze => {
                gruppe(ui, "Skizze", |ui| {
                    if gross(ui, Icon::Sketch, "Profil\nbearbeiten", "Teil zeichnen oder das geladene Profil als Skizze bearbeiten", false, true) {
                        self.open_sketch();
                    }
                    if gross(ui, Icon::FilePlus, "Neue\nSkizze", "Leeres Halbprofil über der Drehachse zeichnen. Das jetzige Teil wird ersetzt.", false, true) {
                        self.neue_skizze();
                    }
                    if gross(ui, Icon::Dxf, "Als Skizze\nöffnen", "STEP oder DXF-Halbprofil laden und gleich als Skizze öffnen", false, true) {
                        self.als_skizze();
                    }
                });
                gruppe(ui, "Ausgabe", |ui| {
                    if gross(ui, Icon::GCode, "Profil\nals DXF", "Fertiges Profil mit Drehachse speichern", false, !self.p.base.loops.is_empty()) {
                        self.profil_dxf();
                    }
                });
            }
            Reiter::Datei => {
                gruppe(ui, "Drehteil", |ui| {
                    if gross(ui, Icon::Dxf, "Öffnen", "STEP, DXF-Halbprofil (X der Zeichnung = Drehachse, Y = Radius), Projekt oder G-Code", false, true) {
                        self.open_step_dialog();
                    }
                    if gross(ui, Icon::GCode, "Profil\nals DXF", "Fertiges Profil mit Drehachse speichern", false, !self.p.base.loops.is_empty()) {
                        self.profil_dxf();
                    }
                });
                gruppe(ui, "Projekt", |ui| {
                    if gross(ui, Icon::Dxf, "Projekt\nöffnen", "Chiply-Drehprojekt (.dcam)", false, true) {
                        if let Some(p) = self.pick(&[("Chiply-Drehprojekt", &["dcam"])]) {
                            self.open_path(p);
                        }
                    }
                    if gross(ui, Icon::Save, "Projekt\nspeichern", "Alles in eine Datei. Ein gespeichertes Projekt wird danach alle 30 Sekunden von selbst gesichert.", false, true) {
                        self.projekt_speichern(self.proj_path.is_none());
                    }
                    stapel(ui, |ui| {
                        if klein(ui, Icon::Save, "Speichern unter…", "Unter neuem Namen speichern", false, true) {
                            self.projekt_speichern(true);
                        }
                        if klein(ui, Icon::Undo, "Letzter Stand", "Automatisch gesicherten Stand öffnen, z. B. nach einem Absturz", false, true) {
                            if let Some(p) = config_path().map(|d| d.join("autosave.dcam")).filter(|p| p.exists()) {
                                self.open_path(p);
                                self.proj_path = None;
                            } else {
                                self.status = "Kein automatisch gespeicherter Stand vorhanden".into();
                            }
                        }
                    });
                });
                self.band_gcode(ui);
                gruppe(ui, "Programm", |ui| stapel(ui, |ui| {
                    if klein(ui, Icon::Swap, "Nach Updates suchen", "", false, true) {
                        self.search_updates();
                    }
                    if klein(ui, Icon::Text, "Über Chiply", "", false, true) {
                        self.about_open = true;
                    }
                    if klein(ui, Icon::Cancel, "Beenden", "", false, true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }));
            }
            Reiter::Cam => self.band_cam(ui),
            Reiter::Simulation => {
                let (da, su, spielt, ende) = self.sim.as_ref().map_or((false, 0, false, false), |s| (true, s.setup, s.playing, s.t >= s.prog.total));
                gruppe(ui, "Aufspannung", |ui| {
                    for (n, ic) in [(1u8, Icon::Chuck), (2, Icon::Flip)] {
                        if gross(ui, ic, &format!("{n}"), &format!("Aufspannung {n} abspielen"), su == n, true) {
                            self.start_sim(n);
                        }
                    }
                });
                gruppe(ui, "Abspielen", |ui| {
                    if gross(ui, Icon::First, "Anfang", "Zum Anfang", false, da) {
                        self.sim_anfang(su);
                    }
                    if gross(ui, if spielt { Icon::Halt } else { Icon::Play }, if spielt { "Pause" } else { "Abspielen" }, "Programm abspielen und Materialabtrag ansehen", spielt, da) {
                        if ende {
                            self.sim_anfang(su);
                        }
                        if let Some(s) = self.sim.as_mut() {
                            s.playing = !spielt;
                        }
                    }
                    if gross(ui, Icon::Last, "Ende", "Fertiges Teil zeigen", false, da) {
                        if let Some(s) = self.sim.as_mut() {
                            s.t = s.prog.total;
                            s.playing = false;
                        }
                    }
                });
                gruppe(ui, "Tempo", |ui| stapel(ui, |ui| {
                    ui.add_space(16.0);
                    if let Some(s) = self.sim.as_mut() {
                        ui.spacing_mut().slider_width = 130.0;
                        ui.add(egui::Slider::new(&mut s.speed, 0.25..=200.0).logarithmic(true).suffix("×").max_decimals(2));
                    }
                }));
                self.band_ansicht(ui);
            }
            Reiter::Maschine => {
                gruppe(ui, "Programm", |ui| {
                    for n in [1u8, 2] {
                        if gross(ui, Icon::Control, &format!("Aufspannung {n}\nladen"), "G-Code aus dem CAM in den Sender laden", false, !self.p.ops.is_empty()) {
                            self.aufspannung(n);
                            self.to_machine();
                        }
                    }
                });
                gruppe(ui, "Einrichten", |ui| {
                    if gross(ui, Icon::Gear, "Drehmaschine\neinstellen", "Arbeitsbereich, Spindel und Drehzahlen", false, true) {
                        self.settings_page_req = true;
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
            if d && !self.d3 {
                self.cam3.fitted = false;
            }
            self.d3 = d;
        }
        if fit {
            self.view.fitted = false;
            self.cam3.fitted = false;
        }
        match neu {
            // aus der offenen Skizze heraus: sie wird übernommen, dann geht es weiter
            Some(r) if skizze && (r == Reiter::Skizze || {
                let anderswo = self.sk_mill || self.sk_tool_target.is_some();
                self.finish_any_sketch();
                anderswo || self.in_sketch()
            }) => {}
            Some(r) if r.nur_band() => {
                self.reiter = Some(r);
                if r == Reiter::Skizze {
                    self.mode = Mode::Cam;
                }
            }
            Some(r) => {
                self.reiter = None;
                match r {
                    Reiter::Simulation => {
                        if self.sim.is_none() {
                            self.start_sim(self.setup);
                        }
                        self.mode = Mode::Sim;
                    }
                    Reiter::Maschine => self.mode = Mode::Maschine,
                    _ => self.mode = Mode::Cam,
                }
            }
            None => {
                if seite(self) != vorher {
                    self.reiter = None;
                }
            }
        }
    }

    /// zurück an den Anfang, das Tempo bleibt
    fn sim_anfang(&mut self, su: u8) {
        let v = self.sim.as_ref().map(|s| s.speed);
        self.start_sim(su.max(1));
        if let (Some(s), Some(v)) = (self.sim.as_mut(), v) {
            s.speed = v;
        }
    }

    fn band_ansicht(&mut self, ui: &mut egui::Ui) {
        use crate::band::{gross, gruppe, klein, stapel};
        use crate::icons::Icon;
        gruppe(ui, "Ansicht", |ui| {
            if gross(ui, Icon::Rect, "2D", "Zeichnung (Schnitt)", !self.d3, true) {
                self.d3 = false;
            }
            if gross(ui, Icon::Cube, "3D", "Drehteil räumlich", self.d3, true) && !self.d3 {
                self.d3 = true;
                self.cam3.fitted = false;
            }
            if gross(ui, Icon::Fit, "Einpassen", "Alles ins Bild holen", false, true) {
                self.view.fitted = false;
                self.cam3.fitted = false;
            }
            if self.d3 && gross(ui, Icon::Swap, "Zurück-\nsetzen", "Blickrichtung zurücksetzen", false, true) {
                self.cam3 = crate::view3d::Cam3::default();
            }
        });
        gruppe(ui, "Zeigen", |ui| {
            stapel(ui, |ui| {
                if klein(ui, Icon::Dimension, "Maße", "Rohteil-Ø, Fertig-Ø, Länge und Abtrag zeigen", self.show_dims, true) {
                    self.show_dims = !self.show_dims;
                }
                if klein(ui, Icon::Line, "Eilgänge", "Wege ohne Schnitt zeigen", self.show_rapids, true) {
                    self.show_rapids = !self.show_rapids;
                }
                if klein(ui, Icon::Tools, "Werkzeug vorne", "Blick von oben auf die Maschine: Der Meißel steht vorne beim Bediener, also unten im Bild", self.tool_front, true) {
                    self.tool_front = !self.tool_front;
                }
            });
            if self.d3 {
                stapel(ui, |ui| {
                    if klein(ui, Icon::Cube, "Halbschnitt", "Vordere Hälfte wegschneiden: Bohrungen und Innenkonturen werden sichtbar", self.half3, true) {
                        self.half3 = !self.half3;
                    }
                    if self.mode == Mode::Cam && klein(ui, Icon::Engrave, "Bahnen", "Werkzeugwege zeigen", self.paths3d, true) {
                        self.paths3d = !self.paths3d;
                    }
                });
            }
        });
        if self.d3 {
            gruppe(ui, "Feinheit", |ui| stapel(ui, |ui| {
                ui.add_space(16.0);
                egui::ComboBox::from_id_salt("seg3").selected_text(format!("{}", self.seg3)).width(70.0).show_ui(ui, |ui| {
                    for n in [32usize, 64, 128, 256, 512] {
                        ui.selectable_value(&mut self.seg3, n, format!("{}", n));
                    }
                }).response.on_hover_text("Teilungen rundherum: mehr ist runder, aber langsamer");
            }));
        }
    }

    fn neue_skizze(&mut self) {
        self.p.sketch = Some(Sketch::default());
        self.p.base = Profile::default();
        self.p.ops.clear();
        self.p.flipped = false;
        self.p.name = "Skizze".into();
        self.sk_mode = true;
        self.sk_tool = SkTool::Linie;
        self.view.fitted = false;
        self.mode = Mode::Cam;
    }

    fn als_skizze(&mut self) {
        if let Some(p) = self.pick(&[("Drehteil (STEP, DXF)", crate::uikit::DREH_TEIL)]) {
            self.open_path(p);
            if !self.p.base.loops.is_empty() {
                self.profile_to_sketch();
                self.view.fitted = false;
            }
        }
    }

    fn profil_dxf(&mut self) {
        let dxf = self.p.effective().0.to_dxf();
        if let Some(path) = self.save_as(("DXF", &["dxf"]), format!("{}_profil.dxf", self.p.name)) {
            match std::fs::write(&path, dxf) {
                Ok(_) => self.status = format!("DXF gespeichert: {}", path.display()),
                Err(e) => self.fail("Speichern fehlgeschlagen", e.to_string()),
            }
        }
    }

    fn projekt_speichern(&mut self, unter: bool) {
        let ziel = if unter { None } else { self.proj_path.clone() };
        let Some(path) = ziel.or_else(|| self.save_as(("Chiply-Drehprojekt", &["dcam"]), format!("{}.dcam", self.p.name))) else { return };
        let s = self.snapshot();
        match std::fs::write(&path, &s) {
            Ok(_) => {
                self.status = format!("Projekt gespeichert: {}", path.display());
                self.proj_path = Some(path);
                self.autosaved = s;
            }
            Err(e) => self.fail("Speichern fehlgeschlagen", e.to_string()),
        }
    }
}

/// Bemaßte Skizze des Gewindefreistichs (Gewinde rechts, Bund links)
fn relief_sketch(ui: &mut egui::Ui, t: &ThreadOp, internal: bool) {
    let size = Vec2::new(ui.available_width().clamp(260.0, 420.0), 170.0);
    let (resp, painter) = ui.allocate_painter(size, Sense::hover());
    let rect = resp.rect;
    painter.rect_filled(rect, 4.0, Color32::from_rgb(28, 30, 35));
    let depth = (t.surf_r - t.relief_d / 2.0).abs().max(0.05);
    let g2 = t.relief_w.max(0.1);
    let slope = relief_slope_len(t);
    let g1 = (g2 - slope).max(0.0);
    let rr = t.relief_r.min(g1 / 2.0).min(depth);
    let thr = (g2 * 0.7).max(t.pitch * 2.5);
    // Maßstab: Breite = Bund 0.25·g2 + g2 + Gewinde, Höhe = 3·Tiefe
    let wmm = g2 * 1.25 + thr;
    let hmm = depth * 3.2;
    let sc = ((rect.width() as f64 - 70.0) / wmm).min((rect.height() as f64 - 56.0) / hmm) as f32;
    let x0 = rect.left() + 20.0 + 0.25 * g2 as f32 * sc; // Bund-Wand
    let ybase = if internal { rect.top() + 40.0 } else { rect.bottom() - 34.0 }; // Nutgrund
    let up = if internal { 1.0f32 } else { -1.0f32 };
    let pt = |z: f64, y: f64| Pos2::new(x0 + z as f32 * sc, ybase + up * y as f32 * sc);
    let line = Stroke::new(1.8f32, Color32::from_rgb(220, 225, 235));
    let dimc = Color32::from_rgb(120, 190, 255);
    let dim = Stroke::new(1.0f32, dimc);
    let font = egui::FontId::proportional(11.5);
    // Kontur: Bund (höher) → Wand → Radius → Grund → Schräge → Gewinde
    let shoulder = depth * 2.6;
    let mut pts = vec![pt(-0.25 * g2, shoulder), pt(0.0, shoulder), pt(0.0, rr)];
    for k in 1..=8 {
        let a = std::f64::consts::FRAC_PI_2 * k as f64 / 8.0;
        pts.push(pt(rr - rr * a.cos(), rr - rr * a.sin()));
    }
    pts.push(pt(g1, 0.0));
    pts.push(pt(g2, depth));
    painter.add(Shape::line(pts, line));
    // Gewinde angedeutet (Zähne)
    let h = thread_depth(t, internal).min(depth * 0.95);
    let p = t.pitch.max(0.1);
    let mut z = g2;
    let mut tooth = vec![pt(g2, depth)];
    while z + p <= g2 + thr {
        tooth.push(pt(z + p * 0.5, depth - h));
        tooth.push(pt(z + p, depth));
        z += p;
    }
    painter.add(Shape::line(tooth, Stroke::new(1.2f32, Color32::from_gray(150))));
    painter.text(pt(g2 + thr * 0.5, depth) + Vec2::new(0.0, up * 12.0 - 2.0), egui::Align2::CENTER_CENTER, "Gewinde", font.clone(), Color32::GRAY);
    painter.text(pt(-0.125 * g2, shoulder) + Vec2::new(0.0, -up * 10.0), egui::Align2::CENTER_CENTER, "Bund", font.clone(), Color32::GRAY);
    // Maßlinie helper
    let arrow = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], dim);
        let d = (b - a).normalized() * 6.0;
        let n = Vec2::new(-d.y, d.x) * 0.45;
        painter.add(Shape::convex_polygon(vec![a, a + d + n, a + d - n], dimc, Stroke::NONE));
        painter.add(Shape::convex_polygon(vec![b, b - d + n, b - d - n], dimc, Stroke::NONE));
    };
    // g2 oberhalb der Gewindekante
    let yg2 = if internal { pt(0.0, depth).y + 16.0 } else { pt(0.0, depth).y - 16.0 };
    painter.line_segment([pt(g2, depth), Pos2::new(pt(g2, depth).x, yg2)], Stroke::new(0.6f32, dimc));
    painter.line_segment([pt(0.0, depth), Pos2::new(pt(0.0, depth).x, yg2)], Stroke::new(0.6f32, dimc));
    arrow(Pos2::new(pt(0.0, 0.0).x, yg2), Pos2::new(pt(g2, 0.0).x, yg2));
    painter.text(Pos2::new(pt(g2 / 2.0, 0.0).x, yg2 - if internal { -8.0 } else { 8.0 }), egui::Align2::CENTER_CENTER, format!("g2 = {}", fmtn(g2)), font.clone(), dimc);
    // g1 am Grund (unterhalb)
    if g1 > 0.05 {
        let yg1 = ybase - up * 16.0;
        painter.line_segment([pt(g1, 0.0), Pos2::new(pt(g1, 0.0).x, yg1)], Stroke::new(0.6f32, dimc));
        painter.line_segment([pt(0.0, 0.0), Pos2::new(pt(0.0, 0.0).x, yg1)], Stroke::new(0.6f32, dimc));
        arrow(Pos2::new(pt(0.0, 0.0).x, yg1), Pos2::new(pt(g1, 0.0).x, yg1));
        painter.text(Pos2::new(pt(g1 / 2.0, 0.0).x, yg1 - up * 9.0), egui::Align2::CENTER_CENTER, format!("g1 = {}", fmtn((g1 * 100.0).round() / 100.0)), font.clone(), dimc);
    }
    // Tiefe rechts neben dem Gewinde
    let xt = pt(g2 + thr, 0.0).x + 14.0;
    painter.line_segment([pt(g1, 0.0), Pos2::new(xt + 4.0, pt(0.0, 0.0).y)], Stroke::new(0.6f32, dimc));
    arrow(Pos2::new(xt, pt(0.0, 0.0).y), Pos2::new(xt, pt(0.0, depth).y));
    painter.text(Pos2::new(xt + 4.0, (pt(0.0, 0.0).y + pt(0.0, depth).y) / 2.0), egui::Align2::LEFT_CENTER, format!("t {}", fmtn((depth * 100.0).round() / 100.0)), font.clone(), dimc);
    // Winkel und Radius
    if slope > 1e-6 {
        painter.text(pt(g1 + slope * 0.55, depth * 0.3) + Vec2::new(10.0, 0.0), egui::Align2::LEFT_CENTER, format!("{}°", fmtn(t.relief_angle)), font.clone(), dimc);
    }
    if rr > 1e-6 {
        painter.text(pt(rr, rr) + Vec2::new(8.0, -up * 2.0), egui::Align2::LEFT_CENTER, format!("r {}", fmtn(rr)), font.clone(), dimc);
    }
    painter.text(rect.left_top() + Vec2::new(6.0, 4.0), egui::Align2::LEFT_TOP, format!("{} · Freistich-Ø dg = {}", t.relief_kind.label(), fmtn(t.relief_d)), font.clone(), Color32::from_gray(200));
    if t.relief_kind != ReliefKind::Eigen {
        painter.text(rect.right_bottom() + Vec2::new(-6.0, -4.0), egui::Align2::RIGHT_BOTTOM, "Richtwerte", egui::FontId::proportional(10.0), Color32::GRAY);
    }
}

/// Knopftext: farbiges Symbol, neutraler Text
fn op_button_text(ui: &egui::Ui, k: LOpKind) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Button.resolve(ui.style());
    job.append(&format!("{} ", op_icon(k)), 0.0, egui::TextFormat { font_id: font.clone(), color: c32(k.color()), ..Default::default() });
    job.append(short_label(k), 0.0, egui::TextFormat { font_id: font, color: ui.visuals().text_color(), ..Default::default() });
    job
}

/// Maßhilfslinie: Punkt waagrecht bis kurz vor x
fn b_ext(p: Pos2, x: f32) -> Pos2 {
    Pos2::new(p.x + 3.0 * (x - p.x).signum(), p.y)
}

/// Zahlenfeld, das auch Komma als Dezimaltrennzeichen annimmt und mit Komma anzeigt
fn dv<N: egui::emath::Numeric>(v: &mut N) -> egui::DragValue<'_> {
    egui::DragValue::new(v)
        .custom_parser(|t| {
            let t = t.trim().replace(' ', "").replace(',', ".");
            // Einheit am Ende ignorieren
            let num: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+' || *c == 'e').collect();
            num.parse::<f64>().ok()
        })
        .custom_formatter(|n, dec| {
            let s = egui::emath::format_with_decimals_in_range(n, dec);
            s.replace('.', ",")
        })
}

/// Passt ein Freistich zum Ende eines Gewindes?
fn relief_matches(rl: &ReliefOp, t: &ThreadOp) -> bool {
    rl.matches(t)
}

/// Freistich als ThreadOp darstellen (für die bemaßte Skizze)
fn relief_as_thread(rl: &ReliefOp) -> ThreadOp {
    ThreadOp {
        name: String::new(),
        major: rl.major(),
        pitch: rl.pitch,
        angle: 60.0,
        right_hand: true,
        z_a: 0.0,
        z_b: 0.0,
        surf_r: rl.surf_r,
        surf_z1: rl.surf_z1,
        surf_z2: rl.surf_z2,
        passes: 1,
        spring: 0,
        flank: false,
        relief: true,
        relief_d: rl.d,
        relief_w: rl.w,
        relief_r: rl.r,
        run_in: 0.0,
        relief_kind: rl.kind,
        relief_angle: rl.angle,
        tpi: 0.0,
        starts: 1,
        depth: 0.0,
        taper: 0.0, run_out: -1.0,
    }
}

/// Werkzeug groß gezeichnet mit den Maßen, die man in der Bibliothek einträgt
fn tool_dims_drawing(ui: &mut egui::Ui, t: &LTool, front: bool) {
    tool_dims_view(ui, t, front, 200.0, false, false);
}

fn tool_dims_view(ui: &mut egui::Ui, t: &LTool, front: bool, height: f32, grid: bool, full: bool) {
    let w = if grid { 420.0 } else { ui.available_width().clamp(240.0, 440.0) };
    let (resp, painter) = ui.allocate_painter(Vec2::new(w, height), Sense::hover());
    let rect = resp.rect;
    painter.rect_filled(rect, 5.0, Color32::from_rgb(26, 28, 33));
    let dimc = Color32::from_rgb(120, 190, 255);
    let dim = Stroke::new(1.0f32, dimc);
    let font = egui::FontId::proportional(12.0);
    let fill = Color32::from_rgba_unmultiplied(240, 200, 60, 200);
    let edge = Stroke::new(1.5f32, Color32::from_rgb(255, 230, 120));
    // Werkzeug wie in der Ansicht: vorne (unten im Bild) -> r nach unten
    let ys = if front { -1.0 } else { 1.0 };
    // Maßpunkte: Ecken der Platte; gezeichnet wird die Form mit Radien
    let out: Vec<P> = if turning_kind(t.kind) && t.insert != Insert::R && t.custom.is_empty() { t.corners() } else { t.outline() }.into_iter().map(|q| P::new(q.x, ys * q.y)).collect();
    let mut bb = BBox::empty();
    for q in t.shape().iter().map(|q| P::new(q.x, ys * q.y)).chain(out.iter().copied()) {
        let q = &q;
        bb.add(*q);
    }
    bb.add(P::new(0.0, 0.0));
    // ganzer Halter (Reiter „Halter“)
    if full {
        for poly in t.holder() {
            for q in poly {
                bb.add(P::new(q.x, ys * q.y));
            }
        }
    }
    // Halterkopf mit ins Bild nehmen (Schaft darf abgeschnitten werden)
    if let Some(head) = t.holder().first().filter(|_| !full) {
        let sz = (bb.max.x - bb.min.x).max(bb.max.y - bb.min.y);
        for q in head {
            let q = P::new(q.x, ys * q.y);
            if q.dist(P::new(0.0, 0.0)) < sz * 2.2 {
                bb.add(q);
            }
        }
    }
    let (bw, bh) = ((bb.max.x - bb.min.x).max(1.0), (bb.max.y - bb.min.y).max(1.0));
    let sc = ((rect.width() as f64 - 210.0) / bw).min((rect.height() as f64 - 60.0) / bh);
    let ox = rect.left() as f64 + 125.0 + ((rect.width() as f64 - 210.0) - bw * sc) / 2.0;
    let oy = rect.top() as f64 + 30.0 + ((rect.height() as f64 - 60.0) - bh * sc) / 2.0;
    let to = |q: P| Pos2::new((ox + (q.x - bb.min.x) * sc) as f32, (oy + (bb.max.y - q.y) * sc) as f32);
    let pts: Vec<Pos2> = out.iter().map(|q| to(*q)).collect();
    let _ = (fill, edge);
    if grid {
        // Raster wie im Werkzeug-Dialog: 1 mm fein, 10 mm kräftig (bzw. 5/50 bei kleinem Maßstab)
        let (fine, coarse) = if sc >= 6.0 { (1.0, 10.0) } else if sc >= 1.5 { (5.0, 50.0) } else { (10.0, 100.0) };
        let o = to(P::new(0.0, 0.0));
        let gp = painter.with_clip_rect(rect.shrink(1.0));
        let step = (fine * sc) as f32;
        let n0 = ((rect.left() - o.x) / step).floor() as i32;
        let n1 = ((rect.right() - o.x) / step).ceil() as i32;
        for k in n0..=n1 {
            let x = o.x + k as f32 * step;
            let strong = (k as f64 * fine) % coarse == 0.0;
            gp.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(if strong { 1.0f32 } else { 0.5f32 }, Color32::from_rgba_unmultiplied(90, 150, 200, if strong { 70 } else { 30 })));
        }
        let m0 = ((rect.top() - o.y) / step).floor() as i32;
        let m1 = ((rect.bottom() - o.y) / step).ceil() as i32;
        for k in m0..=m1 {
            let y = o.y + k as f32 * step;
            let strong = (k as f64 * fine) % coarse == 0.0;
            gp.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(if strong { 1.0f32 } else { 0.5f32 }, Color32::from_rgba_unmultiplied(90, 150, 200, if strong { 70 } else { 30 })));
        }
        // Maßstab unten rechts
        let len = (coarse.min(fine * 5.0) * sc) as f32;
        let a = Pos2::new(rect.right() - 18.0 - len, rect.bottom() - 14.0);
        gp.line_segment([a, a + Vec2::new(len, 0.0)], Stroke::new(2.0f32, Color32::from_gray(200)));
        gp.text(a + Vec2::new(len / 2.0, -3.0), egui::Align2::CENTER_BOTTOM, format!("{} mm", fmtn(coarse.min(fine * 5.0))), egui::FontId::proportional(11.0), Color32::from_gray(200));
        // Achsen wie in der Ansicht
        gp.text(Pos2::new(rect.left() + 6.0, o.y - 2.0), egui::Align2::LEFT_BOTTOM, "−Z", egui::FontId::proportional(11.0), Color32::from_gray(150));
        gp.text(Pos2::new(o.x + 4.0, rect.top() + 24.0), egui::Align2::LEFT_TOP, "+X", egui::FontId::proportional(11.0), Color32::from_gray(150));
    }
    paint_tool(&cam_ui::fixed_colors(&painter.with_clip_rect(rect.shrink(1.0))), |q: P| to(P::new(q.x, ys * q.y)), t, 0.9);
    if full {
        let hold = t.holder();
        if let Some(sh) = hold.get(1).or(hold.first()) {
            let mut hb = BBox::empty();
            for q in sh {
                hb.add(P::new(q.x, ys * q.y));
            }
            let dc = DIMCOL;
            let st = Stroke::new(1.0f32, dc);
            let f = egui::FontId::proportional(12.0);
            let inner = matches!(t.kind, LToolKind::Innen | LToolKind::GewindeInnen);
            if inner {
                // Bohrstange: Ø und Länge
                let x = to(P::new(hb.max.x, 0.0)).x - 14.0;
                let (a, b) = (to(P::new(0.0, hb.min.y)).y, to(P::new(0.0, hb.max.y)).y);
                painter.line_segment([Pos2::new(x, a), Pos2::new(x, b)], st);
                painter.text(Pos2::new(x - 4.0, (a + b) / 2.0), egui::Align2::RIGHT_CENTER, format!("Ø{}", fmtn(hb.max.y - hb.min.y)), f.clone(), dc);
                let y = to(P::new(0.0, if front { hb.max.y } else { hb.min.y })).y + if front { -12.0 } else { 12.0 };
                let (l0, l1) = (to(P::new(hb.min.x, 0.0)).x, to(P::new(hb.max.x, 0.0)).x);
                painter.line_segment([Pos2::new(l0, y), Pos2::new(l1, y)], st);
                painter.text(Pos2::new((l0 + l1) / 2.0, y + 2.0), egui::Align2::CENTER_TOP, format!("Länge {}", fmtn(hb.max.x - hb.min.x)), f.clone(), dc);
            } else if t.kind != LToolKind::Bohrer {
                // Schaftbreite b (oben) und Länge ab Schneidenspitze
                let yy = to(P::new(0.0, if front { hb.min.y } else { hb.max.y })).y + if front { 14.0 } else { -14.0 };
                let (l0, l1) = (to(P::new(hb.min.x, 0.0)).x, to(P::new(hb.max.x, 0.0)).x);
                painter.line_segment([Pos2::new(l0, yy), Pos2::new(l1, yy)], st);
                painter.text(Pos2::new((l0 + l1) / 2.0, yy + if front { 2.0 } else { -2.0 }), if front { egui::Align2::CENTER_TOP } else { egui::Align2::CENTER_BOTTOM }, format!("b {}", fmtn(hb.max.x - hb.min.x)), f.clone(), dc);
                let x = to(P::new(hb.max.x, 0.0)).x + 16.0;
                let (a, b) = (to(P::new(0.0, 0.0)).y, to(P::new(0.0, if front { hb.min.y } else { hb.max.y })).y);
                painter.line_segment([Pos2::new(x, a), Pos2::new(x, b)], st);
                painter.line_segment([to(P::new(0.0, 0.0)), Pos2::new(x + 4.0, a)], Stroke::new(0.5f32, dc));
                painter.text(Pos2::new(x + 4.0, (a + b) / 2.0), egui::Align2::LEFT_CENTER, format!("l {}", fmtn((if front { -hb.min.y } else { hb.max.y }).abs())), f.clone(), dc);
            }
        }
    }
    let arrow = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], dim);
        let d = (b - a).normalized() * 6.0;
        let n = Vec2::new(-d.y, d.x) * 0.45;
        painter.add(Shape::convex_polygon(vec![a, a + d + n, a + d - n], dimc, Stroke::NONE));
        painter.add(Shape::convex_polygon(vec![b, b - d + n, b - d - n], dimc, Stroke::NONE));
    };
    // Maß parallel zu a-b, um `off` px nach außen versetzt
    let dim_par = |a: Pos2, b: Pos2, off: f32, txt: String| {
        let d = (b - a).normalized();
        let n = Vec2::new(-d.y, d.x) * off;
        painter.line_segment([a, a + n * 1.15], Stroke::new(0.6f32, dimc));
        painter.line_segment([b, b + n * 1.15], Stroke::new(0.6f32, dimc));
        arrow(a + n, b + n);
        let m = a + (b - a) * 0.5 + n * 1.25;
        let anchor = if n.x.abs() > n.y.abs() {
            if n.x > 0.0 { egui::Align2::LEFT_CENTER } else { egui::Align2::RIGHT_CENTER }
        } else if n.y > 0.0 {
            egui::Align2::CENTER_TOP
        } else {
            egui::Align2::CENTER_BOTTOM
        };
        painter.text(m, anchor, txt, egui::FontId::proportional(12.0), dimc);
    };
    let tip = to(P::new(0.0, 0.0));
    let label = |p: Pos2, txt: String, anchor: egui::Align2| {
        painter.text(p, anchor, txt, egui::FontId::proportional(12.0), dimc);
    };
    match t.kind {
        LToolKind::Aussen | LToolKind::Innen if t.custom.is_empty() => {
            if t.insert == Insert::R {
                let c = to(P::new(t.nose_offset().x, ys * t.nose_r));
                let rr = (t.nose_r * sc) as f32;
                arrow(c + Vec2::new(-rr, 0.0), c + Vec2::new(rr, 0.0));
                label(c + Vec2::new(0.0, -10.0), format!("Platten-Ø {}", fmtn(2.0 * t.nose_r)), egui::Align2::CENTER_BOTTOM);
            } else if pts.len() >= 3 {
                // Hauptschneide 0->1, Nebenschneide 0->3
                // Schneidenlänge an der gegenüberliegenden Kante (dort ist Platz)
                let ctr = Pos2::new(pts.iter().map(|q| q.x).sum::<f32>() / pts.len() as f32, pts.iter().map(|q| q.y).sum::<f32>() / pts.len() as f32);
                let last = pts.len() - 1;
                let (ea, eb) = (pts[last], pts[last - 1]);
                let d = (eb - ea).normalized();
                let n = Vec2::new(-d.y, d.x);
                let side = if (ea - ctr).dot(n) > 0.0 { 1.0 } else { -1.0 };
                dim_par(ea, eb, 16.0 * side, format!("Schneide {}", fmtn((t.edge_true() * 10.0).round() / 10.0)));
                // Einstellwinkel κr: zwischen Vorschubrichtung und Hauptschneide
                let feed_dir = match t.hand {
                    Hand::R => Vec2::new(-1.0, 0.0),
                    Hand::L => Vec2::new(1.0, 0.0),
                    Hand::N => Vec2::new(-1.0, 0.0),
                };
                painter.line_segment([tip, tip + feed_dir * 60.0], Stroke::new(0.8f32, Color32::from_gray(150)));
                let a0 = feed_dir.y.atan2(feed_dir.x);
                let me = (pts[1] - pts[0]).normalized();
                let mut a1 = me.y.atan2(me.x);
                let mut da = a1 - a0;
                while da > std::f32::consts::PI {
                    da -= 2.0 * std::f32::consts::PI;
                }
                while da < -std::f32::consts::PI {
                    da += 2.0 * std::f32::consts::PI;
                }
                a1 = a0 + da;
                let rad = 34.0;
                let arc: Vec<Pos2> = (0..=20).map(|k| {
                    let a = a0 + (a1 - a0) * k as f32 / 20.0;
                    tip + Vec2::new(a.cos(), a.sin()) * rad
                }).collect();
                let mid = arc[10];
                painter.add(Shape::line(arc, dim));
                let _ = mid;
                if t.hand != Hand::N {
                    let lp = tip + feed_dir * 40.0 + Vec2::new(0.0, if front { 12.0 } else { -12.0 });
                    label(lp, format!("κr {}°", fmtn(t.kappa)), if feed_dir.x < 0.0 { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER });
                }
                // Eckenwinkel
                let c = pts[0] + ((pts[1] - pts[0]).normalized() + (pts[last] - pts[0]).normalized()).normalized() * 46.0;
                painter.text(c, egui::Align2::CENTER_CENTER, format!("ε {}°", fmtn(t.insert.angle())), egui::FontId::proportional(11.5), Color32::from_rgb(60, 50, 20));
                // Vorschubrichtung
                painter.text(tip + feed_dir * 64.0, if feed_dir.x < 0.0 { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER }, "Vorschub", egui::FontId::proportional(11.0), Color32::from_gray(150));
            }
            // Eckenradius
            if t.insert != Insert::R {
                let rr = ((t.nose_r * sc) as f32).max(5.0);
                let off = t.nose_offset();
                let c = to(P::new(off.x, ys * off.y));
                painter.circle_stroke(c, rr, Stroke::new(1.2f32, Color32::from_rgb(255, 120, 90)));
                let lp = c + Vec2::new(26.0, if front { -22.0 } else { 22.0 });
                painter.line_segment([c, lp], Stroke::new(0.8f32, Color32::from_rgb(255, 120, 90)));
                painter.text(lp + Vec2::new(3.0, 0.0), egui::Align2::LEFT_CENTER, format!("rε {}", fmtn(t.nose_r)), font.clone(), Color32::from_rgb(255, 150, 120));
            }
            painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, format!("{} · {}", t.insert.label().split(" (").next().unwrap_or(""), t.hand.label().split(" (").next().unwrap_or("")), egui::FontId::proportional(11.5), Color32::from_gray(200));
        }
        LToolKind::Stech if pts.len() >= 4 => {
            dim_par(pts[0], pts[1], if front { -16.0 } else { 16.0 }, format!("Breite {}", fmtn(t.width)));
            dim_par(pts[1], pts[2], if front { -16.0 } else { 16.0 }, format!("max. Tiefe {}", fmtn(t.max_depth)));
            painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, "Bezugspunkt = linke Ecke", egui::FontId::proportional(11.5), Color32::from_gray(200));
        }
        LToolKind::GewindeAussen | LToolKind::GewindeInnen => {
            label(tip + Vec2::new(14.0, if front { 18.0 } else { -18.0 }), format!("Flanke {}°", fmtn(t.flank_angle)), egui::Align2::LEFT_CENTER);
            painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, format!("Steigung {} – {} mm", fmtn(t.pitch_min), fmtn(t.pitch_max)), egui::FontId::proportional(11.5), Color32::from_gray(200));
        }
        LToolKind::Bohrer if pts.len() >= 5 => {
            dim_par(pts[3], pts[2], 14.0, format!("Ø {}", fmtn(t.diameter)));
            painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, format!("Spitzenwinkel {}° · {} Schneiden", fmtn(t.tip_angle), t.flutes), egui::FontId::proportional(11.5), Color32::from_gray(200));
        }
        _ => {
            painter.text(rect.left_top() + Vec2::new(8.0, 6.0), egui::Align2::LEFT_TOP, "eigene Form (selbst gezeichnet)", egui::FontId::proportional(11.5), Color32::from_gray(200));
        }
    }
    painter.circle_filled(tip, 3.5, Color32::RED);
    painter.text(tip + Vec2::new(-6.0, if front { -6.0 } else { 6.0 }), if front { egui::Align2::RIGHT_BOTTOM } else { egui::Align2::RIGHT_TOP }, "Bezugspunkt", egui::FontId::proportional(10.5), Color32::from_rgb(255, 120, 120));
}

fn op_icon_kind(k: LOpKind) -> crate::icons::Icon {
    use crate::icons::Icon;
    match k {
        LOpKind::Plandrehen => Icon::Plan,
        LOpKind::SchruppenAussen => Icon::Rough,
        LOpKind::SchlichtenAussen => Icon::Finish,
        LOpKind::SchruppenInnen => Icon::RoughIn,
        LOpKind::SchlichtenInnen => Icon::FinishIn,
        LOpKind::Einstechen => Icon::Groove,
        LOpKind::Abstechen => Icon::PartOff,
        LOpKind::Bohren => Icon::Drill,
        LOpKind::GewindeAussen => Icon::ThreadOut,
        LOpKind::GewindeInnen => Icon::ThreadIn,
        LOpKind::Freistich => Icon::Relief,
        LOpKind::Pause => Icon::Pause,
    }
}

/// Bezugsfläche + Abstand + Richtung (wie eine Bemaßung in der Skizze)
fn pos_ref_ui(ui: &mut egui::Ui, pr: &mut PosRef, faces: &[(f64, String)], tip: &str) {
    ui.label("Bezugsfläche").on_hover_text("Planfläche, von der aus bemaßt wird");
    let cur = faces.iter().find(|f| (f.0 - pr.z_ref).abs() < 1e-3).map(|f| f.1.clone()).unwrap_or_else(|| format!("Z {:.2}", pr.z_ref));
    egui::ComboBox::from_id_salt("posref").selected_text(cur).width(210.0).show_ui(ui, |ui| {
        for (z, name) in faces {
            if ui.selectable_label((z - pr.z_ref).abs() < 1e-3, name).clicked() {
                // Lage beibehalten, nur den Bezug wechseln
                let e = pr.z();
                pr.z_ref = *z;
                pr.dist = (e - z).abs();
                pr.dir = if e < *z { -1.0 } else { 1.0 };
            }
        }
    });
    ui.end_row();
    numh(ui, "Abstand", tip, &mut pr.dist, 0.05, 0.0..=10000.0, " mm");
    ui.label("Richtung");
    ui.horizontal(|ui| {
        ui.radio_value(&mut pr.dir, -1.0, "Richtung Futter");
        ui.radio_value(&mut pr.dir, 1.0, "Richtung Stirn");
    });
    ui.end_row();
}

/// Einstich von Hand: Vorgabe auf der gewählten Fläche
fn default_groove(face: Option<(f64, f64, f64)>, tool_w: f64, faces: &[(f64, String)]) -> GrooveSpec {
    let (r, z1, z2) = face.unwrap_or((10.0, -20.0, 0.0));
    // Bezug: Planfläche am stirnseitigen Ende der Fläche, sonst Stirnfläche
    let z_ref = faces.iter().map(|f| f.0).find(|z| (z - z2).abs() < 1e-3).unwrap_or(0.0);
    let width = tool_w.max(0.5);
    let dist = ((z_ref - z2).abs() + ((z2 - z1) - width).max(0.0) / 2.0).max(0.0);
    GrooveSpec { surf_r: r, surf_z1: z1, surf_z2: z2, pos: PosRef { z_ref, dist: (dist * 10.0).round() / 10.0, dir: -1.0 }, width, d: (2.0 * r - 2.0).max(0.5) }
}

// ------------------------------------------------------------- Werkzeug-Editor (Reiter wie im CAM-Programm)

#[allow(clippy::too_many_arguments)]
fn tool_editor(
    ui: &mut egui::Ui,
    t: &mut LTool,
    tab: &mut u8,
    code: &mut (String, String, String),
    msg: &mut Option<(bool, String)>,
    draw: &mut bool,
    sketch_req: &mut bool,
    mats: &[Material],
    proj_mat: &str,
) {
    let turning = matches!(t.kind, LToolKind::Aussen | LToolKind::Innen);
    let thread = matches!(t.kind, LToolKind::GewindeAussen | LToolKind::GewindeInnen);
    // Kopf: Nummer, Name, Typ
    ui.horizontal(|ui| {
        ui.label(RichText::new("T").strong());
        ui.add(dv(&mut t.id).range(1..=99)).on_hover_text("Werkzeugnummer (T-Wort im G-Code)");
        ui.add(egui::TextEdit::singleline(&mut t.name).desired_width(260.0));
        egui::ComboBox::from_id_salt("libkind").selected_text(t.kind.label()).width(170.0).show_ui(ui, |ui| {
            for k in LToolKind::ALL {
                ui.selectable_value(&mut t.kind, k, k.label());
            }
        });
    });
    ui.add_space(4.0);
    // Reiter
    let tab_names: [&str; 4] = [
        "Allgemein",
        match t.kind {
            LToolKind::Stech => "Stechplatte",
            LToolKind::Bohrer => "Bohrer",
            LToolKind::GewindeAussen | LToolKind::GewindeInnen => "Gewindeplatte",
            _ => "Wendeplatte",
        },
        if t.kind == LToolKind::Innen { "Bohrstange" } else { "Halter" },
        "Schnittdaten",
    ];
    egui::Frame::new().fill(Color32::from_rgb(36, 39, 45)).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (i, n) in tab_names.iter().enumerate() {
                let sel = *tab == i as u8;
                let txt = RichText::new(*n).size(14.5).color(if sel { Color32::WHITE } else { Color32::from_gray(170) });
                if ui.add(egui::Button::new(txt).selected(sel).frame(sel).min_size(Vec2::new(90.0, 26.0))).clicked() && *tab != i as u8 {
                    *tab = i as u8;
                    *msg = None;
                }
            }
        });
    });
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        // ---------- linke Spalte: Felder
        ui.vertical(|ui| {
            ui.set_width(330.0);
            egui::ScrollArea::vertical().id_salt("tooledit").max_height(430.0).show(ui, |ui| {
                match *tab {
                    0 => {
                        egui::Grid::new("te_gen").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                            if turning && t.insert != Insert::R {
                                ui.label("Schneidrichtung").on_hover_text("R: dreht von der Stirnseite Richtung Futter (Standard).\nL: dreht vom Futter zur Stirnseite – kommt hinter Bunde.\nN: neutral, dreht in beide Richtungen.");
                                egui::ComboBox::from_id_salt("hand").selected_text(t.hand.label()).width(190.0).show_ui(ui, |ui| {
                                    for h in Hand::ALL {
                                        ui.selectable_value(&mut t.hand, h, h.label());
                                    }
                                });
                                ui.end_row();
                            }
                            ui.label("Platte");
                            ui.label(if t.insert_code.is_empty() { "–".to_string() } else { t.insert_code.clone() });
                            ui.end_row();
                            ui.label("Halter");
                            ui.label(if t.holder_code.is_empty() { "–".to_string() } else { t.holder_code.clone() });
                            ui.end_row();
                        });
                        ui.add_space(6.0);
                        ui.label("Notiz");
                        ui.add(egui::TextEdit::multiline(&mut t.note).desired_rows(3).desired_width(310.0).hint_text("z. B. Hersteller, Sorte, Lagerplatz"));
                        if t.kind == LToolKind::Aussen || t.kind == LToolKind::Innen {
                            ui.add_space(8.0);
                            ui.label(RichText::new("Eigene Schneidenform").strong()).on_hover_text("Für Formdrehmeißel und selbst geschliffene Meißel");
                            ui.horizontal_wrapped(|ui| {
                                if ui.add(egui::Button::new(RichText::new(if *draw { "✔ Zeichnen beenden" } else { "✏ Form anklicken" }).color(ORANGE)).selected(*draw)).on_hover_text("Umriss im Vorschaufeld anklicken (Spitze = Kreuz). Rechtsklick entfernt den letzten Punkt.").clicked() {
                                    *draw = !*draw;
                                    if *draw && t.custom.is_empty() {
                                        t.custom.push(P::new(0.0, 0.0));
                                    }
                                }
                                if ui.button("📐 In der Skizze zeichnen").on_hover_text("Form im Skizzen-Reiter mit Linien, Bögen, Maßen und Beziehungen zeichnen – „Form übernehmen“ speichert sie im Werkzeug.").clicked() {
                                    *sketch_req = true;
                                }
                                if !t.custom.is_empty() && ui.small_button("Form zurücksetzen").clicked() {
                                    t.custom.clear();
                                    *draw = false;
                                }
                            });
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new(tool_summary(t)).small().color(Color32::GRAY));
                    }
                    1 => {
                        if turning || thread {
                            ui.label(RichText::new("ISO-Bezeichnung").strong()).on_hover_text("Bezeichnung von der Plattenschachtel eintippen – Form, Größe, Dicke, Freiwinkel und Eckenradius werden übernommen.\nBeispiele: CNMG 120408 · VCMT 160404 · DCMT 11T304 · RCMT 10T3M0 · 16ER 1.5 ISO · 16IR AG60");
                            ui.horizontal(|ui| {
                                let r = ui.add(egui::TextEdit::singleline(&mut code.0).desired_width(190.0).hint_text(if thread { "z. B. 16ER 1.5 ISO" } else { "z. B. CNMG 120408" }));
                                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if ui.button("Übernehmen").clicked() || enter {
                                    *msg = Some(match t.apply_insert_code(&code.0) {
                                        Ok(m) => (true, m),
                                        Err(e) => (false, e),
                                    });
                                }
                            });
                            if let Some((ok, m)) = msg.as_ref() {
                                ui.label(RichText::new(m).small().color(if *ok { Color32::from_rgb(120, 230, 140) } else { RED }));
                            }
                            ui.add_space(6.0);
                        }
                        egui::Grid::new("te_ins").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| match t.kind {
                            LToolKind::Aussen | LToolKind::Innen => {
                                ui.label("Plattenform").on_hover_text("ISO-Form der Wendeplatte (Eckenwinkel)");
                                let was_round = t.insert == Insert::R;
                                egui::ComboBox::from_id_salt("ins").selected_text(t.insert.label()).width(190.0).show_ui(ui, |ui| {
                                    for sh in Insert::ALL {
                                        ui.selectable_value(&mut t.insert, sh, sh.label());
                                    }
                                });
                                ui.end_row();
                                if t.insert == Insert::R {
                                    if !was_round {
                                        t.nose_r = 5.0;
                                    }
                                    let mut d = t.nose_r * 2.0;
                                    if numh(ui, "Platten-Ø", "Durchmesser der runden Wendeplatte (RCMT 10 = Ø10). Der ganze Plattenradius wird als Schneidenradius ausgeglichen.", &mut d, 0.5, 2.0..=40.0, " mm") {
                                        t.nose_r = d / 2.0;
                                    }
                                    t.hand = Hand::N;
                                } else {
                                    if was_round {
                                        t.nose_r = 0.8;
                                        t.hand = Hand::R;
                                    }
                                    numh(ui, "Schneidenlänge l", "Länge der Schneidkante (Kennzahl in der Bezeichnung, z. B. CNMG 12… = 12,9 mm)", &mut t.edge_len, 0.1, 2.0..=40.0, " mm");
                                    numh(ui, "Eckenradius rε", "Radius an der Schneidenecke (…04 = 0,4 / …08 = 0,8 mm) – wird automatisch ausgeglichen", &mut t.nose_r, 0.05, 0.0..=5.0, " mm");
                                }
                                let mut th = t.thickness();
                                if numh(ui, "Dicke s", "Plattendicke (…04… = 4,76 mm, …T3… = 3,97 mm)", &mut th, 0.1, 1.0..=15.0, " mm") {
                                    t.thick = th;
                                }
                                numh(ui, "Freiwinkel", "N = 0° (negative Platte, beidseitig), B = 5°, C = 7°, P = 11° (positive Platte)", &mut t.clearance, 1.0, 0.0..=30.0, "°");
                                ui.label("Bohrung");
                                ui.checkbox(&mut t.ins_hole, "mit Befestigungsbohrung");
                                ui.end_row();
                            }
                            LToolKind::Stech => {
                                numh(ui, "Breite", "Schneidenbreite (Bezugspunkt: linke Ecke)", &mut t.width, 0.05, 0.2..=20.0, " mm");
                                numh(ui, "Eckenradius", "Radius an den Schneidenecken", &mut t.nose_r, 0.05, 0.0..=3.0, " mm");
                                numh(ui, "max. Stechtiefe", "Wie tief die Platte/Klinge maximal einstechen kann", &mut t.max_depth, 0.5, 1.0..=200.0, " mm");
                            }
                            LToolKind::GewindeAussen | LToolKind::GewindeInnen => {
                                numh(ui, "Größe l", "Kennzahl der Platte (11, 16, 22 mm)", &mut t.edge_len, 1.0, 6.0..=40.0, " mm");
                                numh(ui, "Flankenwinkel", "60° metrisch/UNC, 55° Whitworth/G", &mut t.flank_angle, 1.0, 29.0..=60.0, "°");
                                numh(ui, "Steigung von", "Kleinste Steigung (Teilprofil) bzw. genau die Steigung (Vollprofil)", &mut t.pitch_min, 0.05, 0.1..=12.0, " mm");
                                numh(ui, "Steigung bis", "Größte Steigung", &mut t.pitch_max, 0.05, 0.1..=12.0, " mm");
                                ui.label("Profil");
                                ui.label(if (t.pitch_min - t.pitch_max).abs() < 1e-9 { "Vollprofil (eine Steigung)" } else { "Teilprofil (Bereich)" });
                                ui.end_row();
                            }
                            LToolKind::Bohrer => {
                                numh(ui, "Durchmesser", "Bohrer-Ø", &mut t.diameter, 0.05, 0.3..=100.0, " mm");
                                numh(ui, "Spitzenwinkel", "118° HSS, 135–140° VHM, 60°/90° Zentrierbohrer", &mut t.tip_angle, 1.0, 0.0..=180.0, "°");
                                ui.label("Schneiden z");
                                ui.add(dv(&mut t.flutes).range(1..=8));
                                ui.end_row();
                                numh(ui, "Schneidenlänge", "Nutzbare Bohrtiefe", &mut t.max_depth, 1.0, 1.0..=500.0, " mm");
                            }
                        });
                    }
                    2 => {
                        if matches!(t.kind, LToolKind::Aussen | LToolKind::Innen) {
                            ui.label(RichText::new("ISO-Bezeichnung").strong()).on_hover_text("Halterbezeichnung eintippen – Einstellwinkel, Ausführung, Schaftmaße und Länge werden übernommen.\nAußen: PCLNR 2020K12 · SVJBR 2020K16 · MWLNR 2525M08\nBohrstange: S20S-SCLCR09 · A16R-SDUCR07");
                            ui.horizontal(|ui| {
                                let r = ui.add(egui::TextEdit::singleline(&mut code.1).desired_width(190.0).hint_text(if t.kind == LToolKind::Innen { "z. B. S20S-SCLCR09" } else { "z. B. PCLNR 2020K12" }));
                                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if ui.button("Übernehmen").clicked() || enter {
                                    *msg = Some(match t.apply_holder_code(&code.1) {
                                        Ok(m) => (true, m),
                                        Err(e) => (false, e),
                                    });
                                }
                            });
                            if let Some((ok, m)) = msg.as_ref() {
                                ui.label(RichText::new(m).small().color(if *ok { Color32::from_rgb(120, 230, 140) } else { RED }));
                            }
                            ui.add_space(6.0);
                        }
                        egui::Grid::new("te_hold").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| match t.kind {
                            LToolKind::Aussen => {
                                if t.insert != Insert::R {
                                    ui.label("Ausführung").on_hover_text("R / L / N (letzter Buchstabe der Halterbezeichnung)");
                                    egui::ComboBox::from_id_salt("hand2").selected_text(t.hand.label()).width(190.0).show_ui(ui, |ui| {
                                        for h in Hand::ALL {
                                            ui.selectable_value(&mut t.hand, h, h.label());
                                        }
                                    });
                                    ui.end_row();
                                    numh(ui, "Einstellwinkel κr", "Winkel der Hauptschneide zur Vorschubrichtung (3. Buchstabe: L = 95°, J = 93°, K = 75°, V = 72,5°)", &mut t.kappa, 0.5, 45.0..=120.0, "°");
                                }
                                let mut b = if t.shank > 0.0 { t.shank } else { 20.0 };
                                if numh(ui, "Schaftbreite b", "Breite des Schafts (2020 = 20 × 20 mm)", &mut b, 1.0, 6.0..=50.0, " mm") {
                                    t.shank = b;
                                }
                                let mut h = if t.shank_h > 0.0 { t.shank_h } else { b };
                                if numh(ui, "Schafthöhe h", "Höhe des Schafts – muss in den Stahlhalter passen", &mut h, 1.0, 6.0..=50.0, " mm") {
                                    t.shank_h = h;
                                }
                                let mut l = t.holder_len;
                                if numh(ui, "Gesamtlänge", "Länge des Halters (K = 125, M = 150 mm). 0 = automatisch", &mut l, 1.0, 0.0..=500.0, " mm") {
                                    t.holder_len = l;
                                }
                            }
                            LToolKind::Innen => {
                                if t.insert != Insert::R {
                                    ui.label("Ausführung");
                                    egui::ComboBox::from_id_salt("hand2").selected_text(t.hand.label()).width(190.0).show_ui(ui, |ui| {
                                        for h in Hand::ALL {
                                            ui.selectable_value(&mut t.hand, h, h.label());
                                        }
                                    });
                                    ui.end_row();
                                    numh(ui, "Einstellwinkel κr", "Winkel der Hauptschneide zur Vorschubrichtung (L = 95°, U = 93°)", &mut t.kappa, 0.5, 45.0..=120.0, "°");
                                }
                                let mut d = if t.bar_d > 0.0 { t.bar_d } else { 0.0 };
                                if numh(ui, "Stangen-Ø d", "Schaftdurchmesser der Bohrstange (S20… = Ø20). 0 = automatisch", &mut d, 0.5, 0.0..=80.0, " mm") {
                                    t.bar_d = d;
                                }
                                let mut tw = t.total_width();
                                if numh(ui, "Gesamtbreite", "Von der Schneidenspitze bis zur Rückseite des Schafts (quer gemessen). Die Bohrung muss mindestens 0,5 mm größer sein.", &mut tw, 0.1, 1.0..=200.0, " mm") {
                                    t.total_w = tw;
                                    t.min_bore = tw + 0.5;
                                }
                                ui.label("");
                                ui.label(RichText::new(format!("kleinste Bohrung Ø{}", fmtn(t.total_width() + 0.5))).small().color(Color32::GRAY));
                                ui.end_row();
                                numh(ui, "Ausspannlänge", "Wie tief die Bohrstange eintauchen kann (Stahl ca. 3×d, Hartmetall ca. 5×d)", &mut t.reach, 1.0, 1.0..=500.0, " mm");
                                let mut l = t.holder_len;
                                if numh(ui, "Gesamtlänge", "Länge der Bohrstange (S = 250 mm). 0 = automatisch", &mut l, 1.0, 0.0..=600.0, " mm") {
                                    t.holder_len = l;
                                }
                            }
                            LToolKind::Stech => {
                                let mut b = if t.shank > 0.0 { t.shank } else { 12.0 };
                                if numh(ui, "Halterbreite", "Breite des Stechhalters bzw. der Klinge im Halter", &mut b, 1.0, 4.0..=50.0, " mm") {
                                    t.shank = b;
                                }
                                numh(ui, "max. Stechtiefe", "Wie weit die Klinge aus dem Halter steht", &mut t.max_depth, 0.5, 1.0..=200.0, " mm");
                            }
                            LToolKind::GewindeAussen | LToolKind::GewindeInnen => {
                                let mut b = if t.shank > 0.0 { t.shank } else { 16.0 };
                                if numh(ui, if t.kind == LToolKind::GewindeInnen { "Stangen-Ø" } else { "Schaftbreite" }, "Schaft des Gewindehalters", &mut b, 1.0, 4.0..=50.0, " mm") {
                                    t.shank = b;
                                }
                                if t.kind == LToolKind::GewindeInnen {
                                    let mut tw = t.total_width();
                                    if numh(ui, "Gesamtbreite", "Von der Schneidenspitze bis zur Rückseite des Schafts. Das Kernloch muss größer sein.", &mut tw, 0.1, 1.0..=200.0, " mm") {
                                        t.total_w = tw;
                                        t.min_bore = tw + 0.5;
                                    }
                                    numh(ui, "Ausspannlänge", "Wie tief der Gewindehalter eintauchen kann", &mut t.reach, 1.0, 1.0..=500.0, " mm");
                                }
                            }
                            LToolKind::Bohrer => {
                                ui.label(RichText::new("Bohrer sitzen im Bohrfutter oder in der Pinole – kein Halter nötig.").small().color(Color32::GRAY));
                                ui.end_row();
                            }
                        });
                    }
                    _ => {
                        cut_data_ui(ui, t, mats, proj_mat);
                    }
                }
            });
        });
        ui.separator();
        // ---------- rechte Spalte: Bilder
        ui.vertical(|ui| {
            if *tab == 1 && t.custom.is_empty() {
                insert_picture(ui, t);
                ui.add_space(4.0);
            }
            if !*draw && t.custom.is_empty() {
                tool_dims_view(ui, t, false, if *tab == 1 { 250.0 } else { 380.0 }, true, *tab == 2);
                ui.label(RichText::new("Bezugspunkt (rot) = programmierte Schneidenspitze · Maßstab unten rechts").small().color(Color32::GRAY));
            } else {
                let (resp, painter) = ui.allocate_painter(Vec2::new(420.0, 330.0), Sense::click());
                if let Some(p) = draw_tool_preview(&painter, resp.rect, t, if *draw { Some(&resp) } else { None }) {
                    if p.x.is_nan() {
                        t.custom.pop();
                    } else {
                        t.custom.push(p);
                    }
                }
                if *draw {
                    ui.label(RichText::new("Klicken: Punkt hinzufügen · Rechtsklick: letzten entfernen · Raster 1 mm").small().color(ORANGE));
                }
            }
            if matches!(t.kind, LToolKind::Aussen | LToolKind::Innen) {
                ui.label(RichText::new(format!("Abtauchwinkel ≈ {:.0}° (wie steil der Meißel nach innen fahren kann)", t.plunge())).small());
            }
        });
    });
}

/// Schnittdaten: Grundwerte (Baustahl) und Tabelle je Werkstoff, mit Leistungsabschätzung
fn cut_data_ui(ui: &mut egui::Ui, t: &mut LTool, mats: &[Material], proj_mat: &str) {
    ui.label(RichText::new(format!("Grundwerte {} (S235/S355)", BASE_MATERIAL)).strong());
    egui::Grid::new("libcut").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
        numh(ui, "vc", "Schnittgeschwindigkeit laut Hersteller (Stahl ~150–250, Alu ~300+, HSS-Bohrer ~25). Die Drehzahl wird daraus am jeweiligen Ø berechnet.", &mut t.vc, 5.0, 1.0..=2000.0, " m/min");
        if t.kind == LToolKind::Bohrer {
            numh(ui, "fz", "Vorschub je Schneide; f = z · fz (0 = Vorschub f verwenden)", &mut t.fz, 0.005, 0.0..=1.0, " mm");
        }
        if !matches!(t.kind, LToolKind::GewindeAussen | LToolKind::GewindeInnen) {
            numh(ui, "Vorschub f", "Vorschub je Umdrehung", &mut t.feed_rev, 0.005, 0.001..=3.0, " mm/U");
        }
        if matches!(t.kind, LToolKind::Aussen | LToolKind::Innen | LToolKind::Stech) {
            numh(ui, "Schnitttiefe ap", "Zustellung je Schnitt beim Schruppen (radial)", &mut t.doc, 0.05, 0.05..=10.0, " mm");
        }
        ui.label("max. Drehzahl").on_hover_text("Höchstdrehzahl mit diesem Werkzeug. 0 = Grenze der Maschine");
        ui.add(dv(&mut t.max_rpm).speed(10.0).range(0.0..=20000.0).max_decimals(0).custom_formatter(|n, _| if n <= 0.0 { "wie Maschine".into() } else { format!("{:.0} U/min", n) }));
        ui.end_row();
        if matches!(t.kind, LToolKind::GewindeAussen | LToolKind::GewindeInnen) {
            numh(ui, "Drehzahl n", "Gewinde: feste Drehzahl", &mut t.rpm, 10.0, 10.0..=5000.0, " U/min");
        }
    });
    ui.add_space(6.0);
    if matches!(t.kind, LToolKind::Aussen | LToolKind::Innen) {
        ui.label(RichText::new("Werte je Bearbeitung").strong()).on_hover_text("Eigene Werte fürs Schlichten und Plandrehen mit diesem Werkzeug. „wie Schruppen“ übernimmt die linke Spalte. Für andere Werkstoffe wird im gleichen Verhältnis umgerechnet.");
        egui::Grid::new("libcols").num_columns(4).striped(true).spacing([8.0, 4.0]).show(ui, |ui| {
            for h in ["", "Schruppen", "Schlichten", "Plandrehen"] {
                ui.label(RichText::new(h).small());
            }
            ui.end_row();
            let own = |ui: &mut egui::Ui, v: &mut f64, sp: f64, max: f64| {
                ui.add(
                    dv(v).speed(sp).range(0.0..=max).max_decimals(3).custom_formatter(|n, d| if n <= 0.0 { "wie Schr.".into() } else { egui::emath::format_with_decimals_in_range(n, d).replace('.', ",") }),
                )
                .on_hover_text("0 = wie Schruppen");
            };
            ui.label("Zustellung mm");
            ui.add(dv(&mut t.doc).speed(0.05).range(0.05..=10.0));
            own(ui, &mut t.fin[2], 0.01, 10.0);
            own(ui, &mut t.face[2], 0.01, 10.0);
            ui.end_row();
            ui.label("Vorschub mm/U");
            ui.add(dv(&mut t.feed_rev).speed(0.005).range(0.001..=3.0).max_decimals(3));
            own(ui, &mut t.fin[1], 0.002, 3.0);
            own(ui, &mut t.face[1], 0.002, 3.0);
            ui.end_row();
            ui.label("vc m/min");
            ui.add(dv(&mut t.vc).speed(1.0).range(1.0..=2000.0));
            own(ui, &mut t.fin[0], 1.0, 2000.0);
            own(ui, &mut t.face[0], 1.0, 2000.0);
            ui.end_row();
        });
        ui.add_space(6.0);
    }
    ui.label(RichText::new("Schnittwerte je Werkstoff").strong()).on_hover_text("Das Programm nimmt automatisch die Werte für den Werkstoff des Rohteils. Fehlen sie, erscheint eine rote Meldung.");
    if t.cut_for(proj_mat).is_none() {
        ui.label(RichText::new(format!("Für „{}“ (Rohteil) fehlen Werte!", proj_mat)).color(RED));
    }
    let mut del = None;
    egui::Grid::new("libmat").num_columns(6).striped(true).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label(RichText::new("Werkstoff").small());
        ui.label(RichText::new("vc m/min").small());
        ui.label(RichText::new("f mm/U").small());
        ui.label(RichText::new("ap mm").small());
        ui.label(RichText::new("Pc kW").small()).on_hover_text("Schnittleistung bei diesen Werten (ohne Wirkungsgrad): vc · ap · f · kc / 60 000");
        ui.label("");
        ui.end_row();
        let base = CutData { material: BASE_MATERIAL.into(), vc: t.vc, f: t.f_rev(), ap: t.doc };
        let kc_of = |name: &str| mats.iter().find(|m| m.name == name).map(material_kc).unwrap_or(2000.0);
        ui.label(RichText::new(BASE_MATERIAL).color(if proj_mat == BASE_MATERIAL { Color32::from_rgb(120, 190, 255) } else { Color32::GRAY }));
        ui.label(fmtn(base.vc));
        ui.label(fmtn(base.f));
        ui.label(fmtn(base.ap));
        ui.label(format!("{:.2}", turn_power_kw(kc_of(BASE_MATERIAL), base.vc, base.ap, base.f)));
        ui.label(RichText::new("(oben)").small().color(Color32::GRAY));
        ui.end_row();
        for (i, c) in t.cut.iter_mut().enumerate() {
            let col = if c.material == proj_mat { Color32::from_rgb(120, 190, 255) } else { ui.visuals().text_color() };
            ui.label(RichText::new(&c.material).color(col));
            ui.add(dv(&mut c.vc).speed(1.0).range(0.0..=3000.0));
            ui.add(dv(&mut c.f).speed(0.005).range(0.0..=3.0).max_decimals(3));
            ui.add(dv(&mut c.ap).speed(0.05).range(0.0..=20.0));
            ui.label(format!("{:.2}", turn_power_kw(kc_of(&c.material), c.vc, c.ap, c.f)));
            if ui.small_button("löschen").clicked() {
                del = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = del {
        t.cut.remove(i);
    }
    ui.horizontal_wrapped(|ui| {
        let missing: Vec<&Material> = mats.iter().filter(|m| m.name != BASE_MATERIAL && !t.cut.iter().any(|c| c.material == m.name)).collect();
        if !missing.is_empty() {
            let mut add: Option<String> = None;
            egui::ComboBox::from_id_salt("addmat").selected_text("+ Werkstoff").width(110.0).show_ui(ui, |ui| {
                for m in &missing {
                    if ui.selectable_label(false, &m.name).clicked() {
                        add = Some(m.name.clone());
                    }
                }
            });
            if let Some(n) = add {
                t.cut.push(CutData { material: n, vc: t.vc, f: t.f_rev(), ap: t.doc });
            }
            if ui.small_button("fehlende aus Faktoren vorschlagen").on_hover_text("Trägt für alle fehlenden Werkstoffe Richtwerte aus den Werkstoff-Faktoren ein – mit Herstellerangaben vergleichen").clicked() {
                t.fill_cut_from_factors(mats);
            }
        }
    });
}

/// Bild der Wendeplatte: Draufsicht mit Bohrung und Seitenansicht mit Dicke und Freiwinkel
/// Farbe der Wendeschneidplatten (orange, wie im Video)
const INSERT_COL: Color32 = Color32::from_rgb(242, 140, 40);

fn insert_picture(ui: &mut egui::Ui, t: &LTool) {
    let (resp, painter) = ui.allocate_painter(Vec2::new(420.0, 150.0), Sense::hover());
    let rect = resp.rect;
    painter.rect_filled(rect, 5.0, Color32::from_rgb(26, 28, 33));
    // Wendeplatte orange (wie in der Simulation)
    let gold = INSERT_COL;
    let gold_l = Color32::from_rgb(255, 188, 110);
    let edge = Stroke::new(1.2f32, Color32::from_rgb(140, 72, 12));
    let dimc = DIMCOL;
    let font = egui::FontId::proportional(11.5);
    // Draufsicht: Plattenumriss ohne Drehung (Ecke unten), zentriert links
    let mut top: Vec<P> = match t.kind {
        LToolKind::Aussen | LToolKind::Innen => {
            let mut tt = t.clone();
            tt.kind = LToolKind::Aussen;
            tt.hand = Hand::N;
            tt.shape()
        }
        LToolKind::GewindeAussen | LToolKind::GewindeInnen => {
            // Dreieckige Gewinde-Wendeplatte (Lay-down), Größe l
            let mut tt = t.clone();
            tt.kind = LToolKind::GewindeAussen;
            tt.custom.clear();
            tt.shape()
        }
        LToolKind::Stech => {
            // zweischneidiger Stecheinsatz (z. B. MGMN), in der Mitte schmaler
            let w = t.width.max(0.5);
            let d = 16.0f64.max(w * 4.0);
            let k = 0.08 * w;
            vec![P::new(0.0, 0.0), P::new(w, 0.0), P::new(w - k, d * 0.3), P::new(w - k, d * 0.7), P::new(w, d), P::new(0.0, d), P::new(k, d * 0.7), P::new(k, d * 0.3)]
        }
        LToolKind::Bohrer => {
            let r = t.diameter / 2.0;
            let tip = if t.tip_angle > 0.0 { r / (t.tip_angle.to_radians() / 2.0).tan() } else { 0.0 };
            let len = (t.diameter * 5.0).max(20.0);
            vec![P::new(0.0, 0.0), P::new(r, tip), P::new(r, len), P::new(-r, len), P::new(-r, tip)]
        }
    };
    if top.len() < 3 {
        return;
    }
    let mut bb = BBox::empty();
    for q in &top {
        bb.add(*q);
    }
    let area = Rect::from_min_size(rect.min + Vec2::new(10.0, 10.0), Vec2::new(200.0, rect.height() - 30.0));
    let sc = ((area.width() as f64) / (bb.max.x - bb.min.x).max(1.0)).min((area.height() as f64) / (bb.max.y - bb.min.y).max(1.0));
    let cx = area.center().x as f64 - (bb.min.x + bb.max.x) / 2.0 * sc;
    let cy = area.center().y as f64 + (bb.min.y + bb.max.y) / 2.0 * sc;
    let to = |q: P| Pos2::new((cx + q.x * sc) as f32, (cy - q.y * sc) as f32);
    if t.kind == LToolKind::Bohrer {
        // Bohrer liegend zeichnen (Spitze links)
        top = top.into_iter().map(|q| P::new(q.x, q.y)).collect();
    }
    let pts: Vec<Pos2> = top.iter().map(|q| to(*q)).collect();
    if t.insert == Insert::R && turning_kind(t.kind) {
        let c = to(P::new((bb.min.x + bb.max.x) / 2.0, (bb.min.y + bb.max.y) / 2.0));
        let r = ((bb.max.x - bb.min.x) / 2.0 * sc) as f32;
        cam_ui::fixed_colors(&painter).circle(c, r, gold, edge);
        painter.circle_stroke(c, r * 0.8, Stroke::new(1.0f32, gold_l));
    } else {
        let ctr = (pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / pts.len() as f32).to_pos2();
        fill_shape(&cam_ui::fixed_colors(&painter), &pts, gold, edge);
        // Spanleitstufe angedeutet: innere Kontur
        if turning_kind(t.kind) || matches!(t.kind, LToolKind::GewindeAussen | LToolKind::GewindeInnen) {
            let inner: Vec<Pos2> = pts.iter().map(|p| ctr + (*p - ctr) * 0.82).collect();
            painter.add(Shape::closed_line(inner, Stroke::new(1.0f32, gold_l)));
        }
    }
    // Bohrung
    {
        let mut tt = t.clone();
        tt.kind = if turning_kind(t.kind) { LToolKind::Aussen } else if t.kind == LToolKind::GewindeInnen { LToolKind::GewindeAussen } else { t.kind };
        tt.hand = Hand::N;
        tt.custom.clear();
        if let Some((c, rr)) = tt.insert_hole() {
            cam_ui::fixed_colors(&painter).circle(to(c), (rr * sc) as f32, Color32::from_rgb(40, 28, 18), Stroke::new(1.5f32, Color32::from_rgb(170, 90, 20)));
        }
    }
    // Maße Draufsicht
    if turning_kind(t.kind) && t.insert != Insert::R && pts.len() >= 3 {
        let mut tt = t.clone();
        tt.kind = LToolKind::Aussen;
        tt.hand = Hand::N;
        let cr: Vec<Pos2> = tt.corners().iter().map(|q| to(*q)).collect();
        let (a, b) = (cr[0], cr[1]);
        let d = (b - a).normalized();
        let nrm = Vec2::new(d.y, -d.x) * 14.0;
        let nrm = if (a + nrm - area.center()).length() < (a - area.center()).length() { -nrm } else { nrm };
        painter.line_segment([a + nrm, b + nrm], Stroke::new(1.0f32, dimc));
        painter.text(a + (b - a) * 0.5 + nrm * 1.6, egui::Align2::CENTER_CENTER, format!("l {}", fmtn((t.edge_true() * 10.0).round() / 10.0)), font.clone(), dimc);
        painter.text(cr[0] + Vec2::new(0.0, 6.0), egui::Align2::CENTER_TOP, format!("rε {} · ε {}°", fmtn(t.nose_r), fmtn(t.insert.angle())), font.clone(), Color32::from_rgb(255, 150, 120));
    } else if t.insert == Insert::R && turning_kind(t.kind) {
        painter.text(area.center_bottom() + Vec2::new(0.0, 4.0), egui::Align2::CENTER_TOP, format!("Ø {}", fmtn(2.0 * t.nose_r)), font.clone(), dimc);
    } else if t.kind == LToolKind::Stech {
        painter.text(area.center_bottom() + Vec2::new(0.0, 4.0), egui::Align2::CENTER_TOP, format!("Breite {}", fmtn(t.width)), font.clone(), dimc);
    } else if matches!(t.kind, LToolKind::GewindeAussen | LToolKind::GewindeInnen) {
        painter.text(area.center_bottom() + Vec2::new(0.0, 4.0), egui::Align2::CENTER_TOP, format!("{} mm · {}°", fmtn(t.edge_len), fmtn(t.flank_angle)), font.clone(), dimc);
    } else if t.kind == LToolKind::Bohrer {
        painter.text(area.center_bottom() + Vec2::new(0.0, 4.0), egui::Align2::CENTER_TOP, format!("Ø {} · {}°", fmtn(t.diameter), fmtn(t.tip_angle)), font.clone(), dimc);
    }
    // Seitenansicht (Dicke, Freiwinkel)
    if t.kind != LToolKind::Bohrer {
        let side = Rect::from_min_size(Pos2::new(rect.left() + 240.0, rect.top() + 20.0), Vec2::new(150.0, rect.height() - 50.0));
        let w = if turning_kind(t.kind) && t.insert == Insert::R { 2.0 * t.nose_r } else if t.kind == LToolKind::Stech { t.max_depth.max(3.0) + 4.0 } else { t.edge_len.max(4.0) };
        let th = t.thickness();
        let s2 = ((side.width() as f64) / w.max(1.0)).min((side.height() as f64) / th.max(0.5) * 0.5).min(sc * 1.5);
        let (pw, ph) = ((w * s2) as f32, (th * s2) as f32);
        let inset = (th * t.clearance.to_radians().tan() * s2) as f32;
        let o = Pos2::new(side.center().x - pw / 2.0, side.center().y - ph / 2.0);
        let poly = vec![o, o + Vec2::new(pw, 0.0), o + Vec2::new(pw - inset, ph), o + Vec2::new(inset, ph)];
        cam_ui::fixed_colors(&painter).add(Shape::convex_polygon(poly.clone(), gold, edge));
        painter.line_segment([o + Vec2::new(0.0, ph * 0.25), o + Vec2::new(pw, ph * 0.25)], Stroke::new(1.0f32, gold_l));
        // Maß Dicke
        let x = o.x + pw + 12.0;
        painter.line_segment([Pos2::new(x, o.y), Pos2::new(x, o.y + ph)], Stroke::new(1.0f32, dimc));
        painter.text(Pos2::new(x + 4.0, o.y + ph / 2.0), egui::Align2::LEFT_CENTER, format!("s {}", fmtn(th)), font.clone(), dimc);
        let cl = if t.clearance > 0.0 { format!("Freiwinkel {}°", fmtn(t.clearance)) } else { "Freiwinkel 0° (negativ)".to_string() };
        painter.text(Pos2::new(side.center().x, o.y + ph + 8.0), egui::Align2::CENTER_TOP, cl, font.clone(), Color32::from_gray(180));
        painter.text(Pos2::new(side.center().x, side.top() - 8.0), egui::Align2::CENTER_TOP, "Seitenansicht", egui::FontId::proportional(10.5), Color32::from_gray(140));
    }
    // Inkreis-Ø (IC) – das Grundmaß jeder Wendeplatte
    if turning_kind(t.kind) {
        let ic = t.insert_ic();
        painter.text(rect.left_top() + Vec2::new(8.0, 20.0), egui::Align2::LEFT_TOP, format!("IC Ø{}", fmtn((ic * 100.0).round() / 100.0)), font.clone(), dimc);
    }
    let title = if t.insert_code.is_empty() { "Draufsicht".to_string() } else { t.insert_code.clone() };
    painter.text(rect.left_top() + Vec2::new(8.0, 4.0), egui::Align2::LEFT_TOP, title, egui::FontId::proportional(11.5), Color32::from_gray(200));
}

/// Drehmeißel mit runder Ecke (Bahn wird als geschnittene Linie gezeichnet)
fn round_nose(t: &LTool) -> bool {
    turning_kind(t.kind) && t.custom.is_empty() && t.nose_r > 1e-3
}

fn turning_kind(k: LToolKind) -> bool {
    matches!(k, LToolKind::Aussen | LToolKind::Innen)
}


/// Zahl aus einem Eingabefeld: „12,5“, „10+2.5“, „100/3“, „2*7.5“ (von links nach rechts, * und / zuerst)
fn eval_num(t: &str) -> Option<f64> {
    let t: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    if t.is_empty() {
        return None;
    }
    // Summanden trennen (Vorzeichen am Anfang oder nach Operator beachten)
    let mut terms: Vec<(f64, String)> = Vec::new();
    let mut cur = String::new();
    let mut sign = 1.0;
    let chars: Vec<char> = t.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let prev_op = i == 0 || matches!(chars[i - 1], '+' | '-' | '*' | '/');
        if (c == '+' || c == '-') && !prev_op {
            terms.push((sign, std::mem::take(&mut cur)));
            sign = if c == '-' { -1.0 } else { 1.0 };
        } else {
            cur.push(c);
        }
    }
    terms.push((sign, cur));
    let mut sum = 0.0;
    for (sg, term) in terms {
        let mut val: Option<f64> = None;
        let mut op = '*';
        let mut num = String::new();
        let flush = |num: &mut String, val: &mut Option<f64>, op: char| -> Option<()> {
            let x: f64 = num.parse().ok()?;
            num.clear();
            *val = Some(match (*val, op) {
                (None, _) => x,
                (Some(v), '*') => v * x,
                (Some(v), _) => {
                    if x == 0.0 {
                        return None;
                    }
                    v / x
                }
            });
            Some(())
        };
        for c in term.chars() {
            if c == '*' || c == '/' {
                flush(&mut num, &mut val, op)?;
                op = c;
            } else {
                num.push(c);
            }
        }
        flush(&mut num, &mut val, op)?;
        sum += sg * val?;
    }
    sum.is_finite().then_some(sum)
}


/// Ecke k eines Netzes (Punkt, Normale, Farbe)
fn vert(m: &crate::view3d::MeshData, k: u32) -> ([f64; 3], [f64; 3], [f32; 4]) {
    let o = k as usize * 10;
    let v = &m.v;
    ([v[o] as f64, v[o + 1] as f64, v[o + 2] as f64], [v[o + 3] as f64, v[o + 4] as f64, v[o + 5] as f64], [v[o + 6], v[o + 7], v[o + 8], v[o + 9]])
}


/// Auswahlkarte für den Materialabtrag beim Schlichten (kleines Bild + Name)
fn fin_strategy_card(ui: &mut egui::Ui, st: FinStrategy, sel: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(118.0, 78.0), egui::Sense::click());
    let acc = crate::theme::accent();
    let p = ui.painter();
    let fill = if sel { crate::theme::accent_soft() } else if resp.hovered() { Color32::from_rgb(44, 48, 57) } else { Color32::from_rgb(35, 39, 47) };
    p.rect(r, crate::theme::rounding() + 2.0, fill, egui::Stroke::new(if sel { 1.5f32 } else { 1.0 }, if sel { acc } else { Color32::from_rgb(55, 60, 70) }), egui::StrokeKind::Inside);
    // Bild: Rohteil oben, Kontur mit Hohlkehle unten
    let b = egui::Rect::from_min_size(r.min + egui::vec2(10.0, 8.0), egui::vec2(98.0, 40.0));
    let at = |x: f32, y: f32| egui::pos2(b.left() + x * b.width(), b.top() + y * b.height());
    let gold = Color32::from_rgb(214, 170, 72);
    let contour = [at(0.0, 0.55), at(0.3, 0.55), at(0.42, 0.95), at(0.58, 0.95), at(0.7, 0.55), at(1.0, 0.55)];
    p.rect_filled(egui::Rect::from_min_max(at(0.0, 0.1), at(1.0, 1.0)), 2.0, Color32::from_rgb(120, 84, 60));
    let mut poly = contour.to_vec();
    poly.push(at(1.0, 1.0));
    poly.push(at(0.0, 1.0));
    p.add(egui::Shape::Path(egui::epaint::PathShape { points: poly, closed: true, fill: gold, stroke: egui::epaint::PathStroke::NONE }));
    let line = egui::Stroke::new(1.3f32, acc);
    match st {
        FinStrategy::Konturparallel => {
            for k in 1..=2 {
                let o = -0.17 * k as f32;
                let pts: Vec<egui::Pos2> = [(0.0, 0.55), (0.3, 0.55), (0.42, 0.95), (0.58, 0.95), (0.7, 0.55), (1.0, 0.55)].iter().map(|&(x, y)| at(x, (y + o).max(0.15))).collect();
                p.add(egui::Shape::line(pts, egui::Stroke::new(1.0f32, acc.gamma_multiply(0.7))));
            }
        }
        FinStrategy::Achsparallel => {
            for y in [0.35f32, 0.55, 0.75] {
                let (x0, x1) = if y > 0.56 { (0.33 + (y - 0.55) * 0.3, 0.67 - (y - 0.55) * 0.3) } else { (0.02, 0.98) };
                p.line_segment([at(x0, y), at(x1, y)], egui::Stroke::new(1.0f32, acc.gamma_multiply(0.7)));
            }
        }
        FinStrategy::NurKontur => {}
    }
    p.add(egui::Shape::line(contour.to_vec(), line));
    p.text(egui::pos2(r.center().x, r.bottom() - 13.0), egui::Align2::CENTER_CENTER, st.label().replace("Stufen parallel zur ", "parallel "), egui::FontId::proportional(12.0), if sel { Color32::WHITE } else { Color32::from_gray(190) });
    resp
}


/// Prüfblatt: alle Platten des Katalogs mit Halter (nur zum Testen: CHIPLY_PRUEFBLATT=1 oder 2)
pub fn tool_sheet(ctx: &egui::Context, page: usize) {
    egui::CentralPanel::default().show(ctx, |ui| {
        let (resp, p) = ui.allocate_painter(ui.available_size(), Sense::hover());
        let r = resp.rect;
        let mut list: Vec<LTool> = Vec::new();
        for (_, code, kind, holder, _) in crate::lathe::ISO_CATALOG {
            let mut t = LTool { kind: *kind, ..Default::default() };
            let _ = t.apply_insert_code(code.trim_end_matches(" innen"));
            t.kind = *kind;
            let _ = t.apply_holder_code(holder);
            t.kind = *kind;
            t.name = format!("{} {}", code, holder);
            list.push(t);
        }
        for t in default_tools() {
            list.push(t);
        }
        let (nc, nr) = (7, 4);
        let (w, h) = (r.width() / nc as f32, r.height() / nr as f32);
        for (k, t) in list.iter().skip((page - 1) * nc * nr).take(nc * nr).enumerate() {
            let cell = Rect::from_min_size(r.min + Vec2::new((k % nc) as f32 * w, (k / nc) as f32 * h), Vec2::new(w, h)).shrink(3.0);
            p.rect_filled(cell, 4.0, Color32::from_rgb(26, 28, 33));
            let o = cell.center_top() + Vec2::new(-20.0, 40.0);
            let sc = 3.0f32;
            // Werkstück: Welle mit Schulter bzw. Bohrung, Werkzeug vorne (unten)
            let inner = matches!(t.kind, LToolKind::Innen | LToolKind::GewindeInnen);
            let q = p.with_clip_rect(cell);
            let o = if inner { cell.center() + Vec2::new(-30.0, 40.0) } else { o };
            let wk = Color32::from_rgb(120, 96, 48);
            if t.kind == LToolKind::Bohrer {
                q.rect_filled(Rect::from_min_max(Pos2::new(cell.left(), o.y - 40.0), Pos2::new(o.x, o.y + 40.0)), 0.0, wk);
            } else if inner {
                q.rect_filled(Rect::from_min_max(Pos2::new(cell.left(), o.y), Pos2::new(cell.right(), o.y + 14.0)), 0.0, wk);
            } else {
                q.rect_filled(Rect::from_min_max(Pos2::new(cell.left(), o.y - 30.0), Pos2::new(cell.right(), o.y)), 0.0, wk);
            }
            paint_tool(&q, |a: P| Pos2::new(o.x + a.x as f32 * sc, o.y + a.y as f32 * sc), t, 1.0);
            q.circle_filled(o, 2.5, Color32::RED);
            p.text(cell.left_bottom() + Vec2::new(4.0, -3.0), egui::Align2::LEFT_BOTTOM, &t.name, egui::FontId::proportional(11.0), Color32::WHITE);
        }
    });
}
