//! Fenster „Bild nachzeichnen“: Vorschau mit Zoom, Einstellungen und Größe.

use super::bild::{self, Art, Bahnen, Grau, Wahl};
use super::dxf::RawPath;
use super::geom::P;
use crate::uikit::{lab, MUTED};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

pub enum Ergebnis {
    Offen,
    Zu,
    /// Konturen übernehmen; true = gleich in der Skizze öffnen
    Nehmen(Vec<RawPath>, bool),
}

type Fertig = Result<(Arc<Grau>, Wahl, Bahnen), String>;

pub struct Bild {
    pub pfad: PathBuf,
    dazu: bool,
    /// für den Laser: nur übernehmen, keine Skizze
    pub laser: bool,
    rest: usize,
    rx: Option<Receiver<Fertig>>,
    grau: Option<Arc<Grau>>,
    wahl: Option<Wahl>,
    /// zu diesen Einstellungen gehört `b`
    stand: Option<Wahl>,
    vorgabe: Option<Wahl>,
    b: Bahnen,
    fehler: Option<String>,
    tex: Option<egui::TextureHandle>,
    zeig_bild: bool,
    /// Breite und Höhe in mm
    gr: [f64; 2],
    gekoppelt: bool,
    /// Mitte in Bildpunkten und Pixel je Bildpunkt
    mitte: P,
    zoom: f64,
}

/// längste Seite der letzten Zeichnung in mm
static LETZTE: Mutex<f64> = Mutex::new(200.0);

