//! „G-Code automatisch“ ohne 3D-Teil: Die Tiefe jeder Kontur gibt man selbst an, den Rest macht die gleiche Automatik.

use super::super::auto::{self, Boden, Wunsch};
use super::*;
use crate::uikit::{card, dvk, komma, LINE, MUTED};
use std::sync::mpsc::{channel, Receiver};

/// gleiche Konturen zusammen
struct Zeile {
    ids: Vec<usize>,
    name: String,
    /// ganz außen
    aussen: bool,
    boden: Boden,
    tiefe: f64,
    /// möglicher Gewindename, Kernloch-Ø, gewünscht
    gewinde: Option<(&'static str, f64)>,
    schneiden: bool,
    /// merkt sich die Angaben für das nächste Mal
    key: String,
}

pub struct AutoZ {
    zeilen: Vec<Zeile>,
    rohteil: Rohteil,
    /// Rohteil war schon eingezeichnet: nur die Dicke fehlt
    roh_da: bool,
    durch: f64,
    stege: bool,
    offen: usize,
    maus: Option<usize>,
    lauf: Option<(Receiver<Result<auto::Ergebnis, String>>, std::sync::Arc<super::super::stand::Stand>, std::time::Instant)>,
    fehler: Option<String>,
}

impl App {
    pub(super) fn auto_zeichnung_auf(&mut self) {
        analyze_nesting(&mut self.project.contours);
        let p = &self.project;
        let roh_da = p.stock.is_some();
        let bb = p.part_bbox();
        let rohteil = p.stock.clone().unwrap_or_else(|| {
            let d = p.tools.iter().filter(|t| t.kind == ToolKind::Schaftfraeser && t.diameter <= 12.0).map(|t| t.diameter).fold(3.0, f64::max) + 2.0;
            let rund = |v: f64| ((v + 2.0 * d) / 5.0).ceil() * 5.0;
            Rohteil { rund: false, c: bb.center(), w: rund(bb.max.x - bb.min.x), h: rund(bb.max.y - bb.min.y), z: 0.0 }
        });
        let dicke = if rohteil.z > 0.0 { rohteil.z } else { p.ops.iter().map(|o| o.depth - o.z_top).fold(0.0, f64::max).max(0.0) };
        let dicke = if dicke > 0.0 { (dicke * 10.0).round() / 10.0 } else { 10.0 };
        let mut z: Vec<(Zeile, [f64; 3])> = Vec::new();
        for (i, c) in p.contours.iter().enumerate().filter(|(_, c)| c.closed && c.pts.len() > 2) {
            let b = c.bbox();
            let form = match c.circle {
                Some((_, r)) => [2.0 * r, 0.0, 0.0],
                None => [area(&c.pts).abs().sqrt(), perimeter(&c.pts, true), 1.0],
            };
            let gleich = |f: &[f64; 3]| (f[0] - form[0]).abs() < 0.02 && (f[1] - form[1]).abs() < 0.05 && f[2] == form[2];
            let kinder = p.contours.iter().any(|k| k.closed && k.parent == Some(i));
            // Ebene gehört zum Schlüssel: ein Loch im Teil ist etwas anderes als eine Scheibe daneben
            let art = format!("{}{}", c.depth.min(9), kinder as u8);
            if let Some((r, _)) = z.iter_mut().find(|(r, f)| gleich(f) && r.key.starts_with(&art)) {
                r.ids.push(i);
                continue;
            }
            let name = match c.circle {
                Some((_, r)) => format!("Kreis Ø{}", komma(2.0 * r, 2)),
                None => format!("{} × {}", komma(b.max.x - b.min.x, 1), komma(b.max.y - b.min.y, 1)),
            };
            let key = format!("{art}|{name}");
            let aussen = c.parent.is_none();
            // Vorschlag: außen Teil, darin Durchbruch; mit etwas darin eher eine Tasche; darin wieder stehen lassen
            let boden = if aussen { Boden::Steht } else if c.depth % 2 == 1 { if kinder { Boden::Tief(0.0) } else { Boden::Durch } } else if c.circle.is_some() { Boden::Durch } else { Boden::Steht };
            let gewinde = c.circle.and_then(|(_, r)| crate::fraes::thread::guess(2.0 * r, true).filter(|t| (crate::fraes::thread::core_drill(t.major, t.pitch, t.angle) - 2.0 * r).abs() < 0.16 && t.name.starts_with('M')).map(|t| (t.name, 2.0 * r)));
            let (boden, tiefe) = self.auto_merk.get(&key).copied().unwrap_or((boden, (dicke / 2.0 * 10.0).round() / 10.0));
            z.push((Zeile { ids: vec![i], name, aussen, boden, tiefe, gewinde: if aussen { None } else { gewinde }, schneiden: false, key }, form));
        }
        // außen zuerst, dann nach Tiefe der Verschachtelung
        z.sort_by(|a, b| a.0.key[..1].cmp(&b.0.key[..1]).then(b.1[0].total_cmp(&a.1[0])));
        let offen = p.contours.iter().filter(|c| !c.closed).count();
        let mut rohteil = rohteil;
        rohteil.z = dicke;
        self.auto_zeichnung = Some(AutoZ { zeilen: z.into_iter().map(|x| x.0).collect(), rohteil, roh_da, durch: 0.3, stege: true, offen, maus: None, lauf: None, fehler: None });
        self.auto_bericht = None;
        self.sel.clear();
        self.sel_op = None;
        self.mu.pick = None;
        self.mu.roh = false;
        self.mode = Mode::Cam;
        self.sim_on = false;
        self.view.d3 = false;
        self.view.fitted = false;
    }

