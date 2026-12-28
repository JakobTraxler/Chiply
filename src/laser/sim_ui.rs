//! Simulation: Programm abspielen, Brandbild entsteht wie auf dem Material.

use super::app::{bauraum, titel, Ansicht, Fertig, BLAU, GELB, ROT};
use super::geraet::Geraet;
use super::job::Satz;
use super::zeit::dauer_text;
use crate::fraes::geom::*;
use crate::icons::Icon;
use crate::uikit::{komma, MUTED, TXT};
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::sync::Arc;

pub struct SimUi {
    pub ansicht: Ansicht,
    t: f64,
    laeuft: bool,
    tempo: f64,
    /// Brandbild: Dunkelheit je Punkt
    bild: Vec<u8>,
    gr: [usize; 2],
    pro: f64,
    /// bis hierher ist es gezeichnet (Satz, Zeit)
    bis: (usize, f64),
    tex: Option<egui::TextureHandle>,
    frisch: bool,
    zu: Option<Arc<Fertig>>,
    /// höchste Leistung und Überschriften des Programms
    max: f32,
    schritte: Vec<(usize, String)>,
}

impl Default for SimUi {
    fn default() -> Self {
        SimUi { ansicht: Ansicht::neu(), t: f64::INFINITY, laeuft: false, tempo: 20.0, bild: Vec::new(), gr: [0, 0], pro: 1.0, bis: (0, 0.0), tex: None, frisch: true, zu: None, max: 1.0, schritte: Vec::new() }
    }
}

/// Stelle zur Zeit t: Satz und Anteil
pub fn stelle(f: &Fertig, t: f64) -> (usize, f64) {
    let i = f.zeiten.partition_point(|z| (*z as f64) <= t);
    if i >= f.zeiten.len() {
        return (f.zeiten.len(), 0.0);
    }
    let t0 = if i == 0 { 0.0 } else { f.zeiten[i - 1] as f64 };
    (i, ((t - t0) / (f.zeiten[i] as f64 - t0).max(1e-9)).clamp(0.0, 1.0))
}

/// Kopfposition vor Satz i
fn vor(f: &Fertig, i: usize) -> P {
    f.job.saetze[..i.min(f.job.saetze.len())].iter().rev().find_map(|s| match s {
        Satz::Fahr(q) => Some(*q),
        Satz::Linie { nach, .. } => Some(*nach),
        _ => None,
    }).unwrap_or(f.start)
}

impl SimUi {
    pub fn neu(&mut self) {
        self.zu = None;
        self.t = f64::INFINITY;
        self.laeuft = false;
    }

    fn leeren(&mut self, g: &Geraet) {
        self.pro = (2400.0 / g.feld[0].max(g.feld[1])).min(8.0);
        self.gr = [(g.feld[0] * self.pro).ceil() as usize, (g.feld[1] * self.pro).ceil() as usize];
        self.bild = vec![0; self.gr[0] * self.gr[1]];
        self.bis = (0, 0.0);
        self.frisch = true;
    }

    fn strich(&mut self, a: P, b: P, v: u8) {
        let (w, h) = (self.gr[0] as i64, self.gr[1] as i64);
        let n = (a.dist(b) * self.pro).ceil().max(1.0) as usize;
        for k in 0..=n {
            let q = a.lerp(b, k as f64 / n as f64);
            let (x, y) = ((q.x * self.pro) as i64, h - 1 - (q.y * self.pro) as i64);
            if x >= 0 && y >= 0 && x < w && y < h {
                let p = &mut self.bild[(y * w + x) as usize];
                *p = (*p).max(v);
            }
        }
        self.frisch = true;
    }

    fn brennen(&mut self, f: &Fertig, g: &Geraet, t: f64) {
        if t < self.bis.1 - 1e-9 {
            self.leeren(g);
        }
        let (ende, anteil) = stelle(f, t);
        let (von, _) = stelle(f, self.bis.1);
        let mut pos = vor(f, von);
        let max = self.max;
        for i in von..=ende {
            let Some(s) = f.job.saetze.get(i) else { break };
            match s {
                Satz::Fahr(q) => {
                    if i < ende {
                        pos = *q;
                    }
                }
                Satz::Linie { nach, s, .. } => {
                    let q = if i < ende { *nach } else { pos.lerp(*nach, anteil) };
                    if *s > 0.0 {
                        self.strich(pos, q, (90.0 + 165.0 * s / max) as u8);
                    }
                    pos = *nach;
                }
                _ => {}
            }
        }
        self.bis = (ende, t);
    }

