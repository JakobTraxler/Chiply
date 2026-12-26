//! Rechtsklick-Menü der Zeichnung und das Fenster „Auf der Platte verteilen“.

use super::*;
use crate::fraes::platte::{self, Auftrag, Dreh, Plan};
use crate::theme;
use crate::uikit::*;
use anordnen::Abb;
use egui::{Id, Ui};
use std::sync::mpsc::{channel, Receiver};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Akt {
    Kopieren,
    Ausschneiden,
    Einfuegen,
    Duplizieren,
    Loeschen,
    Drehen(f64),
    /// links/rechts vertauschen, sonst vorne/hinten
    Spiegeln(bool),
    Skalieren(f64),
    /// Seite in X und Y am Rohteil: −1, 0 (Mitte), 1; None = nicht bewegen
    AnsRohteil(Option<i32>, Option<i32>),
    Gruppieren,
    Aufloesen,
    Platte(bool),
    Neu(OpKind),
    Dxf,
    Anordnen,
    Alles,
    Einpassen,
    Rohteil,
}

pub struct PlattenFenster {
    pub offen: bool,
    /// zuletzt gewählt: auffüllen statt ausrichten
    fuellen: bool,
    /// vom Benutzer geändert, sonst passend zum Fräser
    abstand: Option<f64>,
    rand: f64,
    dreh: Dreh,
    hoechstens: usize,
    lauf: Option<(Receiver<Plan>, Vec<BTreeSet<usize>>, usize, bool)>,
    text: Option<(bool, String)>,
}

impl Default for PlattenFenster {
    fn default() -> Self {
        PlattenFenster { offen: false, fuellen: true, abstand: None, rand: 5.0, dreh: Dreh::Frei, hoechstens: 0, lauf: None, text: None }
    }
}

