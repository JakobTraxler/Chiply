//! Maus-Bedienung der 3D-Ansicht: Tasten, Richtungen und Tempo sind einstellbar und gelten im ganzen Programm.

use eframe::egui::{self, PointerButton, RichText, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Taste {
    Links,
    Rechts,
    /// Mausrad gedrückt
    Mitte,
    ShiftMitte,
    StrgMitte,
    ShiftRechts,
    ShiftLinks,
}

impl Taste {
    pub const ALL: [Taste; 7] = [Taste::Links, Taste::Rechts, Taste::Mitte, Taste::ShiftLinks, Taste::ShiftRechts, Taste::ShiftMitte, Taste::StrgMitte];
    pub fn name(self) -> &'static str {
        match self {
            Taste::Links => "Linke Maustaste",
            Taste::Rechts => "Rechte Maustaste",
            Taste::Mitte => "Mausrad drücken",
            Taste::ShiftLinks => "Umschalt + links",
            Taste::ShiftRechts => "Umschalt + rechts",
            Taste::ShiftMitte => "Umschalt + Mausrad drücken",
            Taste::StrgMitte => "Strg + Mausrad drücken",
        }
    }
    fn knopf(self) -> PointerButton {
        match self {
            Taste::Links | Taste::ShiftLinks => PointerButton::Primary,
            Taste::Rechts | Taste::ShiftRechts => PointerButton::Secondary,
            _ => PointerButton::Middle,
        }
    }
    /// Umschalt, Strg
    fn dazu(self) -> (bool, bool) {
        (matches!(self, Taste::ShiftLinks | Taste::ShiftRechts | Taste::ShiftMitte), self == Taste::StrgMitte)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Maus {
    pub drehen: Taste,
    pub schieben: Taste,
    /// Richtung umkehren: Drehen links/rechts, Drehen oben/unten, Verschieben, Mausrad
    pub um_dreh_x: bool,
    pub um_dreh_y: bool,
    pub um_schieb: bool,
    pub um_rad: bool,
    /// Tempo in Prozent
    pub tempo_dreh: f64,
    pub tempo_rad: f64,
    /// zur Mausposition zoomen statt zur Bildmitte
    pub zur_maus: bool,
}

impl Default for Maus {
    fn default() -> Self {
        STANDARD
    }
}

const STANDARD: Maus = Maus { drehen: Taste::Links, schieben: Taste::Rechts, um_dreh_x: false, um_dreh_y: false, um_schieb: false, um_rad: false, tempo_dreh: 100.0, tempo_rad: 100.0, zur_maus: true };
static MAUS: RwLock<Maus> = RwLock::new(STANDARD);

/// Belegung wie in anderen Programmen
const VORLAGEN: [(&str, Taste, Taste); 4] = [("Chiply", Taste::Links, Taste::Rechts), ("Onshape", Taste::Rechts, Taste::Mitte), ("Fusion 360", Taste::ShiftMitte, Taste::Mitte), ("SolidWorks", Taste::Mitte, Taste::StrgMitte)];

pub fn maus() -> Maus {
    MAUS.read().map(|m| *m).unwrap_or(STANDARD)
}

fn datei() -> Option<std::path::PathBuf> {
    crate::app::config_path().map(|p| p.join("bedienung.json"))
}

pub fn load() {
    if let Some(m) = datei().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()) {
        if let Ok(mut x) = MAUS.write() {
            *x = m;
        }
    }
}

fn setzen(m: Maus) {
    if let Ok(mut x) = MAUS.write() {
        *x = m;
    }
    if let Some(p) = datei() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::to_string_pretty(&m).unwrap_or_default());
    }
}

fn zieht(ui: &egui::Ui, resp: &egui::Response, t: Taste, streng: bool) -> bool {
    if !resp.dragged_by(t.knopf()) {
        return false;
    }
    let (s, c) = ui.input(|i| (i.modifiers.shift, i.modifiers.command || i.modifiers.ctrl));
    !streng || (s, c) == t.dazu()
}

/// Diese Mausbewegung: (drehen: Gier- und Kippwinkel in rad, verschieben in Pixeln)
pub fn bewegung(ui: &egui::Ui, resp: &egui::Response) -> (Option<[f64; 2]>, Option<Vec2>) {
    let m = maus();
    // Zusatztasten nur prüfen, wenn beide Funktionen auf demselben Knopf liegen oder eine verlangt wird
    let gleich = m.drehen.knopf() == m.schieben.knopf();
    let streng = |t: Taste| gleich || t.dazu() != (false, false);
    let d = resp.drag_delta();
    if zieht(ui, resp, m.drehen, streng(m.drehen)) {
        let k = 0.01 * m.tempo_dreh / 100.0;
        // das Teil folgt der Maus
        let r = [d.x as f64 * if m.um_dreh_x { -k } else { k }, d.y as f64 * if m.um_dreh_y { -k } else { k }];
        return (Some(r), None);
    }
    // eine freie rechte oder mittlere Taste verschiebt immer mit
    let frei = [Taste::Rechts, Taste::Mitte].into_iter().any(|t| t.knopf() != m.drehen.knopf() && t.knopf() != m.schieben.knopf() && resp.dragged_by(t.knopf()));
    if zieht(ui, resp, m.schieben, streng(m.schieben)) || frei {
        return (None, Some(if m.um_schieb { -d } else { d }));
    }
    (None, None)
}

