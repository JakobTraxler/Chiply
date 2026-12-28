//! Webcam anzeigen und kalibrieren.

use super::app::{knopf, App, Modus, GELB, ROT};
use super::geraet::Geraet;
use super::kamera::{Draufsicht, Farbbild, Kalib};
use super::test;
use crate::fraes::geom::P;
use crate::uikit::{komma, MUTED, TXT};
use egui::{Align2, Color32, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Teil {
    neu: Option<Farbbild>,
    fehler: Option<String>,
}

/// Kamera in einem eigenen Thread
struct Quelle {
    name: String,
    halt: Arc<AtomicBool>,
    teil: Arc<Mutex<Teil>>,
}

impl Drop for Quelle {
    fn drop(&mut self) {
        self.halt.store(true, Ordering::Relaxed);
    }
}

impl Quelle {
    fn neu(name: &str, ctx: egui::Context) -> Quelle {
        let q = Quelle { name: name.into(), halt: Default::default(), teil: Default::default() };
        let (n, halt, teil) = (q.name.clone(), q.halt.clone(), q.teil.clone());
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                super::aufnahme::laufen(&n, &halt, &mut |b| {
                    teil.lock().unwrap_or_else(|e| e.into_inner()).neu = Some(b);
                    ctx.request_repaint();
                })
            }));
            if let Err(e) = r.unwrap_or_else(|_| Err("Die Kamera ist unerwartet ausgefallen.".into())) {
                teil.lock().unwrap_or_else(|e| e.into_inner()).fehler = Some(e);
                ctx.request_repaint();
            }
        });
        q
    }
}

#[derive(Default)]
pub struct KameraUi {
    quelle: Option<Quelle>,
    roh: Option<Farbbild>,
    roh_tex: Option<egui::TextureHandle>,
    oben: Option<(Kalib, [f64; 2], Draufsicht)>,
    oben_tex: Option<egui::TextureHandle>,
    fehler: Option<String>,
    liste: Option<Vec<String>>,
    /// Kalibrieren: angeklickte Punkte
    punkte: Option<Vec<P>>,
    letzte: Option<Instant>,
    ergebnis: Option<Result<Kalib, String>>,
}

impl KameraUi {
    pub fn offen(&self) -> bool {
        self.punkte.is_some()
    }

    /// neues Kamerabild abholen, wenn die Kamera gebraucht wird
    pub fn bild_holen(&mut self, ctx: &egui::Context, g: &Geraet, live: bool) {
        let k = &g.kamera;
        let braucht = !k.name.is_empty() && (k.an && k.kalib.is_some() || self.punkte.is_some() || live);
        if !braucht {
            self.quelle = None;
            return;
        }
        if self.quelle.as_ref().map_or(true, |q| q.name != k.name) {
            self.fehler = None;
            self.quelle = Some(Quelle::neu(&k.name, ctx.clone()));
        }
        let (neu, fehler) = {
            let mut t = self.quelle.as_ref().unwrap().teil.lock().unwrap_or_else(|e| e.into_inner());
            (t.neu.take(), t.fehler.take())
        };
        if fehler.is_some() {
            self.fehler = fehler;
        }
        let Some(b) = neu else { return };
        self.letzte = Some(Instant::now());
        let farbe = |w: usize, h: usize, rgb: &[u8]| egui::ColorImage::from_rgb([w, h], rgb);
        let setzen = |t: &mut Option<egui::TextureHandle>, n: &str, im: egui::ColorImage| match t {
            Some(t) => t.set(im, egui::TextureOptions::LINEAR),
            None => *t = Some(ctx.load_texture(n, im, egui::TextureOptions::LINEAR)),
        };
        if self.punkte.is_some() || live {
            setzen(&mut self.roh_tex, "kamera_roh", farbe(b.w, b.h, &b.rgb));
        }
        if let (Some(c), true) = (k.kalib, k.an) {
            if self.oben.as_ref().map_or(true, |o| o.0 != c || o.1 != g.feld || !o.2.passt(&b)) {
                self.oben = Draufsicht::neu(&c, g.feld, [b.w, b.h]).map(|d| (c, g.feld, d));
                if self.oben.is_none() {
                    self.fehler = Some("Die Kamera liefert ein anderes Bildformat als beim Kalibrieren. Bitte neu kalibrieren.".into());
                }
            }
            if let Some((_, _, d)) = &self.oben {
                setzen(&mut self.oben_tex, "kamera_oben", farbe(d.w, d.h, &d.rechnen(&b)));
            }
        }
        self.roh = Some(b);
    }

    pub fn draufsicht(&self, g: &Geraet) -> Option<(egui::TextureId, f32)> {
        if !g.kamera.an || g.kamera.kalib.is_none() || self.oben.is_none() {
            return None;
        }
        self.oben_tex.as_ref().map(|t| (t.id(), if g.kamera.deckkraft > 0.0 { g.kamera.deckkraft as f32 / 100.0 } else { 0.85 }))
    }
}

