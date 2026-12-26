//! Bedienoberfläche „Drehen“: Aufbau wie in Estlcam – links die Funktionen, oben rechts die Werkzeuge,
//! unten rechts die Eigenschaften, dazwischen die Zeichnung über die ganze Fläche.

use super::*;
use crate::icons::Icon;
use crate::theme;
use crate::uikit::*;
use egui::{Align2, Area, FontId, Id, Order, Ui};

/// Funktionen der linken Spalte
#[derive(PartialEq, Clone, Copy, Debug)]
pub(super) enum Fun {
    Auswahl,
    Plan,
    Schruppen,
    Schlichten,
    Stechen,
    Abstechen,
    Gewinde,
    Bohren,
    Null,
    Spannen,
    Laden,
    Zeichnen,
    Umdrehen,
    Auto,
}

/// Nächster Klick auf eine Fläche …
#[derive(PartialEq, Clone, Copy, Debug)]
pub(super) enum Pick {
    Nichts,
    /// … legt diese Bearbeitung an
    Schritt(LOpKind),
    /// … nimmt sie vom gewählten Schritt aus
    Auslassen,
}

pub(super) struct CamUi {
    /// Aktion aus einem Knopf, wird im selben Bild ausgeführt
    act: &'static str,
    pub fun: Fun,
    pub fly: Option<Fun>,
    pub pick: Pick,
    clip: Option<LOp>,
    /// in der Tabelle gewähltes Werkzeug (für neue Schritte)
    pub act_tool: Option<u32>,
    pub tool_win: bool,
    pub part_win: bool,
    pub msg_open: bool,
    table_open: bool,
    tools_dirty: bool,
    /// Bauteil wird im Futter verschoben (Ausspannung beim Start, Weg in mm)
    pub drag: Option<(f64, f64)>,
    pub cursor: Option<P>,
}

impl Default for CamUi {
    fn default() -> Self {
        CamUi {  act: "",fun: Fun::Auswahl, fly: None, pick: Pick::Nichts, clip: None, act_tool: None, tool_win: false, part_win: false, msg_open: false, table_open: true, tools_dirty: false, drag: None, cursor: None }
    }
}

fn fun_of(k: LOpKind) -> Fun {
    match k {
        LOpKind::Plandrehen => Fun::Plan,
        LOpKind::SchruppenAussen | LOpKind::SchruppenInnen => Fun::Schruppen,
        LOpKind::SchlichtenAussen | LOpKind::SchlichtenInnen => Fun::Schlichten,
        LOpKind::Einstechen => Fun::Stechen,
        LOpKind::Abstechen => Fun::Abstechen,
        LOpKind::GewindeAussen | LOpKind::GewindeInnen | LOpKind::Freistich => Fun::Gewinde,
        LOpKind::Bohren => Fun::Bohren,
        LOpKind::Pause => Fun::Auswahl,
    }
}

/// auf 3 Stellen aufrunden, damit die Anzahl der Durchgänge beim Zurückrechnen stimmt
pub(super) fn step_for(total: f64, n: u32) -> f64 {
    (total / n.max(1) as f64 * 1000.0).ceil() / 1000.0
}

pub(super) fn tool_col(k: LToolKind) -> Color32 {
    c32(match k {
        LToolKind::Aussen => LOpKind::SchruppenAussen,
        LToolKind::Innen => LOpKind::SchruppenInnen,
        LToolKind::Stech => LOpKind::Einstechen,
        LToolKind::GewindeAussen => LOpKind::GewindeAussen,
        LToolKind::GewindeInnen => LOpKind::GewindeInnen,
        LToolKind::Bohrer => LOpKind::Bohren,
    }
    .color())
}

impl CamUi {
    pub(super) fn pick_leer(&mut self) {
        self.pick = Pick::Nichts;
        self.fly = None;
        self.fun = Fun::Auswahl;
    }
}

impl App {
    /// Freie Fläche zwischen den Feldern (für „Einpassen“)
    pub(super) fn free_rect(rect: Rect) -> Rect {
        if rect.width() < 760.0 || rect.height() < 420.0 {
            return rect;
        }
        Rect::from_min_max(rect.min + Vec2::new(108.0, 150.0), rect.max - Vec2::new((rect.width() * 0.29).min(400.0), 60.0))
    }

    /// Alle schwebenden Felder über der Zeichnung
    pub(super) fn cam_overlays(&mut self, ctx: &egui::Context, rect: Rect) {
        self.functions(ctx, rect);
        self.tool_table(ctx, rect);
        self.properties(ctx, rect);
        self.aktionen(ctx);
        self.pick_banner(ctx, rect);
        self.cam_windows(ctx, rect);
        if self.cu.tools_dirty && !ctx.input(|i| i.pointer.any_down()) && !ctx.wants_keyboard_input() {
            self.cu.tools_dirty = false;
            self.save_tool_library();
        }
    }

    // ------------------------------------------------------------- 1 + 2 Funktionen