/// Zoomfaktor aus dem Mausrad (1 = nichts)
pub fn zoom(ui: &egui::Ui, resp: &egui::Response) -> f64 {
    let d = if resp.hovered() { ui.input(|i| i.smooth_scroll_delta.y) as f64 } else { 0.0 };
    let m = maus();
    (d * 0.0025 * m.tempo_rad / 100.0 * if m.um_rad { -1.0 } else { 1.0 }).exp()
}

/// Kurze Anleitung für Hinweise in der 3D-Ansicht
pub fn hilfe() -> String {
    let m = maus();
    format!("{} = drehen · {} = verschieben · Mausrad = zoomen", m.drehen.name(), m.schieben.name())
}

/// Reiter „Bedienung“ in den Einstellungen
pub fn ui(ui: &mut egui::Ui) {
    let alt = maus();
    let mut m = alt;
    ui.horizontal(|ui| {
        ui.label("Belegung wie in");
        for (n, d, s) in VORLAGEN {
            if ui.selectable_label(m.drehen == d && m.schieben == s, n).clicked() {
                m.drehen = d;
                m.schieben = s;
            }
        }
    });
    ui.add_space(8.0);
    egui::Grid::new("maus").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
        for (name, id, hier) in [("Drehen", "mdreh", true), ("Verschieben", "mschieb", false)] {
            ui.label(name);
            let vor = if hier { m.drehen } else { m.schieben };
            let mut t = vor;
            egui::ComboBox::from_id_salt(id).selected_text(t.name()).width(230.0).show_ui(ui, |ui| {
                for x in Taste::ALL {
                    ui.selectable_value(&mut t, x, x.name());
                }
            });
            // schon vergeben: die beiden tauschen
            if t != vor {
                if hier {
                    if t == m.schieben {
                        m.schieben = vor;
                    }
                    m.drehen = t;
                } else {
                    if t == m.drehen {
                        m.drehen = vor;
                    }
                    m.schieben = t;
                }
            }
            ui.end_row();
        }
        ui.label("Tempo beim Drehen");
        ui.add(egui::Slider::new(&mut m.tempo_dreh, 20.0..=300.0).suffix(" %").step_by(10.0));
        ui.end_row();
        ui.label("Tempo beim Zoomen");
        ui.add(egui::Slider::new(&mut m.tempo_rad, 20.0..=300.0).suffix(" %").step_by(10.0));
        ui.end_row();
        ui.label("Richtung umkehren");
        ui.vertical(|ui| {
            ui.checkbox(&mut m.um_dreh_x, "Drehen links/rechts");
            ui.checkbox(&mut m.um_dreh_y, "Drehen oben/unten");
            ui.checkbox(&mut m.um_schieb, "Verschieben");
            ui.checkbox(&mut m.um_rad, "Zoomen mit dem Mausrad");
        });
        ui.end_row();
        ui.label("Zoomen");
        ui.checkbox(&mut m.zur_maus, "zur Mausposition (sonst zur Bildmitte)");
        ui.end_row();
    });
    ui.add_space(6.0);
    ui.label(RichText::new("Zum Ausprobieren im Feld ziehen und am Mausrad drehen:").size(12.5).color(egui::Color32::from_gray(150)));
    probe(ui);
    ui.add_space(6.0);
    if ui.button("Auf Standard zurücksetzen").clicked() {
        m = STANDARD;
    }
    if m != alt {
        setzen(m);
    }
}

/// Kleiner Würfel zum Testen der Belegung
fn probe(ui: &mut egui::Ui) {
    let id = egui::Id::new("maus_probe");
    let mut cam: crate::view3d::Cam3 = ui.data(|d| d.get_temp(id)).unwrap_or(crate::view3d::Cam3 { s: 3.0, fitted: true, ..Default::default() });
    let (resp, painter) = ui.allocate_painter(Vec2::new(ui.available_width().min(460.0), 220.0), egui::Sense::click_and_drag());
    cam.input(ui, &resp);
    painter.rect_filled(resp.rect, 8.0, crate::view3d::BG3);
    let mut mesh = crate::gl3d::MeshData::default();
    let c = crate::gl3d::rgba(crate::simkit::ROH3);
    let (a, b, h) = (30.0, 18.0, 12.0);
    let k = |x: f64, y: f64, z: f64| [x * a, y * b, z * h];
    for (q, n) in [
        ([k(-1., -1., 1.), k(1., -1., 1.), k(1., 1., 1.), k(-1., 1., 1.)], [0., 0., 1.]),
        ([k(-1., 1., -1.), k(1., 1., -1.), k(1., -1., -1.), k(-1., -1., -1.)], [0., 0., -1.]),
        ([k(-1., -1., -1.), k(1., -1., -1.), k(1., -1., 1.), k(-1., -1., 1.)], [0., -1., 0.]),
        ([k(1., 1., -1.), k(-1., 1., -1.), k(-1., 1., 1.), k(1., 1., 1.)], [0., 1., 0.]),
        ([k(1., -1., -1.), k(1., 1., -1.), k(1., 1., 1.), k(1., -1., 1.)], [1., 0., 0.]),
        ([k(-1., 1., -1.), k(-1., -1., -1.), k(-1., -1., 1.), k(-1., 1., 1.)], [-1., 0., 0.]),
    ] {
        mesh.flat_quad(q, n, c);
        for i in 0..4 {
            mesh.edge(q[i], q[(i + 1) % 4], c);
        }
    }
    crate::gl3d::paint(&painter, resp.rect, &cam, vec![std::sync::Arc::new(mesh)]);
    ui.data_mut(|d| d.insert_temp(id, cam));
}
