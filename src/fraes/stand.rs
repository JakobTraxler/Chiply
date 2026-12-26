//! Fortschritt langer Berechnungen: Prozent, Text und Abbrechen.
//!
//! Der Rechenfaden meldet sich mit `mit` an. Danach teilen `abschnitt` und `schritt` den Balken auf, ohne dass die
//! Rechenwege davon wissen müssen. Ohne Anmeldung kosten die Aufrufe nichts.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Stand {
    /// in Zehntausendsteln, läuft nie zurück
    anteil: AtomicU32,
    text: Mutex<String>,
    halt: AtomicBool,
}

impl Stand {
    pub fn anteil(&self) -> f32 {
        self.anteil.load(Relaxed) as f32 / 10000.0
    }
    pub fn text(&self) -> String {
        self.text.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn abbrechen(&self) {
        self.halt.store(true, Relaxed);
    }
    pub fn abgebrochen(&self) -> bool {
        self.halt.load(Relaxed)
    }
    fn setzen(&self, v: f64) {
        self.anteil.fetch_max((v.clamp(0.0, 1.0) * 10000.0) as u32, Relaxed);
    }
}

/// Angemeldeter Stand mit dem Stück des Balkens, das gerade gefüllt wird
#[derive(Clone)]
pub struct Teil {
    s: Arc<Stand>,
    von: f64,
    bis: f64,
}

thread_local!(static JETZT: RefCell<Option<Teil>> = const { RefCell::new(None) });

/// für Hilfsfäden: diese melden über `Teil::schritt`
pub fn jetzt() -> Option<Teil> {
    JETZT.with(|j| j.borrow().clone())
}

/// Nutzlast beim Abbrechen
struct Abbruch;

impl Teil {
    /// `i` von `n` sind fertig. Bricht die Rechnung ab, wenn das gewünscht ist.
    pub fn schritt(&self, i: usize, n: usize) {
        if self.s.abgebrochen() {
            // ohne Meldung im Protokoll; `mit` fängt das auf
            std::panic::resume_unwind(Box::new(Abbruch));
        }
        self.s.setzen(self.von + (self.bis - self.von) * i as f64 / n.max(1) as f64);
    }
}

pub fn schritt(i: usize, n: usize) {
    if let Some(t) = jetzt() {
        t.schritt(i, n);
    }
}

pub fn text(t: impl FnOnce() -> String) {
    if let Some(j) = jetzt() {
        *j.s.text.lock().unwrap_or_else(|e| e.into_inner()) = t();
    }
}

/// `f` füllt den Balken nur zwischen `von` und `bis` (0 bis 1, bezogen auf den jetzigen Abschnitt)
pub fn abschnitt<T>(von: f64, bis: f64, f: impl FnOnce() -> T) -> T {
    let Some(alt) = jetzt() else { return f() };
    let l = alt.bis - alt.von;
    let neu = Teil { s: alt.s.clone(), von: alt.von + l * von, bis: alt.von + l * bis };
    neu.schritt(0, 1);
    JETZT.with(|j| *j.borrow_mut() = Some(neu));
    let r = f();
    JETZT.with(|j| *j.borrow_mut() = Some(alt));
    r
}

/// Rechnung mit Fortschritt; None = abgebrochen oder fehlgeschlagen
pub fn mit<T>(s: &Arc<Stand>, f: impl FnOnce() -> T) -> Option<T> {
    JETZT.with(|j| *j.borrow_mut() = Some(Teil { s: s.clone(), von: 0.0, bis: 1.0 }));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok();
    JETZT.with(|j| *j.borrow_mut() = None);
    r
}

/// Balken mit Prozent, Text und „Abbrechen“; true = abbrechen geklickt
#[cfg(not(test))]
pub fn anzeige(ui: &mut eframe::egui::Ui, s: &Stand, breite: f32, sek: f64) -> bool {
    use eframe::egui::{self, RichText};
    let a = s.anteil();
    let t = s.text();
    let mut stop = false;
    ui.vertical(|ui| {
        ui.set_width(breite);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Fräsbahnen: {:.0} %", (a * 100.0).floor())).strong().size(15.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                stop = ui.button("Abbrechen").clicked();
                ui.label(RichText::new(if sek < 60.0 { format!("{sek:.0} s") } else { format!("{}:{:02} min", sek as i64 / 60, sek as i64 % 60) }).size(12.5));
            });
        });
        let (r, _) = ui.allocate_exact_size(egui::Vec2::new(breite, 8.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 4.0, egui::Color32::from_rgb(58, 64, 76));
        let mut v = r;
        v.set_width(r.width() * a.clamp(0.0, 1.0));
        ui.painter().rect_filled(v, 4.0, crate::theme::accent());
        ui.add(egui::Label::new(RichText::new(if t.is_empty() { "wird vorbereitet …".to_string() } else { t }).size(12.5)).truncate());
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
    stop
}