    fn functions(&mut self, ctx: &egui::Context, rect: Rect) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cu.pick = Pick::Nichts;
            self.cu.fly = None;
            self.cu.fun = Fun::Auswahl;
        }
        // in der Reihenfolge, in der man arbeitet; None = Trennlinie
        let list: [Option<(Fun, Icon, &str, &str)>; 18] = [
            Some((Fun::Auswahl, Icon::Select, "Auswählen", "Schritte, Flächen und das Bauteil anklicken. Esc führt immer hierher zurück.")),
            None,
            Some((Fun::Laden, Icon::Step, "Laden", "Drehteil laden (STEP, DXF) – geht auch durch Hineinziehen")),
            Some((Fun::Zeichnen, Icon::Sketch, "Zeichnen", "Teil zeichnen oder das geladene Profil als Skizze bearbeiten")),
            Some((Fun::Umdrehen, Icon::Flip, "Umdrehen", "Teil umdrehen: die andere Seite zuerst bearbeiten")),
            None,
            Some((Fun::Spannen, Icon::Chuck, "Rohteil", "Rohteil, Werkstoff, Ausspannung und Futter")),
            Some((Fun::Null, Icon::Zero, "Nullpunkt", "Werkstück-Nullpunkt Z0 festlegen (X0 = Drehachse)")),
            None,
            Some((Fun::Auto, Icon::Auto, "Automatik", "G-Code automatisch erstellen: Aus dem Drehteil und den Maßen des Rohteils entstehen Aufspannungen, Reihenfolge und Werkzeuge. Danach ist alles normal änderbar.")),
            None,
            Some((Fun::Plan, Icon::Plan, "Plandrehen", LOpKind::Plandrehen.help())),
            Some((Fun::Schruppen, Icon::Rough, "Schruppen", "Material in Durchgängen abtragen – außen oder innen")),
            Some((Fun::Schlichten, Icon::Finish, "Schlichten", "Fertigkontur drehen – außen oder innen")),
            Some((Fun::Stechen, Icon::Groove, "Einstechen", "Einstiche automatisch aus der Kontur oder von Hand auf einer Fläche")),
            Some((Fun::Bohren, Icon::Drill, "Bohren", LOpKind::Bohren.help())),
            Some((Fun::Gewinde, Icon::ThreadOut, "Gewinde", "Außen- und Innengewinde, Freistich")),
            Some((Fun::Abstechen, Icon::PartOff, "Abstechen", LOpKind::Abstechen.help())),
        ];
        let bh = crate::uikit::spalte_hoehe(rect.height(), 14, 4);
        let sel_fun = if self.cu.pick != Pick::Nichts || self.cu.fly.is_some() {
            self.cu.fun
        } else if let Some(o) = self.sel_op.and_then(|i| self.p.ops.get(i)) {
            fun_of(o.kind)
        } else if self.zero_open {
            Fun::Null
        } else {
            self.cu.fun
        };
        let mut hit: Option<(Fun, bool)> = None;
        let mut fly_y = rect.top() + 10.0;
        let more = ctx.input(|i| i.modifiers.command);
        Area::new(Id::new("cam_fun")).order(Order::Middle).fixed_pos(rect.left_top() + Vec2::new(10.0, 10.0)).constrain(false).show(ctx, |ui| {
            card().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                for x in list {
                    let Some((f, ic, name, tip)) = x else {
                        crate::uikit::trenner(ui, 76.0);
                        continue;
                    };
                    let r = fbtn(ui, ic, name, sel_fun == f, true, Vec2::new(76.0, bh));
                    if self.cu.fly == Some(f) {
                        fly_y = r.rect.top() - 8.0;
                    }
                    if r.on_hover_text(tip).clicked() {
                        hit = Some((f, more));
                    }
                }
            });
        });
        if let Some(f) = self.cu.fly {
            let sel = self.sel_op.and_then(|i| self.p.ops.get(i)).map(|o| (o.kind, o.groove.is_some()));
            let stech = self.sel_op.and_then(|i| self.p.ops.get(i)).map_or(false, |o| o.kind == LOpKind::SchruppenAussen && self.op_is_stech(o));
            let subs: Vec<(Icon, &str, LOpKind, bool)> = match f {
                Fun::Schruppen => vec![(Icon::Rough, "Außen", LOpKind::SchruppenAussen, false), (Icon::RoughIn, "Innen", LOpKind::SchruppenInnen, false), (Icon::Groove, "Stechstahl", LOpKind::SchruppenAussen, true)],
                Fun::Schlichten => vec![(Icon::Finish, "Außen", LOpKind::SchlichtenAussen, false), (Icon::FinishIn, "Innen", LOpKind::SchlichtenInnen, false)],
                Fun::Stechen => vec![(Icon::Auto, "Automatisch", LOpKind::Einstechen, false), (Icon::Groove, "Von Hand", LOpKind::Einstechen, true)],
                _ => vec![(Icon::ThreadOut, "Außen", LOpKind::GewindeAussen, true), (Icon::ThreadIn, "Innen", LOpKind::GewindeInnen, true), (Icon::Relief, "Freistich", LOpKind::Freistich, true)],
            };
            let mut go: Option<(LOpKind, bool)> = None;
            Area::new(Id::new("cam_fly")).order(Order::Middle).fixed_pos(Pos2::new(rect.left() + 112.0, fly_y)).constrain(false).show(ctx, |ui| {
                card().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    for (ic, name, k, by_face) in subs {
                        let on = self.cu.pick == Pick::Schritt(k) || (self.cu.pick == Pick::Nichts && sel.map_or(false, |s| s.0 == k && (k != LOpKind::Einstechen || s.1 == by_face)));
                        let on = if k == LOpKind::SchruppenAussen { self.cu.pick == Pick::Nichts && sel.map_or(false, |s| s.0 == k) && stech == by_face } else { on };
                        let tip = if k == LOpKind::SchruppenAussen && by_face { "Schruppen mit dem Stechmeißel: sticht überlappend die ganze Kontur bis aufs Aufmaß und fährt danach die Stufen ab. Kommt auch hinter Bunde. Danach mit einem Drehmeißel schlichten." } else { k.help() };
                        if fbtn(ui, ic, name, on, true, Vec2::new(82.0, bh)).on_hover_text(tip).clicked() {
                            go = Some((k, by_face));
                        }
                    }
                });
            });
            if let Some((k, by_face)) = go {
                if k == LOpKind::SchruppenAussen && by_face {
                    self.start_stech_rough(more);
                } else {
                    self.start_kind(k, by_face, more);
                }
            }
        }
        if let Some((f, more)) = hit {
            self.cu.pick = Pick::Nichts;
            let same = self.cu.fly == Some(f);
            self.cu.fly = None;
            self.cu.fun = f;
            match f {
                Fun::Auswahl => self.sel_op = None,
                Fun::Plan => self.start_kind(LOpKind::Plandrehen, false, more),
                Fun::Abstechen => self.start_kind(LOpKind::Abstechen, false, more),
                Fun::Bohren => self.start_kind(LOpKind::Bohren, false, more),
                Fun::Schruppen | Fun::Schlichten | Fun::Stechen | Fun::Gewinde => {
                    if !same {
                        self.cu.fly = Some(f);
                    }
                }
                Fun::Null => self.zero_open = !self.zero_open,
                Fun::Spannen => self.sel_op = None,
                Fun::Laden | Fun::Zeichnen | Fun::Umdrehen | Fun::Auto => {
                    self.cu.fun = Fun::Auswahl;
                    match f {
                        Fun::Laden => self.cu.act = "step",
                        Fun::Zeichnen => self.cu.act = "sketch",
                        Fun::Umdrehen => self.cu.act = "flip",
                        _ => self.auto_start(),
                    }
                }
            }
        }
    }

    /// Bearbeitung anlegen. Gibt es sie in dieser Aufspannung schon, wird sie gewählt (Strg+Klick legt eine weitere an).
    pub(super) fn start_kind(&mut self, k: LOpKind, by_face: bool, more: bool) {
        self.cu.pick = Pick::Nichts;
        if by_face {
            if self.sel_face.is_none() {
                self.sel_op = None;
                self.cu.pick = Pick::Schritt(k);
                return;
            }
            self.add_op(k);
            self.cu.fly = None;
            return;
        }
        let single = !matches!(k, LOpKind::Bohren | LOpKind::Pause);
        if single && !more {
            if let Some(i) = self.p.ops.iter().position(|o| o.kind == k && o.setup == self.setup && !(k == LOpKind::SchruppenAussen && self.op_is_stech(o)) && (k != LOpKind::Einstechen || o.groove.is_none())) {
                self.sel_op = Some(i);
                self.cu.fly = None;
                self.status = format!("„{}“ gibt es schon – gewählt. Strg+Klick legt einen weiteren Schritt an.", self.p.ops[i].name);
                return;
            }
        }
        let face = self.sel_face.take(); // Einstechen automatisch: gewählte Fläche nicht verwenden
        self.add_op(k);
        self.sel_face = face;
        self.cu.fly = None;
    }

    pub(super) fn op_is_stech(&self, o: &LOp) -> bool {
        self.p.tool(o.tool_id).map_or(false, |t| t.kind == LToolKind::Stech)
    }

    /// Schruppen mit dem Stechmeißel anlegen (oder vorhandenes wählen)
    pub(super) fn start_stech_rough(&mut self, more: bool) {
        self.cu.pick = Pick::Nichts;
        self.cu.fly = None;
        if !more {
            if let Some(i) = self.p.ops.iter().position(|o| o.kind == LOpKind::SchruppenAussen && o.setup == self.setup && self.op_is_stech(o)) {
                self.sel_op = Some(i);
                return;
            }
        }
        let act = self.cu.act_tool.and_then(|id| self.p.tool(id)).filter(|t| t.kind == LToolKind::Stech).map(|t| t.id);
        let Some(id) = act.or(self.p.tools.iter().find(|t| t.kind == LToolKind::Stech).map(|t| t.id)) else {
            self.fail("Stechmeißel fehlt", "Zuerst einen Stechmeißel in der Werkzeugliste anlegen (z. B. MGMN 300).".into());
            return;
        };
        self.add_op(LOpKind::SchruppenAussen);
        if let Some(o) = self.sel_op.and_then(|i| self.p.ops.get_mut(i)) {
            o.tool_id = id;
            o.name = "Schruppen Stechstahl".into();
            o.allowance = 0.3;
            o.peck = 2.0;
        }
        if !self.p.ops.iter().any(|o| o.enabled && o.setup == self.setup && o.kind == LOpKind::SchlichtenAussen) {
            self.status = "Danach mit einem Drehmeißel schlichten: links „Schlichten › Außen“".into();
        }
    }

    /// Klick auf eine Fläche bei aktiver Funktion
    pub(super) fn pick_done(&mut self) {
        match self.cu.pick {
            Pick::Schritt(k) if self.sel_face.is_some() => {
                self.cu.pick = Pick::Nichts;
                self.cu.fly = None;
                self.add_op(k);
            }
            Pick::Auslassen if !self.sel_faces.is_empty() => self.exclude_faces(),
            _ => {}
        }
    }

    fn exclude_faces(&mut self) {
        let Some(op) = self.sel_op.and_then(|i| self.p.ops.get_mut(i)) else { return };
        for (a, b) in &self.sel_faces {
            let (z1, z2) = (a.x.min(b.x), a.x.max(b.x));
            if let Some(k) = op.exclude.iter().position(|(x, y)| (x - z1).abs() < 1e-6 && (y - z2).abs() < 1e-6) {
                op.exclude.remove(k);
            } else {
                op.exclude.push((z1, z2));
            }
        }
        self.sel_faces.clear();
        self.sel_face = None;
    }

    fn pick_banner(&mut self, ctx: &egui::Context, rect: Rect) {
        let txt = match self.cu.pick {
            Pick::Nichts => return,
            Pick::Schritt(LOpKind::GewindeInnen) => "Bohrung anklicken, die das Gewinde bekommt",
            Pick::Schritt(LOpKind::GewindeAussen) => "Zylinder anklicken, der das Gewinde bekommt",
            Pick::Schritt(LOpKind::Freistich) => "Zylinder anklicken, an dessen Bund der Freistich kommt",
            Pick::Schritt(_) => "Fläche anklicken, auf der eingestochen wird",
            Pick::Auslassen => "Flächen anklicken, die dieser Schritt auslässt (nochmal = wieder bearbeiten)",
        };
        Area::new(Id::new("cam_pick")).order(Order::Middle).fixed_pos(rect.left_top() + Vec2::new(214.0, 12.0)).show(ctx, |ui| {
            egui::Frame::new().fill(theme::accent()).corner_radius(theme::rounding()).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(txt).strong().color(theme::ON_ACCENT));
                    if ui.add(egui::Button::new(RichText::new(if self.cu.pick == Pick::Auslassen { "Fertig" } else { "Abbrechen (Esc)" }).color(theme::ON_ACCENT)).frame(false)).clicked() {
                        self.cu.pick = Pick::Nichts;
                        self.cu.fly = None;
                        self.cu.fun = Fun::Auswahl;
                    }
                });
            });
        });
    }

    // ------------------------------------------------------------- 3 Werkzeuge

    /// Schnittwerte eines Werkzeugs für den Werkstoff des Rohteils ändern (0 = vc, 1 = Vorschub, 2 = Zustellung)
    fn set_tool_val(&mut self, ti: usize, what: usize, v: f64) {
        let mat = if self.p.material.is_empty() { BASE_MATERIAL.to_string() } else { self.p.material.clone() };
        let (fv, ff) = (self.p.mat.vc.max(0.05), self.p.mat.f.max(0.05));
        let t = &mut self.p.tools[ti];
        if mat == BASE_MATERIAL {
            match what {
                0 => t.vc = v,
                1 if t.kind == LToolKind::Bohrer && t.fz > 0.0 => t.fz = v / t.flutes.max(1) as f64,
                1 => t.feed_rev = v,
                _ => t.doc = v,
            }
        } else {
            if !t.cut.iter().any(|c| c.material == mat) {
                let c = CutData { material: mat.clone(), vc: t.vc * fv, f: t.f_rev() * ff, ap: t.doc };
                t.cut.push(c);
            }
            let c = t.cut.iter_mut().find(|c| c.material == mat).unwrap();
            match what {
                0 => c.vc = v,
                1 => c.f = v,
                _ => c.ap = v,
            }
        }
        self.cu.tools_dirty = true;
    }

    fn tool_table(&mut self, ctx: &egui::Context, rect: Rect) {
        let mat = if self.p.material.is_empty() { BASE_MATERIAL.to_string() } else { self.p.material.clone() };
        let w = (rect.width() - 140.0).min(610.0);
        if w < 420.0 {
            return;
        }
        let k = w / 610.0;
        let cx = [0.0, 30.0, 220.0, 322.0, 392.0, 456.0, 510.0, 580.0].map(|x: f32| x * k);
        let used = self.sel_op.and_then(|i| self.p.ops.get(i)).filter(|o| o.kind != LOpKind::Pause).map(|o| (o.tool_id, o.kind));
        let mut assign: Option<u32> = None;
        let mut edit: Option<usize> = None;
        let mut set: Option<(usize, usize, f64)> = None;
        let mut max_rpm: Option<(usize, f64)> = None;
        let mut list_page = false;
        Area::new(Id::new("cam_tools")).order(Order::Middle).pivot(Align2::RIGHT_TOP).fixed_pos(rect.right_top() + Vec2::new(-10.0, 10.0)).constrain(false).show(ctx, |ui| {
            card().show(ui, |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 0.0;
                let (h, hr) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
                let heads = ["Nr", "Werkzeug", "Platte", "Zustellung", "Vorschub", "vc", "max. Drehz."];
                for (i, t) in heads.iter().enumerate() {
                    let right = i >= 3;
                    let x = if right { cx[i + 1] - 6.0 } else { cx[i] + 6.0 };
                    ui.painter().text(Pos2::new(h.left() + x, h.center().y), if right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER }, t, FontId::proportional(11.5), MUTED);
                }
                let c = Pos2::new(h.right() - 14.0, h.center().y);
                let d = if self.cu.table_open { -3.0 } else { 3.0 };
                ui.painter().add(Shape::line(vec![c + Vec2::new(-5.0, -d), c + Vec2::new(0.0, d), c + Vec2::new(5.0, -d)], Stroke::new(1.6f32, MUTED)));
                if hr.on_hover_text("Werkzeugtabelle auf- und zuklappen").clicked() {
                    self.cu.table_open = !self.cu.table_open;
                }
                if !self.cu.table_open {
                    return;
                }
                let maxh = (rect.height() - 470.0).clamp(112.0, 168.0);
                egui::ScrollArea::vertical().id_salt("camtools").max_height(maxh).show(ui, |ui| {
                    ui.set_width(w);
                    for (ti, t) in self.p.tools.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
                        let sel = used.map_or(self.cu.act_tool == Some(t.id), |u| u.0 == t.id);
                        let p = ui.painter();
                        if sel {
                            let a = theme::accent();
                            p.rect_filled(r, 5.0, Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 70));
                        } else if resp.hovered() {
                            p.rect_filled(r, 5.0, HOVER);
                        }
                        p.hline(r.x_range(), r.top(), Stroke::new(1.0f32, LINE));
                        let y = r.center().y;
                        p.text(Pos2::new(r.left() + 8.0, y), Align2::LEFT_CENTER, t.id, FontId::proportional(13.0), TXT);
                        p.rect_filled(Rect::from_center_size(Pos2::new(r.left() + cx[1] + 11.0, y), Vec2::splat(10.0)), 3.0, self.p.ops.iter().find(|o| o.tool_id == t.id && t.kind != LToolKind::Stech && o.kind != LOpKind::Plandrehen && o.kind != LOpKind::Pause).map(|o| c32(o.kind.color())).unwrap_or(tool_col(t.kind)));
                        let clip = |a: f32, b: f32| p.with_clip_rect(Rect::from_min_max(Pos2::new(r.left() + a, r.top()), Pos2::new(r.left() + b, r.bottom())));
                        clip(cx[1], cx[2] - 4.0).text(Pos2::new(r.left() + cx[1] + 24.0, y), Align2::LEFT_CENTER, &t.name, FontId::proportional(13.0), TXT);
                        let plate = match t.kind {
                            LToolKind::Bohrer => format!("Ø {}", fmtn(t.diameter).replace('.', ",")),
                            LToolKind::Stech if t.insert_code.is_empty() => format!("{} mm breit", fmtn(t.width).replace('.', ",")),
                            LToolKind::GewindeAussen | LToolKind::GewindeInnen if t.insert_code.is_empty() => format!("Gewinde {:.0}°", t.flank_angle),
                            _ if t.insert_code.is_empty() => format!("{:.0}° r {}", t.insert.angle(), fmtn(t.nose_r).replace('.', ",")),
                            _ => t.insert_code.clone(),
                        };
                        clip(cx[2], cx[3]).text(Pos2::new(r.left() + cx[2] + 6.0, y), Align2::LEFT_CENTER, plate, FontId::proportional(12.5), MUTED);
                        let thread = matches!(t.kind, LToolKind::GewindeAussen | LToolKind::GewindeInnen);
                        let cut = t.cut_for(&mat).unwrap_or(CutData { material: mat.clone(), vc: t.vc * self.p.mat.vc, f: t.f_rev() * self.p.mat.f, ap: t.doc });
                        let cell = |ui: &mut Ui, i: usize, d: egui::DragValue<'_>, tip: &str| -> bool {
                            let cr = Rect::from_min_max(Pos2::new(r.left() + cx[i], r.top() + 2.0), Pos2::new(r.left() + cx[i + 1] - 2.0, r.bottom() - 2.0));
                            let mut c = ui.new_child(egui::UiBuilder::new().id_salt((ti, i)).max_rect(cr).layout(egui::Layout::right_to_left(egui::Align::Center)));
                            let v = c.visuals_mut();
                            v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            v.widgets.inactive.bg_stroke = Stroke::NONE;
                            c.spacing_mut().button_padding = Vec2::new(4.0, 2.0);
                            c.add(d.update_while_editing(false)).on_hover_text(tip).changed()
                        };
                        let dash = |ui: &Ui, i: usize| {
                            ui.painter().text(Pos2::new(r.left() + cx[i + 1] - 8.0, y), Align2::RIGHT_CENTER, "–", FontId::proportional(12.5), MUTED);
                        };
                        if matches!(t.kind, LToolKind::Aussen | LToolKind::Innen) {
                            let mut v = cut.ap;
                            if cell(ui, 3, dv(&mut v).speed(0.02).range(0.05..=20.0).max_decimals(2), "größte Zustellung je Schnitt im Radius (mm)") {
                                set = Some((ti, 2, v));
                            }
                        } else {
                            dash(ui, 3);
                        }
                        if thread {
                            dash(ui, 4);
                            dash(ui, 5);
                        } else {
                            let mut v = cut.f;
                            if cell(ui, 4, dv(&mut v).speed(0.002).range(0.001..=5.0).max_decimals(3), "Vorschub je Umdrehung (mm/U)") {
                                set = Some((ti, 1, v));
                            }
                            let mut v = cut.vc;
                            if cell(ui, 5, dv(&mut v).speed(1.0).range(1.0..=3000.0).max_decimals(0), "Schnittgeschwindigkeit (m/min)") {
                                set = Some((ti, 0, v));
                            }
                        }
                        let mut v = t.max_rpm;
                        if cell(ui, 6, dv0(&mut v, "Maschine", "").speed(10.0).range(0.0..=20000.0).max_decimals(0), "Höchstdrehzahl mit diesem Werkzeug (U/min). „Maschine“ = Grenze aus den Maschinendaten; 0 eintippen stellt das wieder her.") {
                            max_rpm = Some((ti, v));
                        }
                        let wr = Rect::from_center_size(Pos2::new(r.left() + cx[7] + 13.0, y), Vec2::splat(22.0));
                        let wresp = ui.interact(wr, ui.id().with(("wrench", ti)), Sense::click());
                        crate::icons::paint(ui.painter(), wr.shrink2(Vec2::new(2.0, 3.0)), Icon::Wrench, if wresp.hovered() { theme::accent() } else { MUTED });
                        if wresp.on_hover_text("Werkzeug bearbeiten").clicked() {
                            edit = Some(ti);
                        }
                        if resp.clicked() {
                            assign = Some(t.id);
                        }
                        if resp.double_clicked() {
                            edit = Some(ti);
                        }
                        resp.on_hover_text(format!("{}\n{}\nKlick: für den gewählten Schritt bzw. den nächsten neuen Schritt verwenden", t.kind.label(), tool_summary(t)));
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let m = if mat == BASE_MATERIAL { String::new() } else { format!("Werte für {} · ", mat) };
                    ui.label(RichText::new(format!("{}Zustellung im Radius, Vorschub mm/U", m)).size(11.0).color(MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new("+ Werkzeugliste").size(11.5).color(theme::accent())).frame(false)).on_hover_text("Werkzeuge anlegen (ISO-Katalog), löschen und ordnen").clicked() {
                            list_page = true;
                        }
                    });
                });
                let teil = crate::lathe::umlauf_volumen(&self.p.base.loops);
                if teil > 0.0 {
                    let s = &self.p.stock;
                    let roh = std::f64::consts::PI / 4.0 * (s.diameter * s.diameter - s.bore * s.bore) * self.p.stock_len();
                    let d = crate::lathe::material_dichte(&mat);
                    let g = |v: f64| crate::fraes::gewicht::text(v, d);
                    ui.label(RichText::new(format!("{}: Rohteil {} · Teil {} · Späne {}", mat, g(roh), g(teil), g((roh - teil).max(0.0)))).size(12.5).color(TXT)).on_hover_text(format!("Gerechnet mit {} g/cm³. Rohteil in der eingestellten Länge ({} mm), was davon abgestochen übrig bleibt, zählt hier zu den Spänen.", komma(d, 2), komma(self.p.stock_len(), 1)));
                }
            });
        });
        if let Some((ti, w, v)) = set {
            self.set_tool_val(ti, w, v);
        }
        if let Some((ti, v)) = max_rpm {
            self.p.tools[ti].max_rpm = v;
            self.cu.tools_dirty = true;
        }
        if let Some(ti) = edit {
            self.lib_sel = ti;
            self.cu.tool_win = true;
        }
        if list_page {
            self.lib_page_req = true;
        }
        if let Some(id) = assign {
            self.cu.act_tool = Some(id);
            if let (Some((_, kind)), Some(i)) = (used, self.sel_op) {
                let ok = self.p.tool(id).map_or(false, |t| {
                    t.kind == kind.default_tool_kind() || (kind == LOpKind::Freistich && matches!(t.kind, LToolKind::Stech | LToolKind::Aussen | LToolKind::Innen)) || (kind == LOpKind::SchruppenAussen && t.kind == LToolKind::Stech)
                });
                if ok {
                    self.p.ops[i].tool_id = id;
                } else {
                    self.status = format!("Dieses Werkzeug passt nicht zu „{}“", self.p.ops[i].name);
                }
            }
        }
    }

    // ------------------------------------------------------------- 4 + 5 Eigenschaften

    fn properties(&mut self, ctx: &egui::Context, rect: Rect) {
        let titel = self.sel_op.and_then(|i| self.p.ops.get(i)).map_or("Rohteil und Spannung".to_string(), |o| o.name.clone());
        crate::uikit::klapp_fenster(ctx, "cam_props", "cam_tools", rect, &titel, |ui| {
            card().show(ui, |ui| {
                ui.set_width(398.0);
                match self.sel_op.filter(|&i| i < self.p.ops.len()) {
                    Some(i) => self.op_props(ui, i),
                    None => self.part_quick(ui),
                }
            });
            if let Some(i) = self.sel_op.filter(|&i| i < self.p.ops.len() && self.p.ops[i].kind != LOpKind::Pause) {
                ui.add_space(2.0);
                card().show(ui, |ui| {
                    ui.set_width(398.0);
                    self.extras(ui, i);
                });
            }
            let da = self.sel_op.map_or(false, |i| i < self.p.ops.len());
            if da || self.cu.clip.is_some() {
                ui.add_space(2.0);
                card().show(ui, |ui| {
                    ui.set_width(398.0);
                    self.auswahl_karte(ui, da);
                });
            }
        });
    }

    fn head(&self, ui: &mut Ui, title: &str, right: &str) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong().size(15.0).color(TXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if right != "-" {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                    let c = r.center();
                    let s = Stroke::new(1.6f32, if resp.hovered() { TXT } else { MUTED });
                    ui.painter().line_segment([c - Vec2::splat(4.0), c + Vec2::splat(4.0)], s);
                    ui.painter().line_segment([c + Vec2::new(-4.0, 4.0), c + Vec2::new(4.0, -4.0)], s);
                    close = resp.on_hover_text("Auswahl aufheben (Esc)").clicked();
                    ui.label(RichText::new(right).size(12.0).color(MUTED));
                }
            });
        });
        ui.add_space(3.0);
        close
    }

    fn op_props(&mut self, ui: &mut Ui, i: usize) {
        let setup = self.p.ops[i].setup;
        let (vals, passes, kw) = {
            let pv = self.prev[(setup.clamp(1, 2) - 1) as usize].as_ref();
            (
                pv.and_then(|p| p.vals.iter().find(|v| v.0 == i).copied()),
                pv.and_then(|p| p.passes.iter().find(|v| v.0 == i).copied()),
                pv.and_then(|p| p.power.iter().find(|v| v.0 == i).map(|v| v.1)),
            )
        };
        let mut op = self.p.ops[i].clone();
        let title = op.name.clone();
        let close = self.head(ui, &title, &format!("Aufspannung {}{}", setup, if op.enabled { "" } else { " · aus" }));
        let tool = self.p.tool(op.tool_id).cloned();
        if op.kind == LOpKind::Pause {
            lab(ui, "Hinweis am Bildschirm", "");
            ui.add(egui::TextEdit::singleline(&mut op.msg).desired_width(f32::INFINITY).hint_text("z. B. Ø 20 h7 messen"));
            ui.horizontal_wrapped(|ui| {
                for t in ["Maße prüfen", "Rändeln", "Reitstock anstellen", "Späne entfernen"] {
                    if ui.small_button(t).clicked() {
                        op.msg = t.into();
                    }
                }
            });
            self.p.ops[i] = op;
            if close {
                self.sel_op = None;
            }
            return;
        }
        let (rpm0, f0, vc0, doc0) = vals.map(|v| (v.1, v.2, v.3, v.4)).unwrap_or_else(|| {
            let t = tool.clone().unwrap_or_default();
            (t.rpm_for(self.p.stock.diameter), t.f_rev(), t.vc, t.doc)
        });
        let idxs: Vec<usize> = (0..self.p.ops.len()).filter(|&k| self.p.ops[k].setup == setup).collect();
        let nr0 = idxs.iter().position(|&k| k == i).unwrap_or(0) as u32 + 1;
        let mut nr = nr0;
        let mut edge = self.p.edge_break;
        let edge0 = edge;
        let mut info = String::new();
        let stech = op.kind == LOpKind::SchruppenAussen && tool.as_ref().map_or(false, |t| t.kind == LToolKind::Stech);
        let turning = matches!(op.kind, LOpKind::Plandrehen | LOpKind::SchruppenAussen | LOpKind::SchruppenInnen);
        let fin = matches!(op.kind, LOpKind::SchlichtenAussen | LOpKind::SchlichtenInnen);
        // Freistich und Gewinde: Zahlen, die sich gegenseitig bestimmen
        egui::Grid::new(("oprops", i, op.kind.label())).num_columns(4).spacing([10.0, 6.0]).min_col_width(74.0).show(ui, |ui| {
            let nr_field = |ui: &mut Ui, nr: &mut u32| {
                lab(ui, "Nr.", "Stelle in der Reihenfolge");
                fld(ui, egui::DragValue::new(nr).speed(0.03).range(1..=idxs.len().max(1) as u32), false, "Stelle in der Reihenfolge dieser Aufspannung (auch unten in der Leiste ziehbar)");
            };
            let n_rpm = |ui: &mut Ui, op: &mut LOp| {
                lab(ui, "Drehzahl", "");
                let mut v = rpm0;
                if fld(ui, dv(&mut v).speed(5.0).range(10.0..=20000.0).max_decimals(0).suffix(" U/min"), false, "feste Drehzahl für diesen Schritt").changed() {
                    op.rpm = v;
                    op.vc = 0.0;
                }
            };
            let f_vc = |ui: &mut Ui, op: &mut LOp| {
                lab(ui, "Vorschub", "Vorschub je Umdrehung");
                let mut v = f0;
                if fld(ui, dv(&mut v).speed(0.002).range(0.001..=5.0).max_decimals(3).suffix(" mm/U"), false, "Vorschub je Umdrehung. Kommt vom Werkzeug, hier nur für diesen Schritt änderbar.").changed() {
                    op.feed = v;
                }
                lab(ui, "vc", "Schnittgeschwindigkeit");
                let mut v = if op.vc > 0.0 { op.vc } else { vc0.round() };
                if fld(ui, dv(&mut v).speed(1.0).range(1.0..=3000.0).max_decimals(0).suffix(" m/min"), false, "Schnittgeschwindigkeit. Kommt vom Werkzeug, hier nur für diesen Schritt änderbar.").changed() {
                    op.vc = v;
                    op.rpm = 0.0;
                }
                ui.end_row();
            };
            let range = |ui: &mut Ui, op: &mut LOp| {
                lab(ui, "Bereich", "Länge ab Stirnfläche");
                fld(ui, dv0(&mut op.z_stop, "ganz", " mm").speed(0.5).range(0.0..=10000.0), false, "„ganz“ = bis zur Trennlinie bzw. zum Futter. Eine Zahl begrenzt den Schritt auf diese Länge ab Stirnfläche, 0 = wieder ganz.");
            };
            let edge_f = |ui: &mut Ui, edge: &mut f64| {
                lab(ui, "Kanten", "Kanten brechen");
                fld(ui, dv0(edge, "scharf", " × 45°").speed(0.02).range(0.0..=5.0), false, "Alle scharfen Außenkanten des Teils bekommen diese Fase (gilt für das ganze Teil). 0 = scharf.");
            };
            match op.kind {
                _ if stech => {
                    let w = tool.as_ref().map_or(2.0, |t| t.width);
                    lab(ui, "Vorgehen", "wie gestochen wird");
                    let st0 = op.stech_strategy;
                    egui::ComboBox::from_id_salt("stst").selected_text(op.stech_strategy.label()).width(98.0).show_ui(ui, |ui| {
                        for s in StechStrategy::ALL {
                            ui.selectable_value(&mut op.stech_strategy, s, s.label()).on_hover_text(s.hint());
                        }
                    }).response.on_hover_text(op.stech_strategy.hint());
                    if op.stech_strategy != st0 {
                        op.stech_step = 0.0;
                    }
                    nr_field(ui, &mut nr);
                    ui.end_row();
                    let (name, auto, lo, hi, tip) = match op.stech_strategy {
                        StechStrategy::Stege => ("Abstand", w * 1.7, w * 1.1, w * 1.8, "So weit versetzt er von Einstich zu Einstich. Dazwischen bleibt ein Steg stehen, der schmaler als die Platte ist und gleich danach wegkommt."),
                        StechStrategy::Ueberlappend => ("Abstand", w * 0.75, 0.1, w * 0.95, "So weit versetzt er von Einstich zu Einstich. Üblich sind 70–80 % der Plattenbreite."),
                        StechStrategy::Stechdrehen => ("Schichttiefe", doc0.min(w * 0.5), 0.1, w * 0.5, "Tiefe je Schicht beim seitlichen Fahren (im Radius)"),
                    };
                    lab(ui, name, "");
                    let mut s = if op.stech_step > 0.0 { op.stech_step } else { auto };
                    if fld(ui, dv(&mut s).speed(0.02).range(lo..=hi.max(lo + 0.05)).max_decimals(2).suffix(" mm"), true, tip).changed() {
                        op.stech_step = s;
                    }
                    ui.end_row();
                    lab(ui, "Rückzug alle", "zum Spanbrechen");
                    fld(ui, dv0(&mut op.peck, "aus", " mm").speed(0.1).range(0.0..=50.0), true, "Nach so viel Tiefe kurz zurückziehen, damit der Span bricht. 0 = aus.");
                    range(ui, &mut op);
                    ui.end_row();
                    f_vc(ui, &mut op);
                    lab(ui, "Aufmaß", "bleibt fürs Schlichten stehen");
                    fld(ui, dv(&mut op.allowance).speed(0.01).range(0.0..=5.0).max_decimals(3).suffix(" mm"), true, "Bleibt überall stehen und wird danach mit dem Drehmeißel geschlichtet");
                    lab(ui, "Seitlich max.", "beim Abfahren der Stufen");
                    fld(ui, dv(&mut op.stech_side).speed(0.01).range(0.1..=5.0).max_decimals(2).suffix(" mm"), false, "So viel darf beim Abfahren der Stufen höchstens seitlich anstehen. Kleiner = schonender für schmale Platten, dafür mehr Einstiche.");
                    ui.end_row();
                    lab(ui, "Stufen", "");
                    ui.checkbox(&mut op.contour_pass, "abfahren").on_hover_text("Nach dem Einstechen einmal die Kontur entlang, damit fürs Schlichten ein gleichmäßiges Aufmaß bleibt");
                    ui.end_row();
                    if let Some((_, n, _, tot)) = passes {
                        info = if op.stech_strategy == StechStrategy::Stechdrehen {
                            "Achtung: nur mit Platte und Halter, die Längsdrehen dürfen".to_string()
                        } else {
                            format!("{} Einstiche, höchstens {} mm tief – danach mit dem Drehmeißel schlichten", n, komma(tot, 1))
                        };
                    }
                }
                _ if turning => {
                    lab(ui, "Zustellung max.", "größte Schnitttiefe im Radius");
                    let mut d = if op.doc > 0.0 { op.doc } else { doc0 };
                    if fld(ui, dv(&mut d).speed(0.01).range(0.02..=20.0).max_decimals(3).suffix(" mm"), true, "Größte Schnitttiefe je Durchgang (im Radius, beim Plandrehen in Z). Die Durchgänge werden daraus berechnet.").changed() {
                        op.doc = d;
                    }
                    nr_field(ui, &mut nr);
                    ui.end_row();
                    lab(ui, "Durchgänge", "Anzahl der Schnitte");
                    let mut n = passes.map(|p| p.1).unwrap_or(1);
                    let total = passes.map(|p| p.3).unwrap_or(0.0);
                    if fld(ui, egui::DragValue::new(&mut n).speed(0.05).range(1..=500), true, "Anzahl der Durchgänge. Die Zustellung wird daraus berechnet.").changed() && total > 0.0 {
                        op.doc = step_for(total, n);
                    }
                    range(ui, &mut op);
                    ui.end_row();
                    if let Some((_, n, st, tot)) = passes {
                        info = format!("{} {} zu {} mm {} (gesamt {} mm)", n, if n == 1 { "Durchgang" } else { "Durchgänge" }, komma(st, 2), if op.kind == LOpKind::Plandrehen || op.rough_dir == RoughDir::Plan { "in Z" } else { "im Radius" }, komma(tot, 2));
                    }
                    f_vc(ui, &mut op);
                    if op.kind == LOpKind::Plandrehen {
                        lab(ui, "Aufmaß Z", "fürs Schlichten");
                        let mut a = if op.face_finish { op.face_fin_allow } else { 0.0 };
                        if fld(ui, dv0(&mut a, "ohne", " mm").speed(0.01).range(0.0..=2.0), false, "So viel bleibt für einen eigenen Schlichtschnitt stehen. 0 = kein Schlichtschnitt.").changed() {
                            op.face_finish = a > 0.0;
                            if a > 0.0 {
                                op.face_fin_allow = a;
                            }
                        }
                    } else {
                        lab(ui, "Aufmaß", "bleibt fürs Schlichten stehen");
                        fld(ui, dv(&mut op.allowance).speed(0.01).range(0.0..=5.0).max_decimals(3).suffix(" mm"), false, "Material, das fürs Schlichten stehen bleibt – im Radius und an den Planflächen");
                    }
                    edge_f(ui, &mut edge);
                    ui.end_row();
                    if op.kind == LOpKind::SchruppenAussen {
                        lab(ui, "Richtung", "der Schnitte");
                        egui::ComboBox::from_id_salt("rdir").selected_text(op.rough_dir.label()).width(98.0).show_ui(ui, |ui| {
                            for d in RoughDir::ALL {
                                ui.selectable_value(&mut op.rough_dir, d, d.label()).on_hover_text(d.hint());
                            }
                        }).response.on_hover_text(op.rough_dir.hint());
                        ui.end_row();
                    }
                }
                _ if fin => {
                    lab(ui, "Zustellung max.", "größte Spandicke");
                    fld(ui, dv(&mut op.fin_max).speed(0.01).range(0.06..=10.0).max_decimals(3).suffix(" mm"), true, "Größte Spandicke. Liegt mehr Material auf der Kontur, wird es in mehreren Durchgängen abgetragen.");
                    nr_field(ui, &mut nr);
                    ui.end_row();
                    lab(ui, "Durchgänge", "Anzahl");
                    let mut n = if op.fin_strategy == FinStrategy::NurKontur { 1 } else { passes.map(|p| p.1).unwrap_or(1) };
                    let total = passes.map(|p| p.3).unwrap_or(0.0);
                    if fld(ui, egui::DragValue::new(&mut n).speed(0.05).range(1..=100), true, "Durchgänge an der dicksten Stelle, einschließlich des Konturschnitts").changed() && total > 0.0 {
                        op.fin_max = step_for(total, n).max(0.06);
                    }
                    range(ui, &mut op);
                    ui.end_row();
                    if let Some((_, n, _, tot)) = passes.filter(|_| op.fin_strategy != FinStrategy::NurKontur) {
                        info = format!("{} {}, größte Spandicke auf der Kontur {} mm", n, if n == 1 { "Durchgang" } else { "Durchgänge" }, komma(tot, 2));
                    }
                    f_vc(ui, &mut op);
                    lab(ui, "Abtrag", "Materialabtrag");
                    let short = |s: FinStrategy| match s {
                        FinStrategy::Konturparallel => "Kontur ∥",
                        FinStrategy::Achsparallel => "Achse ∥",
                        FinStrategy::NurKontur => "ein Schnitt",
                    };
                    egui::ComboBox::from_id_salt("finst").selected_text(short(op.fin_strategy)).width(98.0).show_ui(ui, |ui| {
                        for s in FinStrategy::ALL {
                            ui.selectable_value(&mut op.fin_strategy, s, s.label()).on_hover_text(s.hint());
                        }
                    });
                    edge_f(ui, &mut edge);
                    ui.end_row();
                }
                LOpKind::Bohren => {
                    lab(ui, "Tiefe", "voller Durchmesser");
                    fld(ui, dv0(&mut op.depth, "auto", " mm").speed(0.1).range(0.0..=1000.0), true, "Tiefe mit vollem Durchmesser, die Spitze kommt dazu. „auto“ = aus der Bohrung im Teil. 0 = auto.");
                    nr_field(ui, &mut nr);
                    ui.end_row();
                    lab(ui, "Entspanen alle", "");
                    fld(ui, dv0(&mut op.peck, "aus", " mm").speed(0.1).range(0.0..=100.0), true, "Den Bohrer alle x mm ganz herausziehen. 0 = durchbohren.");
                    n_rpm(ui, &mut op);
                    ui.end_row();
                    f_vc(ui, &mut op);
                    if op.depth > 0.0 && op.peck > 0.0 {
                        let n = (op.depth / op.peck).ceil();
                        info = format!("{:.0} Bohrhübe", n);
                    }
                }
                LOpKind::Einstechen | LOpKind::Abstechen => {
                    if let Some(g) = op.groove.as_mut() {
                        lab(ui, "Breite", "");
                        fld(ui, dv(&mut g.width).speed(0.02).range(0.1..=200.0).max_decimals(3).suffix(" mm"), true, "Breite des Einstichs. Ist er breiter als der Stechmeißel, wird mehrmals nebeneinander gestochen.");
                        lab(ui, "Tiefe", "im Radius");
                        let mut t = (g.surf_r - g.d / 2.0).max(0.0);
                        if fld(ui, dv(&mut t).speed(0.02).range(0.05..=(g.surf_r - 0.05).max(0.1)).max_decimals(3).suffix(" mm"), true, "Tiefe im Radius ab der gewählten Fläche").changed() {
                            g.d = 2.0 * (g.surf_r - t);
                        }
                        ui.end_row();
                        lab(ui, "Ø Grund", "");
                        fld(ui, dv(&mut g.d).speed(0.05).range(0.1..=2000.0).max_decimals(3).suffix(" mm"), false, "Durchmesser im Einstichgrund");
                        lab(ui, "Abstand", "zur Bezugsfläche");
                        fld(ui, dv(&mut g.pos.dist).speed(0.05).range(-1000.0..=1000.0).max_decimals(3).suffix(" mm"), false, "Abstand der nächsten Einstichkante zur Bezugsfläche (Bezug wählen: „Von – bis“)");
                        ui.end_row();
                        if let Some(t) = &tool {
                            info = if t.width > g.width + 1e-6 {
                                format!("Achtung: Der Stechmeißel ({} mm) ist breiter als der Einstich", komma(t.width, 2))
                            } else {
                                format!("Stechmeißel {} mm breit · {} {}", komma(t.width, 2), (g.width / t.width.max(0.1)).ceil(), if g.width <= t.width + 1e-6 { "Stich" } else { "Stiche nebeneinander" })
                            };
                        }
                    } else if op.kind == LOpKind::Einstechen {
                        info = "Automatisch: alle Stellen der Kontur, an die der Drehmeißel nicht hinkommt".into();
                    } else if let Some(t) = &tool {
                        info = format!("Stechmeißel {} mm breit · {}", komma(t.width, 2), if op.part_pos.is_some() { "Lage von Hand" } else { "am Teilende mit Aufmaß" });
                    }
                    f_vc(ui, &mut op);
                    lab(ui, "Rückzug alle", "");
                    fld(ui, dv0(&mut op.peck, "aus", " mm").speed(0.1).range(0.0..=100.0), false, "Nach x mm kurz zurückziehen, damit der Span bricht. 0 = aus.");
                    nr_field(ui, &mut nr);
                    ui.end_row();
                }
                LOpKind::GewindeAussen | LOpKind::GewindeInnen => {
                    let internal = op.kind == LOpKind::GewindeInnen;
                    if let Some(th) = op.thread.as_mut() {
                        lab(ui, "Größe", "");
                        let before = th.name.clone();
                        egui::ComboBox::from_id_salt("thsz").selected_text(&th.name).width(98.0).show_ui(ui, |ui| {
                            for t in THREADS {
                                if ui.selectable_label(th.name == t.0, format!("{}  (P {})", t.0, fmtn(t.2))).clicked() {
                                    th.name = t.0.into();
                                    th.major = t.1;
                                    th.pitch = t.2;
                                    th.angle = 60.0;
                                    th.tpi = 0.0;
                                    th.taper = 0.0;
                                    th.depth = 0.0;
                                }
                            }
                        });
                        if th.name != before {
                            th.passes = ((0.6134 * th.pitch / 0.12).ceil() as u32).clamp(3, 30);
                            relief_defaults(th, internal);
                        }
                        nr_field(ui, &mut nr);
                        ui.end_row();
                        lab(ui, "Durchgänge", "");
                        fld(ui, egui::DragValue::new(&mut th.passes).speed(0.05).range(1..=60), true, "Anzahl der Zustellungen – der Spanquerschnitt bleibt gleich, die Schritte werden kleiner");
                        lab(ui, "Leerschnitte", "");
                        fld(ui, egui::DragValue::new(&mut th.spring).speed(0.03).range(0..=10), true, "Durchgänge ohne Zustellung am Ende – machen das Gewinde maßhaltig");
                        ui.end_row();
                        lab(ui, "Steigung", "");
                        let p0 = th.pitch;
                        if fld(ui, dv(&mut th.pitch).speed(0.01).range(0.1..=20.0).max_decimals(3).suffix(" mm"), false, "Steigung. Weicht sie von der Norm ab, wird es ein eigenes Gewinde.").changed() {
                            th.name = CUSTOM_THREAD.into();
                            th.tpi = 0.0;
                            keep_depth(th, internal, p0);
                        }
                        lab(ui, "Länge", "");
                        let sg = if th.z_b < th.z_a { -1.0 } else { 1.0 };
                        let mut l = (th.z_b - th.z_a).abs();
                        if fld(ui, dv(&mut l).speed(0.1).range(0.5..=20000.0).max_decimals(2).suffix(" mm"), false, "Gewindelänge ab dem Anfang").changed() {
                            th.z_b = th.z_a + sg * l;
                        }
                        ui.end_row();
                        lab(ui, "Flankenwinkel", "");
                        if fld(ui, dv(&mut th.angle).speed(0.5).range(20.0..=90.0).max_decimals(1).suffix("°"), false, "60° metrisch, 55° Whitworth, 30° Trapez, 29° ACME. Die Platte muss dazu passen.").changed() {
                            th.name = CUSTOM_THREAD.into();
                        }
                        lab(ui, "Tiefe", "im Radius");
                        let mut h = thread_depth(th, internal);
                        if fld(ui, dv(&mut h).speed(0.01).range(0.01..=20.0).max_decimals(3).suffix(" mm"), false, "Gewindetiefe im Radius. Wird aus Steigung und Winkel berechnet, bis du sie selbst einträgst.").changed() {
                            th.depth = h;
                            th.name = CUSTOM_THREAD.into();
                        }
                        ui.end_row();
                        // Tiefe von Hand oder nach einer neuen Steigung: Normtiefe anbieten
                        let nh = norm_depth(th, internal);
                        let off = th.depth > 0.0 && (th.depth - nh).abs() > 0.002;
                        if off {
                            lab(ui, "", "");
                            ui.label("");
                            lab(ui, "", "");
                            if ui.add_sized([98.0, 22.0], egui::Button::new(RichText::new(format!("Norm {}", komma(nh, 3))).size(12.0).color(theme::accent())).fill(BTN).stroke(Stroke::new(1.0f32, theme::accent()))).on_hover_text("Tiefe passend zu Steigung und Flankenwinkel übernehmen").clicked() {
                                th.depth = 0.0;
                            }
                            ui.end_row();
                        }
                        info = format!("Ø {} · {} · {}", komma(th.major, 2), if th.right_hand { "rechts" } else { "links" }, if th.flank { "Zustellung über die Flanke" } else { "Zustellung radial" });
                    }
                    n_rpm(ui, &mut op);
                    ui.end_row();
                }
                _ => {
                    if let Some(rl) = op.relief.as_mut() {
                        lab(ui, "Form", "DIN 76-1");
                        egui::ComboBox::from_id_salt("rfk").selected_text(rl.kind.label()).width(98.0).show_ui(ui, |ui| {
                            for k in ReliefKind::for_side(rl.internal) {
                                ui.selectable_value(&mut rl.kind, k, k.label());
                            }
                        });
                        if rl.kind != ReliefKind::Eigen {
                            rl.apply_defaults();
                        }
                        nr_field(ui, &mut nr);
                        ui.end_row();
                        info = format!("Ø {} · {} mm breit · Radius {} mm", komma(rl.d, 2), komma(rl.w, 2), komma(rl.r, 2));
                    }
                    f_vc(ui, &mut op);
                }
            }
        });
        ui.add_space(3.0);
        if op.thread.is_some() && ui.add_sized([398.0, 27.0], egui::Button::new(RichText::new("Gewinde mit Skizze bearbeiten").color(theme::accent())).fill(BTN).stroke(Stroke::new(1.0f32, theme::accent()))).clicked() {
            self.dlg_tab = DlgTab::Gewinde;
            self.dialog = Some(i);
        }
        if !info.is_empty() {
            let warn = info.starts_with("Achtung");
            ui.label(RichText::new(info).size(12.5).color(if warn { YELLOW } else { theme::accent() }));
        }
        let mut line = format!("{} U/min · {} mm/min", komma(rpm0, 0), komma(rpm0 * f0, 0));
        if let Some(k) = kw {
            line += &format!(" · ca. {} kW", komma(k, 2));
        }
        ui.horizontal(|ui| {
            if matches!(op.kind, LOpKind::GewindeAussen | LOpKind::GewindeInnen) {
                line = format!("{} U/min", komma(rpm0, 0));
            }
            ui.label(RichText::new(line).size(12.0).color(MUTED)).on_hover_text("Drehzahl am Bezugs-Durchmesser. Außen und innen wird sie dem Durchmesser nachgeführt.");
            let own = op.doc > 0.0 || op.feed > 0.0 || op.vc > 0.0 || op.rpm > 0.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if own && ui.add(egui::Button::new(RichText::new("⟲ Werte vom Werkzeug").size(12.0).color(theme::accent())).frame(false)).on_hover_text("Eigene Werte dieses Schritts verwerfen").clicked() {
                    op.doc = 0.0;
                    op.feed = 0.0;
                    op.vc = 0.0;
                    op.rpm = 0.0;
                }
            });
        });
        self.p.ops[i] = op;
        if edge != edge0 {
            self.p.edge_break = edge;
        }
        if nr != nr0 {
            let to = idxs[(nr as usize - 1).min(idxs.len() - 1)];
            self.move_op(i, if to > i { to + 1 } else { to }, setup);
        }
        if close {
            self.sel_op = None;
            self.cu.pick = Pick::Nichts;
            self.cu.fun = Fun::Auswahl;
        }
    }

    fn extras(&mut self, ui: &mut Ui, i: usize) {
        let k = self.p.ops[i].kind;
        let mut open: Option<DlgTab> = None;
        let sz = Vec2::new(61.0, 48.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.4;
            let has_range = !matches!(k, LOpKind::GewindeAussen | LOpKind::GewindeInnen | LOpKind::Freistich);
            if fbtn(ui, Icon::Range, "Von – bis", false, has_range, sz).on_hover_text("Bereich, Lage und Trennlinie").clicked() {
                open = Some(DlgTab::Bereich);
            }
            let can_ex = matches!(k, LOpKind::SchlichtenAussen | LOpKind::SchlichtenInnen | LOpKind::SchruppenAussen);
            let ex = !self.p.ops[i].exclude.is_empty();
            if fbtn(ui, Icon::Skip, "Auslassen", self.cu.pick == Pick::Auslassen || ex, can_ex, sz).on_hover_text("Flächen, die dieser Schritt nicht bearbeitet").clicked() {
                self.cu.pick = if self.cu.pick == Pick::Auslassen { Pick::Nichts } else { Pick::Auslassen };
                if self.cu.pick == Pick::Auslassen && !self.sel_faces.is_empty() {
                    self.exclude_faces();
                }
            }
            let th = matches!(k, LOpKind::GewindeAussen | LOpKind::GewindeInnen);
            if fbtn(ui, Icon::Relief, "Freistich", false, true, sz).on_hover_text(if th { "Freistich am Ende dieses Gewindes einfügen" } else { "Freistich an einem Bund einfügen" }).clicked() {
                if th {
                    self.add_relief_for_thread(i);
                } else {
                    self.start_kind(LOpKind::Freistich, true, false);
                }
            }
            let m = self.p.ops[i].pause_after;
            if fbtn(ui, Icon::Pause, "Messen", m, true, sz).on_hover_text("Danach anhalten, z. B. zum Messen (Text unter „Erweitert“)").clicked() {
                self.p.ops[i].pause_after = !m;
            }
            let c = self.p.ops[i].coolant;
            if fbtn(ui, Icon::Drop, "Kühlung", c, true, sz).on_hover_text("Kühlmittel ein (M8)").clicked() {
                self.p.ops[i].coolant = !c;
            }
            if fbtn(ui, Icon::More, "Erweitert", false, true, sz).on_hover_text("Alle Einstellungen dieses Schritts").clicked() {
                open = Some(if self.p.ops[i].thread.is_some() || self.p.ops[i].relief.is_some() { DlgTab::Gewinde } else { DlgTab::Schnittdaten });
            }
        });
        if let Some(t) = open {
            self.dlg_tab = t;
            self.dialog = Some(i);
        }
    }

    /// Was man mit dem gewählten Schritt machen kann
    fn auswahl_karte(&mut self, ui: &mut Ui, da: bool) {
        let sz = Vec2::new(61.0, 46.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.4;
            for (ic, t, id, en, tip) in [
                (Icon::Copy, "Kopieren", "copy", da, "Schritt kopieren (Strg+C)"),
                (Icon::Paste, "Einfügen", "paste", self.cu.clip.is_some(), "Schritt einfügen (Strg+V) – auch in der anderen Aufspannung"),
                (Icon::Trash, "Löschen", "del", da, "Schritt löschen (Entf)"),
            ] {
                if fbtn(ui, ic, t, false, en, sz).on_hover_text(tip).clicked() {
                    self.cu.act = id;
                }
            }
        });
    }

    /// Nichts gewählt: Rohteil und Spannung
    fn part_quick(&mut self, ui: &mut Ui) {
        let name = if self.p.name.is_empty() { "Rohteil".to_string() } else { self.p.name.clone() };
        self.head(ui, &name, "-");
        let si = (self.setup.clamp(1, 2) - 1) as usize;
        let eff = self.p.stickout_eff(self.setup);
        let slen = self.p.stock_len();
        egui::Grid::new("pquick").num_columns(4).spacing([10.0, 6.0]).min_col_width(74.0).show(ui, |ui| {
            lab(ui, "Rohteil Ø", "");
            fld(ui, dv(&mut self.p.stock.diameter).speed(0.5).range(1.0..=5000.0).suffix(" mm"), true, "Durchmesser des Rundmaterials");
            lab(ui, "Länge", "");
            fld(ui, dv0(&mut self.p.stock.length, "auto", " mm").speed(0.5).range(0.0..=10000.0), false, &format!("Gesägte Länge. „auto“ = Teil + Aufmaße + Platz zum Spannen, jetzt {} mm. 0 = auto.", fmtn((slen * 10.0).round() / 10.0)));
            ui.end_row();
            lab(ui, "Ausspannung", "");
            fld(ui, dv0(&mut self.p.stickout[si], "auto", " mm").speed(0.5).range(0.0..=20000.0), true, &format!("Planfläche bis Backen in Aufspannung {}, jetzt {} mm. Auch direkt am Teil ziehbar. 0 = automatisch.", self.setup, fmtn((eff * 10.0).round() / 10.0)));
            lab(ui, "Innen-Ø", "Rohr");
            fld(ui, dv0(&mut self.p.stock.bore, "voll", " mm").speed(0.5).range(0.0..=5000.0), false, "Bei Rohr der Innendurchmesser. 0 = Vollmaterial.");
            ui.end_row();
            lab(ui, "Aufmaß Stirn", "");
            let f = if self.setup == 1 { &mut self.p.stock.face1 } else { &mut self.p.stock.face2 };
            fld(ui, dv(f).speed(0.1).range(0.0..=500.0).suffix(" mm"), false, "So viel steht das Rohteil über die fertige Stirnfläche – wird plangedreht");
            lab(ui, "Kanten", "");
            fld(ui, dv0(&mut self.p.edge_break, "scharf", " × 45°").speed(0.02).range(0.0..=5.0), false, "Alle scharfen Außenkanten bekommen diese Fase. 0 = scharf.");
            ui.end_row();
            lab(ui, "Werkstoff", "");
            let cur = if self.p.material.is_empty() { BASE_MATERIAL.to_string() } else { self.p.material.clone() };
            egui::ComboBox::from_id_salt("qmat").selected_text(&cur).width(98.0).show_ui(ui, |ui| {
                for m in &self.materials {
                    ui.selectable_value(&mut self.p.material, m.name.clone(), &m.name).on_hover_text(&m.note);
                }
            });
            ui.end_row();
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let b = self.p.base.bbox();
            if b.is_valid() {
                ui.label(RichText::new(format!("Fertigteil Ø {} × {} mm", komma(b.max.y * 2.0, 2), komma(self.p.length(), 2))).size(12.0).color(MUTED));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Futter, Trennlinie, alles …").size(12.0).color(theme::accent())).frame(false)).clicked() {
                    self.cu.part_win = true;
                }
            });
        });
    }

    // ------------------------------------------------------------- 6 Bearbeiten

    /// Knöpfe und Tasten ausführen
    fn aktionen(&mut self, ctx: &egui::Context) {
        let mut act = std::mem::take(&mut self.cu.act);
        let has = self.sel_op.map_or(false, |i| i < self.p.ops.len());
        if !ctx.wants_keyboard_input() {
            ctx.input(|i| {
                for e in &i.events {
                    match e {
                        egui::Event::Copy if has => act = "copy",
                        egui::Event::Paste(_) => act = "paste",
                        egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. } if modifiers.command => act = "paste",
                        _ => {}
                    }
                }
            });
        }
        match act {
            "step" => self.open_step_dialog(),
            "sketch" => self.open_sketch(),
            "flip" => {
                self.p.flipped = !self.p.flipped;
                self.p.split = self.p.length() - self.p.split;
                self.sel_face = None;
            }
            "copy" => {
                if let Some(o) = self.sel_op.and_then(|i| self.p.ops.get(i)) {
                    self.status = format!("„{}“ kopiert", o.name);
                    self.cu.clip = Some(o.clone());
                }
            }
            "paste" => {
                if let Some(mut o) = self.cu.clip.clone() {
                    o.setup = self.setup;
                    if self.p.ops.iter().any(|x| x.name == o.name) {
                        o.name = format!("{} (Kopie)", o.name.trim_end_matches(" (Kopie)"));
                    }
                    let at = self.sel_op.map(|i| i + 1).unwrap_or(self.p.ops.len()).min(self.p.ops.len());
                    self.p.ops.insert(at, o);
                    self.sel_op = Some(at);
                    self.dialog = None;
                }
            }
            "del" => {
                if let Some(i) = self.sel_op {
                    self.op_action(i, "del");
                }
            }
            _ => {}
        }
    }

    pub(super) fn open_sketch(&mut self) {
        self.cu.pick = Pick::Nichts;
        self.cu.fly = None;
        if self.p.sketch.is_some() {
            self.sk_mode = true;
            self.p.flipped = false;
        } else if !self.p.base.loops.is_empty() {
            self.profile_to_sketch();
        } else {
            self.p.sketch = Some(Sketch::default());
            self.sk_mode = true;
            self.sk_tool = SkTool::Linie;
        }
        self.view.fitted = false;
    }

    // ------------------------------------------------------------- 8 Reihenfolge

    pub(super) fn sequence_bar(&mut self, ui: &mut Ui) {
        let mut action: Option<(usize, &'static str)> = None;
        let mut mv: Option<(usize, usize)> = None;
        let msgs = self.messages();
        let nerr = msgs.iter().filter(|m| m.0).count();
        ui.horizontal(|ui| {
            ui.set_height(34.0);
            ui.label(RichText::new("Reihenfolge").size(12.5).color(MUTED)).on_hover_text("Schritte dieser Aufspannung. Ziehen ändert die Reihenfolge, Rechtsklick öffnet das Menü.");
            let right = 330.0;
            let w = (ui.available_width() - right).max(120.0);
            egui::ScrollArea::horizontal().id_salt("seqbar").max_width(w).auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                if ui.rect_contains_pointer(ui.clip_rect()) {
                    // Mausrad blättert waagrecht
                    let d = ui.input(|i| i.smooth_scroll_delta.y);
                    if d != 0.0 {
                        ui.scroll_with_delta(Vec2::new(d, 0.0));
                    }
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let mut nr = 0;
                    for i in 0..self.p.ops.len() {
                        if self.p.ops[i].setup != self.setup {
                            continue;
                        }
                        nr += 1;
                        let op = &self.p.ops[i];
                        let t = if op.kind == LOpKind::Pause { String::new() } else { format!("  T{}", op.tool_id) };
                        let sel = self.sel_op == Some(i);
                        let col = if !op.enabled { Color32::from_gray(105) } else if sel { theme::ON_ACCENT } else { TXT };
                        let g = ui.painter().layout_no_wrap(format!("{} · {}{}{}", nr, op.name, t, if op.pause_after { "  ⏸" } else { "" }), FontId::proportional(13.0), col);
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 34.0, 28.0), Sense::click_and_drag());
                        let p = ui.painter();
                        p.rect(r, theme::rounding(), if sel { theme::accent() } else if resp.hovered() { HOVER } else { BTN }, Stroke::new(if sel { 2.0f32 } else { 1.0f32 }, if sel { TXT } else { LINE }), egui::StrokeKind::Inside);
                        p.rect_filled(Rect::from_center_size(Pos2::new(r.left() + 14.0, r.center().y), Vec2::splat(9.0)), 3.0, if op.enabled { c32(op.kind.color()) } else { Color32::from_gray(90) });
                        let gp = Pos2::new(r.left() + 25.0, r.center().y - g.size().y / 2.0);
                        let gw = g.size().x;
                        p.galley(gp, g, col);
                        if !op.enabled {
                            p.hline(gp.x..=gp.x + gw, r.center().y, Stroke::new(1.0f32, col));
                        }
                        resp.dnd_set_drag_payload(i);
                        if resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        }
                        if resp.dnd_hover_payload::<usize>().map_or(false, |s| *s != i) {
                            let left = ui.input(|x| x.pointer.hover_pos().map_or(true, |q| q.x < r.center().x));
                            ui.painter().vline(if left { r.left() - 4.0 } else { r.right() + 3.0 }, r.y_range(), Stroke::new(3.0f32, theme::accent()));
                        }
                        if let Some(s) = resp.dnd_release_payload::<usize>() {
                            let left = ui.input(|x| x.pointer.interact_pos().map_or(true, |q| q.x < r.center().x));
                            mv = Some((*s, if left { i } else { i + 1 }));
                        }
                        if resp.clicked() {
                            action = Some((i, "select"));
                        }
                        if resp.double_clicked() {
                            action = Some((i, "open"));
                        }
                        let en = op.enabled;
                        resp.context_menu(|ui| {
                            for (id, t) in [("open", "Alle Einstellungen…"), ("dup", "Duplizieren"), ("toggle", if en { "Überspringen" } else { "Wieder ausführen" }), ("other", if self.setup == 1 { "In Aufspannung 2 verschieben" } else { "In Aufspannung 1 verschieben" }), ("del", "Löschen")] {
                                if ui.button(t).clicked() {
                                    action = Some((i, id));
                                    ui.close();
                                }
                            }
                        });
                    }
                    if nr == 0 {
                        ui.label(RichText::new("noch leer – links eine Funktion wählen").size(12.5).italics().color(MUTED));
                    }
                    if ui.add(egui::Button::new(RichText::new("+ Halt").size(12.5).color(MUTED)).frame(false)).on_hover_text(LOpKind::Pause.help()).clicked() {
                        action = Some((0, "pause"));
                    }
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let t = self.prev[(self.setup.clamp(1, 2) - 1) as usize].as_ref().map(|p| p.time).unwrap_or(0.0);
                let pos = self.cu.cursor.map(|c| format!("Ø {}  Z {}", komma(2.0 * c.y.abs(), 2), komma(c.x, 2))).unwrap_or_default();
                ui.allocate_ui_with_layout(Vec2::new(128.0, 20.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.set_min_width(128.0);
                    ui.label(RichText::new(pos).monospace().size(11.5).color(MUTED));
                });
                ui.label(RichText::new(format!("{}:{:02} min", (t / 60.0) as i64, (t % 60.0) as i64)).size(12.5).color(MUTED)).on_hover_text("geschätzte Laufzeit dieser Aufspannung");
                if !msgs.is_empty() || !self.p.ignored.is_empty() {
                    let (txt, col) = if nerr > 0 { (format!("⛔ {} Fehler", nerr), RED) } else if msgs.is_empty() { ("Hinweise".to_string(), MUTED) } else { (format!("⚠ {} {}", msgs.len(), if msgs.len() == 1 { "Hinweis" } else { "Hinweise" }), YELLOW) };
                    if ui.add(egui::Button::new(RichText::new(txt).size(12.5).color(col)).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).clicked() {
                        self.cu.msg_open = !self.cu.msg_open;
                    }
                }
            });
        });
        if let Some((s, d)) = mv {
            if s != d && s + 1 != d {
                self.move_op(s, d, self.setup);
            }
        }
        match action {
            Some((_, "pause")) => self.start_kind(LOpKind::Pause, false, true),
            Some((i, a)) => {
                self.cu.pick = Pick::Nichts;
                self.cu.fly = None;
                self.op_action(i, a);
            }
            None => {}
        }
    }

    /// (Fehler?, Anzeige, Originaltext)
    fn messages(&self) -> Vec<(bool, String, String)> {
        let mut msgs = Vec::new();
        for s in [0usize, 1] {
            if let Some(pv) = &self.prev[s] {
                msgs.extend(pv.errors.iter().map(|e| (true, format!("Aufspannung {}: {}", s + 1, e), e.clone())));
                msgs.extend(pv.warnings.iter().map(|w| (false, format!("Aufspannung {}: {}", s + 1, w), w.clone())));
            }
        }
        msgs
    }

    fn cam_windows(&mut self, ctx: &egui::Context, rect: Rect) {
        if self.cu.msg_open {
            let msgs = self.messages();
            let mut ignore = None;
            let mut open = true;
            egui::Window::new("Hinweise").id(Id::new("cam_msgs")).open(&mut open).collapsible(false).default_width(420.0).pivot(Align2::RIGHT_BOTTOM).default_pos(rect.right_bottom() - Vec2::new(440.0, 10.0)).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    if msgs.is_empty() {
                        ui.label(RichText::new("Keine offenen Hinweise.").color(MUTED));
                    }
                    for (err, m, orig) in &msgs {
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new(if *err { "⛔" } else { "⚠" }).color(if *err { RED } else { YELLOW }));
                            ui.vertical(|ui| {
                                ui.label(RichText::new(m).size(13.0));
                                if !*err && ui.small_button("Ignorieren").on_hover_text("In diesem Projekt nicht mehr anzeigen").clicked() {
                                    ignore = Some(orig.clone());
                                }
                            });
                        });
                        ui.add_space(4.0);
                    }
                    if !self.p.ignored.is_empty() && ui.small_button(format!("{} ignorierte wieder zeigen", self.p.ignored.len())).clicked() {
                        self.p.ignored.clear();
                    }
                });
            });
            if let Some(w) = ignore {
                self.p.ignored.push(w);
            }
            self.cu.msg_open = open;
        }
        if self.cu.part_win {
            let mut open = true;
            egui::Window::new("Rohteil, Aufspannung und Futter").id(Id::new("cam_part")).open(&mut open).default_width(360.0).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| self.part_props(ui));
            });
            self.cu.part_win = open;
        }
        if self.cu.tool_win {
            if self.lib_sel >= self.p.tools.len() {
                self.cu.tool_win = false;
                return;
            }
            let mut open = true;
            let mut sketch_req = false;
            let mats = self.materials.clone();
            let proj_mat = if self.p.material.is_empty() { BASE_MATERIAL.to_string() } else { self.p.material.clone() };
            let before = serde_json::to_string(&self.p.tools[self.lib_sel]).unwrap_or_default();
            if self.lib_code.2 != format!("#{}", self.lib_sel) {
                let t = &self.p.tools[self.lib_sel];
                self.lib_code = (t.insert_code.clone(), t.holder_code.clone(), format!("#{}", self.lib_sel));
                self.lib_msg = None;
            }
            let old_id = self.p.tools[self.lib_sel].id;
            egui::Window::new("Werkzeug bearbeiten").id(Id::new("cam_tool")).open(&mut open).default_width(860.0).default_pos(rect.left_top() + Vec2::new(200.0, 50.0)).show(ctx, |ui| {
                let t = &mut self.p.tools[self.lib_sel];
                tool_editor(ui, t, &mut self.lib_tab, &mut self.lib_code, &mut self.lib_msg, &mut self.lib_draw, &mut sketch_req, &mats, &proj_mat);
            });
            let new_id = self.p.tools[self.lib_sel].id;
            if new_id != old_id {
                // Nummer geändert: Schritte mitnehmen
                for o in self.p.ops.iter_mut().filter(|o| o.tool_id == old_id) {
                    o.tool_id = new_id;
                }
            }
            if serde_json::to_string(&self.p.tools[self.lib_sel]).unwrap_or_default() != before {
                self.cu.tools_dirty = true;
            }
            if self.lib_draw_sketch.take().is_some() {
                sketch_req = true;
            }
            self.cu.tool_win = open && !sketch_req;
            if sketch_req {
                self.edit_tool_in_sketch(self.lib_sel);
            }
        }
    }

    // ------------------------------------------------------------- 7 Futter und Bauteil

    /// Bauteil mit der Maus im Futter verschieben. Das Futter bleibt stehen, das Teil wandert.
    pub(super) fn chuck_drag(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(jz) = self.p.jaw_z(self.setup) else { return };
        let si = (self.setup.clamp(1, 2) - 1) as usize;
        let c = self.view.sc(rect, P::new(jz * 0.5, 0.0));
        let hr = Rect::from_center_size(c, Vec2::splat(34.0));
        let id = ui.id().with("part_handle");
        let resp = ui.interact(hr, id, Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let max = if self.setup == 1 { self.p.stock_len() - self.p.stock.face1 } else { self.p.length() + self.p.stock.face2 } - 5.0;
        if resp.drag_started() {
            self.cu.drag = Some((self.p.stickout_eff(self.setup), 0.0));
        }
        if let Some((s0, w)) = self.cu.drag {
            if resp.dragged() {
                let w = w + resp.drag_delta().x as f64 / self.view.s;
                self.cu.drag = Some((s0, w));
                let new = ((s0 + w) * 2.0).round() / 2.0;
                let new = new.clamp(5.0, max.max(5.0));
                let old = self.p.stickout_eff(self.setup);
                self.p.stickout[si] = new;
                // Ansicht mitführen: Die Backen bleiben am Bildschirm stehen
                self.view.c.x -= new - old;
            } else {
                self.cu.drag = None;
            }
        }
        let c = self.view.sc(rect, P::new(-self.p.stickout_eff(self.setup) * 0.5, 0.0));
        let p = ui.painter();
        p.circle_filled(c, 16.0, theme::accent());
        p.circle_stroke(c, 16.0, Stroke::new(2.0f32, theme::ON_ACCENT));
        let s = Stroke::new(2.0f32, theme::ON_ACCENT);
        p.line_segment([c - Vec2::new(8.0, 0.0), c + Vec2::new(8.0, 0.0)], s);
        for d in [-1.0f32, 1.0] {
            p.add(Shape::line(vec![c + Vec2::new(d * 4.0, -4.0), c + Vec2::new(d * 8.5, 0.0), c + Vec2::new(d * 4.0, 4.0)], s));
        }
        resp.on_hover_text("Ziehen: Bauteil im Futter verschieben (Ausspannung)");
        // Maß Ausspannung, zum Eintippen anklickbar
        let stick = self.p.stickout_eff(self.setup);
        let r_jaw = self.clamp_radius(self.setup) + self.p.chuck.jaw_h;
        let r_top = self.p.stock.diameter / 2.0;
        let a = self.view.sc(rect, P::new(-stick, -r_top));
        let b = self.view.sc(rect, P::new(0.0, -r_top));
        let up = -self.view.dir() as f32;
        let y = a.y + up * 26.0;
        let col = theme::accent();
        let ln = Stroke::new(1.2f32, col);
        p.line_segment([Pos2::new(a.x, a.y), Pos2::new(a.x, y + up * 6.0)], Stroke::new(1.0f32, col));
        p.line_segment([Pos2::new(b.x, b.y), Pos2::new(b.x, y + up * 6.0)], Stroke::new(1.0f32, col));
        p.line_segment([Pos2::new(a.x, y), Pos2::new(b.x, y)], ln);
        for (x, d) in [(a.x, 1.0f32), (b.x, -1.0)] {
            p.add(Shape::line(vec![Pos2::new(x + d * 8.0, y - 4.0), Pos2::new(x, y), Pos2::new(x + d * 8.0, y + 4.0)], ln));
        }
        let w = 158.0;
        let br = Rect::from_center_size(Pos2::new((a.x + b.x) / 2.0, y), Vec2::new(w, 24.0));
        let auto = self.p.stickout_auto(self.setup);
        let mut v = (stick * 100.0).round() / 100.0;
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("stickout").max_rect(br));
        {
            let vis = child.visuals_mut();
            vis.widgets.inactive.weak_bg_fill = BTN;
            vis.widgets.inactive.bg_stroke = Stroke::new(1.0f32, col);
            vis.widgets.hovered.weak_bg_fill = HOVER;
        }
        let r = child.add_sized(br.size(), dv(&mut v).prefix("Ausspannung ").suffix(if auto { " mm (auto)" } else { " mm" }).speed(0.0).range(1.0..=20000.0).min_decimals(0).max_decimals(2).update_while_editing(false));
        if r.changed() && (v - stick).abs() > 0.006 {
            let new = v.clamp(1.0, max.max(5.0));
            self.p.stickout[si] = new;
            self.view.c.x -= new - stick;
        }
        r.on_hover_text("Planfläche bis Backen – anklicken und Wert eintippen, oder das Teil am blauen Griff ziehen");
        // Einspannlänge
        let rest = if self.setup == 1 { self.p.stock_len() - self.p.stock.face1 - stick } else { self.p.length() + self.p.stock.face2 - stick };
        let held = rest.min(self.p.chuck.jaw_w).max(0.0);
        let short = held < 8.0;
        let q = self.view.sc(rect, P::new(-stick, r_jaw));
        ui.painter().text(Pos2::new(q.x + 8.0, q.y + up * 14.0), Align2::LEFT_CENTER, format!("eingespannt {} mm", komma(held, 1)), FontId::proportional(12.0), if short { RED } else { MUTED });
    }

    /// Radius, an dem die Backen anliegen: Rohteil bzw. fertiges Teil unter den Backen
    pub(super) fn clamp_radius(&self, setup: u8) -> f64 {
        let r = self.p.stock.diameter / 2.0;
        let Some(jz) = self.p.jaw_z(setup).filter(|_| setup != 1) else { return r };
        let prof = self.p.machine_profile(setup);
        let mut m: f64 = 0.0;
        for k in 0..=10 {
            let z = jz - self.p.chuck.jaw_w * k as f64 / 10.0;
            for lp in &prof.loops {
                for (i, a) in lp.iter().enumerate() {
                    let b = lp[(i + 1) % lp.len()];
                    if (a.x - z) * (b.x - z) <= 0.0 && (a.x - b.x).abs() > 1e-9 {
                        let t = (z - a.x) / (b.x - a.x);
                        m = m.max(a.y + (b.y - a.y) * t);
                    }
                }
            }
        }
        if m > 0.0 {
            m
        } else {
            r
        }
    }

    /// Dreibackenfutter in der Seitenansicht: Spindelnase, Körper mit Schlüsselvierkant, gestufte Backen
    pub(super) fn draw_chuck(&self, painter: &egui::Painter, rect: Rect, setup: u8) {
        let Some(jz) = self.p.jaw_z(setup) else { return };
        let painter = &fixed_colors(painter);
        let v = &self.view;
        let ch = &self.p.chuck;
        let cr = self.clamp_radius(setup);
        let sc = |z: f64, r: f64| v.sc(rect, P::new(z, r));
        let bf = jz - ch.jaw_w; // Planseite des Körpers
        let bb = bf - ch.body_len;
        let rb = (ch.diameter / 2.0).max(cr + ch.jaw_h * 0.6);
        let g = |k: u8| Color32::from_rgb(k, (k as f32 * 1.04).min(255.0) as u8, (k as f32 * 1.14).min(255.0) as u8);
        // Zylinder: quer schattiert
        let cyl = |z0: f64, z1: f64, r: f64, lo: u8, hi: u8| {
            let st = [(-1.0, 0.0), (-0.75, 0.45), (-0.35, 1.0), (0.1, 0.72), (0.65, 0.25), (1.0, 0.0)];
            let mut m = egui::Mesh::default();
            for (k, (f, l)) in st.iter().enumerate() {
                let c = g((lo as f64 + (hi - lo) as f64 * l) as u8);
                m.colored_vertex(sc(z0, r * f * v.dir()), c);
                m.colored_vertex(sc(z1, r * f * v.dir()), c);
                if k > 0 {
                    let i = (k * 2) as u32;
                    m.add_triangle(i - 2, i - 1, i);
                    m.add_triangle(i - 1, i + 1, i);
                }
            }
            painter.add(Shape::mesh(m));
        };
        let edge = Stroke::new(1.2f32, Color32::from_rgb(176, 184, 200));
        let thin = Stroke::new(1.0f32, Color32::from_rgb(60, 66, 80));
        cyl(bb - ch.body_len * 1.6, bb, rb * 0.58, 40, 74);
        cyl(bb, bf, rb, 62, 150);
        let q = [sc(bb, rb), sc(bf, rb), sc(bf, -rb), sc(bb, -rb)];
        painter.add(Shape::closed_line(q.to_vec(), edge));
        for f in [0.1, 0.86] {
            let z = bb + ch.body_len * f;
            painter.line_segment([sc(z, rb), sc(z, -rb)], thin);
        }
        // Schlüsselvierkant
        let c = sc((bb + bf) / 2.0, 0.0);
        let h = (rb * 0.13 * v.s) as f32;
        painter.circle_filled(c, h * 1.55, g(70));
        painter.circle_stroke(c, h * 1.55, thin);
        painter.rect(Rect::from_center_size(c, Vec2::splat(h * 1.7)), 1.0, Color32::from_rgb(16, 18, 22), thin, egui::StrokeKind::Outside);
        // Backen: außen am höchsten, zum Werkstück hin gestuft
        let (w, jh) = (ch.jaw_w, ch.jaw_h);
        for s in [1.0f64, -1.0] {
            let steps = [(0.0, 0.34), (0.3, 0.67), (0.6, 1.0)];
            let mut outline = vec![sc(bf, s * cr), sc(jz, s * cr)];
            for (k, (z, t)) in steps.iter().enumerate() {
                let z1 = jz - w * z;
                let z2 = if k + 1 < steps.len() { jz - w * steps[k + 1].0 } else { bf };
                let (r0, r1) = (cr, cr + jh * t);
                let (a, b) = (sc(z1, s * r0), sc(z2, s * r1));
                let m = Rect::from_two_pos(a, b);
                let mut me = egui::Mesh::default();
                let (ct, cb) = (g(216), g(140));
                me.colored_vertex(m.left_top(), ct);
                me.colored_vertex(m.right_top(), ct);
                me.colored_vertex(m.left_bottom(), cb);
                me.colored_vertex(m.right_bottom(), cb);
                me.add_triangle(0, 1, 2);
                me.add_triangle(1, 3, 2);
                painter.add(Shape::mesh(me));
                outline.push(sc(z1, s * r1));
                outline.push(sc(z2, s * r1));
            }
            painter.add(Shape::closed_line(outline, Stroke::new(1.3f32, Color32::from_rgb(238, 242, 250))));
            // Verzahnung an der Spannfläche und Befestigungsschraube
            let n = 9;
            for k in 1..n {
                let z = jz - w * k as f64 / n as f64;
                painter.line_segment([sc(z, s * cr), sc(z, s * (cr + jh * 0.07))], thin);
            }
            let sp = sc(jz - w * 0.8, s * (cr + jh * 0.62));
            painter.circle(sp, (w * 0.1 * v.s) as f32, Color32::from_rgb(42, 46, 56), thin);
        }
        // Grenze für die Schneide
        let gz = jz + ch.clearance;
        let r = self.p.stock.diameter / 2.0;
        painter.add(Shape::dashed_line(&[sc(gz, -r - 4.0), sc(gz, r + 4.0)], Stroke::new(1.0f32, RED), 3.0, 3.0));
    }

    /// Rohteil und Fertigteil als Flächen
    pub(super) fn draw_solids(&self, painter: &egui::Painter, rect: Rect, setup: u8, prof: &Profile) {
        let painter = &fixed_colors(painter);
        let v = &self.view;
        let (r, bore) = (self.p.stock.diameter / 2.0, self.p.stock.bore / 2.0);
        let l = self.p.length();
        let face = if setup == 1 { self.p.stock.face1 } else { self.p.stock.face2 };
        let left = if setup == 1 { self.p.stock.face1 - self.p.stock_len() } else { -l };
        let raw = Color32::from_rgb(150, 90, 56);
        let done = Color32::from_rgb(222, 178, 84);
        for s in [1.0, -1.0] {
            // in Aufspannung 2 ist links der Trennlinie schon das fertige Teil
            let zl = if setup == 1 { left } else { self.p.z_split(2) };
            painter.rect_filled(Rect::from_two_pos(v.sc(rect, P::new(zl, s * bore)), v.sc(rect, P::new(face, s * r))), 0.0, raw);
        }
        let quads = profile_quads(prof);
        let hatch = Stroke::new(1.0f32, Color32::from_rgb(186, 142, 58));
        for s in [1.0, -1.0] {
            let mut m = egui::Mesh::default();
            for q in &quads {
                let k = m.vertices.len() as u32;
                for p in q {
                    m.colored_vertex(v.sc(rect, P::new(p.x, s * p.y)), done);
                }
                m.add_triangle(k, k + 1, k + 2);
                m.add_triangle(k, k + 2, k + 3);
            }
            painter.add(Shape::mesh(m));
        }
        // Schraffur 45°, je Viereck geklemmt
        for s in [1.0, -1.0] {
            for q in &quads {
                let pts: Vec<Pos2> = q.iter().map(|p| v.sc(rect, P::new(p.x, s * p.y))).collect();
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for p in &pts {
                    lo = lo.min(p.x + p.y);
                    hi = hi.max(p.x + p.y);
                }
                if hi - lo > 8000.0 {
                    continue;
                }
                let mut c = (lo / 11.0).ceil() * 11.0;
                while c < hi {
                    if let Some(sg) = clip_diag(&pts, c) {
                        painter.line_segment(sg, hatch);
                    }
                    c += 11.0;
                }
            }
        }
        // Durchmesser auf den Zylinderflächen (nicht unter den Backen und nicht übereinander)
        let zmin = self.p.jaw_z(setup).map_or(f64::NEG_INFINITY, |j| j - self.p.chuck.jaw_w * 0.6);
        let mut placed: Vec<Rect> = Vec::new();
        for sg in prof.segs.iter().filter(|s| !s.axis && s.is_horizontal()) {
            let (a, b) = (v.sc(rect, P::new(sg.a.x, -sg.a.y)), v.sc(rect, P::new(sg.b.x, -sg.a.y)));
            if (a.x - b.x).abs() < 46.0 || (sg.a.x + sg.b.x) / 2.0 < zmin || sg.a.y * v.s < 26.0 {
                continue;
            }
            // Innenflächen: Beschriftung bleibt im Material
            let outer = quads.iter().any(|q| q.iter().any(|p| (p.x - (sg.a.x + sg.b.x) / 2.0).abs() < 1e9 && p.y < sg.a.y - 1e-6) && q[0].x.min(q[2].x) <= (sg.a.x + sg.b.x) / 2.0 && q[0].x.max(q[2].x) >= (sg.a.x + sg.b.x) / 2.0);
            let inward = if outer { v.dir() as f32 } else { -v.dir() as f32 };
            let at = Pos2::new((a.x + b.x) / 2.0, a.y + inward * 12.0);
            let box_r = Rect::from_center_size(at, Vec2::new(44.0, 16.0));
            if placed.iter().any(|q| q.intersects(box_r)) {
                continue;
            }
            placed.push(box_r);
            painter.text(at, Align2::CENTER_CENTER, format!("Ø{}", fmtn((2.0 * sg.a.y * 100.0).round() / 100.0).replace('.', ",")), FontId::proportional(12.5), Color32::from_rgb(64, 42, 12));
        }
    }

    /// Werkzeug des gewählten Schritts am Anfang seines ersten Schnitts
    pub(super) fn draw_op_tool(&self, painter: &egui::Painter, rect: Rect) {
        let Some(i) = self.sel_op else { return };
        let Some(op) = self.p.ops.get(i).filter(|o| o.setup == self.setup) else { return };
        let Some(pv) = &self.prev[(self.setup.clamp(1, 2) - 1) as usize] else { return };
        let Some(t) = self.p.tool(op.tool_id) else { return };
        let Some((a, ..)) = pv.segs.iter().find(|s| s.3 == Some(i) && !s.2) else { return };
        let a = *a;
        let v = &self.view;
        let painter = &fixed_colors(painter);
        paint_tool(painter, |q: P| v.sc(rect, P::new(a.x + q.x, a.y + q.y)), t, 1.0);
    }
}