impl Bild {
    pub fn neu(pfad: PathBuf, dazu: bool, rest: usize) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let p = pfad.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| {
                bild::laden(&p).map(|g| {
                    let (w, b) = bild::vorschlag_zu(&g);
                    (Arc::new(g), w, b)
                })
            });
            let _ = tx.send(r.unwrap_or_else(|_| Err("Das Bild lässt sich nicht nachzeichnen".into())));
        });
        Bild { pfad, dazu, laser: false, rest, rx: Some(rx), grau: None, wahl: None, stand: None, vorgabe: None, b: Bahnen::default(), fehler: None, tex: None, zeig_bild: true, gr: [0.0; 2], gekoppelt: true, mitte: P::new(0.0, 0.0), zoom: 0.0 }
    }

    /// Größe der Zeichnung in Bildpunkten
    fn masse(&self) -> Option<[f64; 2]> {
        self.b.rahmen().map(|(a, b)| [(b.x - a.x).max(1e-6), (b.y - a.y).max(1e-6)])
    }

    fn abholen(&mut self, ctx: &egui::Context) {
        if let Some(r) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.rx = None;
            match r {
                Ok((g, w, b)) => {
                    let alt = self.masse();
                    self.b = b;
                    self.stand = Some(w);
                    if self.grau.is_none() {
                        self.wahl = Some(w);
                        self.vorgabe = Some(w);
                        let im = egui::ColorImage::from_gray([g.w, g.h], &g.v);
                        self.tex = Some(ctx.load_texture("bild", im, egui::TextureOptions::LINEAR));
                        self.grau = Some(g);
                    }
                    // Maßstab behalten, auch wenn sich der Rahmen etwas ändert
                    if let Some(n) = self.masse() {
                        let mm = match alt {
                            Some(a) if self.gr[0] > 0.0 => [self.gr[0] / a[0], self.gr[1] / a[1]],
                            _ => [*LETZTE.lock().unwrap_or_else(|e| e.into_inner()) / n[0].max(n[1]); 2],
                        };
                        self.gr = [n[0] * mm[0], n[1] * mm[1]];
                    }
                }
                Err(e) => self.fehler = Some(e),
            }
        }
        // geänderte Einstellung: neu rechnen, die letzte zählt
        if self.rx.is_none() && self.wahl != self.stand {
            if let (Some(g), Some(w)) = (self.grau.clone(), self.wahl) {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let r = std::panic::catch_unwind(|| bild::nachzeichnen(&g, &w)).map(|b| (g.clone(), w, b));
                    let _ = tx.send(r.map_err(|_| "Mit diesen Einstellungen klappt es nicht".into()));
                });
                self.rx = Some(rx);
            }
        }
        if self.rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
    }

    pub fn zeigen(&mut self, ctx: &egui::Context) -> Ergebnis {
        self.abholen(ctx);
        let mut erg = Ergebnis::Offen;
        let mut offen = true;
        let voll = ctx.viewport_rect();
        egui::Area::new(egui::Id::new("bild_bg")).order(egui::Order::Middle).fixed_pos(voll.min).show(ctx, |ui| {
            let r = ui.allocate_rect(voll, Sense::click_and_drag()).rect;
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(130));
        });
        let size = Vec2::new((voll.width() - 120.0).clamp(420.0, 1200.0), (voll.height() - 130.0).clamp(320.0, 780.0));
        let name = self.pfad.file_name().unwrap_or_default().to_string_lossy().to_string();
        let w = egui::Window::new(format!("Bild nachzeichnen – {name}")).id(egui::Id::new("bildfenster")).order(egui::Order::Foreground).open(&mut offen).collapsible(false).resizable(false).fixed_size(size).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO);
        w.show(ctx, |ui| {
            ui.label(RichText::new("So kommt das Bild in die Zeichnung. Mausrad zoomt, Ziehen verschiebt, Doppelklick zeigt alles.").size(14.5).strong());
            if self.rest > 0 {
                ui.label(RichText::new(format!("Danach {} noch {} {}.", if self.rest == 1 { "kommt" } else { "kommen" }, self.rest, if self.rest == 1 { "Datei" } else { "Dateien" })).size(12.5).color(MUTED));
            }
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                let (resp, painter) = ui.allocate_painter(Vec2::new(ui.available_width() - 300.0, size.y - 60.0), Sense::click_and_drag());
                self.vorschau(ui, &resp, &painter);
                ui.vertical(|ui| {
                    ui.set_width(285.0);
                    egui::ScrollArea::vertical().id_salt("bildsp").max_height(size.y - 64.0).show(ui, |ui| {
                        if let Some(e) = self.spalte(ui) {
                            erg = e;
                        }
                    });
                });
            });
        });
        if !offen || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            erg = Ergebnis::Zu;
        }
        erg
    }

    fn vorschau(&mut self, ui: &egui::Ui, resp: &egui::Response, painter: &egui::Painter) {
        let rect = resp.rect;
        // Papier bleibt weiß, auch im hellen Modus wird hier nichts umgefärbt
        let painter = &painter.with_clip_rect(rect);
        crate::theme::protect(rect);
        painter.rect_filled(rect, 6.0, Color32::WHITE);
        let Some(g) = &self.grau else {
            let t = self.fehler.clone().unwrap_or_else(|| "Bild wird nachgezeichnet …".into());
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(16.0), Color32::from_gray(90));
            return;
        };
        let (gw, gh) = (g.w as f64, g.h as f64);
        let ganz = ((rect.width() as f64 - 30.0) / gw).min((rect.height() as f64 - 30.0) / gh);
        if self.zoom <= 0.0 || resp.double_clicked() {
            self.zoom = ganz;
            self.mitte = P::new(gw / 2.0, gh / 2.0);
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            self.mitte = P::new(self.mitte.x - d.x as f64 / self.zoom, self.mitte.y - d.y as f64 / self.zoom);
        }
        if let Some(m) = resp.hover_pos() {
            let (d, z) = ui.input(|i| (i.smooth_scroll_delta.y as f64, i.zoom_delta() as f64));
            let f = (d * 0.004).exp() * z;
            if f != 1.0 {
                let neu = (self.zoom * f).clamp(ganz * 0.5, ganz * 60.0);
                // der Punkt unter der Maus bleibt stehen
                let (dx, dy) = ((m.x - rect.center().x) as f64, (m.y - rect.center().y) as f64);
                self.mitte = P::new(self.mitte.x + dx / self.zoom - dx / neu, self.mitte.y + dy / self.zoom - dy / neu);
                self.zoom = neu;
            }
        }
        let (mitte, zoom) = (self.mitte, self.zoom);
        let sc = |p: P| Pos2::new(rect.center().x + ((p.x - mitte.x) * zoom) as f32, rect.center().y + ((p.y - mitte.y) * zoom) as f32);
        let painter = painter.with_clip_rect(rect);
        if let (true, Some(t)) = (self.zeig_bild, &self.tex) {
            let r = Rect::from_min_max(sc(P::new(0.0, 0.0)), sc(P::new(gw, gh)));
            painter.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            // Bild blass, damit die Linien gut zu sehen sind
            painter.rect_filled(r, 0.0, Color32::from_white_alpha(150));
        }
        for zu in [false, true] {
            for (p, _) in self.b.linien.iter().filter(|l| l.1 == zu) {
                let q: Vec<Pos2> = p.iter().map(|p| sc(*p)).collect();
                let s = Stroke::new(2.2f32, if zu { Color32::from_rgb(10, 90, 190) } else { Color32::from_rgb(230, 110, 0) });
                painter.add(if zu { Shape::closed_line(q, s) } else { Shape::line(q, s) });
            }
        }
        if self.rx.is_some() {
            painter.text(rect.left_top() + Vec2::new(10.0, 8.0), egui::Align2::LEFT_TOP, "wird gerechnet …", egui::FontId::proportional(13.0), Color32::from_gray(90));
        }
    }

    fn spalte(&mut self, ui: &mut egui::Ui) -> Option<Ergebnis> {
        let mut erg = None;
        let Some(mut w) = self.wahl else {
            if ui.button("Abbrechen").clicked() {
                return Some(Ergebnis::Zu);
            }
            return None;
        };
        let masse = self.masse();
        ui.label(RichText::new("Was ist zu sehen?").strong());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut w.art, Art::Linien, "Striche").on_hover_text("Jeder Strich wird zu einer einzigen Linie in seiner Mitte. Ausgemalte Stellen bekommen ihren Rand.");
            ui.selectable_value(&mut w.art, Art::Flaechen, "Flächen").on_hover_text("Der Rand von allem Dunklen, für ausgefüllte Formen, Schattenbilder und Schrift.");
        });
        ui.add_space(8.0);
        ui.label(RichText::new("Größe").strong());
        egui::Grid::new("bildgr").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            for (i, t) in ["Breite", "Höhe"].into_iter().enumerate() {
                ui.label(t);
                let vor = self.gr[i];
                let r = ui.add_enabled(masse.is_some(), egui::DragValue::new(&mut self.gr[i]).speed(0.5).range(1.0..=5000.0).max_decimals(2).suffix(" mm").custom_parser(|t| t.trim().trim_end_matches("mm").trim().replace(',', ".").parse().ok()).custom_formatter(|n, _| crate::uikit::komma(n, 1)));
                if r.changed() && self.gekoppelt && vor > 0.0 {
                    let f = self.gr[i] / vor;
                    self.gr[1 - i] = (self.gr[1 - i] * f).clamp(0.1, 50000.0);
                }
                ui.end_row();
            }
        });
        if ui.checkbox(&mut self.gekoppelt, "Seitenverhältnis halten").changed() && self.gekoppelt {
            if let Some(m) = masse {
                self.gr[1] = self.gr[0] * m[1] / m[0];
            }
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Erkennen").strong());
        ui.spacing_mut().slider_width = 170.0;
        let mut hell = w.schwelle / 2.55;
        lab(ui, "Schwarz-Weiß-Schwelle", "Links zählen auch blasse Striche, rechts nur ganz dunkle.");
        if ui.add(egui::Slider::new(&mut hell, 4.0..=96.0).fixed_decimals(0).suffix(" %")).changed() && (hell - w.schwelle / 2.55).abs() > 0.4 {
            w.schwelle = hell * 2.55;
        }
        lab(ui, "Glätten", "0 folgt jedem Zittern und jeder Pixelstufe, 10 macht ganz ruhige Linien. Ecken werden dabei runder.");
        ui.add(egui::Slider::new(&mut w.glatt, 0.0..=10.0).fixed_decimals(0));
        // Längen in mm anzeigen, gerechnet wird in Bildpunkten
        let mm = masse.map_or(0.1, |m| self.gr[0] / m[0]).max(1e-6);
        let mut klein = w.klein * mm;
        lab(ui, "Flecken weglassen bis", "Kleinere Punkte, Löcher und Strichreste kommen nicht mit.");
        let seite = self.grau.as_ref().map_or(1000.0, |g| g.w.max(g.h) as f64);
        if ui.add(egui::Slider::new(&mut klein, 0.0..=seite / 15.0 * mm).max_decimals(1).suffix(" mm")).changed() && (klein - w.klein * mm).abs() > 0.051 {
            w.klein = klein / mm;
        }
        if w.art == Art::Linien {
            let mut l = w.luecke * mm;
            lab(ui, "Lücken schließen bis", "Verbindet Strichenden, die nicht ganz zusammenlaufen, damit der Umriss geschlossen ist.");
            if ui.add(egui::Slider::new(&mut l, 0.0..=seite / 8.0 * mm).max_decimals(1).suffix(" mm")).changed() && (l - w.luecke * mm).abs() > 0.051 {
                w.luecke = l / mm;
            }
            ui.checkbox(&mut w.rand, "Außenrand als eine Kontur").on_hover_text("Der äußere Umriss wird eine geschlossene Kontur zum Ausschneiden, auch wenn innen Striche daran anstoßen.");
            ui.checkbox(&mut w.nur_zu, "Nur geschlossene Konturen").on_hover_text("Offene Striche (orange) weglassen. Zum Gravieren kannst du sie behalten.");
        }
        ui.checkbox(&mut w.umkehren, "Hell auf dunkel").on_hover_text("Für helle Striche auf dunklem Grund");
        ui.checkbox(&mut w.foto, "Foto: Schatten ausgleichen").on_hover_text("Für abfotografiertes Papier mit ungleichem Licht");
        ui.checkbox(&mut self.zeig_bild, "Bild unter den Linien zeigen");
        if self.vorgabe != Some(w) && ui.small_button("Vorschlag wiederherstellen").clicked() {
            w = self.vorgabe.unwrap();
        }
        self.wahl = Some(w);
        ui.add_space(8.0);
        let zu = self.b.linien.iter().filter(|l| l.1).count();
        let auf = self.b.linien.len() - zu;
        ui.label(RichText::new(format!("{} geschlossene {}", zu, if zu == 1 { "Kontur" } else { "Konturen" })).color(crate::theme::accent()));
        if auf > 0 {
            ui.label(RichText::new(format!("{} {} (orange)", auf, if auf == 1 { "offener Strich" } else { "offene Striche" })).color(Color32::from_rgb(230, 110, 0)));
        }
        if self.rx.is_none() && self.b.umriss_offen() {
            ui.label(RichText::new("Hinweis: Der Umriss ist nicht geschlossen. Versuch „Lücken schließen“ weiter nach rechts. Du kannst die Linien auch so übernehmen und selbst schließen.").color(Color32::from_rgb(230, 110, 0)));
        }
        if zu + auf == 0 && self.rx.is_none() {
            ui.label(RichText::new("Nichts gefunden. Verschiebe die Schwelle oder probier „Hell auf dunkel“.").color(Color32::from_rgb(230, 110, 0)));
        }
        if let Some(f) = &self.fehler {
            ui.label(RichText::new(f).color(Color32::from_rgb(220, 80, 60)));
        }
        ui.add_space(6.0);
        let da = masse.filter(|_| self.rx.is_none() && self.wahl == self.stand).map(|m| (self.gr[0] / m[0], self.gr[1] / m[1]));
        let b = egui::Button::new(RichText::new(if self.laser { "In den Laser übernehmen" } else if self.dazu { "Zur Zeichnung dazu" } else { "In Fräsen übernehmen" }).strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent());
        if ui.add_enabled(da.is_some(), b).clicked() {
            *LETZTE.lock().unwrap_or_else(|e| e.into_inner()) = self.gr[0].max(self.gr[1]);
            erg = da.map(|(x, y)| Ergebnis::Nehmen(self.b.zeichnung(x, y), false));
        }
        if auf > 0 && !self.laser {
            let b = ui.add_enabled(da.is_some(), egui::Button::new("Übernehmen und in der Skizze schließen"));
            if b.on_hover_text("Öffnet die Konturen gleich als Skizze. Dort ziehst du die Enden zusammen oder zeichnest das fehlende Stück als Linie oder Bogen.").clicked() {
                *LETZTE.lock().unwrap_or_else(|e| e.into_inner()) = self.gr[0].max(self.gr[1]);
                erg = da.map(|(x, y)| Ergebnis::Nehmen(self.b.zeichnung(x, y), true));
            }
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(da.is_some(), egui::Button::new("DXF speichern…")).clicked() {
                let stem = self.pfad.file_stem().unwrap_or_default().to_string_lossy();
                let mut dl = rfd::FileDialog::new().add_filter("DXF", &["dxf"]).set_file_name(format!("{stem}.dxf"));
                if let Some(d) = self.pfad.parent() {
                    dl = dl.set_directory(d);
                }
                if let (Some(p), Some((x, y))) = (dl.save_file(), da) {
                    self.fehler = std::fs::write(&p, bild::als_dxf(&self.b.zeichnung(x, y))).err().map(|e| format!("DXF konnte nicht gespeichert werden: {e}"));
                }
            }
            if ui.button("Abbrechen").clicked() {
                erg = Some(Ergebnis::Zu);
            }
        });
        erg
    }
}
