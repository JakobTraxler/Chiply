//! Tabs: mehrere Fräsprojekte gleichzeitig offen.

use super::*;
use crate::uikit::{blatt_leiste, blatt_schliessen, BlattAkt};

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
    aktiv: usize,
    zu: Option<usize>,
}

fn name(p: &Project) -> String {
    if p.source_name.is_empty() { "Neues Projekt".into() } else { p.source_name.clone() }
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
        self.rechnet = None;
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
    pub(super) fn blatt_neu(&mut self) {
        if self.blaetter.alle.is_empty() {
            self.blaetter.alle.push(None);
        }
        let p = Project { tools: self.project.tools.clone(), settings: self.project.settings.clone(), ..Default::default() };
        self.blaetter.alle.push(Some(Blatt { project: p, undo: Vec::new(), redo: Vec::new(), committed: String::new(), modell: None }));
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
        if self.blaetter.aktiv > i {
            self.blaetter.aktiv -= 1;
        }
    }

    pub(super) fn blaetter_leiste(&mut self, ctx: &egui::Context) {
        if self.blaetter.alle.is_empty() {
            self.blaetter.alle.push(None);
        }
        let namen: Vec<String> = self.blaetter.alle.iter().map(|b| name(b.as_ref().map_or(&self.project, |b| &b.project))).collect();
        match blatt_leiste(ctx, "blaetter_m", &namen, self.blaetter.aktiv) {
            Some(BlattAkt::Wahl(i)) => self.blatt_wechsel(i),
            Some(BlattAkt::Neu) => self.blatt_neu(),
            Some(BlattAkt::Zu(i)) => {
                let leer = self.blaetter.alle[i].as_ref().map_or(&self.project, |b| &b.project).contours.is_empty();
                if leer {
                    self.blatt_zu(i);
                } else {
                    self.blaetter.zu = Some(i);
                }
            }
            None => {}
        }
        if let Some(i) = self.blaetter.zu {
            match blatt_schliessen(ctx, "blatt_zu_m", namen.get(i).map_or("", |n| n)) {
                Some(true) => {
                    self.blaetter.zu = None;
                    if i < self.blaetter.alle.len() {
                        self.blatt_zu(i);
                    }
                }
                Some(false) => self.blaetter.zu = None,
                None => {}
            }
        }
    }
}