impl App {
    pub(super) fn kontext_menu(&mut self, ui: &mut Ui) -> Option<Akt> {
        let mut act = None;
        let mut hinw: Vec<(&str, Akt, &str, bool)> = Vec::new();
        let n = self.sel.len();
        let da = n > 0;
        ui.set_min_width(215.0);
        let mut e = |ui: &mut Ui, t: &str, k: &str, a: Akt, en: bool| {
            if ui.add_enabled(en, egui::Button::new(t).shortcut_text(k)).clicked() {
                act = Some(a);
                ui.close();
            }
        };
        if da {
            let t = if n == 1 { self.project.contours.get(*self.sel.iter().next().unwrap()).map(|c| c.describe()).unwrap_or_default() } else { format!("{} Konturen gewählt", n) };
            ui.label(RichText::new(t).size(12.0).color(theme::accent()));
            e(ui, "Kopieren", "Strg+C", Akt::Kopieren, true);
            e(ui, "Ausschneiden", "Strg+X", Akt::Ausschneiden, true);
        }
        e(ui, "Hier einfügen", "Strg+V", Akt::Einfuegen, !self.mu.kclip.leer());
        if da {
            e(ui, "Duplizieren", "", Akt::Duplizieren, true);
            e(ui, "Löschen", "", Akt::Loeschen, true);
            ui.separator();
            ui.menu_button("Drehen", |ui| {
                for (t, g) in [("90° nach links", 90.0), ("90° nach rechts", -90.0), ("180°", 180.0)] {
                    e(ui, t, "", Akt::Drehen(g), true);
                }
                ui.horizontal(|ui| {
                    ui.add(dvk(&mut self.mu.menu_wert[0]).speed(0.5).range(-360.0..=360.0).max_decimals(2).suffix("°"));
                    e(ui, "Drehen", "", Akt::Drehen(self.mu.menu_wert[0]), true);
                });
            });
            ui.menu_button("Spiegeln", |ui| {
                e(ui, "Links ↔ rechts", "", Akt::Spiegeln(true), true);
                e(ui, "Vorne ↔ hinten", "", Akt::Spiegeln(false), true);
            });
            ui.menu_button("Skalieren", |ui| {
                for (t, f) in [("Halb so groß (50 %)", 0.5), ("Doppelt so groß (200 %)", 2.0)] {
                    e(ui, t, "", Akt::Skalieren(f), true);
                }
                ui.horizontal(|ui| {
                    ui.add(dvk(&mut self.mu.menu_wert[1]).speed(0.5).range(1.0..=10000.0).max_decimals(2).suffix(" %"));
                    e(ui, "Skalieren", "", Akt::Skalieren(self.mu.menu_wert[1] / 100.0), true);
                });
            });
            e(ui, "Maße, Muster, Verschieben …", "", Akt::Anordnen, true);
            ui.separator();
            let g: BTreeSet<u32> = self.sel.iter().filter_map(|&i| self.project.contours.get(i)).map(|c| c.group).collect();
            let eine = g.len() == 1 && !g.contains(&0);
            e(ui, "Gruppieren", "", Akt::Gruppieren, n > 1 && !eine);
            e(ui, "Gruppe auflösen", "", Akt::Aufloesen, g.iter().any(|g| *g != 0));
            ui.separator();
            let roh = self.project.stock.is_some();
            ui.menu_button("Ans Rohteil anlegen", |ui| {
                for (t, x, y) in [("Mitte", Some(0), Some(0)), ("Links vorne", Some(-1), Some(-1)), ("Rechts vorne", Some(1), Some(-1)), ("Links hinten", Some(-1), Some(1)), ("Rechts hinten", Some(1), Some(1)), ("Linker Rand", Some(-1), None), ("Rechter Rand", Some(1), None), ("Vorderer Rand", None, Some(-1)), ("Hinterer Rand", None, Some(1))] {
                    e(ui, t, "", Akt::AnsRohteil(x, y), roh);
                }
            });
            e(ui, "Auf Rohteil ausrichten …", "", Akt::Platte(false), true);
            e(ui, "Rohteil auffüllen …", "", Akt::Platte(true), true);
            ui.separator();
            ui.menu_button("Bearbeitung anlegen", |ui| {
                for k in OpKind::ALL {
                    if self.sel.iter().filter_map(|&i| self.project.contours.get(i)).any(|c| ui::fits(k, c)) {
                        e(ui, k.label(), "", Akt::Neu(k), true);
                    }
                }
            });
            e(ui, "Als DXF exportieren …", "", Akt::Dxf, true);
        } else {
            hinw.push(("Alles wählen", Akt::Alles, "Strg+A", !self.project.contours.is_empty()));
            hinw.push(("Einpassen", Akt::Einpassen, "F", true));
            hinw.push((if self.project.stock.is_some() { "Rohteil ändern …" } else { "Rohteil einzeichnen …" }, Akt::Rohteil, "", true));
        }
        for (t, a, k, en) in hinw {
            e(ui, t, k, a, en);
        }
        act
    }

