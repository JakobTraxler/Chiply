//! Fenster „G-Code automatisch“ für das Drehen.

use super::*;
use crate::drehauto::{self, Ergebnis, Wunsch};

/// Zylindrische Fläche, auf der ein Gewinde sitzen könnte
struct Flaeche {
    innen: bool,
    r: f64,
    z1: f64,
    z2: f64,
    name: String,
    an: bool,
}

pub struct AutoDreh {
    w: Wunsch,
    stange: bool,
    flaechen: Vec<Flaeche>,
    rx: Option<std::sync::mpsc::Receiver<Result<Ergebnis, String>>>,
    fehler: Option<String>,
}

fn flaechen(p: &LProject) -> Vec<Flaeche> {
    let idx = crate::geom::EdgeIndex::new(&p.base.loops, 1.0);
    let mut v: Vec<Flaeche> = Vec::new();
    for s in p.base.segs.iter().filter(|s| matches!(s.kind, crate::profile::SegKind::Line) && !s.axis && (s.a.y - s.b.y).abs() < 1e-6) {
        let (r, z1, z2) = (s.a.y, s.a.x.min(s.b.x), s.a.x.max(s.b.x));
        if r < 1.0 || z2 - z1 < 3.0 {
            continue;
        }
        let innen = !idx.inside(P::new((z1 + z2) / 2.0, r - 0.05));
        let d = 2.0 * r;
        let passt = THREADS.iter().filter(|t| !t.0.contains('x')).find(|t| if innen { (t.1 - 1.0825 * t.2 - d).abs() < 0.12 || (t.1 - t.2 - d).abs() < 0.12 } else { (t.1 - d).abs() < 0.21 });
        if let Some(t) = passt {
            v.push(Flaeche { innen, r, z1, z2, name: t.0.to_string(), an: false });
        }
    }
    // im Modell erkannte Gewinde: gleich angehakt, statt eines Vorschlags auf derselben Fläche
    for g in &p.gewinde {
        v.retain(|f| !(f.innen == g.innen && (2.0 * f.r - g.glatt).abs() < 0.06 && f.z1 < g.z2 && f.z2 > g.z1));
        v.push(Flaeche { innen: g.innen, r: g.glatt / 2.0, z1: g.z1, z2: g.z2, name: g.name(), an: true });
    }
    v.sort_by(|a, b| b.z2.total_cmp(&a.z2));
    v
}

impl App {
    pub(super) fn auto_start(&mut self) {
        self.auto_bericht = None;
        if self.p.base.loops.is_empty() {
            self.open_step_dialog();
        }
        if !self.p.base.loops.is_empty() {
            self.auto_oeffnen();
        }
    }

    pub(super) fn auto_oeffnen(&mut self) {
        let s = &self.p.stock;
        let l = self.p.length();
        let stange = s.length <= 0.0;
        self.auto = Some(AutoDreh {
            w: Wunsch { d: s.diameter, bohrung: s.bore, laenge: if stange { (l + 2.0).ceil() } else { s.length }, aufmass: if s.face1 > 0.0 { s.face1 } else { 1.0 } },
            stange,
            flaechen: flaechen(&self.p),
            rx: None,
            fehler: None,
        });
        self.mode = Mode::Cam;
        self.dialog = None;
    }

