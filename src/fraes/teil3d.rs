//! Fenster „3D-Teil“: STEP oder STL drehen, eine ebene Fläche anklicken, ihr Umriss wird die Zeichnung.

use crate::gl3d::{rgba, MeshData};
use crate::simkit::FERTIG3;
use crate::step::koerper::{dxf, Ablage, Koerper};
use crate::uikit::{komma, LINE, MUTED};
use crate::view3d::{Cam3, BG3};
use egui::{Color32, Pos2, Rect, RichText, Sense, Vec2};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Instant;

pub struct Teil3d {
    pub pfad: PathBuf,
    rx: Option<Receiver<Result<Koerper, String>>>,
    k: Koerper,
    pub fehler: Option<String>,
    netz: Arc<MeshData>,
    /// Fläche unter der Maus mit ihrem hervorgehobenen Netz
    maus: Option<(usize, Arc<MeshData>)>,
    wahl: Option<usize>,
    viertel: i32,
    tiefer: bool,
    lage: Option<Ablage>,
    cam: Cam3,
    /// Kamerafahrt nach der Wahl: Beginn, Startwinkel
    fahrt: Option<(Instant, f64, f64)>,
}

pub enum Ergebnis {
    Offen,
    Zu,
    /// DXF-Text in die Zeichnung übernehmen
    Nehmen(String),
}