    fn auto_zeichnung_los(&mut self) {
        let Some(a) = self.auto_zeichnung.as_mut() else { return };
        for z in &a.zeilen {
            self.auto_merk.insert(z.key.clone(), (z.boden, z.tiefe));
        }
        let mut boden = vec![Boden::Egal; self.project.contours.len()];
        for z in &a.zeilen {
            for &i in &z.ids {
                boden[i] = match z.boden {
                    Boden::Tief(_) if z.tiefe >= a.rohteil.z - 1e-6 => Boden::Durch,
                    Boden::Tief(_) => Boden::Tief(z.tiefe),
                    b => b,
                };
            }
        }
        // kein Umriss gewählt: die Platte selbst ist das Teil
        let umriss = a.zeilen.iter().any(|z| z.aussen && z.boden == Boden::Steht);
        let r = a.rohteil.clone();
        let platte = (!umriss).then(|| if r.rund { circle_points(r.c, r.w / 2.0, 0.01) } else {
            let b = r.bbox();
            vec![b.min, P::new(b.max.x, b.min.y), b.max, P::new(b.min.x, b.max.y)]
        });
        let w = Wunsch { rohteil: r.clone(), durch: a.durch, planen: false, stege: a.stege, fasen: false, gewinde: a.zeilen.iter().filter(|z| z.schneiden).filter_map(|z| z.gewinde.map(|g| g.1)).collect(), lage_fest: true, ohne_aussen: !umriss, flaechen: true };
        let (cs, tools, set) = (self.project.contours.clone(), self.project.tools.clone(), self.project.settings.clone());
        let (tx, rx) = channel();
        let stand = std::sync::Arc::new(super::super::stand::Stand::default());
        let st = stand.clone();
        std::thread::spawn(move || {
            let e = super::super::stand::mit(&st, || {
                let (l, lose) = auto::aus_zeichnung(&cs, &boden, r.z, platte);
                if l.eben.is_empty() {
                    return Err("Es ist nichts zu fräsen: Alle Konturen stehen auf „nicht fräsen“.".to_string());
                }
                let mut e = auto::planen_liegend(&l, &tools, &set, &w)?;
                if lose > 0 {
                    e.hinweise.insert(0, format!("{} Konturen liegen außerhalb der Umrisse und wurden ausgelassen.", lose));
                }
                Ok(e)
            }).unwrap_or_else(|| Err(if st.abgebrochen() { "Abgebrochen." } else { "Diese Zeichnung ließ sich nicht automatisch auswerten." }.into()));
            let _ = tx.send(e);
        });
        a.fehler = None;
        a.lauf = Some((rx, stand, std::time::Instant::now()));
    }

