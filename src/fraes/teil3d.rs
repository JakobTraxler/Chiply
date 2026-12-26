//! Fenster „3D-Teil“: STEP oder STL drehen, eine ebene Fläche anklicken, ihr Umriss wird die Zeichnung.

use crate::gl3d::{rgba, MeshData};
use crate::simkit::FERTIG3;
use super::auto::{self, Loch, Wunsch};
use super::geom::P;
use super::model::{Rohteil, Settings, Tool};
use crate::step::koerper::{an_null, dxf, Ablage, Hoehen, Koerper, Teil};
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
    k: Arc<Koerper>,
    pub fehler: Option<String>,
    netz: Arc<MeshData>,
    /// Fläche unter der Maus mit ihrem hervorgehobenen Netz
    maus: Option<(usize, Arc<MeshData>)>,
    wahl: Option<usize>,
    viertel: i32,
    /// die gewählte Fläche liegt unten auf dem Tisch
    unten: bool,
    tiefer: bool,
    lage: Option<Ablage>,
    cam: Cam3,
    /// Linien, die in die Zeichnung kommen, an ihrem Platz im Teil
    linien: Vec<Vec<[f64; 3]>>,
    /// zur vorhandenen Zeichnung dazu statt sie zu ersetzen
    pub dazu: bool,
    /// so viele Dateien kommen danach noch
    pub rest: usize,
    /// Kamerafahrt nach der Wahl: Beginn, Startwinkel
    fahrt: Option<(Instant, f64, f64)>,
    /// „G-Code automatisch“: Rohteil und Wünsche
    auto: Option<AutoUi>,
}

pub enum Ergebnis {
    Offen,
    Zu,
    /// DXF-Text in die Zeichnung übernehmen
    Nehmen(String, Option<(u64, [f64; 2])>),
    /// fertige Konturen und Bearbeitungen
    Fertig(Box<auto::Ergebnis>, Rohteil),
    /// anderes 3D-Teil wählen (G-Code automatisch)
    Anderes,
}

/// Angaben für „G-Code automatisch“
struct AutoUi {
    /// eingezeichnetes Rohteil (Maße vorausgefüllt)
    vorgabe: Option<Rohteil>,
    rohteil: Rohteil,
    /// Benutzer hat die Maße geändert
    fest: bool,
    durch: f64,
    planen: bool,
    stege: bool,
    fasen: bool,
    /// 3D-Bahnen für schräge und gewölbte Flächen
    flaechen: bool,
    /// Lochgrößen: Ø, Anzahl, möglicher Gewindename, gewünscht
    loecher: Vec<(f64, usize, Option<&'static str>, bool)>,
    groesse: [f64; 3],
    tools: Vec<Tool>,
    settings: Settings,
    lauf: Option<Receiver<Result<auto::Ergebnis, String>>>,
    fehler: Option<String>,
    /// die vorhandene Zeichnung wird ersetzt
    ersetzt: bool,
}

impl Teil3d {
    /// Fenster für „G-Code automatisch“ einrichten
    pub fn auto_modus(&mut self, vorgabe: Option<Rohteil>, tools: Vec<Tool>, settings: Settings, ersetzt: bool) {
        let r = vorgabe.clone().unwrap_or(Rohteil { rund: false, c: P::new(0.0, 0.0), w: 0.0, h: 0.0, z: 0.0 });
        self.auto = Some(AutoUi { fest: vorgabe.is_some(), vorgabe, rohteil: r, durch: 0.3, planen: true, stege: true, fasen: true, flaechen: true, loecher: Vec::new(), groesse: [0.0; 3], tools, settings, lauf: None, fehler: None, ersetzt });
        self.fehler = None;
        if self.rx.is_none() {
            self.auto_vorbereiten();
        }
    }
    pub fn auto_aus(&mut self) {
        self.auto = None;
    }