impl App {
    /// Live-Bild der Webcam, unentzerrt. Geht auch ohne Einmessen.
    pub(super) fn live_fenster(&mut self, ctx: &egui::Context, platz: Rect) {
        if !self.g().kamera.live {
            return;
        }
        let mut offen = true;
        let v = self.kamera.roh.as_ref().map_or(0.75, |b| b.h as f32 / b.w.max(1) as f32);
        egui::Window::new("Live-Bild").id(Id::new("kamera_live")).open(&mut offen).collapsible(true).resizable(true).default_width(360.0).default_pos(platz.right_top() + Vec2::new(-390.0, 10.0)).constrain_to(platz).show(ctx, |ui| {
            let b = ui.available_width().max(160.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(b, b * v), Sense::hover());
            crate::theme::protect(r);
            let p = ui.painter();
            p.rect_filled(r, 0.0, Color32::BLACK);
            let alt = self.kamera.letzte.map_or(true, |t| t.elapsed() > Duration::from_secs(3));
            if let Some(t) = self.kamera.roh_tex.as_ref().filter(|_| !alt || self.kamera.fehler.is_none()) {
                p.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                if alt {
                    p.text(r.left_top() + Vec2::splat(8.0), Align2::LEFT_TOP, "kein neues Bild", FontId::proportional(14.0), Color32::from_rgb(255, 200, 80));
                }
            } else {
                let t = self.kamera.fehler.clone().unwrap_or_else(|| "Kamera wird geöffnet …".into());
                let g = p.layout(t, FontId::proportional(14.0), Color32::from_gray(210), r.width() - 20.0);
                p.galley(r.center() - g.size() / 2.0, g, Color32::from_gray(210));
            }
        });
        ctx.request_repaint_after(Duration::from_millis(500));
        if !offen {
            self.g_mut().kamera.live = false;
        }
    }