    /// Ergebnis übernehmen: vorhandene Konturen bleiben, neue (erweiterte Taschen) kommen dazu
    fn auto_zeichnung_fertig(&mut self, e: auto::Ergebnis) {
        let Some(a) = self.auto_zeichnung.take() else { return };
        let alt = self.project.contours.len();
        let map: Vec<usize> = e.contours.iter().map(|c| {
            let b = c.bbox();
            let fl = area(&c.pts).abs();
            let da = (0..alt).find(|&i| {
                let o = &self.project.contours[i];
                let x = o.bbox();
                o.closed && x.min.dist(b.min) < 0.02 && x.max.dist(b.max) < 0.02 && (area(&o.pts).abs() - fl).abs() < 0.02 + fl * 1e-3
            });
            da.unwrap_or_else(|| {
                self.project.contours.push(c.clone());
                self.project.contours.len() - 1
            })
        }).collect();
        let mut ops = e.ops;
        for o in &mut ops {
            for l in [&mut o.contours, &mut o.islands] {
                l.iter_mut().for_each(|c| *c = map[*c]);
                let mut da = BTreeSet::new();
                l.retain(|c| da.insert(*c));
            }
        }
        analyze_nesting(&mut self.project.contours);
        self.project.ops = ops;
        if !a.roh_da {
            self.project.zero.rohteil = true;
            self.project.zero.pos = ZeroPos::LinksVorne;
        }
        self.project.stock = Some(a.rohteil);
        self.sel.clear();
        self.view.fitted = false;
        self.prog_key.clear();
        let n = self.project.ops.len();
        self.status = format!("G-Code automatisch: {} Bearbeitungen angelegt", n);
        let mut hin = e.hinweise;
        if a.offen > 0 {
            hin.push(format!("{} offene Linien wurden nicht gefräst. Zum Gravieren die Funktion „Gravur“ nehmen.", a.offen));
        }
        let min = e.minuten;
        self.auto_bericht = Some((format!("{} Bearbeitungen · {} {} · rund {}:{:02} min", n, e.werkzeuge, if e.werkzeuge == 1 { "Werkzeug" } else { "Werkzeugeinsätze" }, min as i64, ((min - min.floor()) * 60.0) as i64), hin));
    }