    fn auto_rechnen(&mut self, ctx: &egui::Context) {
        let p = self.p.clone();
        let Some(a) = self.auto.as_mut() else { return };
        let mut w = a.w.clone();
        if a.stange {
            w.laenge = 0.0;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        a.rx = Some(rx);
        a.fehler = None;
        let c = ctx.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drehauto::planen(&p, &w))).unwrap_or_else(|_| Err("Bei der Berechnung ist ein Fehler aufgetreten.".into()));
            let _ = tx.send(r);
            c.request_repaint();
        });
    }

    fn auto_uebernehmen(&mut self, e: Ergebnis) {
        let gew: Vec<(bool, f64, f64, f64, String)> = self.auto.take().map(|a| a.flaechen.into_iter().filter(|f| f.an).map(|f| (f.innen, f.r, f.z1, f.z2, f.name)).collect()).unwrap_or_default();
        self.p = e.p;
        let mut hin = e.hinweise;
        for (innen, r, z1, z2, name) in gew {
            // Aufspannung, in der diese Fläche gedreht wird
            let tief = -self.p.to_machine(1, z1).min(self.p.to_machine(1, z2));
            self.setup = if tief <= -self.p.z_split(1) + 0.05 { 1 } else { 2 };
            // ohne fertige Bohrung stößt der Gewindemeißel ins Volle
            if innen {
                let eng = !self.p.ops.iter().any(|o| o.enabled && o.setup == self.setup && matches!(o.kind, LOpKind::SchruppenInnen | LOpKind::SchlichtenInnen))
                    && self.p.stock.bore < 2.0 * r - 0.3
                    && !self.p.ops.iter().any(|o| o.enabled && o.setup == self.setup && o.kind == LOpKind::Bohren && self.p.tools.iter().any(|t| t.id == o.tool_id && t.diameter >= 2.0 * r - 0.3));
                if eng {
                    hin.insert(0, format!("Gewinde {name} innen ausgelassen – die Bohrung wird mit den vorhandenen Werkzeugen nicht auf Kern-Ø{} fertig.", fmtn((20.0 * r).round() / 10.0)));
                    continue;
                }
            }
            self.sel_face = Some((r, z1, z2));
            let vorher = self.p.ops.len();
            self.add_op(if innen { LOpKind::GewindeInnen } else { LOpKind::GewindeAussen });
            if let Some(i) = self.sel_op.filter(|_| self.p.ops.len() > vorher) {
                let g = generate(&self.p, self.setup);
                let n = format!("{}:", self.p.ops[i].name);
                if let Some(m) = g.errors.iter().find(|m| m.starts_with(&n)).cloned() {
                    self.p.ops.remove(i);
                    hin.insert(0, format!("Gewinde {} ausgelassen – {}", name, m));
                }
            }
        }
        let min = drehauto::minuten(&self.p);
        self.setup = 1;
        self.sel_face = None;
        self.sel_faces.clear();
        self.sel_op = None;
        self.dialog = None;
        self.sim = None;
        self.view.fitted = false;
        self.mode = Mode::Cam;
        let n = self.p.ops.len();
        let auf = 1 + self.p.ops.iter().any(|o| o.setup == 2) as usize;
        self.status = format!("G-Code automatisch: {} Schritte angelegt", n);
        self.auto_bericht = Some((format!("{} Schritte · {} · rund {}:{:02} min", n, if auf == 1 { "1 Aufspannung" } else { "2 Aufspannungen" }, min as i64, (min.fract() * 60.0) as i64), hin));
    }

    /// Nach dem Laden: modellierte Zähne als Gewinde übernehmen?
    fn gewinde_frage(&mut self, ctx: &egui::Context) {
        let Some(v) = self.gew_frage.as_mut() else { return };
        let (mut ja, mut nein) = (false, false);
        egui::Window::new("Gewinde erkannt").id(egui::Id::new("gew_frage")).collapsible(false).resizable(false).default_width(430.0).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
            ui.label("Im Modell sind Gewindezähne gezeichnet:");
            ui.add_space(6.0);
            for (g, an) in v.iter_mut() {
                ui.checkbox(an, RichText::new(format!("{} {}, {} mm lang", g.name(), if g.innen { "innen" } else { "außen" }, fmtn(((g.z2 - g.z1) * 10.0).round() / 10.0).replace('.', ","))).strong());
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Als Gewinde: Chiply dreht dort einen glatten Zylinder und schneidet das Gewinde danach mit dem Gewindemeißel. Sonst bleiben die Zähne einzelne Rillen in der Kontur.").size(12.0).color(Color32::GRAY));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ja = ui.add_enabled(v.iter().any(|x| x.1), egui::Button::new(RichText::new("Als Gewinde übernehmen").strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent())).clicked();
                nein = ui.button("Zähne so lassen").clicked();
            });
        });
        if ja {
            self.gewinde_uebernehmen();
        } else if nein {
            self.gew_frage = None;
        }
    }

    pub(super) fn gewinde_uebernehmen(&mut self) {
        let mut n = 0;
        for (g, _) in self.gew_frage.take().unwrap_or_default().into_iter().filter(|x| x.1) {
            if let Some(p) = crate::gewinde::glaetten(&self.p.base, &g) {
                self.p.base = p;
                self.p.gewinde.push(g);
                n += 1;
            }
        }
        self.sel_face = None;
        self.view.fitted = false;
        self.status = format!("{n} Gewinde übernommen. „Gewinde“ auf dieser Fläche (oder „G-Code automatisch“) nimmt die Maße aus dem Modell.");
        if let Some(a) = self.auto.as_mut() {
            a.flaechen = flaechen(&self.p);
        }
    }

    pub(super) fn auto_fenster(&mut self, ctx: &egui::Context) {
        if self.gew_frage.is_some() {
            return self.gewinde_frage(ctx);
        }
        if let Some((kopf, hin)) = &self.auto_bericht {
            let (sim, zu) = crate::uikit::auto_bericht(ctx, "auto_bericht_d", kopf, "Das Programm wurde simuliert und mit dem Drehteil verglichen.", hin, "Backen, Futter und Reitstock prüft Chiply hier nicht. Vor dem Start immer die Simulation ansehen.");
            if sim {
                self.start_sim(1);
                self.mode = Mode::Sim;
            }
            if zu {
                self.auto_bericht = None;
            }
        }
        let fertig = self.auto.as_ref().and_then(|a| a.rx.as_ref()).and_then(|r| r.try_recv().ok());
        match fertig {
            Some(Ok(e)) => return self.auto_uebernehmen(e),
            Some(Err(m)) => {
                if let Some(a) = self.auto.as_mut() {
                    a.rx = None;
                    a.fehler = Some(m);
                }
            }
            None => {}
        }
        let l = self.p.length();
        let dmax = 2.0 * self.p.base.bbox().max.y;
        let ersetzt = !self.p.ops.is_empty();
        let modell = !self.p.gewinde.is_empty();
        let Some(a) = self.auto.as_mut() else { return };
        let (mut offen, mut los, mut zu, mut neu) = (true, false, false, false);
        egui::Window::new("G-Code automatisch").id(egui::Id::new("auto_dreh")).open(&mut offen).collapsible(false).resizable(false).default_width(420.0).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Drehteil Ø{} × {} mm", fmtn(dmax), fmtn(l))).strong().size(15.0).color(crate::theme::accent()));
                neu = ui.add_enabled(a.rx.is_none(), egui::Button::new("Anderes Teil…")).clicked();
            });
            ui.add_space(6.0);
            ui.add_enabled_ui(a.rx.is_none(), |ui| {
                egui::Grid::new("auto_dreh_g").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    let f = |ui: &mut egui::Ui, v: &mut f64, max: f64| ui.add(egui::DragValue::new(v).speed(0.1).range(0.0..=max).max_decimals(2).suffix(" mm"));
                    ui.label("Rohteil Ø");
                    f(ui, &mut a.w.d, 2000.0);
                    ui.end_row();
                    ui.label("Rohteil");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut a.stange, true, "lange Stange").on_hover_text("Das Teil wird am Ende abgestochen");
                        ui.selectable_value(&mut a.stange, false, "abgelängt").on_hover_text("Das Rohteil hat eine feste Länge");
                    });
                    ui.end_row();
                    if !a.stange {
                        ui.label("Länge");
                        f(ui, &mut a.w.laenge, 20000.0);
                        ui.end_row();
                    }
                    ui.label("Bohrung im Rohteil Ø").on_hover_text("0 = volles Material, sonst Innendurchmesser vom Rohr");
                    f(ui, &mut a.w.bohrung, 2000.0);
                    ui.end_row();
                    ui.label("Aufmaß Stirnfläche");
                    f(ui, &mut a.w.aufmass, 20.0);
                    ui.end_row();
                });
                if !a.flaechen.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Gewinde").strong());
                    ui.label(RichText::new(if modell { "Im Modell erkannte Gewinde sind schon angehakt. Hier änderbar:" } else { "In der Datei stehen keine Gewinde. Hier anhaken, was eines bekommen soll:" }).size(12.0).color(Color32::GRAY));
                    egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                        for f in a.flaechen.iter_mut() {
                            ui.checkbox(&mut f.an, format!("{} {} (Ø{}, {} mm lang)", f.name, if f.innen { "innen" } else { "außen" }, fmtn(2.0 * f.r), fmtn(f.z2 - f.z1)));
                        }
                    });
                }
            });
            ui.add_space(6.0);
            if ersetzt {
                ui.label(RichText::new("Die jetzigen Schritte werden ersetzt (Strg+Z holt sie zurück).").size(12.0).color(Color32::GRAY));
            }
            if let Some(m) = &a.fehler {
                ui.colored_label(Color32::from_rgb(240, 120, 100), m);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if a.rx.is_some() {
                    ui.spinner();
                    ui.label("Arbeitspläne werden durchgerechnet …");
                } else {
                    los = ui.add(egui::Button::new(RichText::new("G-Code erzeugen").strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent())).clicked();
                }
                zu = ui.button("Abbrechen").clicked();
            });
        });
        if zu || !offen {
            self.auto = None;
        } else if los {
            self.auto_rechnen(ctx);
        } else if neu {
            self.auto = None;
            if let Some(p) = self.pick(&[("STEP-Datei", &["step", "stp", "STEP", "STP", "p21"])]) {
                self.open_path(p);
                if self.error.is_none() && !self.p.base.loops.is_empty() {
                    self.auto_oeffnen();
                }
            }
        }
    }

    /// nur für Bildschirmfotos: gleich losrechnen
    pub(super) fn auto_demo(&mut self, ctx: &egui::Context, gewinde: bool) {
        self.auto_oeffnen();
        if gewinde {
            self.auto.iter_mut().for_each(|a| a.flaechen.iter_mut().for_each(|f| f.an = true));
        }
        self.auto_rechnen(ctx);
    }
}