    /// Oberseite vorschlagen, Löcher suchen, Rohteil vorausfüllen
    fn auto_vorbereiten(&mut self) {
        if self.wahl.is_none() {
            match self.k.beste_lage() {
                Some((i, u)) => {
                    self.unten = u;
                    self.tiefer = !u; // ohne ebene Oberseite genügt der Umriss
                    self.waehle(i)
                }
                None => return,
            }
        }
        self.auto_lage();
    }

    fn auto_lage(&mut self) {
        let (Some(a), Some(ab)) = (self.auto.as_mut(), self.lage.as_ref()) else { return };
        let l = self.k.liegend(ab);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in l.tris.iter().flatten() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        a.groesse = [hi[0] - lo[0], hi[1] - lo[1], l.dicke];
        let loch: Vec<Loch> = auto::loecher(&l, &Hoehen::neu(&l));
        let alt = std::mem::take(&mut a.loecher);
        a.loecher = auto::gewinde_vorschlaege(&loch).into_iter().map(|(d, n, g)| (d, n, g, alt.iter().any(|x| x.3 && (x.0 - d).abs() < 0.03))).collect();
        if !a.fest {
            let rund = |v: f64| ((v + 26.0) / 5.0).ceil() * 5.0;
            let (w, h) = (rund(a.groesse[0]), rund(a.groesse[1]));
            a.rohteil = Rohteil { rund: false, c: P::new(w / 2.0, h / 2.0), w, h, z: (a.groesse[2] * 100.0).round() / 100.0 };
        } else if a.rohteil.z <= 0.0 {
            a.rohteil.z = (a.groesse[2] * 100.0).round() / 100.0;
        }
    }