    pub fn zeigen(&mut self, ctx: &egui::Context, f: Option<Arc<Fertig>>, g: &Geraet, rechnet: bool) {
        let ende = f.as_ref().map_or(0.0, |f| f.dauer());
        if let Some(f) = &f {
            if self.zu.as_ref().map_or(true, |z| !Arc::ptr_eq(z, f)) {
                self.zu = Some(f.clone());
                self.max = f.job.saetze.iter().fold(1.0f32, |m, s| if let Satz::Linie { s, .. } = s { m.max(*s) } else { m });
                self.schritte = f.job.saetze.iter().enumerate().filter_map(|(i, s)| if let Satz::Text(t) = s { Some((i, t.clone())) } else { None }).take(200).collect();
                self.leeren(g);
                self.t = ende;
            }
            if self.laeuft {
                self.t += ctx.input(|i| i.stable_dt.min(0.1) as f64) * self.tempo;
                if self.t >= ende {
                    self.t = ende;
                    self.laeuft = false;
                }
                ctx.request_repaint();
            }
            self.t = self.t.clamp(0.0, ende);
            let f = f.clone();
            let t = self.t;
            if t != self.bis.1 || self.bis.0 == 0 {
                self.brennen(&f, g, t);
            }
        }
        egui::TopBottomPanel::bottom("laser_sim_zeit").show(ctx, |ui| self.zeitleiste(ui, ende));
        self.schritte_links(ctx, f.as_deref());
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(24, 26, 30))).show(ctx, |ui| {
            let (resp, p) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
            let r = resp.rect;
            if !self.ansicht.passt {
                let mut b = BBox::empty();
                b.add(P::new(0.0, 0.0));
                b.add(P::new(g.feld[0], g.feld[1]));
                self.ansicht.einpassen(b, r, [24.0, 24.0, 24.0, 40.0]);
            }
            self.ansicht.bedienen(ui, &resp, r);
            bauraum(&p, r, &self.ansicht, g, None);
            let Some(f) = f else {
                p.text(r.center(), Align2::CENTER_CENTER, if rechnet { "wird gerechnet …" } else { "Noch nichts zu lasern" }, FontId::proportional(17.0), MUTED);
                return;
            };
            if self.frisch && !self.bild.is_empty() {
                let v: Vec<Color32> = self.bild.iter().map(|d| Color32::from_rgba_unmultiplied(214, 150, 86, *d)).collect();
                let im = egui::ColorImage::new(self.gr, v);
                match &mut self.tex {
                    Some(t) => t.set(im, egui::TextureOptions::LINEAR),
                    None => self.tex = Some(ctx.load_texture("laser_brand", im, egui::TextureOptions::LINEAR)),
                }
                self.frisch = false;
            }
            if let Some(t) = &self.tex {
                let q = Rect::from_two_pos(self.ansicht.pos(r, P::new(0.0, 0.0)), self.ansicht.pos(r, P::new(self.gr[0] as f64 / self.pro, self.gr[1] as f64 / self.pro)));
                p.image(t.id(), q, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            // Kopf
            let (i, k) = stelle(&f, self.t);
            let a = vor(&f, i);
            let (q, an, _, _) = match f.job.saetze.get(i) {
                Some(Satz::Fahr(n)) => (a.lerp(*n, k), false, 0.0, 0.0),
                Some(Satz::Linie { nach, s, v }) => (a.lerp(*nach, k), *s > 0.0, *v, *s),
                _ => (a, false, 0.0, 0.0),
            };
            kopf(&p, self.ansicht.pos(r, q), an);
        });
    }

    /// links: wo der Kopf steht und die Schritte des Programms
    fn schritte_links(&mut self, ctx: &egui::Context, f: Option<&Fertig>) {
        crate::band::baum(ctx, "laser_baum", |ui| {
            let Some(f) = f else { return };
            let (i, k) = stelle(f, self.t);
            let a = vor(f, i);
            let (q, an, v, s) = match f.job.saetze.get(i) {
                Some(Satz::Fahr(n)) => (a.lerp(*n, k), false, 0.0, 0.0),
                Some(Satz::Linie { nach, s, v }) => (a.lerp(*nach, k), *s > 0.0, *v, *s),
                _ => (a, false, 0.0, 0.0),
            };
            titel(ui, "Laserkopf");
            ui.label(RichText::new(format!("X {}   Y {}", komma(q.x, 1), komma(q.y, 1))).monospace().size(15.0).color(TXT));
            ui.label(RichText::new(if an { format!("Laser {} % · {} mm/s", komma(s as f64, 0), komma(v as f64, 0)) } else { "Laser aus".into() }).color(if an { ROT } else { MUTED }));
            crate::band::abschnitt(ui, "Schritte");
            let jetzt = self.schritte.iter().rev().find(|s| s.0 <= i).map(|s| s.0);
            for (i, t) in self.schritte.clone() {
                if crate::band::zeile(ui, i, crate::band::Zeile { text: &t, gewaehlt: jetzt == Some(i), ..Default::default() }).resp.clicked() {
                    self.t = f.zeiten[i] as f64 + 1e-3;
                    self.laeuft = false;
                }
            }
            for h in f.job.fehler.iter() {
                ui.label(RichText::new(h).color(GELB));
            }
        });
    }

    fn start_pause(&mut self, ende: f64) {
        if !self.laeuft && self.t >= ende - 1e-6 {
            self.t = 0.0;
        }
        self.laeuft = !self.laeuft;
    }

    /// Knöpfe im Reiter „Simulation“
    pub fn band(&mut self, ui: &mut Ui, ende: f64) {
        use crate::band::{gross, gruppe, stapel};
        let da = ende > 0.0;
        gruppe(ui, "Abspielen", |ui| {
            if gross(ui, Icon::First, "Anfang", "Zum Anfang", false, da) {
                self.t = 0.0;
                self.laeuft = false;
            }
            if gross(ui, if self.laeuft { Icon::Halt } else { Icon::Play }, if self.laeuft { "Pause" } else { "Abspielen" }, "Programm abspielen (Leertaste)", self.laeuft, da) {
                self.start_pause(ende);
            }
            if gross(ui, Icon::Last, "Ende", "Fertiges Teil zeigen", false, da) {
                self.t = ende;
                self.laeuft = false;
            }
        });
        gruppe(ui, "Tempo", |ui| stapel(ui, |ui| {
            ui.add_space(16.0);
            ui.spacing_mut().slider_width = 130.0;
            ui.add(egui::Slider::new(&mut self.tempo, 1.0..=500.0).logarithmic(true).custom_formatter(|v, _| format!("{}×", v.round())));
        }));
    }

    fn zeitleiste(&mut self, ui: &mut Ui, ende: f64) {
        if ende > 0.0 && !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Space)) {
            self.start_pause(ende);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut t = if self.t.is_finite() { self.t } else { ende };
            let g = ui.painter().layout_no_wrap(format!("{} von {}", dauer_text(t), dauer_text(ende)), FontId::proportional(13.0), TXT);
            ui.spacing_mut().slider_width = (ui.available_width() - g.size().x - 26.0).max(50.0);
            if ui.add_enabled(da_zeit(ende), egui::Slider::new(&mut t, 0.0..=ende.max(1e-3)).show_value(false)).changed() {
                self.t = t;
                self.laeuft = false;
            }
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(r.min, g, TXT);
        });
        ui.add_space(4.0);
    }
}

fn da_zeit(ende: f64) -> bool {
    ende > 0.0
}

/// Laserkopf als Fadenkreuz, beim Lasern rot
pub fn kopf(p: &egui::Painter, q: Pos2, an: bool) {
    let c = if an { ROT } else { BLAU };
    p.circle_stroke(q, 9.0, Stroke::new(2.0f32, c));
    for d in [Vec2::new(1.0, 0.0), Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(0.0, -1.0)] {
        p.line_segment([q + d * 5.0, q + d * 15.0], Stroke::new(1.5f32, c));
    }
    if an {
        p.circle_filled(q, 3.0, c);
    }
}