/// Maler, dessen Farben im hellen Modus nicht umgerechnet werden (Stahl, Rohteil, Fertigteil)
pub(super) fn fixed_colors(p: &egui::Painter) -> egui::Painter {
    let r = p.clip_rect().shrink(0.25);
    theme::protect_clip(r);
    p.with_clip_rect(r)
}

/// Profil (Vielecke, auch mit Löchern) exakt in Trapeze zwischen benachbarten Z-Werten zerlegen
fn profile_quads(prof: &Profile) -> Vec<[P; 4]> {
    let mut zs: Vec<f64> = prof.loops.iter().flatten().map(|p| p.x).collect();
    zs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    let mut out = Vec::new();
    for w in zs.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mid = (a + b) / 2.0;
        let mut e: Vec<(f64, f64, f64)> = Vec::new();
        for lp in &prof.loops {
            for (i, p) in lp.iter().enumerate() {
                let q = lp[(i + 1) % lp.len()];
                if (p.x - mid) * (q.x - mid) < 0.0 {
                    let f = |z: f64| p.y + (q.y - p.y) * (z - p.x) / (q.x - p.x);
                    e.push((f(mid), f(a), f(b)));
                }
            }
        }
        e.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
        for k in e.chunks(2) {
            if k.len() == 2 {
                out.push([P::new(a, k[0].1), P::new(b, k[0].2), P::new(b, k[1].2), P::new(a, k[1].1)]);
            }
        }
    }
    out
}