impl Teil3d {
    pub fn neu(pfad: PathBuf) -> Self {
        let (tx, rx) = channel();
        let p = pfad.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| Koerper::aus_datei(&p)).unwrap_or_else(|_| Err("Die Datei ließ sich nicht auswerten.".into()));
            let _ = tx.send(r);
        });
        Teil3d {
            pfad,
            rx: Some(rx),
            k: Koerper::default(),
            fehler: None,
            netz: Arc::default(),
            maus: None,
            wahl: None,
            viertel: 0,
            tiefer: false,
            lage: None,
            cam: Cam3 { yaw: -0.6, elev: 0.65, ..Cam3::default() },
            fahrt: None,
        }
    }

    fn ort(&self, p: [f64; 3]) -> [f64; 3] {
        self.lage.map_or(p, |l| l.punkt(p))
    }

    fn flaeche(&self, m: &mut MeshData, i: usize, c: Color32) {
        let f = &self.k.flaechen[i];
        let col = rgba(c);
        for (p, n) in &f.tris {
            let v = [0, 1, 2].map(|k| m.vertex(self.ort(p[k]), self.lage.map_or(n[k], |l| l.richtung(n[k])), col));
            m.tri(v[0], v[1], v[2]);
        }
        for w in f.kanten.iter().flat_map(|k| k.windows(2)) {
            m.edge(self.ort(w[0]), self.ort(w[1]), col);
        }
    }

    fn baue(&mut self) {
        let mut m = MeshData::default();
        for i in 0..self.k.flaechen.len() {
            self.flaeche(&mut m, i, if self.wahl == Some(i) { crate::theme::accent() } else { FERTIG3 });
        }
        self.netz = Arc::new(m);
        self.maus = None;
    }

    fn einpassen(&mut self, rect: Rect) {
        let (a, b) = self.k.grenzen();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for i in 0..8 {
            let p = self.ort([0, 1, 2].map(|k| if i >> k & 1 == 0 { a[k] } else { b[k] }));
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        self.cam.fit(lo, hi, rect);
    }

    /// vorderste Fläche unter dem Mauszeiger
    fn treffer(&self, rect: Rect, m: Pos2) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        let cen = rect.center() + self.cam.pan;
        let q = [(m.x - cen.x) as f64 / self.cam.s, -(m.y - cen.y) as f64 / self.cam.s];
        for (i, f) in self.k.flaechen.iter().enumerate() {
            for (p, _) in &f.tris {
                let [a, b, c] = p.map(|p| self.cam.view(self.ort(p)));
                let kr = |p: [f64; 3], r: [f64; 3]| (r[0] - p[0]) * (q[1] - p[1]) - (r[1] - p[1]) * (q[0] - p[0]);
                let (x, y, z) = (kr(b, c), kr(c, a), kr(a, b));
                let s = x + y + z;
                if s.abs() < 1e-12 || !((x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)) {
                    continue;
                }
                let t = (x * a[2] + y * b[2] + z * c[2]) / s;
                if best.map_or(true, |b| t < b.0) {
                    best = Some((t, i));
                }
            }
        }
        best.map(|b| b.1)
    }

    pub fn waehle(&mut self, i: usize) {
        if self.wahl != Some(i) {
            self.viertel = 0;
        }
        self.wahl = Some(i);
        self.lage = self.k.ablage(i, self.viertel);
        self.baue();
        self.cam.yaw = -0.5;
        self.cam.elev = 0.8;
        self.cam.fitted = false;
        self.fahrt = Some((Instant::now(), self.cam.yaw, self.cam.elev));
    }

    fn zeichnung(&self) -> Option<String> {
        Some(dxf(&self.k.zeichnung(self.wahl?, self.lage.as_ref()?, self.tiefer)))
    }

    pub fn zeigen(&mut self, ctx: &egui::Context) -> Ergebnis {
        if let Some(r) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.rx = None;
            match r {
                Ok(k) => {
                    self.k = k;
                    self.baue();
                    if let Some(i) = std::env::var("CHIPLY_FLAECHE").ok().and_then(|v| v.parse().ok()) {
                        self.waehle(i); // nur für Bildschirmfotos
                    }
                }
                Err(e) => self.fehler = Some(e),
            }
        }
        if self.rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let mut erg = Ergebnis::Offen;
        let mut offen = true;
        let voll = ctx.screen_rect();
        // Hintergrund abdunkeln und sperren
        egui::Area::new(egui::Id::new("teil3d_bg")).order(egui::Order::Middle).fixed_pos(voll.min).show(ctx, |ui| {
            let r = ui.allocate_rect(voll, Sense::click_and_drag()).rect;
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(130));
        });
        let size = Vec2::new((voll.width() - 120.0).clamp(420.0, 1100.0), (voll.height() - 130.0).clamp(320.0, 760.0));
        let name = self.pfad.file_name().unwrap_or_default().to_string_lossy().to_string();
        let w = egui::Window::new(format!("3D-Teil in Zeichnung umwandeln – {name}")).id(egui::Id::new("teil3d")).order(egui::Order::Foreground).open(&mut offen).collapsible(false).resizable(false).fixed_size(size).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO);
        w.show(ctx, |ui| {
            let schritt = if self.wahl.is_some() { "2. So wird das Teil gefräst: Die blaue Fläche liegt oben. Andere Fläche anklicken geht auch." } else { "1. Klicke die ebene Fläche an, die beim Fräsen oben liegen soll." };
            ui.label(RichText::new(schritt.replace("blaue ", "farbige ")).size(14.5).strong());
            ui.add_space(4.0);
            let (resp, painter) = ui.allocate_painter(Vec2::new(ui.available_width(), size.y - 128.0), Sense::click_and_drag());
            self.bild(ui, &resp, &painter);
            ui.add_space(6.0);
            for h in &self.k.hinweise {
                ui.label(RichText::new(h).size(12.0).color(Color32::from_rgb(230, 180, 60)));
            }
            ui.horizontal(|ui| {
                let da = self.wahl.is_some();
                if ui.add_enabled(da, egui::Button::new("90° drehen")).on_hover_text("Zeichnung um eine Vierteldrehung weiterdrehen").clicked() {
                    self.viertel += 1;
                    self.lage = self.wahl.and_then(|i| self.k.ablage(i, self.viertel));
                    self.baue();
                    self.cam.fitted = false;
                }
                ui.add_enabled(da, egui::Checkbox::new(&mut self.tiefer, "Taschen und Absätze darunter mitnehmen")).on_hover_text("Nimmt auch die Ränder tiefer liegender, paralleler Flächen mit, zum Beispiel eine Bohrung im Taschenboden. Die Tiefe stellst du danach bei der Bearbeitung ein.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = egui::Button::new(RichText::new("In Fräsen übernehmen").strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent());
                    if ui.add_enabled(da, b).clicked() {
                        if let Some(d) = self.zeichnung() {
                            erg = Ergebnis::Nehmen(d);
                        }
                    }
                    if ui.add_enabled(da, egui::Button::new("DXF speichern…")).clicked() {
                        let stem = self.pfad.file_stem().unwrap_or_default().to_string_lossy();
                        let mut dl = rfd::FileDialog::new().add_filter("DXF", &["dxf"]).set_file_name(format!("{stem}.dxf"));
                        if let Some(d) = self.pfad.parent() {
                            dl = dl.set_directory(d);
                        }
                        if let (Some(p), Some(d)) = (dl.save_file(), self.zeichnung()) {
                            self.fehler = std::fs::write(&p, d).err().map(|e| format!("DXF konnte nicht gespeichert werden: {e}"));
                        }
                    }
                });
            });
        });
        if !offen || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            erg = Ergebnis::Zu;
        }
        erg
    }

    fn bild(&mut self, ui: &mut egui::Ui, resp: &egui::Response, painter: &egui::Painter) {
        let rect = resp.rect;
        // wie die 3D-Ansicht im CAM: bleibt auch im hellen Modus dunkel
        crate::theme::protect(rect);
        painter.rect_filled(rect, 6.0, BG3);
        let text = |t: &str, c: Color32| {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(17.0), c);
        };
        if let Some(e) = &self.fehler {
            text(e, Color32::from_rgb(255, 140, 120));
            return;
        }
        if self.rx.is_some() {
            text("Teil wird geladen …", Color32::from_gray(190));
            return;
        }
        if !self.cam.fitted {
            self.einpassen(rect);
        }
        if resp.dragged() || ui.input(|i| i.smooth_scroll_delta.y != 0.0) && resp.hovered() {
            self.fahrt = None;
        }
        if let Some((t0, y0, e0)) = self.fahrt {
            // sanft in die Draufsicht drehen
            let t = (t0.elapsed().as_secs_f64() / 0.6).min(1.0);
            let f = t * t * (3.0 - 2.0 * t);
            self.cam.yaw = y0 * (1.0 - f);
            self.cam.elev = e0 + (std::f64::consts::FRAC_PI_2 - e0) * f;
            if t >= 1.0 {
                self.fahrt = None;
            }
            ui.ctx().request_repaint();
        }
        self.cam.input(ui, resp, true);
        let hit = resp.hover_pos().filter(|_| !resp.dragged() && self.fahrt.is_none()).and_then(|m| self.treffer(rect, m));
        let eben = hit.filter(|&i| self.k.flaechen[i].ist_eben());
        let mark = eben.filter(|i| self.wahl != Some(*i));
        if self.maus.as_ref().map(|m| m.0) != mark {
            self.maus = mark.map(|i| {
                let a = crate::theme::accent();
                let mix = |x: u8, y: u8| ((x as u16 + y as u16) / 2) as u8;
                let mut m = MeshData::default();
                self.flaeche(&mut m, i, Color32::from_rgb(mix(a.r(), FERTIG3.r()), mix(a.g(), FERTIG3.g()), mix(a.b(), FERTIG3.b())));
                (i, Arc::new(m))
            });
        }
        if hit.is_some() {
            ui.ctx().set_cursor_icon(if eben.is_some() { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed });
        }
        let mut ms = vec![self.netz.clone()];
        ms.extend(self.maus.iter().map(|m| m.1.clone()));
        crate::gl3d::paint(painter, rect, &self.cam, ms);
        if hit.is_some() && eben.is_none() {
            painter.text(rect.center_bottom() - Vec2::new(0.0, 30.0), egui::Align2::CENTER_BOTTOM, "Diese Fläche ist gekrümmt – bitte eine ebene Fläche wählen", egui::FontId::proportional(13.0), Color32::from_gray(200));
        }
        let (lo, hi) = self.k.grenzen();
        let mut txt = "Links drehen · rechts verschieben · Rad zoomen".to_string();
        if lo[0].is_finite() {
            let (mut a, mut b) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            if self.wahl.is_some() {
                for p in self.k.flaechen.iter().flat_map(|f| f.kanten.iter().flatten()) {
                    let p = self.ort(*p);
                    for k in 0..3 {
                        a[k] = a[k].min(p[k]);
                        b[k] = b[k].max(p[k]);
                    }
                }
            } else {
                (a, b) = (lo, hi);
            }
            txt = format!("{} × {} × {} mm   ·   {}", komma(b[0] - a[0], 1), komma(b[1] - a[1], 1), komma(b[2] - a[2], 1), txt);
        }
        painter.text(rect.left_bottom() + Vec2::new(12.0, -10.0), egui::Align2::LEFT_BOTTOM, txt, egui::FontId::proportional(12.5), MUTED);
        painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0f32, LINE), egui::StrokeKind::Inside);
        if resp.clicked() {
            if let Some(i) = eben {
                self.waehle(i);
            }
        }
    }
}