    pub(super) fn kontext_aktion(&mut self, a: Akt) {
        self.sel.retain(|&i| i < self.project.contours.len());
        let bb = anordnen::bbox_of(&self.project, &self.sel);
        let c = if bb.is_valid() { bb.center() } else { P::new(0.0, 0.0) };
        let mut abb = None;
        match a {
            Akt::Kopieren | Akt::Ausschneiden => {
                self.mu.kclip = anordnen::Zwischenablage::aus(&self.project, &self.sel);
                self.mu.ziel_kontur = true;
                let n = self.sel.len();
                if a == Akt::Ausschneiden {
                    self.delete_contours();
                }
                self.status = format!("{} {} kopiert – mit Strg+V oder Rechtsklick einfügen", n, if n == 1 { "Kontur" } else { "Konturen" });
            }
            Akt::Einfuegen => {
                let m = self.mu.menu_pos.take().unwrap_or_else(|| self.mu.kclip.mitte().add(P::new(10.0, 10.0)));
                self.sel = self.mu.kclip.einfuegen(&mut self.project, m);
                self.sel_op = None;
                self.status = format!("{} Konturen eingefügt – ihre Bearbeitungen gelten auch für die Kopie", self.sel.len());
            }
            Akt::Duplizieren => {
                let d = ((bb.max.x - bb.min.x) * 0.1).clamp(5.0, 20.0);
                self.sel = anordnen::kopieren(&mut self.project, &self.sel, &[Abb::schieben(P::new(d, d))]);
                self.sel_op = None;
                self.status = "Dupliziert – mit der Maus an die richtige Stelle ziehen".into();
                self.mu.arrange = true;
            }
            Akt::Loeschen => self.delete_contours(),
            Akt::Drehen(g) => abb = Some(Abb::drehen(g, c)),
            Akt::Spiegeln(lr) => abb = Some(Abb::spiegeln(lr, c)),
            Akt::Skalieren(f) => abb = Some(Abb::skalieren(f, f, c)),
            Akt::AnsRohteil(x, y) => {
                if let Some(s) = self.project.stock.as_ref().map(|s| s.bbox()) {
                    let zu = |k: Option<i32>, lo: f64, hi: f64, a: f64, b: f64| match k {
                        None => 0.0,
                        Some(-1) => lo - a,
                        Some(1) => hi - b,
                        _ => (lo + hi - a - b) / 2.0,
                    };
                    abb = Some(Abb::schieben(P::new(zu(x, s.min.x, s.max.x, bb.min.x, bb.max.x), zu(y, s.min.y, s.max.y, bb.min.y, bb.max.y))));
                }
            }
            Akt::Gruppieren | Akt::Aufloesen => {
                let g = if a == Akt::Gruppieren { anordnen::next_group(&self.project) } else { 0 };
                for &i in &self.sel {
                    self.project.contours[i].group = g;
                }
                let used: BTreeSet<u32> = self.project.contours.iter().map(|c| c.group).collect();
                self.project.texts.retain(|t| used.contains(&t.group));
                self.status = if g != 0 { "Gruppiert – ein Klick wählt jetzt alle zusammen".into() } else { "Gruppe aufgelöst".into() };
            }
            Akt::Platte(f) => {
                self.mu.platte.offen = true;
                self.mu.platte.fuellen = f;
                self.mu.platte.text = None;
            }
            Akt::Neu(k) => {
                self.sel_op = None;
                self.start_kind(k);
            }
            Akt::Dxf => {
                let name = if self.project.source_name.is_empty() { "Auswahl".to_string() } else { format!("{}_Auswahl", self.project.source_name) };
                if let Some(p) = rfd::FileDialog::new().add_filter("DXF", &["dxf"]).set_file_name(format!("{name}.dxf")).save_file() {
                    self.status = match std::fs::write(&p, anordnen::als_dxf(&self.project, &self.sel)) {
                        Ok(_) => format!("DXF gespeichert: {}", p.display()),
                        Err(e) => format!("DXF konnte nicht gespeichert werden: {}", e),
                    };
                }
            }
            Akt::Anordnen => self.mu.arrange = true,
            Akt::Alles => self.sel = (0..self.project.contours.len()).collect(),
            Akt::Einpassen => self.view.fitted = false,
            Akt::Rohteil => self.rohteil_zeichnen(),
        }
        if let Some(a) = abb {
            anordnen::anwenden(&mut self.project, &self.sel, a);
        }
    }

    pub(super) fn rohteil_zeichnen(&mut self) {
        self.mu.pick = None;
        self.view.d3 = false;
        self.mu.roh = true;
        match &self.project.stock {
            Some(s) => self.mu.roh_rund = s.rund,
            None => self.project.stock = Some(self.project.stock_around(self.mu.roh_rund)),
        }
    }

    /// Abstand passend zum Fräser, der die gewählten Teile ausschneidet
    fn platten_abstand(&self) -> f64 {
        let d = self.project.ops.iter().filter(|o| o.enabled && o.kind == OpKind::KonturAussen && o.contours.iter().any(|c| self.sel.contains(c))).filter_map(|o| self.project.tool(o.tool_id)).map(|t| t.diameter).fold(0.0, f64::max);
        if d > 0.0 { (d + 1.0).ceil() } else { 7.0 }
    }