    pub(super) fn auto_zeichnung_fenster(&mut self, ctx: &egui::Context, rect: Rect) {
        let fertig = self.auto_zeichnung.as_ref().and_then(|a| a.lauf.as_ref()).and_then(|r| match r.0.try_recv() {
            Ok(e) => Some(e),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err("Die Berechnung ist abgebrochen.".into())),
            _ => None,
        });
        match fertig {
            Some(Ok(e)) => return self.auto_zeichnung_fertig(e),
            Some(Err(t)) => {
                if let Some(a) = self.auto_zeichnung.as_mut() {
                    a.lauf = None;
                    a.fehler = Some(t);
                }
            }
            None => {}
        }
        // Zeichnung inzwischen geändert (Rückgängig, Löschen): neu einlesen
        let n = self.project.contours.len();
        if self.auto_zeichnung.as_ref().map_or(false, |a| a.lauf.is_none() && a.zeilen.iter().flat_map(|z| &z.ids).any(|i| *i >= n)) {
            self.auto_zeichnung = None;
            return;
        }
        let ersetzt = !self.project.ops.is_empty();
        let gewaehlt = self.sel.clone();
        let Some(a) = self.auto_zeichnung.as_mut() else { return };
        let (mut los, mut zu, mut teil) = (false, false, false);
        let mut maus = None;
        let laeuft = a.lauf.is_some();
        if laeuft {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        egui::Area::new(egui::Id::new("autoz")).order(egui::Order::Foreground).fixed_pos(rect.left_top() + Vec2::new(112.0, 10.0)).constrain(true).show(ctx, |ui| {
            card().show(ui, |ui| {
                ui.set_width(430.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("G-Code automatisch").strong().size(16.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        zu = ui.add(egui::Button::new(RichText::new("×").size(18.0).color(MUTED)).frame(false)).on_hover_text("Schließen").clicked();
                        teil = ui.add_enabled(!laeuft, egui::Button::new("3D-Teil laden …")).on_hover_text("Mit einem STEP oder STL kommen die Tiefen von selbst").clicked();
                    });
                });
                ui.label(RichText::new("Tiefen angeben, ab Oberkante gemessen. Die Maus auf einer Zeile zeigt, was gemeint ist.").size(12.5).color(MUTED));
                ui.add_space(6.0);
                ui.add_enabled_ui(!laeuft, |ui| {
                    ui.horizontal(|ui| {
                        let r = &mut a.rohteil;
                        ui.label(RichText::new("Dicke").strong());
                        ui.add(dvk(&mut r.z).speed(0.1).range(0.1..=500.0).max_decimals(2).suffix(" mm")).on_hover_text("Materialstärke der Platte");
                        ui.add_space(8.0);
                        ui.label("Rohteil");
                        if r.rund {
                            ui.add(dvk(&mut r.w).speed(0.5).range(1.0..=5000.0).max_decimals(2).prefix("Ø ").suffix(" mm"));
                            r.h = r.w;
                        } else {
                            ui.add(dvk(&mut r.w).speed(0.5).range(1.0..=5000.0).max_decimals(2).suffix(" mm")).on_hover_text("Länge in X");
                            ui.label("×");
                            ui.add(dvk(&mut r.h).speed(0.5).range(1.0..=5000.0).max_decimals(2).suffix(" mm")).on_hover_text("Breite in Y");
                        }
                    });
                    ui.add_space(4.0);
                    let dicke = a.rohteil.z;
                    egui::ScrollArea::vertical().max_height((rect.height() - 330.0).clamp(140.0, 560.0)).auto_shrink([false, true]).show(ui, |ui| {
                        for (k, z) in a.zeilen.iter_mut().enumerate() {
                            let an = z.ids.iter().any(|i| gewaehlt.contains(i));
                            let f = egui::Frame::new().fill(if an { crate::theme::accent_soft() } else { Color32::TRANSPARENT }).stroke(Stroke::new(1.0f32, LINE)).corner_radius(5.0).inner_margin(egui::Margin::symmetric(8, 5));
                            let r = f.show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let t = if z.ids.len() > 1 { format!("{} × {}", z.ids.len(), z.name) } else { z.name.clone() };
                                    ui.add_sized([128.0, 20.0], egui::Label::new(RichText::new(t).strong()).truncate());
                                    let wahl = |b: &Boden| match b {
                                        Boden::Steht if z.aussen => "Teil ausschneiden",
                                        Boden::Steht => "bleibt stehen",
                                        Boden::Durch => "ganz durch",
                                        Boden::Tief(_) => "Tiefe",
                                        Boden::Egal => "nicht fräsen",
                                    };
                                    egui::ComboBox::from_id_salt(("bz", k)).width(136.0).selected_text(wahl(&z.boden)).show_ui(ui, |ui| {
                                        for b in [Boden::Steht, Boden::Durch, Boden::Tief(0.0), Boden::Egal] {
                                            let gleich = std::mem::discriminant(&b) == std::mem::discriminant(&z.boden);
                                            if ui.selectable_label(gleich, wahl(&b)).clicked() {
                                                z.boden = b;
                                            }
                                        }
                                    });
                                    if let Boden::Tief(_) = z.boden {
                                        ui.add(dvk(&mut z.tiefe).speed(0.05).range(0.05..=dicke).max_decimals(2).suffix(" mm"));
                                    }
                                    if let (Some((g, _)), true) = (z.gewinde, matches!(z.boden, Boden::Durch | Boden::Tief(_))) {
                                        ui.checkbox(&mut z.schneiden, g).on_hover_text("Das passt als Kernloch. Anhaken, wenn das Gewinde gefräst werden soll.");
                                    }
                                });
                            });
                            if ui.rect_contains_pointer(r.response.rect) {
                                maus = Some(k);
                            }
                            ui.add_space(3.0);
                        }
                    });
                    if a.offen > 0 {
                        ui.label(RichText::new(format!("{} offene Linien bleiben unbeachtet.", a.offen)).size(12.0).color(MUTED));
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut a.stege, "Haltestege").on_hover_text("Halten Teile und ausgeschnittene Stücke bis zum Schluss fest");
                        ui.add_space(10.0);
                        ui.label("Durchbrüche tiefer um");
                        ui.add(dvk(&mut a.durch).speed(0.02).range(0.0..=5.0).max_decimals(2).suffix(" mm")).on_hover_text("So weit fährt der Fräser unter die Unterkante. Opferplatte unterlegen!");
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    los = ui.add_enabled(!laeuft && !a.zeilen.is_empty(), egui::Button::new(RichText::new("G-Code erzeugen").strong().color(crate::theme::ON_ACCENT)).fill(crate::theme::accent())).clicked();
                    if laeuft {
                        ui.spinner();
                    } else if ersetzt {
                        ui.label(RichText::new("ersetzt die jetzigen Bearbeitungen (Strg+Z)").size(12.0).color(MUTED));
                    }
                });
                if let Some((_, st, t0)) = &a.lauf {
                    ui.add_space(4.0);
                    if super::super::stand::anzeige(ui, st, ui.available_width().min(420.0), t0.elapsed().as_secs_f64()) {
                        st.abbrechen();
                    }
                }
                if let Some(f) = &a.fehler {
                    ui.colored_label(Color32::from_rgb(255, 140, 120), f);
                }
            });
        });
        a.maus = maus;
        if zu {
            self.auto_zeichnung = None;
        } else if teil {
            if let Some(p) = self.teil_waehlen() {
                self.auto_zeichnung = None;
                self.auto_datei(p);
            }
        } else if los || std::env::var_os("CHIPLY_AUTO").is_some() && !laeuft && a.fehler.is_none() {
            self.auto_zeichnung_los();
        }
    }

    /// angegebene Tiefen an den Konturen anschreiben, Zeile unter der Maus hervorheben
    pub(super) fn auto_tiefen_zeichnen(&self, painter: &egui::Painter, rect: Rect) {
        let Some(a) = &self.auto_zeichnung else { return };
        let v = &self.view;
        for (k, z) in a.zeilen.iter().enumerate() {
            let an = a.maus == Some(k);
            let text = match z.boden {
                Boden::Durch => "durch".to_string(),
                Boden::Tief(_) => format!("{} mm", komma(z.tiefe, 2)),
                _ => String::new(),
            };
            for &i in &z.ids {
                let Some(c) = self.project.contours.get(i) else { continue };
                let b = c.bbox();
                let (lo, hi) = (v.to_screen(rect, b.min.x, b.max.y, 0.0), v.to_screen(rect, b.max.x, b.min.y, 0.0));
                if !Rect::from_two_pos(lo, hi).expand(4.0).intersects(rect) {
                    continue;
                }
                if an {
                    let pts: Vec<Pos2> = c.pts.iter().chain(c.pts.first()).map(|p| v.to_screen(rect, p.x, p.y, 0.0)).collect();
                    painter.add(Shape::line(pts, Stroke::new(4.0f32, crate::theme::accent())));
                }
                // Beschriftung nur, wenn sie Platz hat (hunderte Löcher auf einer Platte)
                if text.is_empty() || !an && hi.x - lo.x < 12.0 {
                    continue;
                }
                let q = Pos2::new((lo.x + hi.x) / 2.0, lo.y - 3.0);
                let g = painter.layout_no_wrap(text.clone(), egui::FontId::proportional(12.0), crate::theme::ON_ACCENT);
                let r = Rect::from_min_size(Pos2::new(q.x - g.size().x / 2.0 - 4.0, q.y - g.size().y - 2.0), g.size() + Vec2::new(8.0, 2.0));
                painter.rect_filled(r, 3.0, crate::theme::accent());
                painter.galley(r.min + Vec2::new(4.0, 1.0), g, crate::theme::ON_ACCENT);
            }
        }
    }
}