    /// Abschnitt in den Geräteeinstellungen
    pub(super) fn kamera_ein(&mut self, ui: &mut egui::Ui) {
        if self.kamera.liste.is_none() {
            self.kamera.liste = Some(super::aufnahme::liste());
        }
        let l = self.kamera.liste.clone().unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label("Kamera");
            let k = &mut self.daten.geraete[self.daten.aktiv].kamera;
            egui::ComboBox::from_id_salt("l_kam").selected_text(if k.name.is_empty() { "keine" } else { &k.name }).width(260.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut k.name, String::new(), "keine");
                for n in &l {
                    ui.selectable_value(&mut k.name, n.clone(), n);
                }
            });
            if ui.button("Neu suchen").clicked() {
                self.kamera.liste = None;
            }
        });
        let k = self.g().kamera.clone();
        if l.is_empty() {
            ui.label(RichText::new("Keine Kamera gefunden. Ist sie angesteckt und in den Windows-Einstellungen für Programme freigegeben?").color(MUTED));
        }
        if k.name.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            if ui.button(if k.kalib.is_some() { "Neu kalibrieren…" } else { "Kalibrieren…" }).clicked() {
                self.kamera.punkte = Some(Vec::new());
                self.kamera.ergebnis = None;
            }
            match &k.kalib {
                Some(c) => ui.label(RichText::new(format!("kalibriert, Abweichung rund {} mm", komma(c.fehler, 2))).color(MUTED)),
                None => ui.label(RichText::new("noch nicht kalibriert").color(GELB)),
            };
        });
        if k.kalib.is_some() {
            let k = &mut self.daten.geraete[self.daten.aktiv].kamera;
            ui.checkbox(&mut k.an, "Draufsicht im Bauraum zeigen");
            let mut d = if k.deckkraft > 0.0 { k.deckkraft } else { 85.0 };
            if ui.add(egui::Slider::new(&mut d, 10.0..=100.0).text("Deckkraft %").max_decimals(0)).changed() {
                k.deckkraft = d;
            }
        }
        if let Some(e) = &self.kamera.fehler {
            ui.label(RichText::new(e).color(ROT));
        }
    }

    /// Fenster zum Kalibrieren
    pub fn kamera_fenster(&mut self, ctx: &egui::Context) {
        let Some(mut pu) = self.kamera.punkte.take() else { return };
        let (mut offen, mut kreuze) = (true, false);
        let g = self.g().clone();
        let voll = ctx.viewport_rect();
        egui::Window::new("Kamera kalibrieren").id(Id::new("kamera_kal")).order(egui::Order::Foreground).open(&mut offen).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.set_width((voll.width() - 200.0).clamp(500.0, 1180.0));
            ui.label("1. Papier oder Karton über den ganzen Bauraum legen und die neun Kreuze lasern. Die Oberfläche soll so hoch liegen wie später dein Material.");
            kreuze = knopf(ui, "Kreuze an Maschine", true).clicked();
            ui.label(format!("2. Danach die Kreuze im Kamerabild der Reihe nach anklicken: jetzt {}.", if pu.len() < 9 { format!("Kreuz {}", pu.len() + 1) } else { "fertig".into() }));
            ui.add_space(4.0);
            let gr = Vec2::new(ui.available_width(), (voll.height() - 330.0).clamp(240.0, 640.0));
            let (resp, p) = ui.allocate_painter(gr, Sense::click());
            crate::theme::protect(resp.rect);
            let p = p.with_clip_rect(resp.rect);
            p.rect_filled(resp.rect, 0.0, Color32::BLACK);
            match (&self.kamera.roh_tex, &self.kamera.roh) {
                (Some(t), Some(b)) => {
                    let k = (gr.x / b.w as f32).min(gr.y / b.h as f32);
                    let r = Rect::from_center_size(resp.rect.center(), Vec2::new(b.w as f32 * k, b.h as f32 * k));
                    p.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    let sc = |q: P| r.min + Vec2::new(q.x as f32 * k, q.y as f32 * k);
                    for (i, q) in pu.iter().enumerate() {
                        p.circle_stroke(sc(*q), 7.0, Stroke::new(2.0f32, Color32::from_rgb(0, 230, 120)));
                        p.text(sc(*q) + Vec2::new(10.0, -10.0), Align2::LEFT_BOTTOM, (i + 1).to_string(), FontId::proportional(16.0), Color32::from_rgb(0, 230, 120));
                    }
                    if let Some(m) = resp.hover_pos().filter(|m| r.contains(*m)) {
                        // Lupe zum genauen Treffen
                        let (l, z) = (62.0, 4.0 * k);
                        let c = if m.x > resp.rect.center().x { resp.rect.left_top() } else { resp.rect.right_top() - Vec2::new(2.0 * l, 0.0) } + Vec2::splat(l);
                        let o = (m - r.min) / k;
                        let h = l / z;
                        let uv = |x: f32, y: f32| Pos2::new(x / b.w as f32, y / b.h as f32);
                        let lr = Rect::from_center_size(c, Vec2::splat(2.0 * l));
                        p.image(t.id(), lr, Rect::from_min_max(uv(o.x - h, o.y - h), uv(o.x + h, o.y + h)), Color32::WHITE);
                        p.rect_stroke(lr, 0.0, Stroke::new(1.5f32, Color32::WHITE), egui::StrokeKind::Inside);
                        p.line_segment([c - Vec2::new(l, 0.0), c + Vec2::new(l, 0.0)], Stroke::new(1.0f32, Color32::from_rgb(0, 230, 120)));
                        p.line_segment([c - Vec2::new(0.0, l), c + Vec2::new(0.0, l)], Stroke::new(1.0f32, Color32::from_rgb(0, 230, 120)));
                        if resp.clicked() && pu.len() < 9 {
                            pu.push(P::new(o.x as f64, o.y as f64));
                            if pu.len() == 9 {
                                self.kamera.ergebnis = Some(Kalib::neu(&test::kreuze(&g), &pu, b.w as f64, b.h as f64));
                            }
                        }
                    }
                }
                _ => {
                    let t = self.kamera.fehler.clone().unwrap_or_else(|| "Kamera wird geöffnet …".into());
                    p.text(resp.rect.center(), Align2::CENTER_CENTER, t, FontId::proportional(16.0), Color32::from_gray(200));
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!pu.is_empty(), egui::Button::new("Letzten Punkt zurück")).clicked() {
                    pu.pop();
                    self.kamera.ergebnis = None;
                }
                match self.kamera.ergebnis.clone() {
                    Some(Ok(k)) => {
                        ui.label(RichText::new(format!("Abweichung rund {} mm", komma(k.fehler, 2))).color(if k.fehler < 1.0 { TXT } else { GELB }));
                        if knopf(ui, "Übernehmen", true).clicked() {
                            let d = &mut self.daten.geraete[self.daten.aktiv].kamera;
                            d.kalib = Some(k);
                            d.an = true;
                            self.kamera.ergebnis = None;
                            pu.clear();
                            // Fenster zu
                            ui.ctx().data_mut(|d| d.insert_temp(Id::new("kam_zu"), true));
                        }
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(ROT));
                    }
                    None => {}
                }
            });
        });
        let fertig = ctx.data_mut(|d| d.remove_temp::<bool>(Id::new("kam_zu"))).unwrap_or(false);
        if offen && !fertig {
            self.kamera.punkte = Some(pu);
        }
        if kreuze {
            let mut w = self.material().linie;
            w.n = 1;
            let z = self.tisch_z(false);
            self.pruefjob("Kreuze für die Kamera", test::kreuze_job(&g, &w, z));
            if self.modus == Modus::Geraet {
                self.kamera.punkte = None;
            }
        }
        // ohne neue Bilder trotzdem weiterzeichnen, damit die Lupe folgt
        if self.kamera.letzte.map_or(false, |t| t.elapsed() < Duration::from_secs(2)) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}