/// Stück der Geraden x + y = c innerhalb eines konvexen Vielecks
fn clip_diag(pts: &[Pos2], c: f32) -> Option<[Pos2; 2]> {
    let mut hit: Vec<Pos2> = Vec::new();
    for (i, p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        let (a, b) = (p.x + p.y - c, q.x + q.y - c);
        if (a <= 0.0) != (b <= 0.0) {
            hit.push(*p + (q - *p) * (a / (a - b)));
        }
    }
    (hit.len() >= 2).then(|| [hit[0], hit[1]])
}


/// Bemaßte Gewindeskizze: Maß anklicken und Wert eintippen (oder ziehen).
/// `m` = Anfang und Ende ab Stirnfläche, `surf` = Fläche ab Stirnfläche. Gibt true zurück, wenn etwas geändert wurde.
pub(super) fn thread_sketch(ui: &mut Ui, t: &mut ThreadOp, internal: bool, m: &mut (f64, f64), surf: (f64, f64)) -> bool {
    let size = Vec2::new(ui.available_width().clamp(520.0, 640.0), 356.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, theme::rounding(), Color32::from_rgb(24, 26, 30));
    let acc = theme::accent();
    let dim = Stroke::new(1.0f32, acc);
    let thin = Stroke::new(0.7f32, acc);
    let line = Stroke::new(1.8f32, TXT);
    let steel = Color32::from_rgb(58, 64, 76);
    let small = FontId::proportional(11.5);
    let mut changed = false;
    let arrow = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], dim);
        let d = (b - a).normalized() * 7.0;
        let n = Vec2::new(-d.y, d.x) * 0.4;
        p.add(Shape::convex_polygon(vec![a, a + d + n, a + d - n], acc, Stroke::NONE));
        p.add(Shape::convex_polygon(vec![b, b - d + n, b - d - n], acc, Stroke::NONE));
    };
    let mut field = |ui: &mut Ui, id: &str, c: Pos2, w: f32, d: egui::DragValue<'_>, tip: &str| -> bool {
        let r = Rect::from_center_size(c, Vec2::new(w, 23.0));
        let mut ch = ui.new_child(egui::UiBuilder::new().id_salt(("thsk", id)).max_rect(r));
        let v = ch.visuals_mut();
        v.widgets.inactive.weak_bg_fill = CARD;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0f32, acc);
        v.widgets.hovered.weak_bg_fill = HOVER;
        let q = ch.add_sized(r.size(), d.update_while_editing(false)).on_hover_text(tip).changed();
        changed |= q;
        q
    };
    // ---- Profil ----
    let h = thread_depth(t, internal);
    let pi = t.pitch.max(0.05);
    let tan = (t.angle / 2.0).to_radians().tan();
    let crest = (if t.angle < 45.0 { 0.366 } else if t.angle < 57.5 { 1.0 / 6.0 } else if internal { 0.25 } else { 0.125 }) * pi;
    let root = pi - crest - 2.0 * h * tan;
    let too_deep = root < -1e-6;
    let (x0, x1) = (rect.left() + 108.0, rect.right() - 128.0);
    let sc = (((x1 - x0) as f64) / (2.6 * pi)).min(92.0 / h.max(0.01));
    let mid = (x0 + x1) / 2.0;
    // Spitzen (Außen-Ø beim Bolzen, Kern-Ø bei der Mutter) an der Luftseite
    let (y_top, up) = if internal { (rect.top() + 160.0, -1.0f32) } else { (rect.top() + 62.0, 1.0f32) };
    let y_root = y_top + up * (h * sc) as f32;
    let y_body = y_root + up * 34.0;
    let rf = root.max(0.0);
    let hw = |v: f64| (v * sc) as f32;
    let mut prof: Vec<Pos2> = Vec::new();
    let n = ((x1 - x0) as f64 / (pi * sc) / 2.0).ceil() as i32 + 1;
    let half_top = (rf / 2.0 + h * tan).min(pi / 2.0);
    for k in -n..=n {
        let c = mid + (k as f64 * pi * sc) as f32;
        prof.extend([Pos2::new(c - hw(half_top), y_top), Pos2::new(c - hw(rf / 2.0), y_root), Pos2::new(c + hw(rf / 2.0), y_root), Pos2::new(c + hw(half_top), y_top)]);
    }
    let q = p.with_clip_rect(Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom())).intersect(rect));
    let mut mesh = egui::Mesh::default();
    for (k, a) in prof.iter().enumerate() {
        mesh.colored_vertex(*a, steel);
        mesh.colored_vertex(Pos2::new(a.x, y_body), steel);
        if k > 0 {
            let i = 2 * k as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i + 1, i);
        }
    }
    q.add(Shape::mesh(mesh));
    q.add(Shape::line(prof, line));
    p.text(Pos2::new(x0 + 8.0, y_body - up * 11.0), Align2::LEFT_CENTER, if internal { "Mutter" } else { "Bolzen" }, small.clone(), MUTED);
    // Steigung: von Rille zu Rille
    let yp = y_top - up * 26.0;
    let (xa, xb) = (mid - hw(pi / 2.0) - hw(pi / 2.0), mid);
    for x in [xa, xb] {
        p.line_segment([Pos2::new(x, y_root), Pos2::new(x, yp - up * 5.0)], thin);
    }
    arrow(Pos2::new(xa, yp), Pos2::new(xb, yp));
    let before = t.pitch;
    if field(ui, "p", Pos2::new((xa + xb) / 2.0, yp), 98.0, dv(&mut t.pitch).prefix("P ").suffix(" mm").speed(0.01).range(0.1..=20.0).max_decimals(4), "Steigung: Abstand von Rille zu Rille") && (t.pitch - before).abs() > 1e-9 {
        t.tpi = 0.0;
        keep_depth(t, internal, before);
        // M20 mit 1,5 heißt M20×1,5; alles andere wird ein eigenes Gewinde
        let base: String = t.name.split(|c| c == 'x' || c == '×').next().unwrap_or("").trim().to_string();
        t.name = match THREADS.iter().find(|x| x.0 == base) {
            Some(x) if (x.2 - t.pitch).abs() < 1e-9 => base,
            Some(_) => format!("{}×{}", base, fmtn(t.pitch).replace('.', ",")),
            None => CUSTOM_THREAD.into(),
        };
    }
    // Flankenwinkel in der Rille bei `mid`
    let apex = Pos2::new(mid, y_root + up * hw(rf / 2.0 / tan.max(1e-3)));
    let ra = (apex.y - y_top).abs() + 14.0;
    let ha = (t.angle / 2.0).to_radians() as f32;
    let arc: Vec<Pos2> = (0..=16).map(|k| -ha + 2.0 * ha * k as f32 / 16.0).map(|a| apex + Vec2::new(ra * a.sin(), -up * ra * a.cos())).collect();
    for s in [-1.0f32, 1.0] {
        p.line_segment([Pos2::new(mid + s * hw(rf / 2.0), y_root), apex + Vec2::new(s * (ra + 5.0) * ha.sin(), -up * (ra + 5.0) * ha.cos())], thin);
    }
    p.add(Shape::line(arc, dim));
    if field(ui, "a", Pos2::new(mid + ra * ha.sin() + 48.0, yp), 66.0, dv(&mut t.angle).suffix("°").speed(0.5).range(20.0..=90.0).max_decimals(1), "Flankenwinkel: 60° metrisch/UNC, 55° Whitworth, 30° Trapez, 29° ACME") {
        t.name = CUSTOM_THREAD.into();
    }
    // Tiefe links
    let xt = x0 - 14.0;
    for y in [y_top, y_root] {
        p.line_segment([Pos2::new(x0, y), Pos2::new(xt - 4.0, y)], thin);
    }
    arrow(Pos2::new(xt, y_top), Pos2::new(xt, y_root));
    let mut hv = h;
    if field(ui, "h", Pos2::new(rect.left() + 48.0, (y_top + y_root) / 2.0), 84.0, dv(&mut hv).prefix("h ").speed(0.01).range(0.01..=20.0).max_decimals(3), "Gewindetiefe im Radius") {
        t.depth = hv;
        t.name = CUSTOM_THREAD.into();
    }
    if t.depth > 0.0 {
        let r = Rect::from_center_size(Pos2::new(rect.left() + 48.0, (y_top + y_root) / 2.0 + 22.0), Vec2::new(84.0, 18.0));
        let mut ch = ui.new_child(egui::UiBuilder::new().id_salt("thauto").max_rect(r));
        if ch.add(egui::Button::new(RichText::new("⟲ berechnen").size(11.0).color(acc)).frame(false)).on_hover_text("Tiefe wieder aus Steigung und Flankenwinkel berechnen").clicked() {
            t.depth = 0.0;
        }
    }
    // Durchmesser rechts: der Bolzen hat den Nenn-Ø an den Spitzen, die Mutter am Grund
    let core = thread_core_d(t, internal);
    let (y_major, y_core) = if internal { (y_root, y_top) } else { (y_top, y_root) };
    for y in [y_major, y_core] {
        p.line_segment([Pos2::new(x1, y), Pos2::new(x1 + 12.0, y)], thin);
    }
    // bei flachen Rillen die Felder auseinanderhalten
    let gap = 28.0f32.max((y_core - y_major).abs());
    let ym = (y_core + y_major) / 2.0;
    let sg = (y_core - y_major).signum();
    let (fy_m, fy_c) = (ym - sg * gap / 2.0, ym + sg * gap / 2.0);
    p.line_segment([Pos2::new(x1 + 12.0, y_major), Pos2::new(x1 + 20.0, fy_m)], thin);
    p.line_segment([Pos2::new(x1 + 12.0, y_core), Pos2::new(x1 + 20.0, fy_c)], thin);
    if field(ui, "d", Pos2::new(x1 + 71.0, fy_m), 102.0, dv(&mut t.major).prefix("Ø ").speed(0.05).range(1.0..=1000.0).max_decimals(3), if internal { "Nenn-Ø des Gewindes (Außen-Ø der Schraube)" } else { "Außen-Ø des Gewindes (Nenn-Ø)" }) {
        t.name = CUSTOM_THREAD.into();
    }
    if internal {
        p.text(Pos2::new(x1 + 71.0, fy_c), Align2::CENTER_CENTER, format!("Kernloch Ø {}", komma(core, 2)), small.clone(), TXT);
    } else {
        let mut c = core;
        if field(ui, "c", Pos2::new(x1 + 71.0, fy_c), 102.0, dv(&mut c).prefix("Kern Ø ").speed(0.02).range(0.1..=(t.major - 0.02).max(0.2)).max_decimals(3), "Kern-Ø – ändert die Gewindetiefe") {
            t.depth = (t.major - c) / 2.0;
            t.name = CUSTOM_THREAD.into();
        }
    }
    let note = if too_deep {
        ("Achtung: für diese Steigung zu tief – die Flanken schneiden sich".to_string(), YELLOW)
    } else {
        (format!("Grund {} mm breit", komma(rf, 2)), MUTED)
    };
    p.text(Pos2::new(mid, rect.top() + 214.0), Align2::CENTER_CENTER, note.0, small.clone(), note.1);

    // ---- Lage am Teil ----
    let yb = rect.top() + 232.0;
    p.line_segment([Pos2::new(rect.left() + 12.0, yb), Pos2::new(rect.right() - 12.0, yb)], Stroke::new(1.0f32, LINE));
    let sgn = if m.1 >= m.0 { 1.0 } else { -1.0 };
    let len = (m.1 - m.0).abs().max(0.1);
    let run_out = if t.run_out >= 0.0 { t.run_out } else { 0.0 };
    let (s0, s1) = (m.0 - sgn * t.run_in, m.1 + sgn * run_out);
    let lo = s0.min(s1).min(surf.0).min(0.0);
    let hi = s0.max(s1).max(surf.1);
    let (xl, xr) = (rect.left() + 24.0, rect.right() - 24.0);
    let k = (xr - xl) as f64 / (hi - lo).max(0.1);
    // Stirnfläche rechts, wie in der Zeichnung
    let zx = |v: f64| xr - ((v - lo) * k) as f32;
    let (ty, by) = (rect.top() + 268.0, rect.top() + 296.0);
    p.rect(Rect::from_min_max(Pos2::new(zx(surf.1), ty), Pos2::new(zx(surf.0), by)), 0.0, steel, Stroke::new(1.2f32, MUTED), egui::StrokeKind::Inside);
    let (ga, gb) = (zx(m.0).min(zx(m.1)), zx(m.0).max(zx(m.1)));
    p.rect_filled(Rect::from_min_max(Pos2::new(ga, ty), Pos2::new(gb, by)), 0.0, c32(LOpKind::GewindeAussen.color()).gamma_multiply(0.35));
    let mut x = ga + 3.0;
    while x < gb - 3.0 {
        p.line_segment([Pos2::new(x, by), Pos2::new((x + 4.0).min(gb), ty)], Stroke::new(1.0f32, c32(LOpKind::GewindeAussen.color())));
        x += 6.0;
    }
    // Weg des Meißels
    let yw = by + 8.0;
    p.add(Shape::dashed_line(&[Pos2::new(zx(s0), yw), Pos2::new(zx(m.0), yw)], Stroke::new(1.4f32, RED), 4.0, 3.0));
    p.line_segment([Pos2::new(zx(m.0), yw), Pos2::new(zx(s1), yw)], Stroke::new(1.4f32, c32(LOpKind::GewindeAussen.color())));
    let yl = ty - 14.0;
    for v in [m.0, m.1] {
        p.line_segment([Pos2::new(zx(v), ty), Pos2::new(zx(v), yl - 5.0)], thin);
    }
    arrow(Pos2::new(ga, yl), Pos2::new(gb, yl));
    let mut l2 = len;
    let lx = ((ga + gb) / 2.0).clamp(rect.left() + 66.0, rect.right() - 66.0);
    if field(ui, "len", Pos2::new(lx, yl), 112.0, dv(&mut l2).prefix("Länge ").suffix(" mm").speed(0.1).range(0.5..=20000.0).max_decimals(2), "Gewindelänge ab dem Anfang") {
        m.1 = m.0 + sgn * l2;
    }
    let fy = rect.bottom() - 20.0;
    let fw = (rect.width() - 24.0) / 4.0;
    let fx = |i: usize| rect.left() + 12.0 + fw * (i as f32 + 0.5);
    let mut ro = if t.run_out >= 0.0 { t.run_out } else { -1.0 };
    let auto_fmt = dv(&mut ro)
        .prefix("Auslauf ")
        .speed(0.05)
        .range(-1.0..=30.0)
        .custom_formatter(|n, _| if n < 0.0 { "auto".into() } else { format!("{} mm", komma(n, 2)) })
        .custom_parser(|s| if s.trim().to_lowercase().starts_with('a') { Some(-1.0) } else { s.trim().replace(',', ".").chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().ok() });
    if field(ui, "ro", Pos2::new(fx(0), fy), fw - 8.0, auto_fmt, "So weit fährt der Meißel über das Gewindeende hinaus. „auto“ = bis in den Freistich. Zahl oder „auto“ eintippen.") {
        t.run_out = if ro < 0.0 { -1.0 } else { ro };
    }
    let mut e = m.1;
    if field(ui, "zb", Pos2::new(fx(1), fy), fw - 8.0, dv(&mut e).prefix("Ende ").suffix(" mm").speed(0.1).range(-50.0..=5000.0).max_decimals(2), "Gewindeende ab Stirnfläche") {
        m.1 = e;
    }
    let mut a = m.0;
    if field(ui, "za", Pos2::new(fx(2), fy), fw - 8.0, dv(&mut a).prefix("Anfang ").suffix(" mm").speed(0.1).range(-50.0..=5000.0).max_decimals(2), "Gewindeanfang ab Stirnfläche") {
        m.0 = a;
    }
    field(ui, "ri", Pos2::new(fx(3), fy), fw - 8.0, dv(&mut t.run_in).prefix("Anlauf ").suffix(" mm").speed(0.1).range(0.1..=50.0).max_decimals(2), "Weg vor dem Gewinde, damit die Achse schon synchron läuft – mindestens 2 × Steigung");
    changed
}
