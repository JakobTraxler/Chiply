//! Tabs: mehrere Drehprojekte gleichzeitig offen.

use super::*;
use crate::uikit::{neue_nummer, BlattInfo};

/// was zu einem Projekt gehört
struct Blatt {
    p: LProject,
    setup: u8,
    undo: Vec<String>,
    redo: Vec<String>,
    committed: String,
    proj_path: Option<std::path::PathBuf>,
    autosaved: String,
}

#[derive(Default)]
pub struct Blaetter {
    /// None = das sichtbare
    alle: Vec<Option<Blatt>>,
    /// Nummern dazu, für die gemeinsame Tab-Leiste
    nr: Vec<u64>,
    aktiv: usize,
}

fn name(p: &LProject) -> String {
    if p.name.is_empty() { "Neues Drehteil".into() } else { p.name.clone() }
}

impl App {
    /// leeres Projekt mit denselben Werkzeugen, Werkstoff und Futter
    fn blatt_leer(&self) -> Blatt {
        let mut p = self.p.clone();
        p.base = Profile::default();
        p.sketch = None;
        p.ops.clear();
        p.ignored.clear();
        p.name.clear();
        p.flipped = false;
        p.split = 0.0;
        p.stickout = [0.0; 2];
        p.stock.length = 0.0;
        p.stock.bore = 0.0;
        let s = serde_json::to_string(&p).unwrap_or_default();
        Blatt { p, setup: 1, undo: Vec::new(), redo: Vec::new(), committed: s.clone(), proj_path: None, autosaved: s }
    }

    fn blatt_hinein(&mut self, b: Blatt) {
        self.p = b.p;
        self.setup = b.setup;
        self.undo = b.undo;
        self.redo = b.redo;
        self.committed = b.committed;
        self.proj_path = b.proj_path;
        self.autosaved = b.autosaved;
        self.sel_op = None;
        self.dialog = None;
        self.sel_face = None;
        self.sel_faces.clear();
        self.sim = None;
        self.auto = None;
        self.auto_bericht = None;
        self.prev_key.clear();
        self.mesh3 = None;
        self.sim_mesh3 = None;
        self.view.fitted = false;
        self.cam3.fitted = false;
        self.cu.pick_leer();
        self.status.clear();
    }

    fn blatt_heraus(&mut self) -> Blatt {
        // offene Projektdatei gleich sichern, sie wird sonst nur im sichtbaren Tab automatisch gespeichert
        let jetzt = self.snapshot();
        if let Some(pp) = self.proj_path.as_ref().filter(|_| jetzt != self.autosaved) {
            if std::fs::write(pp, &jetzt).is_ok() {
                self.autosaved = jetzt.clone();
            }
        }
        if jetzt != self.committed {
            self.undo.push(std::mem::take(&mut self.committed));
            self.redo.clear();
        }
        Blatt { p: self.p.clone(), setup: self.setup, undo: std::mem::take(&mut self.undo), redo: std::mem::take(&mut self.redo), committed: jetzt, proj_path: self.proj_path.take(), autosaved: std::mem::take(&mut self.autosaved) }
    }

    fn blatt_wechsel(&mut self, i: usize) {
        if i == self.blaetter.aktiv || i >= self.blaetter.alle.len() {
            return;
        }
        let Some(neu) = self.blaetter.alle[i].take() else { return };
        let tools = self.p.tools.clone();
        let alt = self.blatt_heraus();
        let a = self.blaetter.aktiv;
        self.blaetter.alle[a] = Some(alt);
        self.blaetter.aktiv = i;
        self.blatt_hinein(neu);
        // inzwischen angelegte Werkzeuge gibt es auch hier
        for t in tools {
            if !self.p.tools.iter().any(|x| x.id == t.id) {
                self.p.tools.push(t);
            }
        }
    }

    pub fn blatt_neu(&mut self) {
        self.blatt_anfang();
        let b = self.blatt_leer();
        self.blaetter.alle.push(Some(b));
        self.blaetter.nr.push(neue_nummer());
        self.blatt_wechsel(self.blaetter.alle.len() - 1);
    }

    fn blatt_zu(&mut self, i: usize) {
        if self.blaetter.alle.len() < 2 {
            let b = self.blatt_leer();
            self.blatt_hinein(b);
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
            let p = b.as_ref().map_or(&self.p, |b| &b.p);
            // das Beispielteil vom Programmstart zählt als leer, solange nichts daran gemacht wurde
            let (undo, pfad) = b.as_ref().map_or((&self.undo, &self.proj_path), |b| (&b.undo, &b.proj_path));
            let beispiel = p.name == "Skizze" && p.ops.is_empty() && (undo.is_empty() || b.is_none() && self.sk_mill) && pfad.is_none();
            BlattInfo { nr: *nr, name: if p.name == "Skizze" { "Drehteil".into() } else { name(p) }, leer: beispiel || p.base.loops.is_empty() && p.sketch.is_none(), aktiv: i == self.blaetter.aktiv }
        }).collect()
    }

    /// alle offenen Projekte für Sicherung und Update
    pub fn backup_entries(&self) -> Vec<(String, Vec<u8>, Option<std::path::PathBuf>)> {
        let andere = self.blaetter.alle.iter().flatten().filter(|b| !(b.p.ops.is_empty() && b.p.base.segs.is_empty() && b.p.sketch.is_none())).filter_map(|b| {
            let n = b.proj_path.as_ref().and_then(|p| p.file_name()).map_or_else(|| format!("{}.dcam", name(&b.p)), |n| n.to_string_lossy().to_string());
            Some((n, serde_json::to_vec(&b.p).ok()?, b.proj_path.clone()))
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
