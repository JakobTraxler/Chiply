//! Tabs: mehrere Fräsprojekte gleichzeitig offen.

use super::*;
use crate::uikit::{neue_nummer, BlattInfo};

/// was zu einem Projekt gehört
struct Blatt {
    project: Project,
    undo: Vec<String>,
    redo: Vec<String>,
    committed: String,
    modell: Option<Box<super::super::teil3d::Teil3d>>,
}

#[derive(Default)]
pub struct Blaetter {
    /// None = das sichtbare
    alle: Vec<Option<Blatt>>,
    /// Nummern dazu, für die gemeinsame Tab-Leiste
    nr: Vec<u64>,
    aktiv: usize,
}

fn name(p: &Project) -> String {
    if p.source_name.is_empty() { "Neues Frästeil".into() } else { p.source_name.clone() }
}

impl App {
    fn blatt_hinein(&mut self, b: Blatt) {
        self.project = b.project;
        self.undo = b.undo;
        self.redo = b.redo;
        self.committed = b.committed;
        self.modell = b.modell;
        self.sel.clear();
        self.sel_op = None;
        self.sim = None;
        self.sim_on = false;
        self.teil3d = None;
        self.auto_zeichnung = None;
        self.auto_bericht = None;
        self.prog_key.clear();
        if let Some(r) = self.rechnet.take() {
            r.3.abbrechen();
        }
        self.original = None;
        self.sim_dann = false;
        self.prog = None;
        self.preview_hm = None;
        self.view.fitted = false;
        self.mu.pick = None;
        self.mu.neu = None;
        self.mu.roh = false;
        self.mu.arrange = false;
        self.mu.text = None;
        self.mu.steg = None;
        self.mu.platte.offen = false;
        self.status.clear();
    }

    fn blatt_heraus(&mut self) -> Blatt {
        // was gerade geändert wurde, zählt noch als Schritt
        let jetzt = self.snapshot();
        if !self.committed.is_empty() && jetzt != self.committed {
            self.undo.push(std::mem::take(&mut self.committed));
            self.redo.clear();
        }
        Blatt { project: std::mem::take(&mut self.project), undo: std::mem::take(&mut self.undo), redo: std::mem::take(&mut self.redo), committed: jetzt, modell: self.modell.take() }
    }

    fn blatt_wechsel(&mut self, i: usize) {
        if i == self.blaetter.aktiv || i >= self.blaetter.alle.len() {
            return;
        }
        let Some(neu) = self.blaetter.alle[i].take() else { return };
        let tools = self.project.tools.clone();
        let alt = self.blatt_heraus();
        let a = self.blaetter.aktiv;
        self.blaetter.alle[a] = Some(alt);
        self.blaetter.aktiv = i;
        self.blatt_hinein(neu);
        // inzwischen angelegte Werkzeuge gibt es auch hier
        for t in tools {
            if !self.project.tools.iter().any(|x| x.id == t.id) {
                self.project.tools.push(t);
            }
        }
        self.project.tools.sort_by_key(|t| t.id);
    }

    /// leeres Projekt in einem neuen Tab
    pub fn blatt_neu(&mut self) {
        self.blatt_anfang();
        let p = Project { tools: self.project.tools.clone(), settings: self.project.settings.clone(), ..Default::default() };
        self.blaetter.alle.push(Some(Blatt { project: p, undo: Vec::new(), redo: Vec::new(), committed: String::new(), modell: None }));
        self.blaetter.nr.push(neue_nummer());
        self.blatt_wechsel(self.blaetter.alle.len() - 1);
    }

    fn blatt_zu(&mut self, i: usize) {
        if self.blaetter.alle.len() < 2 {
            // letzter Tab: leeren statt schließen
            let p = Project { tools: self.project.tools.clone(), settings: self.project.settings.clone(), ..Default::default() };
            self.blatt_hinein(Blatt { project: p, undo: Vec::new(), redo: Vec::new(), committed: String::new(), modell: None });
            return;
        }
        if i == self.blaetter.aktiv {
            self.blatt_wechsel(if i > 0 { i - 1 } else { 1 });
        }
        self.blaetter.alle.remove(i);
        self.blaetter.nr.remove(i);
        if self.blaetter.aktiv > i {
            self.blaetter.aktiv -= 1;
        }
    }

    fn blatt_anfang(&mut self) {
        if self.blaetter.alle.is_empty() {
            self.blaetter.alle.push(None);
            self.blaetter.nr.push(neue_nummer());
        }
    }

    /// alle offenen Projekte für die gemeinsame Tab-Leiste
    pub fn blatt_liste(&mut self) -> Vec<BlattInfo> {
        self.blatt_anfang();
        let b = &self.blaetter;
        b.alle.iter().zip(&b.nr).enumerate().map(|(i, (b, nr))| {
            let p = b.as_ref().map_or(&self.project, |b| &b.project);
            BlattInfo { nr: *nr, name: name(p), leer: p.contours.is_empty(), aktiv: i == self.blaetter.aktiv }
        }).collect()
    }

    /// alle offenen Projekte für Sicherung und Update
    pub fn backup_entries(&self) -> Vec<(String, Vec<u8>, Option<std::path::PathBuf>)> {
        let andere = self.blaetter.alle.iter().flatten().filter(|b| !b.project.contours.is_empty() || !b.project.ops.is_empty()).filter_map(|b| {
            Some((format!("{}.fcam", name(&b.project)), super::super::relief::projekt_text(&b.project).ok()?.into_bytes(), None))
        });
        self.backup_entry().into_iter().chain(andere).collect()
    }

    /// Projekt zeigen; false, wenn das gerade nicht geht
    pub fn blatt_zeigen(&mut self, nr: u64) -> bool {
        let Some(i) = self.blaetter.nr.iter().position(|n| *n == nr) else { return false };
        if i != self.blaetter.aktiv && !self.blatt_frei() {
            return false;
        }
        self.blatt_wechsel(i);
        true
    }

    /// Darf das sichtbare Projekt verlassen werden? Mit verbundener Maschine nicht.
    pub fn blatt_frei(&mut self) -> bool {
        if self.mode == Mode::Maschine && self.machine_connected() {
            self.status = "Erst die Verbindung zur Maschine trennen, dann das Projekt wechseln.".into();
            return false;
        }
        self.mode = Mode::Cam;
        true
    }

    pub fn blatt_schliessen(&mut self, nr: u64) -> bool {
        let Some(i) = self.blaetter.nr.iter().position(|n| *n == nr) else { return true };
        if i == self.blaetter.aktiv && self.mode == Mode::Maschine && self.machine_connected() {
            self.status = "Erst die Verbindung zur Maschine trennen, dann das Projekt schließen.".into();
            return false;
        }
        self.blatt_zu(i);
        true
    }
}