    fn auto_start(&mut self) {
        let (Some(a), Some(ab)) = (self.auto.as_mut(), self.lage) else { return };
        let w = Wunsch { rohteil: a.rohteil.clone(), durch: a.durch, planen: a.planen, stege: a.stege, fasen: a.fasen, gewinde: a.loecher.iter().filter(|l| l.3).map(|l| l.0).collect(), lage_fest: false, ohne_aussen: false, flaechen: a.flaechen };
        let (k, tools, set) = (self.k.clone(), a.tools.clone(), a.settings.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| auto::planen(&k, &ab, &tools, &set, &w))).unwrap_or_else(|_| Err("Dieses Teil ließ sich nicht automatisch auswerten.".into()));
            let _ = tx.send(r);
        });
        a.fehler = None;
        a.lauf = Some(rx);
    }

    fn auto_spalte(&mut self, ui: &mut egui::Ui) -> Option<Ergebnis> {
        let bereit = self.wahl.is_some() && self.rx.is_none();
        let a = self.auto.as_mut()?;
        let mut erg = None;
        let mut start = false;
        let kopf = |ui: &mut egui::Ui, t: &str| {
            ui.add_space(8.0);
            ui.label(RichText::new(t).strong().size(14.0));
            ui.add_space(2.0);
        };
        kopf(ui, "Rohteil");
        if a.vorgabe.is_some() {
            ui.label(RichText::new("Maße aus dem eingezeichneten Rohteil").size(12.0).color(MUTED));
        }
        egui::Grid::new("autoroh").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            let mm = |ui: &mut egui::Ui, v: &mut f64| ui.add(crate::uikit::dvk(v).speed(0.2).range(0.1..=5000.0).max_decimals(2).suffix(" mm")).changed();
            let r = &mut a.rohteil;
            let (x0, y0) = (r.c.x - r.w / 2.0, r.c.y - r.h / 2.0);
            let mut neu = false;
            if r.rund {
                ui.label("Durchmesser");
                neu |= mm(ui, &mut r.w);
                r.h = r.w;
                ui.end_row();
            } else {
                ui.label("Länge (X)");
                neu |= mm(ui, &mut r.w);
                ui.end_row();
                ui.label("Breite (Y)");
                neu |= mm(ui, &mut r.h);
                ui.end_row();
            }
            ui.label("Dicke (Z)");
            neu |= mm(ui, &mut r.z);
            ui.end_row();
            // solange das Teil noch lädt, sind die Felder leer – das ist keine Eingabe
            if neu && a.groesse[2] > 0.0 {
                // vordere linke Ecke bleibt
                r.c = P::new(x0 + r.w / 2.0, y0 + r.h / 2.0);
                a.fest = true;
            }
        });
        ui.label(RichText::new(format!("Teil: {} × {} × {} mm", komma(a.groesse[0], 1), komma(a.groesse[1], 1), komma(a.groesse[2], 2))).size(12.0).color(MUTED));
        if a.groesse[2] > 0.0 && a.rohteil.z > a.groesse[2] + 0.01 {
            ui.checkbox(&mut a.planen, "Oberseite auf Maß planen").on_hover_text("Das Rohteil ist dicker als das Teil. Ohne Planen bleibt unten Material stehen.");
        }
        kopf(ui, "Löcher");
        if a.loecher.is_empty() {
            ui.label(RichText::new("keine runden Löcher").size(12.5).color(MUTED));
        }
        for (d, n, g, an) in a.loecher.iter_mut() {
            ui.horizontal(|ui| {
                ui.label(format!("{} × Ø{}", n, komma(*d, 2)));
                if let Some(g) = g {
                    ui.checkbox(an, format!("Gewinde {g}")).on_hover_text("Im 3D-Modell stehen Gewinde meist nur als Kernloch. Hier ankreuzen, wenn eines gefräst werden soll.");
                }
            });
        }
        kopf(ui, "Einstellungen");
        ui.checkbox(&mut a.fasen, "Fasen fräsen");
        ui.checkbox(&mut a.flaechen, "3D-Flächen fräsen").on_hover_text("Rundungen, Schrägen und Freiformen mit einem Schaftfräser schruppen und mit einem Kugelfräser schlichten. Nur dort, wo die übrigen Bearbeitungen etwas stehen lassen.");
        ui.checkbox(&mut a.stege, "Haltestege").on_hover_text("Halten das Teil und ausgeschnittene Stücke bis zum Schluss fest");
        ui.horizontal(|ui| {
            ui.label("Durchbrüche tiefer um");
            ui.add(crate::uikit::dvk(&mut a.durch).speed(0.02).range(0.0..=5.0).max_decimals(2).suffix(" mm")).on_hover_text("So weit fährt der Fräser unter die Unterkante. Opferplatte unterlegen!");
        });
        ui.add_space(12.0);
        let laeuft = a.lauf.is_some();
        ui.horizontal(|ui| {
            let b = egui::Button::new(RichText::new("G-Code erzeugen").strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent());
            start = ui.add_enabled(bereit && !laeuft, b).clicked();
            if laeuft {
                ui.spinner();
                ui.label("rechnet …");
            } else if ui.button("Anderes Teil …").clicked() {
                erg = Some(Ergebnis::Anderes);
            }
        });
        if let Some(f) = &a.fehler {
            ui.label(RichText::new(f).color(Color32::from_rgb(255, 140, 120)));
        }
        ui.add_space(6.0);
        let t = if a.ersetzt { "Die jetzige Zeichnung und ihre Bearbeitungen werden ersetzt (Strg+Z holt sie zurück). " } else { "" };
        ui.label(RichText::new(format!("{t}Werkzeuge kommen aus deiner Werkzeugliste. Danach ist alles normal änderbar.")).size(12.0).color(MUTED));
        if let Some(rx) = &a.lauf {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
            match rx.try_recv() {
                Ok(r) => {
                    a.lauf = None;
                    match r {
                        Ok(e) => erg = Some(Ergebnis::Fertig(Box::new(e), a.rohteil.clone())),
                        Err(e) => a.fehler = Some(e),
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    a.lauf = None;
                    a.fehler = Some("Die Berechnung ist abgebrochen.".into());
                }
                _ => {}
            }
        }
        if start || (std::env::var_os("CHIPLY_AUTO").is_some() && bereit && !laeuft && erg.is_none() && self.auto.as_ref().map_or(false, |a| a.fehler.is_none())) {
            self.auto_start();
        }
        erg
    }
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
            k: Arc::default(),
            fehler: None,
            netz: Arc::default(),
            maus: None,
            wahl: None,
            viertel: 0,
            unten: false,
            tiefer: true,
            linien: Vec::new(),
            dazu: false,
            rest: 0,
            lage: None,
            cam: Cam3 { yaw: -0.6, elev: 0.65, ..Cam3::default() },
            fahrt: None,
            auto: None,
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
        self.linien_neu();
    }

    fn linien_neu(&mut self) {
        self.linien.clear();
        if self.auto.is_some() {
            return;
        }
        let (Some(i), Some(ab)) = (self.wahl, self.lage.as_ref()) else { return };
        for (t, z) in self.k.zeichnung_z(i, ab, self.tiefer) {
            let kreis = |c: crate::geom::P, r: f64, a: f64, w: f64| (0..=48).map(|k| a + w * k as f64 / 48.0).map(|t| [c.x + r * t.cos(), c.y + r * t.sin(), z]).collect::<Vec<_>>();
            self.linien.push(match t {
                Teil::Linie(p, q) => vec![[p.x, p.y, z], [q.x, q.y, z]],
                Teil::Kreis(c, r) => kreis(c, r, 0.0, std::f64::consts::TAU),
                Teil::Bogen(c, r, a, b) => kreis(c, r, a, (b - a).rem_euclid(std::f64::consts::TAU)),
                Teil::Zug(p) => p.iter().map(|p| [p.x, p.y, z]).collect(),
            });
        }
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
        self.lage = self.k.ablage_seite(i, self.viertel, self.unten);
        self.baue();
        self.auto_lage();
        self.cam.yaw = -0.5;
        self.cam.elev = 0.8;
        self.cam.fitted = false;
        self.fahrt = Some((Instant::now(), self.cam.yaw, self.cam.elev));
    }

    fn zeichnung(&self) -> Option<String> {
        let mut t = self.k.zeichnung(self.wahl?, self.lage.as_ref()?, self.tiefer);
        an_null(&mut t);
        Some(dxf(&t))
    }

    pub fn zeigen(&mut self, ctx: &egui::Context) -> Ergebnis {
        if let Some(r) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.rx = None;
            match r {
                Ok(k) => {
                    self.k = Arc::new(k);
                    self.baue();
                    if self.auto.is_some() {
                        self.auto_vorbereiten();
                    } else if let Some((i, u)) = self.k.beste_lage() {
                        self.unten = u;
                    self.tiefer = !u; // ohne ebene Oberseite genügt der Umriss
                        self.waehle(i); // Vorschlag, eine andere Fläche geht genauso
                    }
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
        let w = egui::Window::new(format!("{} – {name}", if self.auto.is_some() { "G-Code automatisch" } else { "3D-Teil in Zeichnung umwandeln" })).id(egui::Id::new("teil3d")).order(egui::Order::Foreground).open(&mut offen).collapsible(false).resizable(false).fixed_size(size).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO);
        w.show(ctx, |ui| {
            let mut unten = self.unten;
            let schritt = if self.wahl.is_some() { "Die blaue Fläche liegt beim Fräsen oben. Passt das nicht, eine andere ebene Fläche anklicken." } else { "Klicke die ebene Fläche an, die beim Fräsen oben liegen soll." };
            let schritt = if self.auto.is_some() { "Die farbige Fläche liegt beim Fräsen oben. Passt das nicht, eine andere ebene Fläche anklicken." } else { schritt };
            let schritt = if self.unten { "Die farbige Fläche liegt beim Fräsen unten auf dem Tisch. Passt das nicht, eine andere ebene Fläche anklicken." } else { schritt };
            ui.horizontal(|ui| {
                ui.label(RichText::new(schritt.replace("blaue ", "farbige ")).size(14.5).strong());
                if self.wahl.is_some() {
                    ui.checkbox(&mut unten, "liegt unten").on_hover_text("Die gewählte Fläche ist die Auflage. Praktisch bei Reliefs und Kuppeln, die oben keine ebene Fläche haben.");
                }
            });
            if unten != self.unten {
                self.unten = unten;
                self.tiefer = !unten;
                if let Some(i) = self.wahl {
                    self.waehle(i);
                }
            }
            if self.rest > 0 {
                ui.label(RichText::new(format!("Danach {} noch {} {}.", if self.rest == 1 { "kommt" } else { "kommen" }, self.rest, if self.rest == 1 { "Datei" } else { "Dateien" })).size(12.5).color(MUTED));
            }
            ui.add_space(4.0);
            if self.auto.is_some() {
                ui.horizontal_top(|ui| {
                    let (resp, painter) = ui.allocate_painter(Vec2::new(ui.available_width() - 300.0, size.y - 96.0), Sense::click_and_drag());
                    self.bild(ui, &resp, &painter);
                    ui.vertical(|ui| {
                        ui.set_width(285.0);
                        egui::ScrollArea::vertical().id_salt("autosp").max_height(size.y - 100.0).show(ui, |ui| {
                            if let Some(e) = self.auto_spalte(ui) {
                                erg = e;
                            }
                        });
                    });
                });
                return;
            }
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
                    self.lage = self.wahl.and_then(|i| self.k.ablage_seite(i, self.viertel, self.unten));
                    self.baue();
                    self.cam.fitted = false;
                }
                if ui.add_enabled(da, egui::Checkbox::new(&mut self.tiefer, "Linien auf allen Ebenen")).on_hover_text("Nimmt auch die Linien mit, die höher oder tiefer liegen als die gewählte Fläche: Taschenböden, Absätze, Bohrungen im Taschenboden, Ränder von Fasen und Senkungen. Ausgeschaltet kommt nur der Umriss der gewählten Fläche mit. Die Tiefe stellst du danach bei der Bearbeitung ein.").changed() {
                    self.linien_neu();
                }
                if da {
                    ui.label(RichText::new("Orange Linien kommen in die Zeichnung").size(12.5).color(MUTED));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = egui::Button::new(RichText::new(if self.dazu { "Zur Zeichnung dazu" } else { "In Fräsen übernehmen" }).strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent());
                    if ui.add_enabled(da, b).clicked() {
                        if let Some(d) = self.zeichnung() {
                            // das Netz kommt mit: so lassen sich danach auch 3D-Flächen fräsen
                            let netz = self.lage.as_ref().map(|ab| self.k.liegend(ab)).filter(|l| !l.tris.is_empty()).map(|l| {
                                let lo = l.tris.iter().flatten().fold([f64::INFINITY; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
                                (super::relief::merken(&l.tris), lo)
                            });
                            erg = Ergebnis::Nehmen(d, netz);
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
        self.cam.input(ui, resp);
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
        let mitte = rect.center() + self.cam.pan;
        for l in &self.linien {
            let pts: Vec<Pos2> = l.iter().map(|p| self.cam.view(*p)).map(|q| Pos2::new(mitte.x + (q[0] * self.cam.s) as f32, mitte.y - (q[1] * self.cam.s) as f32)).collect();
            painter.with_clip_rect(rect).add(egui::Shape::line(pts, egui::Stroke::new(2.2f32, Color32::from_rgb(255, 140, 20))));
        }
        if hit.is_some() && eben.is_none() {
            painter.text(rect.center_bottom() - Vec2::new(0.0, 30.0), egui::Align2::CENTER_BOTTOM, "Diese Fläche ist gekrümmt – bitte eine ebene Fläche wählen", egui::FontId::proportional(13.0), Color32::from_gray(200));
        }
        let (lo, hi) = self.k.grenzen();
        let mut txt = crate::bedienung::hilfe();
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