    pub(super) fn platte_start(&mut self, fuellen: bool) {
        let Some(s) = self.project.stock.clone() else {
            self.mu.platte.text = Some((false, "Zuerst das Rohteil einzeichnen.".into()));
            return;
        };
        let teile = platte::teile(&self.project, &self.sel);
        if teile.is_empty() {
            return;
        }
        let dabei: BTreeSet<usize> = teile.iter().flatten().copied().collect();
        // was sonst auf der Platte liegt, bleibt liegen
        let rest: BTreeSet<usize> = (0..self.project.contours.len()).filter(|i| !dabei.contains(i)).collect();
        let fest: Vec<Vec<P>> = platte::umriss(&self.project, &rest).into_iter().filter(|l| l.iter().any(|q| s.margin(*q) > 0.0)).collect();
        let n_fest = fest.len();
        let a = Auftrag {
            rohteil: s,
            teile: teile.iter().map(|t| platte::umriss(&self.project, t)).collect(),
            fest,
            abstand: self.mu.platte.abstand.unwrap_or_else(|| self.platten_abstand()),
            rand: self.mu.platte.rand,
            dreh: self.mu.platte.dreh,
            fuellen,
            hoechstens: self.mu.platte.hoechstens,
            zeit: 5.0,
        };
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(platte::planen(&a));
        });
        self.mu.platte.fuellen = fuellen;
        self.mu.platte.text = None;
        self.mu.platte.lauf = Some((rx, teile, n_fest, fuellen));
    }

    fn platte_fertig(&mut self, plan: Plan, teile: Vec<BTreeSet<usize>>, fest: usize, fuellen: bool) {
        if plan.lagen.is_empty() || !fuellen && plan.fehlt > 0 {
            let t = if fuellen { "Kein Platz: Das Teil passt nicht aufs Rohteil. Rand oder Abstand kleiner machen oder ein größeres Rohteil nehmen.".into() } else { format!("{} von {} Teilen passen nicht aufs Rohteil. Es wurde nichts verschoben.", plan.fehlt, teile.len()) };
            self.mu.platte.text = Some((false, t));
            return;
        }
        // die Zeichnung kann sich inzwischen geändert haben
        if teile.iter().flatten().any(|&i| i >= self.project.contours.len()) {
            return;
        }
        let mut sel = BTreeSet::new();
        for (t, ids) in teile.iter().enumerate() {
            let l: Vec<Abb> = plan.lagen.iter().filter(|x| x.0 == t).map(|x| x.1).collect();
            let Some((erste, rest)) = l.split_first() else { continue };
            sel.extend(anordnen::kopieren(&mut self.project, ids, rest));
            anordnen::anwenden(&mut self.project, ids, *erste);
            sel.extend(ids.iter().copied());
        }
        self.sel = sel;
        self.sel_op = None;
        let n = plan.lagen.len();
        let mut t = if fuellen { format!("{} {} auf der Platte, {} % genutzt.", n, if n == 1 { "Teil" } else { "Teile" }, komma(plan.nutzung, 0)) } else { format!("{} Teile ausgerichtet, belegt sind {} mm in X.", n, komma(plan.breite, 0)) };
        if fest > 0 {
            t += &format!(" {} andere {} liegen geblieben.", fest, if fest == 1 { "Kontur ist" } else { "Konturen sind" });
        }
        t += " Strg+Z macht es rückgängig.";
        self.status = t.clone();
        self.mu.platte.text = Some((true, t));
    }

    pub(super) fn platten_fenster(&mut self, ctx: &egui::Context, rect: Rect) {
        if let Some((rx, ..)) = &self.mu.platte.lauf {
            match rx.try_recv() {
                Ok(p) => {
                    let (_, teile, fest, f) = self.mu.platte.lauf.take().unwrap();
                    self.platte_fertig(p, teile, fest, f);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.mu.platte.lauf = None;
                    self.mu.platte.text = Some((false, "Das Verteilen ist fehlgeschlagen.".into()));
                }
                _ => ctx.request_repaint_after(Duration::from_millis(60)),
            }
        }
        if !self.mu.platte.offen {
            return;
        }
        let mut offen = true;
        let mut start = None;
        let mut zeichnen = false;
        let auto = self.platten_abstand();
        let teile = platte::teile(&self.project, &self.sel).len();
        let roh = self.project.stock.clone();
        egui::Window::new("Auf der Platte verteilen").id(Id::new("mill_platte")).open(&mut offen).collapsible(false).resizable(false).default_pos(rect.left_top() + Vec2::new(200.0, 60.0)).show(ctx, |ui| {
            ui.set_width(350.0);
            let f = &mut self.mu.platte;
            match &roh {
                Some(s) => {
                    let m = if s.rund { format!("Ø{} mm", komma(s.w, 1)) } else { format!("{} × {} mm", komma(s.w, 1), komma(s.h, 1)) };
                    ui.label(RichText::new(format!("{} {} gewählt · Rohteil {}", teile, if teile == 1 { "Teil" } else { "Teile" }, m)).color(theme::accent()));
                }
                None => {
                    ui.label("Es ist noch kein Rohteil eingezeichnet.");
                    zeichnen = ui.button("Rohteil einzeichnen").clicked();
                }
            }
            ui.add_space(4.0);
            egui::Grid::new("plg").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.label("Abstand zwischen den Teilen");
                let mut v = f.abstand.unwrap_or(auto);
                if ui.add(dvk(&mut v).speed(0.1).range(0.0..=200.0).max_decimals(2).suffix(" mm")).on_hover_text("Mindestens der Durchmesser des Fräsers, der die Teile ausschneidet. Vorgabe: Fräser-Ø + 1 mm.").changed() {
                    f.abstand = Some(v);
                }
                ui.end_row();
                ui.label("Rand frei lassen");
                ui.add(dvk(&mut f.rand).speed(0.1).range(0.0..=500.0).max_decimals(2).suffix(" mm")).on_hover_text("Platz am Rand für Spannpratzen und den Fräser");
                ui.end_row();
                ui.label("Teile drehen");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut f.dreh, Dreh::Frei, "frei");
                    ui.selectable_value(&mut f.dreh, Dreh::Viertel, "nur 90°").on_hover_text("z. B. wegen der Faserrichtung");
                    ui.selectable_value(&mut f.dreh, Dreh::Nein, "nicht");
                });
                ui.end_row();
                ui.label("Höchstens beim Auffüllen");
                ui.add(egui::DragValue::new(&mut f.hoechstens).speed(0.1).range(0..=5000).custom_formatter(|v, _| if v < 0.5 { "so viele wie möglich".into() } else { format!("{} Stück", v) }));
                ui.end_row();
            });
            ui.add_space(6.0);
            let laeuft = f.lauf.is_some();
            ui.horizontal(|ui| {
                let ok = !laeuft && teile > 0 && roh.is_some();
                if ui.add_enabled(ok, egui::Button::new(RichText::new("Rohteil auffüllen").color(theme::ON_ACCENT)).fill(theme::accent())).on_hover_text("So viele Kopien der gewählten Teile wie Platz haben").clicked() {
                    start = Some(true);
                }
                if ui.add_enabled(ok, egui::Button::new("Nur ausrichten")).on_hover_text("Die gewählten Teile so legen, dass möglichst viel Platte am Stück übrig bleibt").clicked() {
                    start = Some(false);
                }
                if laeuft {
                    ui.spinner();
                }
            });
            if teile == 0 {
                ui.label(RichText::new("Teile in der Zeichnung wählen. Löcher in einem Teil wandern automatisch mit.").color(MUTED));
            }
            if let Some((ok, t)) = &f.text {
                ui.label(RichText::new(t).size(12.5).color(if *ok { theme::accent() } else { Color32::from_rgb(240, 200, 80) }));
            }
        });
        if zeichnen {
            self.rohteil_zeichnen();
        }
        if let Some(f) = start {
            self.platte_start(f);
        }
        if !offen {
            self.mu.platte.offen = false;
        }
    }
}
