//! Mehrere Dateien laden: Zeichnungen und 3D-Teile nebeneinander in ein Projekt holen.

use super::*;

/// wartende Dateien
#[derive(Default)]
pub struct Laden {
    /// noch zu laden (3D-Teile brauchen je ein Fenster)
    offen: std::collections::VecDeque<PathBuf>,
    /// Dateien, bei denen noch „dazu“ oder „ersetzen“ zu klären ist
    frage: Vec<PathBuf>,
    /// 3D-Teile dieser Runde: Nummer und Anzahl
    pub(super) dazu: bool,
    neu: BTreeSet<usize>,
    anzahl: usize,
    fehler: Vec<String>,
    /// Fenster, wenn sich gar nichts laden ließ
    meldung: Vec<String>,
}

fn endung(p: &std::path::Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn ist_bild(p: &std::path::Path) -> bool {
    crate::uikit::BILDER.contains(&endung(p).as_str())
}

impl App {
    /// Dateien aus dem Dialog oder hineingezogen
    pub(super) fn laden(&mut self, mut dateien: Vec<PathBuf>, dazu: Option<bool>) {
        // ein Projekt zuerst: es ersetzt alles, der Rest kommt dazu
        if let Some(i) = dateien.iter().position(|p| endung(p) == "fcam") {
            let p = dateien.remove(i);
            self.load_project(p);
            dateien.retain(|p| endung(p) != "fcam");
            return if dateien.is_empty() { () } else { self.laden(dateien, Some(true)) };
        }
        let (zeichnungen, andere): (Vec<_>, Vec<_>) = dateien.into_iter().partition(|p| matches!(endung(p).as_str(), "dxf" | "svg" | "step" | "stp" | "stl" | "heic") || ist_bild(p));
        for p in andere {
            self.open_path(p);
        }
        if zeichnungen.is_empty() {
            return;
        }
        self.mode = Mode::Cam;
        let leer = self.project.contours.is_empty();
        match dazu {
            None if !leer => self.lade.frage = zeichnungen,
            d => self.laden_start(zeichnungen, d.unwrap_or(false) && !leer),
        }
    }

    fn laden_start(&mut self, dateien: Vec<PathBuf>, dazu: bool) {
        self.teil3d = None;
        self.lade = Laden { offen: dateien.into(), dazu, ..Default::default() };
        self.laden_weiter();
    }

    /// nächste Datei; bei einem 3D-Teil wartet es auf das Fenster
    pub(super) fn laden_weiter(&mut self) {
        while let Some(p) = self.lade.offen.pop_front() {
            if matches!(endung(&p).as_str(), "step" | "stp" | "stl") {
                self.open_3d(p);
                if let Some(t) = self.teil3d.as_mut() {
                    t.dazu = self.lade.dazu;
                    t.rest = self.lade.offen.len();
                }
                return;
            }
            self.last_dir = p.parent().map(|p| p.to_path_buf());
            if ist_bild(&p) {
                self.bild = Some(Box::new(super::super::bildfenster::Bild::neu(p, self.lade.dazu, self.lade.offen.len())));
                return;
            }
            if endung(&p) == "heic" {
                self.lade.fehler.push(format!("{}: HEIC-Fotos kann Chiply nicht lesen. Bitte am iPad oder iPhone als JPG oder PNG exportieren.", p.file_name().unwrap_or_default().to_string_lossy()));
                continue;
            }
            match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| {
                let text = String::from_utf8_lossy(&b).to_string();
                if endung(&p) == "svg" { crate::fraes::svg::parse_svg(&text, 0.004) } else { dxf::parse_dxf(&text, 0.002).map(|r| (r, Vec::new())) }
            }) {
                Ok((raw, hinweise)) => {
                    self.lade.fehler.extend(hinweise);
                    self.aufnehmen(raw, &p);
                }
                Err(e) => self.lade.fehler.push(format!("{}: {}", p.file_name().unwrap_or_default().to_string_lossy(), e)),
            }
        }
        self.laden_fertig();
    }

    /// Zeichnung übernehmen: die erste ersetzt (wenn so gewählt), alle weiteren kommen rechts daneben
    pub(super) fn aufnehmen(&mut self, raw: Vec<dxf::RawPath>, p: &std::path::Path) {
        if self.lade.dazu {
            let cs = build_contours(raw, self.project.settings.join_tol);
            if cs.is_empty() {
                self.lade.fehler.push(format!("{}: keine Konturen gefunden", p.file_name().unwrap_or_default().to_string_lossy()));
                return;
            }
            self.lade.neu.extend(anordnen::dazu(&mut self.project, cs));
            self.modell = None;
            self.auto_bericht = None;
        } else {
            self.set_drawing(raw, p);
            self.lade.neu = (0..self.project.contours.len()).collect();
            self.lade.dazu = !self.project.contours.is_empty();
        }
        self.lade.anzahl += 1;
    }

    pub(super) fn laden_fertig(&mut self) {
        let l = std::mem::take(&mut self.lade);
        if l.anzahl > 1 || l.anzahl == 1 && l.dazu && l.neu.len() < self.project.contours.len() {
            self.status = format!("{} {} geladen, {} neue Konturen (ausgewählt). Rechtsklick › „Auf Rohteil ausrichten“ ordnet sie an, Strg+Z nimmt sie zurück.", l.anzahl, if l.anzahl == 1 { "Datei" } else { "Dateien" }, l.neu.len());
            self.sel = l.neu;
            self.sel_op = None;
        }
        self.mode = Mode::Cam;
        self.sim_on = false;
        self.sim = None;
        self.view.fitted = false;
        self.prog_key.clear();
        if !l.fehler.is_empty() {
            self.status = l.fehler.join(" · ");
            if l.anzahl == 0 {
                self.lade.meldung = l.fehler;
            }
        }
    }

    /// Rückfrage, wenn schon eine Zeichnung da ist
    pub(super) fn laden_frage(&mut self, ctx: &egui::Context) {
        if !self.lade.meldung.is_empty() {
            let mut zu = false;
            egui::Window::new("Datei nicht geladen").id(egui::Id::new("laden_meldung")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
                ui.set_width(420.0);
                for m in &self.lade.meldung {
                    ui.label(m);
                }
                ui.add_space(8.0);
                zu = ui.button("OK").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter));
            });
            if zu {
                self.lade.meldung.clear();
            }
        }
        if self.lade.frage.is_empty() {
            return;
        }
        let n = self.lade.frage.len();
        let name = if n == 1 { self.lade.frage[0].file_name().unwrap_or_default().to_string_lossy().to_string() } else { format!("{} Dateien", n) };
        let mut wahl: Option<Option<bool>> = None;
        let mut neu = false;
        egui::Window::new("Datei laden").id(egui::Id::new("laden_frage")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(&name).strong().size(15.0));
            ui.label("Im Projekt ist schon eine Zeichnung. Dazuladen setzt die neue rechts daneben, Bearbeitungen und Rohteil bleiben.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Dazuladen").strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent())).clicked() {
                    wahl = Some(Some(true));
                }
                if ui.button("Neuer Tab").on_hover_text("In einem eigenen Projekt öffnen, das jetzige bleibt offen").clicked() {
                    neu = true;
                }
                if ui.button("Zeichnung ersetzen").on_hover_text("Die jetzige Zeichnung und ihre Bearbeitungen verschwinden (Strg+Z holt sie zurück)").clicked() {
                    wahl = Some(Some(false));
                }
                if ui.button("Abbrechen").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    wahl = Some(None);
                }
            });
        });
        if neu {
            let f = std::mem::take(&mut self.lade.frage);
            self.blatt_neu();
            self.laden_start(f, false);
        }
        if let Some(w) = wahl {
            let f = std::mem::take(&mut self.lade.frage);
            if let Some(dazu) = w {
                self.laden_start(f, dazu);
            }
        }
    }
}
