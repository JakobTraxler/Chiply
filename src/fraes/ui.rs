//! Bedienoberfläche „Fräsen“: gleicher Aufbau wie beim Drehen – links die Funktionen, oben rechts die
//! Werkzeuge, unten rechts die Eigenschaften, unten die Reihenfolge, dazwischen die Zeichnung.
//! Arbeitsweise wie in Estlcam: erst die Funktion wählen, dann Konturen anklicken oder aufziehen.

use super::*;
use crate::fraes::laufweg;
use crate::fraes::schrift::{self, Align, TextObj};
use crate::theme;
use crate::uikit::*;
use egui::{Align2, Area, FontId, Id, Order, Ui};

/// Gruppe mit mehreren Funktionen (klappt neben der Spalte auf)
#[derive(PartialEq, Clone, Copy, Debug)]
pub(super) enum Fly {
    Zeichnen,
    Gravur,
    Loch,
    Gewinde,
    Flaeche,
}

/// Funktion ist aktiv: Klicks in der Zeichnung nehmen Konturen dazu oder weg
#[derive(PartialEq, Clone, Copy, Debug)]
pub(super) struct Pick {
    pub kind: OpKind,
    /// Bearbeitung, zu der die Klicks gehören (None = der erste Klick legt sie an)
    pub op: Option<usize>,
    /// Klicks bestimmen die Inseln der Tasche
    pub insel: bool,
    /// eben mit der Funktion angelegt: ein anderes Werkzeug beginnt die nächste Bearbeitung
    pub frisch: bool,
}

/// Was beim Ziehen am Rohteil passiert
#[derive(Clone, Copy, Debug)]
pub enum Griff {
    Neu(P),
    Schieben(P),
    /// Seite in X und Y (−1, 0, 1); beim Kreis immer der Rand
    Rand(i32, i32),
}

pub(super) struct MillUi {
    fly: Option<Fly>,
    pub pick: Option<Pick>,
    clip: Option<Operation>,
    /// kopierte Konturen
    pub kclip: anordnen::Zwischenablage,
    /// Strg+C und Strg+V meinen die Zeichnung (zuletzt dort geklickt), sonst die Bearbeitung
    pub ziel_kontur: bool,
    /// Stelle des Rechtsklicks
    pub menu_pos: Option<P>,
    pub menu_wert: [f64; 2],
    pub platte: menue::PlattenFenster,
    /// Rohteil einzeichnen
    pub roh: bool,
    pub roh_rund: bool,
    pub griff: Option<Griff>,
    pub griff_alt: Option<Rohteil>,
    /// Einstellungen für die nächste Bearbeitung (vor dem Anklicken der Konturen)
    pub neu: Option<Operation>,
    pub neu_thr: Option<String>,
    /// zuletzt benutzte Werte je Art
    last: Vec<Operation>,
    pub act_tool: Option<u32>,
    table_open: bool,
    pub tool_win: bool,
    pub adv: bool,
    msg_open: bool,
    pub tools_dirty: bool,
    pub cursor: Option<P>,
    /// zuletzt optimierter Laufweg (Text)
    way: Option<String>,
    /// Text wird bearbeitet (Gruppe)
    pub text: Option<u32>,
    font_find: String,
    pub arrange: bool,
    /// gewählte Konturen werden mit der Maus gezogen (letzter Punkt)
    pub grab: Option<P>,
    /// Aktion aus einem Knopf, wird im selben Bild ausgeführt
    pub act: &'static str,
    /// Haltesteg wird gezogen: Bearbeitung, Kontur, Nummer in `tab_at`
    pub steg: Option<(usize, usize, usize)>,
    /// neue Taschen bekommen ihre Inseln von selbst
    pub insel_auto: bool,
    pub volumen: Option<(String, f64)>,
    /// Haltesteg unter dem Rechtsklick
    pub menu_steg: Option<usize>,
    arr: Arr,
    /// gespeicherte Einstellungen (Vorlagen)
    vorl: Option<Vec<Operation>>,
}

/// Eingaben im Fenster „Anordnen“
struct Arr {
    dx: f64,
    dy: f64,
    grad: f64,
    ratio: bool,
    nx: u32,
    ny: u32,
    gap_x: f64,
    gap_y: f64,
    n: u32,
    cx: f64,
    cy: f64,
    span: f64,
}

impl Default for Arr {
    fn default() -> Self {
        Arr { dx: 10.0, dy: 0.0, grad: 45.0, ratio: true, nx: 2, ny: 1, gap_x: 10.0, gap_y: 10.0, n: 6, cx: 0.0, cy: 0.0, span: 360.0 }
    }
}

impl MillUi {
    /// Einfügen meint die kopierten Konturen
    fn kpaste(&self) -> bool {
        !self.kclip.leer() && (self.ziel_kontur || self.clip.is_none())
    }
    pub fn can_drag(&self) -> bool {
        self.pick.is_none() && (self.arrange || self.text.is_some())
    }
}

fn vorlagen_file() -> Option<PathBuf> {
    config_path().map(|p| p.with_file_name("vorlagen_fraesen.json"))
}

impl Default for MillUi {
    fn default() -> Self {
        MillUi { fly: None, pick: None, clip: None, kclip: Default::default(), ziel_kontur: false, menu_pos: None, menu_wert: [45.0, 200.0], platte: Default::default(), roh: false, roh_rund: false, griff: None, griff_alt: None, neu: None, neu_thr: None, last: Vec::new(), act_tool: None, table_open: true, tool_win: false, adv: false, msg_open: false, tools_dirty: false, cursor: None, way: None, text: None, font_find: String::new(), arrange: false, grab: None, act: "", insel_auto: false, volumen: None, steg: None, menu_steg: None, arr: Arr::default(), vorl: None }
    }
}

/// passt die Kontur zu dieser Bearbeitung?
pub(super) fn fits(k: OpKind, c: &Contour) -> bool {
    match k {
        OpKind::Bohren | OpKind::Kreistasche | OpKind::GewindeInnen | OpKind::GewindeAussen => c.circle.is_some(),
        OpKind::AufLinie => true,
        _ => c.closed,
    }
}

fn what(k: OpKind, n: usize) -> String {
    let (one, many) = match k {
        OpKind::Bohren | OpKind::Kreistasche | OpKind::GewindeInnen => ("Loch", "Löcher"),
        OpKind::GewindeAussen => ("Zapfen", "Zapfen"),
        OpKind::AufLinie => ("Linie", "Linien"),
        _ => ("Kontur", "Konturen"),
    };
    format!("{} {}", n, if n == 1 { one } else { many })
}

impl App {
    /// Freie Fläche zwischen den Feldern (für „Einpassen“): links neben oder unter der Werkzeugtabelle,
    /// je nachdem, wo das Teil größer dargestellt wird
    pub(super) fn free_rect(rect: Rect, bb: BBox) -> Rect {
        if rect.width() < 760.0 || rect.height() < 420.0 {
            return rect;
        }
        let a = Rect::from_min_max(rect.min + Vec2::new(112.0, 60.0), rect.max - Vec2::new(636.0, 70.0));
        let b = Rect::from_min_max(rect.min + Vec2::new(112.0, 280.0), rect.max - Vec2::new(436.0, 70.0));
        let scale = |r: Rect| (r.width() as f64 / (bb.max.x - bb.min.x).max(1.0)).min(r.height() as f64 / (bb.max.y - bb.min.y).max(1.0));
        if a.width() > 100.0 && (b.width() < 100.0 || b.height() < 100.0 || scale(a) >= scale(b)) {
            a
        } else {
            b
        }
    }

    pub(super) fn overlays(&mut self, ctx: &egui::Context, rect: Rect) {
        self.functions(ctx, rect);
        self.tool_table(ctx, rect);
        self.properties(ctx, rect);
        self.auto_zeichnung_fenster(ctx, rect);
        self.aktionen(ctx);
        self.pick_banner(ctx, rect);
        self.mill_windows(ctx, rect);
        self.text_window(ctx, rect);
        self.arrange_window(ctx, rect);
        if self.mu.tools_dirty && !ctx.input(|i| i.pointer.any_down()) && !ctx.wants_keyboard_input() {
            self.mu.tools_dirty = false;
            if let Err(e) = save_tools(&self.project.tools) {
                self.status = e;
            }
        }
    }

    // ------------------------------------------------------------- Funktionen

    fn functions(&mut self, ctx: &egui::Context, rect: Rect) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.finish_pick();
            self.mu.fly = None;
            self.mu.roh = false;
        }
        #[derive(Clone, Copy, PartialEq)]
        enum F {
            Wahl,
            Op(OpKind),
            Fly(Fly),
            Roh,
            Null,
            Laden,
            Auto,
        }
        // in der Reihenfolge, in der man arbeitet; None = Trennlinie
        let list: [Option<(F, Icon, &str, &str)>; 18] = [
            Some((F::Wahl, Icon::Select, "Auswählen", "Konturen und Bearbeitungen anklicken. Strg+Klick wählt mehrere, Rahmen aufziehen wählt alles darin. Esc führt immer hierher zurück.")),
            None,
            Some((F::Laden, Icon::Dxf, "Laden", "Zeichnungen (DXF, SVG), Bilder (PNG, JPG) oder 3D-Teile (STEP, STL) laden, auch mehrere auf einmal oder zu einer vorhandenen Zeichnung dazu – geht auch durch Hineinziehen. Beim 3D-Teil wählst du die Fläche, die oben liegt.")),
            Some((F::Fly(Fly::Zeichnen), Icon::Sketch, "Zeichnen", "Frästeil selbst zeichnen, Kreis oder Rechteck mit Maßen, Text")),
            None,
            Some((F::Roh, Icon::Stock, "Rohteil", "Rohteil als Rechteck oder Kreis über die Zeichnung ziehen: Man sieht, ob das Teil hineinpasst, und kann den Nullpunkt darauf setzen")),
            Some((F::Null, Icon::Zero, "Nullpunkt", "Werkstück-Nullpunkt X0 Y0 Z0 festlegen")),
            None,
            Some((F::Auto, Icon::Auto, "Automatik", "G-Code automatisch erstellen: aus einem 3D-Teil (STEP, STL) kommen die Tiefen von selbst, bei einer Zeichnung gibst du sie je Loch und Tasche an. Werkzeuge kommen aus der Liste, alles bleibt änderbar.")),
            None,
            Some((F::Op(OpKind::KonturAussen), Icon::MillOut, "Außen", OpKind::KonturAussen.help())),
            Some((F::Op(OpKind::KonturInnen), Icon::MillIn, "Innen", OpKind::KonturInnen.help())),
            Some((F::Op(OpKind::Tasche), Icon::Pocket, "Tasche", OpKind::Tasche.help())),
            Some((F::Fly(Fly::Loch), Icon::DrillTop, "Bohren", "Löcher bohren oder als Kreistasche fräsen")),
            Some((F::Fly(Fly::Gravur), Icon::Engrave, "Gravur", "Auf der Linie gravieren oder V-Carving für Schriften und Verzierungen")),
            Some((F::Fly(Fly::Gewinde), Icon::ThreadMillIn, "Gewinde", "Gewinde fräsen – innen oder außen")),
            Some((F::Op(OpKind::Fase), Icon::Chamfer, "Fase", OpKind::Fase.help())),
            Some((F::Fly(Fly::Flaeche), Icon::Fine3d, "3D", "Gewölbte und schräge Flächen aus einem 3D-Teil (STEP, STL) fräsen: erst schruppen, dann schlichten. Am einfachsten geht es mit „Automatik“.")),
        ];
        let bh = crate::uikit::spalte_hoehe(rect.height(), 14, 4);
        let cur = self.mu.pick.map(|p| p.kind).or(self.sel_op.and_then(|i| self.project.ops.get(i)).map(|o| o.kind));
        let is = |f: F| match f {
            F::Wahl => cur.is_none() && self.mu.fly.is_none() && !self.zero_open && !self.mu.roh,
            F::Roh => self.mu.roh,
            F::Null => self.zero_open,
            F::Laden => false,
            F::Auto => self.auto_zeichnung.is_some(),
            F::Op(k) => cur == Some(k) && self.mu.fly.is_none(),
            F::Fly(g) => self.mu.fly == Some(g) || self.mu.fly.is_none() && cur.map_or(false, |k| subs(g).iter().any(|s| s.2 == k)),
        };
        fn subs(g: Fly) -> Vec<(Icon, &'static str, OpKind)> {
            match g {
                Fly::Zeichnen => Vec::new(),
                Fly::Gravur => vec![(Icon::Engrave, "Auf Linie", OpKind::AufLinie), (Icon::VCarve, "V-Carving", OpKind::VCarve)],
                Fly::Flaeche => vec![(Icon::Rough3d, "Schruppen", OpKind::Schruppen3d), (Icon::Fine3d, "Schlichten", OpKind::Schlichten3d)],
                Fly::Loch => vec![(Icon::DrillTop, "Bohren", OpKind::Bohren), (Icon::CirclePocket, "Kreistasche", OpKind::Kreistasche)],
                Fly::Gewinde => vec![(Icon::ThreadMillIn, "Innen", OpKind::GewindeInnen), (Icon::ThreadMillOut, "Außen", OpKind::GewindeAussen)],
            }
        }
        let mut hit = None;
        let mut fly_y = rect.top() + 10.0;
        Area::new(Id::new("mill_fun")).order(Order::Middle).fixed_pos(rect.left_top() + Vec2::new(10.0, 10.0)).constrain(false).show(ctx, |ui| {
            card().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                for x in list {
                    let Some((f, ic, name, tip)) = x else {
                        crate::uikit::trenner(ui, 76.0);
                        continue;
                    };
                    let r = fbtn(ui, ic, name, is(f), true, Vec2::new(76.0, bh));
                    if matches!(f, F::Fly(g) if self.mu.fly == Some(g)) {
                        fly_y = r.rect.top() - 8.0;
                    }
                    if r.on_hover_text(tip).clicked() {
                        hit = Some(f);
                    }
                }
            });
        });
        if self.mu.fly == Some(Fly::Zeichnen) {
            let mut go = "";
            Area::new(Id::new("mill_fly_z")).order(Order::Middle).fixed_pos(Pos2::new(rect.left() + 112.0, fly_y)).constrain(false).show(ctx, |ui| {
                card().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    for (ic, name, id, tip) in [
                        (Icon::Sketch, "Skizze", "sketch", "Frästeil selbst zeichnen oder die vorhandene Skizze bearbeiten"),
                        (Icon::Pen, "Umzeichnen", "umzeichnen", "Geladene Konturen (DXF, STEP, SVG) als Skizze öffnen und ändern. Sind Konturen ausgewählt, nur diese, sonst alle. Bearbeitungen bleiben an den Konturen."),
                        (Icon::Circle, "Kreis", "kreis", "Kreis mit Koordinaten einfügen, z. B. für eine Bohrung"),
                        (Icon::Rect, "Rechteck", "rechteck", "Rechteck mit Koordinaten einfügen"),
                        (Icon::Text, "Text", "text", "Text einfügen – mit jeder Schrift des Rechners oder einer einlinigen Gravurschrift"),
                    ] {
                        if fbtn(ui, ic, name, false, true, Vec2::new(82.0, bh)).on_hover_text(tip).clicked() {
                            go = id;
                        }
                    }
                });
            });
            if !go.is_empty() {
                self.mu.fly = None;
                self.mu.roh = false;
                self.mu.act = go;
            }
        } else if let Some(g) = self.mu.fly {
            let mut go = None;
            Area::new(Id::new("mill_fly")).order(Order::Middle).fixed_pos(Pos2::new(rect.left() + 112.0, fly_y)).constrain(false).show(ctx, |ui| {
                card().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    for (ic, name, k) in subs(g) {
                        if fbtn(ui, ic, name, cur == Some(k), true, Vec2::new(82.0, bh)).on_hover_text(k.help()).clicked() {
                            go = Some(k);
                        }
                    }
                });
            });
            if let Some(k) = go {
                self.start_kind(k);
            }
        }
        if let Some(f) = hit {
            let same = matches!(f, F::Fly(g) if self.mu.fly == Some(g));
            self.mu.fly = None;
            self.mu.pick = None;
            if f != F::Roh && f != F::Null {
                self.mu.roh = false;
            }
            match f {
                F::Wahl => {
                    self.sel_op = None;
                    self.sel.clear();
                }
                F::Op(k) => self.start_kind(k),
                F::Fly(g) if !same => self.mu.fly = Some(g),
                F::Fly(_) => {}
                F::Roh => {
                    self.mu.roh = !self.mu.roh;
                    self.mu.neu = None;
                    self.sel.clear();
                    self.sel_op = None;
                    self.view.d3 = false;
                    match &self.project.stock {
                        Some(s) => self.mu.roh_rund = s.rund,
                        None => self.project.stock = Some(self.project.stock_around(self.mu.roh_rund)),
                    }
                }
                F::Null => self.zero_open = !self.zero_open,
                F::Laden => self.mu.act = "dxf",
                F::Auto => self.auto_req = true,
            }
        }
    }

    /// Funktion gewählt: mit passender Auswahl sofort anlegen, sonst auf Klicks warten
    pub(super) fn start_kind(&mut self, k: OpKind) {
        self.mu.fly = None;
        self.mu.pick = None;
        self.view.d3 = false;
        let ok: BTreeSet<usize> = self.sel.iter().copied().filter(|&i| self.project.contours.get(i).map_or(false, |c| fits(k, c))).collect();
        // Konturen der gerade gewählten Bearbeitung sind keine neue Auswahl
        let from_op = self.sel_op.and_then(|i| self.project.ops.get(i)).map_or(false, |o| o.contours.iter().copied().collect::<BTreeSet<_>>() == self.sel);
        if !ok.is_empty() && !from_op {
            self.sel = ok;
            self.mu.neu = None;
            self.add_op(k);
        } else {
            self.sel.clear();
            self.sel_op = None;
            let d = self.draft(k);
            self.mu.neu_thr = Some(d.thread.standard.clone());
            self.mu.neu = Some(d);
            self.mu.pick = Some(Pick { kind: k, op: None, insel: false, frisch: false });
        }
    }

    /// Das in der Tabelle gewählte Werkzeug: gilt für alles, was neu angelegt wird
    fn cur_tool(&self) -> u32 {
        self.mu.act_tool.filter(|id| self.project.tool(*id).is_some()).or(self.project.tools.first().map(|t| t.id)).unwrap_or(1)
    }

    /// Einstellungen für eine neue Bearbeitung: zuletzt benutzte Werte dieser Art, gewähltes Werkzeug
    pub(super) fn draft(&self, k: OpKind) -> Operation {
        let mut o = match self.mu.last.iter().find(|o| o.kind == k).or(self.project.ops.iter().rev().find(|o| o.kind == k)) {
            Some(l) => l.clone(),
            None => {
                let mut o = Operation::new(k, 1, vec![]);
                o.tabs = k == OpKind::KonturAussen;
                o
            }
        };
        o.name = k.label().into();
        o.tool_id = self.cur_tool();
        if k == OpKind::Schlichten3d && self.project.tool(o.tool_id).map_or(true, |t| t.corner_r_eff() <= 0.0) {
            // zum Schlichten gehört ein Kugelfräser
            if let Some(t) = self.project.tools.iter().filter(|t| t.kind == ToolKind::Kugelfraeser).max_by(|a, b| a.diameter.total_cmp(&b.diameter)) {
                o.tool_id = t.id;
            }
        }
        o.contours.clear();
        o.islands.clear();
        o.start_pt = None;
        o.enabled = true;
        o.z_top = 0.0;
        o.insel = Some(false);
        // eigene Zustellung und Restmaterial gehören zum alten Werkzeug
        o.stepdown = 0.0;
        o.rest_tool = 0;
        o
    }

    /// „Inseln automatisch erkennen“ ist an: auch für diese Tasche
    fn inseln_auto(&mut self, oi: Option<usize>) {
        if !self.mu.insel_auto {
            return;
        }
        if let Some(mut op) = oi.and_then(|i| self.project.ops.get(i)).filter(|o| o.kind == OpKind::Tasche && !o.contours.is_empty()).cloned() {
            self.status = inseln_setzen(&self.project, &mut op);
            self.project.ops[oi.unwrap()] = op;
        }
    }

    /// Konturen zur aktiven Funktion dazunehmen (sind alle schon dabei: wegnehmen)
    pub(super) fn pick_contours(&mut self, ids: &[usize]) {
        let Some(pk) = self.mu.pick else { return };
        if pk.insel {
            let Some(oi) = pk.op.filter(|&i| i < self.project.ops.len()) else { return };
            let ins: Vec<usize> = ids.iter().copied().filter(|&i| self.project.contours[i].closed && self.project.ops[oi].contours.iter().any(|&o| is_inside(&self.project, i, o))).collect();
            if ins.is_empty() {
                self.status = "Insel: geschlossene Konturen anklicken, die innerhalb der Tasche liegen".into();
                return;
            }
            let op = &mut self.project.ops[oi];
            if ins.iter().all(|i| op.islands.contains(i)) {
                op.islands.retain(|i| !ins.contains(i));
            } else {
                for i in ins {
                    if !op.islands.contains(&i) {
                        op.islands.push(i);
                    }
                }
            }
            return;
        }
        let ids: Vec<usize> = ids.iter().copied().filter(|&i| self.project.contours.get(i).map_or(false, |c| fits(pk.kind, c))).collect();
        if ids.is_empty() {
            self.status = format!("Für „{}“ {} wählen", pk.kind.label(), if matches!(pk.kind, OpKind::Bohren | OpKind::Kreistasche | OpKind::GewindeInnen | OpKind::GewindeAussen) { "Kreise" } else { "geschlossene Konturen" });
            return;
        }
        match pk.op.filter(|&i| i < self.project.ops.len()) {
            None => {
                self.sel = ids.into_iter().collect();
                self.add_op(pk.kind);
                self.mu.pick = Some(Pick { kind: pk.kind, op: self.sel_op, insel: false, frisch: true });
                self.inseln_auto(self.sel_op);
            }
            Some(oi) => {
                let op = &mut self.project.ops[oi];
                if ids.iter().all(|i| op.contours.contains(i)) {
                    op.contours.retain(|i| !ids.contains(i));
                } else {
                    for i in ids {
                        if !op.contours.contains(&i) {
                            op.contours.push(i);
                        }
                    }
                }
                self.sel = op.contours.iter().copied().collect();
                self.sel_op = Some(oi);
                self.inseln_auto(Some(oi));
            }
        }
    }

    fn same_circles(&mut self, all: bool) {
        let Some(pk) = self.mu.pick.or(self.sel_op.and_then(|i| self.project.ops.get(i).map(|o| Pick { kind: o.kind, op: Some(i), insel: false, frisch: false }))) else { return };
        let have: Vec<usize> = pk.op.and_then(|i| self.project.ops.get(i)).map(|o| o.contours.clone()).unwrap_or_default();
        let dias: Vec<f64> = have.iter().filter_map(|&i| self.project.contours[i].circle.map(|c| c.1)).collect();
        let ids: Vec<usize> = self.project.contours.iter().enumerate().filter(|(i, c)| !have.contains(i) && fits(pk.kind, c) && (all || c.circle.map_or(false, |c| dias.iter().any(|d| (d - c.1).abs() < 0.005)))).map(|x| x.0).collect();
        if ids.is_empty() {
            self.status = "Keine weiteren passenden Konturen".into();
            return;
        }
        let was = self.mu.pick;
        self.mu.pick = Some(pk);
        self.pick_contours(&ids);
        if was.is_none() {
            self.mu.pick = None;
        }
    }

    fn pick_banner(&mut self, ctx: &egui::Context, rect: Rect) {
        let Some(pk) = self.mu.pick else { return };
        let n = pk.op.and_then(|i| self.project.ops.get(i)).map_or(0, |o| o.contours.len());
        let circles = matches!(pk.kind, OpKind::Bohren | OpKind::Kreistasche | OpKind::GewindeInnen | OpKind::GewindeAussen);
        let (mut same, mut all, mut done) = (false, false, false);
        let x = if self.mu.fly.is_some() { 214.0 } else { 116.0 };
        Area::new(Id::new("mill_pick")).order(Order::Middle).fixed_pos(rect.left_top() + Vec2::new(x, 12.0)).show(ctx, |ui| {
            egui::Frame::new().fill(theme::accent()).corner_radius(theme::rounding()).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.set_max_width((rect.width() - 760.0).max(330.0));
                let c = theme::ON_ACCENT;
                let t = if pk.insel {
                    "Insel: Konturen anklicken, die in der Tasche stehen bleiben – nochmal klicken nimmt weg".to_string()
                } else if n == 0 { format!("{} mit T{}: unten rechts die Tiefe einstellen, dann {} anklicken oder aufziehen", pk.kind.label(), self.mu.neu.as_ref().map_or(self.cur_tool(), |o| o.tool_id), if circles { "Löcher" } else { "Konturen" }) } else { format!("{}: {} – weitere anklicken oder aufziehen, nochmal klicken nimmt weg", pk.kind.label(), what(pk.kind, n)) };
                ui.label(RichText::new(t).strong().color(c));
                ui.horizontal(|ui| {
                    let b = |ui: &mut Ui, t: &str| ui.add(egui::Button::new(RichText::new(t).color(c)).fill(Color32::from_black_alpha(40)).stroke(Stroke::NONE)).clicked();
                    if circles && n > 0 {
                        same = b(ui, "Gleich große dazu");
                    }
                    all = !pk.insel && b(ui, if circles { "Alle Kreise" } else { "Alle" });
                    done = b(ui, if n > 0 || pk.insel { "Fertig (Esc)" } else { "Abbrechen (Esc)" });
                });
            });
        });
        if same {
            self.same_circles(false);
        }
        if all {
            self.same_circles(true);
        }
        if done {
            self.finish_pick();
            self.mu.fly = None;
        }
    }

    // ------------------------------------------------------------- Werkzeuge

    fn tool_table(&mut self, ctx: &egui::Context, rect: Rect) {
        let w = (rect.width() - 140.0).min(600.0);
        if w < 420.0 {
            return;
        }
        let k = w / 600.0;
        let cx = [0.0, 30.0, 226.0, 290.0, 362.0, 430.0, 500.0, 570.0].map(|x: f32| x * k);
        let cur = self.sel_op.and_then(|i| self.project.ops.get(i)).map_or(self.cur_tool(), |o| o.tool_id);
        let mut assign = None;
        let mut edit = None;
        let mut list_page = false;
        let mut dirty = false;
        Area::new(Id::new("mill_tools")).order(Order::Middle).pivot(Align2::RIGHT_TOP).fixed_pos(rect.right_top() + Vec2::new(-10.0, 10.0)).constrain(false).show(ctx, |ui| {
            card().show(ui, |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 0.0;
                let (h, hr) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
                for (i, t) in ["Nr", "Werkzeug", "Ø", "Zustellung", "Vorschub", "Eintauchen", "Drehzahl"].iter().enumerate() {
                    let right = i >= 2;
                    let x = if right { cx[i + 1] - 6.0 } else { cx[i] + 6.0 };
                    ui.painter().text(Pos2::new(h.left() + x, h.center().y), if right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER }, t, FontId::proportional(11.5), MUTED);
                }
                let c = Pos2::new(h.right() - 14.0, h.center().y);
                let d = if self.mu.table_open { -3.0 } else { 3.0 };
                ui.painter().add(Shape::line(vec![c + Vec2::new(-5.0, -d), c + Vec2::new(0.0, d), c + Vec2::new(5.0, -d)], Stroke::new(1.6f32, MUTED)));
                if hr.on_hover_text("Werkzeugtabelle auf- und zuklappen").clicked() {
                    self.mu.table_open = !self.mu.table_open;
                }
                if !self.mu.table_open {
                    return;
                }
                let maxh = (rect.height() - 500.0).clamp(112.0, 196.0);
                egui::ScrollArea::vertical().id_salt("milltools").max_height(maxh).show(ui, |ui| {
                    ui.set_width(w);
                    for (ti, t) in self.project.tools.iter_mut().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
                        let sel = cur == t.id;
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
                        let col = self.project.ops.iter().find(|o| o.tool_id == t.id).map(|o| c32(o.kind.color())).unwrap_or(Color32::from_gray(110));
                        p.rect_filled(Rect::from_center_size(Pos2::new(r.left() + cx[1] + 11.0, y), Vec2::splat(10.0)), 3.0, col);
                        p.with_clip_rect(Rect::from_min_max(Pos2::new(r.left() + cx[1], r.top()), Pos2::new(r.left() + cx[2] - 2.0, r.bottom()))).text(Pos2::new(r.left() + cx[1] + 24.0, y), Align2::LEFT_CENTER, &t.name, FontId::proportional(13.0), TXT);
                        p.text(Pos2::new(r.left() + cx[3] - 6.0, y), Align2::RIGHT_CENTER, komma(t.diameter, 2).trim_end_matches('0').trim_end_matches(','), FontId::proportional(12.5), MUTED);
                        let mut cell = |ui: &mut Ui, i: usize, d: egui::DragValue<'_>, tip: &str| {
                            let cr = Rect::from_min_max(Pos2::new(r.left() + cx[i], r.top() + 2.0), Pos2::new(r.left() + cx[i + 1] - 2.0, r.bottom() - 2.0));
                            let mut c = ui.new_child(egui::UiBuilder::new().id_salt((ti, i)).max_rect(cr).layout(egui::Layout::right_to_left(egui::Align::Center)));
                            let v = c.visuals_mut();
                            v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            v.widgets.inactive.bg_stroke = Stroke::NONE;
                            c.spacing_mut().button_padding = Vec2::new(4.0, 2.0);
                            dirty |= c.add(d.update_while_editing(false)).on_hover_text(tip).changed();
                        };
                        let drill = t.kind == ToolKind::Bohrer;
                        if drill || t.kind == ToolKind::Gewindefraeser {
                            ui.painter().text(Pos2::new(r.left() + cx[4] - 8.0, y), Align2::RIGHT_CENTER, "–", FontId::proportional(12.5), MUTED);
                        } else {
                            cell(ui, 3, dvk(&mut t.stepdown).speed(0.02).range(0.02..=100.0).max_decimals(2), "Zustellung in die Tiefe je Durchgang (mm)");
                        }
                        if drill {
                            ui.painter().text(Pos2::new(r.left() + cx[5] - 8.0, y), Align2::RIGHT_CENTER, "–", FontId::proportional(12.5), MUTED);
                        } else {
                            cell(ui, 4, dvk(&mut t.feed).speed(5.0).range(1.0..=20000.0).max_decimals(0), "Vorschub (mm/min)");
                        }
                        cell(ui, 5, dvk(&mut t.plunge).speed(2.0).range(1.0..=20000.0).max_decimals(0), "Vorschub beim Eintauchen bzw. Bohren (mm/min)");
                        cell(ui, 6, dvk(&mut t.rpm).speed(20.0).range(0.0..=100000.0).max_decimals(0), "Spindeldrehzahl (U/min)");
                        let wr = Rect::from_center_size(Pos2::new(r.left() + cx[7] + 13.0, y), Vec2::splat(22.0));
                        let wresp = ui.interact(wr, ui.id().with(("wrench", ti)), Sense::click());
                        paint(ui.painter(), wr.shrink2(Vec2::new(2.0, 3.0)), Icon::Wrench, if wresp.hovered() { theme::accent() } else { MUTED });
                        if wresp.on_hover_text("Werkzeug bearbeiten").clicked() {
                            edit = Some(ti);
                        }
                        if resp.clicked() {
                            assign = Some(t.id);
                        }
                        if resp.double_clicked() {
                            edit = Some(ti);
                        }
                        resp.on_hover_text(format!("{} · {} Schneiden\nKlick: Werkzeug wählen. Es gilt für alles, was du danach anlegst, und für die gerade gewählte Bearbeitung.", t.kind.label(), t.flutes));
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    self.material_wahl(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new("+ Werkzeugliste").size(11.5).color(theme::accent())).frame(false)).on_hover_text("Werkzeuge anlegen, löschen und ordnen").clicked() {
                            list_page = true;
                        }
                    });
                });
                self.gewichte(ui);
            });
        });
        self.mu.tools_dirty |= dirty;
        if let Some(ti) = edit {
            self.sel_tool = ti;
            self.mu.tool_win = true;
        }
        if list_page {
            self.tools_open = true;
        }
        if let Some(id) = assign {
            self.mu.act_tool = Some(id);
            let fresh = self.mu.pick.filter(|p| p.frisch && p.op == self.sel_op);
            if let Some(o) = self.mu.neu.as_mut() {
                o.tool_id = id;
                o.stepdown = 0.0;
            } else if let Some(pk) = fresh {
                // eben angelegte Bearbeitung ist fertig, mit dem neuen Werkzeug kommt die nächste
                if self.sel_op.and_then(|i| self.project.ops.get(i)).map_or(false, |o| o.tool_id != id) {
                    self.start_kind(pk.kind);
                    self.status = format!("T{} gewählt für die nächste Bearbeitung – die vorige bleibt, wie sie ist", id);
                }
            } else if let Some(o) = self.sel_op.and_then(|i| self.project.ops.get_mut(i)) {
                if o.tool_id != id {
                    o.tool_id = id;
                    o.stepdown = 0.0;
                    self.status = format!("„{}“ verwendet jetzt T{}", o.name, id);
                }
            }
        }
    }

    /// Volumen der 3D-Teile in der Zeichnung (je Lage einmal gerechnet)
    fn teile_volumen(&mut self) -> f64 {
        let t = self.teile_3d();
        if t.is_empty() {
            return 0.0;
        }
        let key = t.iter().map(|r| format!("{}{:?}", r.netz, r.lage.m)).collect::<String>();
        if self.mu.volumen.as_ref().map_or(true, |v| v.0 != key) {
            self.mu.volumen = Some((key, t.iter().map(super::super::gewicht::netz_volumen).sum()));
        }
        self.mu.volumen.as_ref().map_or(0.0, |v| v.1)
    }

    /// Gewicht von Rohteil, Teil und Spänen, sobald ein Material gewählt ist
    fn gewichte(&mut self, ui: &mut Ui) {
        use super::super::{gewicht, material};
        let Some(d) = self.project.tools.first().and_then(|t| material::dichte(&t.material)) else { return };
        let zeile = |ui: &mut Ui, t: String| {
            ui.label(RichText::new(t).size(12.0).color(MUTED));
        };
        let Some(s) = self.project.stock.clone().filter(|s| s.z > 0.0) else {
            let teil: f64 = self.teile_volumen();
            zeile(ui, if teil > 0.0 { format!("Teil {} · für Rohteil und Späne ein Rohteil mit Dicke angeben", gewicht::text(teil, d)) } else { "Gewicht: dafür Rohteil mit Dicke angeben".into() });
            return;
        };
        if self.rechnet.is_some() {
            zeile(ui, "Gewicht: wird nach den Fräsbahnen gerechnet …".into());
            return;
        }
        let Some((segs, total)) = self.prog.as_ref().map(|p| (p.segs.clone(), p.total)) else { return };
        let key = format!("{:?}|{}", s, self.prog_key);
        let teile = self.teile_3d();
        let pr = &self.project;
        let v = self.gewicht.holen(&key, || {
            let ausschnitt = |o: &&Operation| o.enabled && o.kind == OpKind::KonturAussen && o.depth - o.z_top >= s.z - 0.05;
            let aussen = pr.ops.iter().filter(ausschnitt).flat_map(|o| o.contours.iter()).filter_map(|&c| pr.contours.get(c)).filter(|c| c.closed).map(|c| c.pts.clone()).collect();
            let fein = pr.ops.iter().filter(|o| o.enabled).filter_map(|o| pr.tool(o.tool_id)).map(|t| t.diameter).fold(6.0, f64::min);
            (s.clone(), segs, total, aussen, teile, fein)
        });
        let Some(v) = v else {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
            zeile(ui, "Gewicht wird gerechnet …".into());
            return;
        };
        let g = |x: f64| gewicht::text(x, d);
        let mut t = format!("Rohteil {} · Teil {} · Späne {}", g(v.roh), g(v.teil), g(v.spaene));
        if v.rest > 0.01 * v.roh {
            t += &format!(" · Verschnitt {}", g(v.rest));
        }
        ui.label(RichText::new(t).size(12.5).color(TXT)).on_hover_text(format!("Gerechnet mit {} g/cm³ für {}. Holz und Kunststoff schwanken je nach Sorte deutlich. Teil = {}. Verschnitt sind die Stücke, die beim Ausschneiden ganz übrig bleiben.", komma(d, 2), material::name(&self.project.tools[0].material), if self.project.contours.iter().any(|c| c.relief.is_some()) { "Volumen aus dem 3D-Modell" } else { "was nach allen Bearbeitungen stehen bleibt" }));
    }

    /// Material unter der Werkzeugtabelle: stellt alle Werkzeuge um, eigene Werte bleiben je Material gespeichert
    fn material_wahl(&mut self, ui: &mut Ui) {
        use super::super::material;
        let jetzt = self.project.tools.first().map(|t| t.material.clone()).unwrap_or_default();
        ui.label(RichText::new("Material").size(12.0).color(MUTED));
        let mut neu: Option<String> = None;
        let mut rechnen = false;
        egui::ComboBox::from_id_salt("mmat").selected_text(material::name(&jetzt)).width(190.0).height(420.0).show_ui(ui, |ui| {
            if ui.selectable_label(jetzt.is_empty(), "eigene Werte").on_hover_text("Die Werte, die du selbst eingetragen hast").clicked() {
                neu = Some(String::new());
            }
            for m in &material::LISTE {
                if ui.selectable_label(jetzt == m.key, m.name).on_hover_text(m.tipp).clicked() {
                    neu = Some(m.key.into());
                }
            }
        }).response.on_hover_text("Setzt Drehzahl, Vorschub, Eintauchen und Zustellung aller Werkzeuge auf Startwerte für dieses Material. Was du danach änderst, merkt sich Chiply je Material. Deine bisherigen Werte findest du unter „eigene Werte“.");
        ui.label(RichText::new("Fräse").size(12.0).color(MUTED));
        const ST: [&str; 3] = ["leicht", "mittel", "stabil"];
        let alt = self.area.steif.min(2);
        let mut st = alt;
        egui::ComboBox::from_id_salt("msteif").selected_text(ST[st as usize]).width(74.0).show_ui(ui, |ui| {
            for (i, (t, h)) in ST.iter().zip(["Holz- oder Kunststoffrahmen, Riemen, Oberfräse", "Aluprofile mit Kugelumlaufspindeln", "Stahl- oder Gussrahmen"]).enumerate() {
                ui.selectable_value(&mut st, i as u8, *t).on_hover_text(h);
            }
        }).response.on_hover_text("Wie steif deine Fräse ist. Bestimmt, wie tief ein Durchgang in den Vorschlägen geht.");
        if st != alt {
            self.area.steif = st;
            if let Err(e) = save_area(&self.area) {
                self.status = e;
            }
            rechnen = !jetzt.is_empty();
        }
        if !jetzt.is_empty() && ui.add(egui::Button::new(RichText::new("⟲").size(13.0).color(theme::accent())).frame(false)).on_hover_text("Startwerte für dieses Material neu berechnen. Eigene Änderungen daran gehen verloren.").clicked() {
            rechnen = true;
        }
        if let Some(k) = neu.filter(|k| *k != jetzt) {
            let n = material::umstellen(&mut self.project.tools, &k, &self.area);
            self.mu.tools_dirty = true;
            let eigen = self.project.ops.iter().filter(|o| o.stepdown > 0.0).count();
            self.status = match material::von(&k) {
                Some(m) => format!("{}: {}{}{}", m.name, if n > 0 { "Startwerte gesetzt – vor dem ersten Teil einen Probeschnitt machen. " } else { "deine gespeicherten Werte sind wieder da. " }, m.tipp, if eigen > 0 { format!(" · {} Bearbeitungen haben eine eigene Zustellung, die bleibt.", eigen) } else { String::new() }),
                None => "Deine eigenen Werte sind wieder da.".into(),
            };
        } else if rechnen {
            material::neu_berechnen(&mut self.project.tools, &self.area);
            self.mu.tools_dirty = true;
            self.status = format!("Startwerte für {} neu berechnet", material::name(&jetzt));
        }
    }

    /// Anklicken beenden; eine eben angelegte Bearbeitung wird abgewählt, damit das nächste Werkzeug sie nicht ändert
    fn finish_pick(&mut self) {
        if self.mu.pick.map_or(false, |p| p.frisch) {
            self.sel_op = None;
            self.sel.clear();
        }
        self.mu.pick = None;
        self.mu.neu = None;
    }

    // ------------------------------------------------------------- Eigenschaften

    fn properties(&mut self, ctx: &egui::Context, rect: Rect) {
        let titel = match self.sel_op.and_then(|i| self.project.ops.get(i)) {
            Some(o) => o.name.clone(),
            None if self.mu.roh => "Rohteil".into(),
            None if self.sel.is_empty() => "Eigenschaften".into(),
            None => format!("{} Konturen gewählt", self.sel.len()),
        };
        crate::uikit::klapp_fenster(ctx, "mill_props", "mill_tools", rect, &titel, |ui| {
            let sel = self.sel_op.filter(|&i| i < self.project.ops.len());
            let neu = sel.is_none() && self.mu.neu.is_some() && self.mu.pick.is_some();
            card().show(ui, |ui| {
                ui.set_width(398.0);
                match sel {
                    Some(i) => self.op_props(ui, Some(i)),
                    None if self.mu.roh => self.stock_props(ui),
                    None if neu => self.op_props(ui, None),
                    None => self.part_props(ui),
                }
            });
            let i = self.sel_op.filter(|&i| i < self.project.ops.len());
            if i.is_some() || neu && self.mu.neu.is_some() {
                ui.add_space(2.0);
                card().show(ui, |ui| {
                    ui.set_width(398.0);
                    self.extras(ui, i);
                });
            }
            if i.is_some() || !self.sel.is_empty() || self.mu.clip.is_some() || !self.mu.kclip.leer() {
                ui.add_space(2.0);
                card().show(ui, |ui| {
                    ui.set_width(398.0);
                    self.auswahl_karte(ui, i);
                });
            }
        });
    }

    /// Was man mit der gewählten Bearbeitung und den gewählten Konturen machen kann (dasselbe wie im Rechtsklick)
    fn auswahl_karte(&mut self, ui: &mut Ui, op: Option<usize>) {
        let sz = Vec2::new(61.0, 46.0);
        let zeile = |ui: &mut Ui, t: String| {
            ui.label(RichText::new(t).size(12.0).color(MUTED));
        };
        let mut act = "";
        let mut akt = None;
        if op.is_some() || self.mu.clip.is_some() {
            zeile(ui, "Bearbeitung".into());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.4;
                if fbtn(ui, Icon::Copy, "Kopieren", false, op.is_some(), sz).on_hover_text("Bearbeitung kopieren (Strg+C)").clicked() {
                    act = "copy";
                }
                if fbtn(ui, Icon::Paste, "Einfügen", false, self.mu.clip.is_some(), sz).on_hover_text("Bearbeitung einfügen (Strg+V). Sind Konturen gewählt, gilt sie für diese.").clicked() {
                    act = "paste";
                }
                if fbtn(ui, Icon::SameCircles, "Übertragen", false, op.is_some() && !self.sel.is_empty(), sz).on_hover_text("Alle Teile mit derselben Form bekommen dieselben Bearbeitungen: einmal anlegen, für hunderte Teile übernehmen").clicked() {
                    akt = Some(menue::Akt::Uebertragen);
                }
                if fbtn(ui, Icon::Trash, "Löschen", false, op.is_some(), sz).on_hover_text("Bearbeitung löschen (Entf). Die Konturen bleiben.").clicked() {
                    act = "del";
                }
            });
            ui.add_space(4.0);
        }
        let da = !self.sel.is_empty();
        if da || !self.mu.kclip.leer() {
            zeile(ui, if self.sel.len() == 1 { "1 Kontur".into() } else { format!("{} Konturen", self.sel.len()) });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.4;
                for (ic, t, a, en, tip) in [
                    (Icon::Copy, "Kopieren", menue::Akt::Kopieren, da, "Konturen samt ihren Bearbeitungen kopieren"),
                    (Icon::Paste, "Einfügen", menue::Akt::Einfuegen, !self.mu.kclip.leer(), "Kopierte Konturen einfügen"),
                    (Icon::Arrange, "Anordnen", menue::Akt::Anordnen, da, "Verschieben, drehen, spiegeln, skalieren, vervielfältigen, verbinden"),
                    (Icon::Stock, "Auf Platte", menue::Akt::Platte(true), da, "Rohteil mit Kopien auffüllen oder die gewählten Teile mit wenig Verschnitt ausrichten. Bearbeitungen kommen mit."),
                    (Icon::Trash, "Löschen", menue::Akt::Loeschen, da, "Konturen löschen"),
                ] {
                    if fbtn(ui, ic, t, false, en, sz).on_hover_text(tip).clicked() {
                        akt = Some(a);
                    }
                }
                if da {
                    ui.menu_button("Mehr …", |ui| {
                        self.mu.menu_steg = None;
                        if let Some(a) = self.kontext_menu(ui) {
                            akt = Some(a);
                        }
                    }).response.on_hover_text("Alles, was auch der Rechtsklick kann");
                }
            });
        }
        if !act.is_empty() {
            self.mu.act = act;
        }
        if let Some(a) = akt {
            if a == menue::Akt::Einfuegen || a == menue::Akt::StegDa {
                self.mu.menu_pos = None;
            }
            self.kontext_aktion(a);
        }
    }

    /// Rohteil: Form, Maße, Lage und ob das Teil hineinpasst
    fn stock_props(&mut self, ui: &mut Ui) {
        let b = |ui: &mut Ui, t: &str, tip: &str| ui.add(egui::Button::new(RichText::new(t).size(12.5)).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).on_hover_text(tip).clicked();
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Rohteil").strong().size(15.0).color(TXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| close = ui.add(egui::Button::new(RichText::new("×").size(18.0).color(MUTED)).frame(false)).on_hover_text("Fertig (Esc)").clicked());
        });
        ui.label(RichText::new("In der Zeichnung aufziehen, innen verschieben, am Rand die Größe ändern").size(12.5).color(MUTED));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (rund, t) in [(false, "Rechteck"), (true, "Kreis")] {
                let on = self.mu.roh_rund == rund;
                if ui.add(egui::Button::new(RichText::new(t).size(12.5).color(if on { theme::ON_ACCENT } else { TXT })).fill(if on { theme::accent() } else { BTN }).stroke(Stroke::new(1.0f32, if on { theme::accent() } else { LINE }))).clicked() && !on {
                    self.mu.roh_rund = rund;
                    self.project.stock = Some(self.project.stock_around(rund));
                }
            }
            ui.add_space(8.0);
            if b(ui, "Passend zum Teil", "Rohteil um das Teil legen, mit genug Rand für den Fräser") {
                self.project.stock = Some(self.project.stock_around(self.mu.roh_rund));
            }
            if b(ui, "Entfernen", "Ohne Rohteil arbeiten") {
                self.project.stock = None;
                self.project.zero.rohteil = false;
                close = true;
            }
        });
        ui.add_space(4.0);
        let part = self.project.part_bbox();
        if let Some(s) = self.project.stock.as_mut() {
            egui::Grid::new("roh").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
                fn mm(v: &mut f64) -> egui::DragValue<'_> {
                    dvk(v).speed(0.2).max_decimals(2).suffix(" mm")
                }
                if s.rund {
                    lab(ui, "Durchmesser", "");
                    if fld(ui, mm(&mut s.w).range(1.0..=5000.0), true, "Durchmesser des Rohteils").changed() {
                        s.h = s.w;
                    }
                } else {
                    lab(ui, "Breite", "in X");
                    fld(ui, mm(&mut s.w).range(1.0..=5000.0), true, "Breite in X – das Rohteil bleibt um seine Mitte");
                    lab(ui, "Höhe", "in Y");
                    fld(ui, mm(&mut s.h).range(1.0..=5000.0), true, "Höhe in Y – das Rohteil bleibt um seine Mitte");
                    ui.end_row();
                }
                lab(ui, "Dicke", "");
                fld(ui, dv0(&mut s.z, "wie Tiefe", " mm").speed(0.1).range(0.0..=1000.0), false, "Materialstärke. Damit zeigt die Simulation Durchbrüche, und „Z0 unten“ stimmt. 0 = so tief wie gefräst wird.");
                ui.end_row();
                if part.is_valid() {
                    // Abstand der Mitte des Rohteils zur Mitte des Teils
                    let m = P::new((part.min.x + part.max.x) / 2.0, (part.min.y + part.max.y) / 2.0);
                    let (mut x, mut y) = (s.c.x - m.x, s.c.y - m.y);
                    let tip = "Versatz des Rohteils zur Mitte des Teils. 0 = mittig.";
                    lab(ui, "Versatz X", tip);
                    if fld(ui, mm(&mut x).range(-5000.0..=5000.0), false, tip).changed() {
                        s.c.x = m.x + x;
                    }
                    lab(ui, "Versatz Y", tip);
                    if fld(ui, mm(&mut y).range(-5000.0..=5000.0), false, tip).changed() {
                        s.c.y = m.y + y;
                    }
                    ui.end_row();
                }
            });
        }
        if let (Some(m), Some(s)) = (self.project.stock_margin(), self.project.stock.clone()) {
            ui.add_space(3.0);
            let deep = self.project.ops.iter().filter(|o| o.enabled).map(|o| o.depth - o.z_top).fold(0.0, f64::max);
            let (t, c) = if m < -1e-6 { (format!("Achtung: Das Teil ragt {} mm über das Rohteil hinaus", komma(-m, 2)), Color32::from_rgb(240, 200, 80)) } else { (format!("Teil passt hinein · kleinster Rand {} mm", komma(m, 2)), theme::accent()) };
            ui.label(RichText::new(t).size(12.5).color(c));
            if s.z > 0.0 && deep > s.z + 1e-6 {
                ui.label(RichText::new(format!("Fräst {} mm tiefer als das Rohteil dick ist", komma(deep - s.z, 2))).size(12.5).color(MUTED));
            }
            ui.add_space(3.0);
            let on = self.project.zero.rohteil;
            let t = if on { format!("Nullpunkt: Rohteil {}", self.project.zero.pos.label()) } else { "Nullpunkt aufs Rohteil setzen".to_string() };
            if ui.add_sized([398.0, 28.0], egui::Button::new(RichText::new(t).color(theme::accent())).fill(BTN).stroke(Stroke::new(1.0f32, theme::accent()))).on_hover_text("X0 Y0 auf eine Ecke, Kante oder die Mitte des Rohteils legen").clicked() {
                if !on {
                    self.project.zero.rohteil = true;
                    if s.rund {
                        self.project.zero.pos = ZeroPos::Mitte;
                    } else if self.project.zero.pos.frac().is_none() {
                        self.project.zero.pos = ZeroPos::LinksVorne;
                    }
                }
                self.zero_open = true;
            }
        }
        if close {
            self.mu.roh = false;
        }
    }

    /// Nichts gewählt: was ist in der Zeichnung, was ist angeklickt?
    fn part_props(&mut self, ui: &mut Ui) {
        let name = if self.project.source_name.is_empty() { "Neues Frästeil".to_string() } else { self.project.source_name.clone() };
        ui.label(RichText::new(name).strong().size(15.0).color(TXT));
        ui.add_space(3.0);
        let n = self.project.contours.len();
        if n == 0 {
            ui.label(RichText::new("Links mit „Laden“ eine Zeichnung (DXF, SVG), ein Bild (PNG, JPG) oder ein 3D-Teil (STEP, STL) laden, selbst zeichnen oder Text einfügen.").color(MUTED));
            return;
        }
        let mut bb = BBox::empty();
        for c in &self.project.contours {
            let b = c.bbox();
            bb.add(b.min);
            bb.add(b.max);
        }
        let holes = self.project.contours.iter().filter(|c| c.circle.is_some()).count();
        ui.label(RichText::new(format!("{} × {} mm · {} Konturen, davon {} Kreise", komma(bb.max.x - bb.min.x, 1), komma(bb.max.y - bb.min.y, 1), n, holes)).size(12.5).color(MUTED));
        ui.add_space(4.0);
        if self.sel.is_empty() {
            ui.label(RichText::new("Links eine Funktion wählen und dann die Konturen anklicken oder aufziehen.").size(13.0).color(TXT));
        } else {
            let t = if self.sel.len() == 1 { self.project.contours[*self.sel.iter().next().unwrap()].describe() } else { format!("{} Konturen gewählt", self.sel.len()) };
            ui.label(RichText::new(t).size(13.0).color(theme::accent()));
            ui.label(RichText::new("Links eine Funktion wählen – sie gilt für alle gewählten.").size(12.5).color(MUTED));
            ui.horizontal(|ui| {
                let b = |ui: &mut Ui, t: &str| ui.add(egui::Button::new(RichText::new(t).size(12.5).color(theme::accent())).fill(BTN).stroke(Stroke::new(1.0f32, theme::accent())));
                let g = self.sel.iter().next().and_then(|&c| self.project.contours.get(c)).map_or(0, |c| c.group);
                if g != 0 && self.project.texts.iter().any(|t| t.group == g) && b(ui, "Text ändern").clicked() {
                    self.edit_text(g);
                }
            });
        }
        ui.horizontal(|ui| {
            let b = |ui: &mut Ui, t: &str, tip: &str| ui.add(egui::Button::new(RichText::new(t).size(12.5)).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).on_hover_text(tip).clicked();
            if b(ui, "Alle", "Alle Konturen wählen (Strg+A)") {
                self.sel = (0..n).collect();
            }
            if b(ui, "Alle Kreise", "Alle Kreise wählen") {
                self.sel = self.project.contours.iter().enumerate().filter(|(_, c)| c.circle.is_some()).map(|x| x.0).collect();
            }
            if b(ui, "Äußere", "Alle äußeren geschlossenen Konturen") {
                self.sel = self.project.contours.iter().enumerate().filter(|(_, c)| c.closed && c.depth % 2 == 0).map(|x| x.0).collect();
            }
            if b(ui, "Innere", "Alle Konturen, die in einer anderen liegen") {
                self.sel = self.project.contours.iter().enumerate().filter(|(_, c)| c.depth % 2 == 1).map(|x| x.0).collect();
            }
            if !self.sel.is_empty() && self.sel.iter().any(|&i| self.project.contours[i].circle.is_some()) && b(ui, "Gleich große", "Alle Kreise mit demselben Durchmesser dazunehmen") {
                let d: Vec<f64> = self.sel.iter().filter_map(|&i| self.project.contours[i].circle.map(|c| c.1)).collect();
                for (i, c) in self.project.contours.iter().enumerate() {
                    if c.circle.map_or(false, |c| d.iter().any(|d| (d - c.1).abs() < 0.005)) {
                        self.sel.insert(i);
                    }
                }
            }
        });
    }

    /// Eigenschaften einer Bearbeitung; None = Einstellungen für die nächste, bevor Konturen gewählt sind
    fn op_props(&mut self, ui: &mut Ui, idx: Option<usize>) {
        let i = idx.unwrap_or(self.project.ops.len());
        let Some(mut op) = idx.map(|i| self.project.ops[i].clone()).or(self.mu.neu.clone()) else { return };
        let tool = self.project.tool(op.tool_id).cloned();
        let (d, sd, fl) = tool.as_ref().map_or((6.0, 1.0, 10.0), |t| (t.diameter, t.stepdown, t.flute_len_eff()));
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(&op.name).strong().size(15.0).color(TXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                let c = r.center();
                let s = Stroke::new(1.6f32, if resp.hovered() { TXT } else { MUTED });
                ui.painter().line_segment([c - Vec2::splat(4.0), c + Vec2::splat(4.0)], s);
                ui.painter().line_segment([c + Vec2::new(-4.0, 4.0), c + Vec2::new(4.0, -4.0)], s);
                close = resp.on_hover_text("Auswahl aufheben (Esc)").clicked();
                if !op.enabled {
                    ui.label(RichText::new("aus").size(12.0).color(MUTED));
                }
            });
        });
        if idx.is_none() {
            ui.label(RichText::new("Werte einstellen, dann in die Zeichnung klicken").size(13.0).color(theme::accent()));
        } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("für {}", what(op.kind, op.contours.len()))).size(13.0).color(theme::accent()));
            let editing = self.mu.pick.map_or(false, |p| p.op == Some(i) && !p.insel);
            if ui.add(egui::Button::new(RichText::new(if editing { "Fertig" } else { "Auswahl ändern" }).size(12.0)).fill(if editing { theme::accent() } else { BTN }).stroke(Stroke::new(1.0f32, LINE))).on_hover_text("Konturen anklicken oder aufziehen: dazunehmen oder wegnehmen. Tiefe und alle Werte gelten für alle.").clicked() {
                if editing {
                    self.finish_pick();
                } else {
                    self.mu.pick = Some(Pick { kind: op.kind, op: Some(i), insel: false, frisch: false });
                    self.sel = op.contours.iter().copied().collect();
                }
                self.view.d3 = false;
            }
            if op.contours.iter().any(|&c| self.project.contours.get(c).map_or(false, |c| c.circle.is_some())) && ui.add(egui::Button::new(RichText::new("Gleich große dazu").size(12.0)).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).on_hover_text("Alle Kreise mit demselben Durchmesser ebenfalls so bearbeiten").clicked() {
                self.same_circles(false);
                op.contours = self.project.ops[i].contours.clone();
            }
        });
        }
        // Innen, Tasche, Insel: wie in Estlcam umschaltbar
        if matches!(op.kind, OpKind::KonturInnen | OpKind::Tasche) {
            ui.horizontal(|ui| {
                let tog = |ui: &mut Ui, t: &str, on: bool, tip: &str| ui.add(egui::Button::new(RichText::new(t).size(12.5).color(if on { theme::ON_ACCENT } else { TXT })).fill(if on { theme::accent() } else { BTN }).stroke(Stroke::new(1.0f32, if on { theme::accent() } else { LINE }))).on_hover_text(tip).clicked();
                let tasche = op.kind == OpKind::Tasche;
                let insel = tasche && op.insel == Some(true);
                let old = op.kind;
                if tog(ui, "Tasche", tasche, "Die ganze Fläche innerhalb der Kontur ausräumen") {
                    op.kind = if tasche { OpKind::KonturInnen } else { OpKind::Tasche };
                    op.insel = Some(false);
                }
                if tog(ui, "Insel", insel, "Tasche, in der Inseln stehen bleiben: alle inneren Konturen, die mit „Außen“ belegt sind, und die mit „Inseln wählen“ angeklickten") {
                    op.kind = OpKind::Tasche;
                    op.insel = Some(!insel);
                    // gleich die Inseln anklicken lassen
                    if idx.is_some() {
                        let frisch = self.mu.pick.map_or(false, |p| p.frisch);
                        self.mu.pick = (!insel).then_some(Pick { kind: op.kind, op: idx, insel: true, frisch });
                        self.view.d3 = false;
                    }
                }
                if op.kind != old {
                    if op.name == old.label() {
                        op.name = op.kind.label().into();
                    }
                    if op.kind == OpKind::KonturInnen && !matches!(op.entry, Entry::Senkrecht | Entry::Kontur) {
                        op.entry = Entry::Rampe;
                    }
                    if let Some(p) = self.mu.pick.as_mut().filter(|p| p.op == idx) {
                        p.kind = op.kind;
                        p.insel &= op.insel == Some(true);
                    }
                }
                if idx.is_some() && op.kind == OpKind::Tasche && op.insel == Some(true) {
                    let on = self.mu.pick.map_or(false, |p| p.op == idx && p.insel);
                    if tog(ui, if on { "Inseln fertig" } else { "Inseln wählen" }, on, "Konturen in der Tasche anklicken, die stehen bleiben sollen") {
                        self.mu.pick = if on { self.mu.pick.filter(|p| p.frisch).map(|p| Pick { insel: false, ..p }) } else { Some(Pick { kind: op.kind, op: idx, insel: true, frisch: self.mu.pick.map_or(false, |p| p.frisch) }) };
                        self.view.d3 = false;
                    }
                }
            });
            if op.kind == OpKind::Tasche {
                let an = self.mu.insel_auto;
                if ui.add(egui::Button::new(RichText::new("Inseln automatisch erkennen").size(12.5).color(if an { theme::ON_ACCENT } else { TXT })).fill(if an { theme::accent() } else { BTN }).stroke(Stroke::new(1.0f32, if an { theme::accent() } else { LINE }))).on_hover_text("Alle Konturen, die direkt in der Tasche liegen, bleiben stehen. Kreise nicht, das sind meist Bohrungen. Bei einem Teil aus einer STEP oder STL wird im 3D-Teil nachgesehen, was wirklich stehen bleibt. Anklicken nimmt eine Insel weg oder holt sie dazu. Bleibt eingeschaltet und gilt dann auch für jede neue Tasche.").clicked() {
                    self.mu.insel_auto = !an;
                    if an {
                        op.insel = Some(false);
                        op.islands.clear();
                        if let Some(p) = self.mu.pick.as_mut() {
                            p.insel = false;
                        }
                    } else {
                        self.status = inseln_setzen(&self.project, &mut op);
                        // gleich weiterklicken: ein Klick auf eine Insel nimmt sie wieder weg
                        if idx.is_some() && op.insel == Some(true) {
                            let frisch = self.mu.pick.map_or(false, |p| p.frisch);
                            self.mu.pick = Some(Pick { kind: op.kind, op: idx, insel: true, frisch });
                            self.view.d3 = false;
                        }
                    }
                }
            }
        }
        let mut split = false;
        ui.horizontal(|ui| {
            self.vorlagen_menu(ui, &mut op);
            if op.contours.len() > 1 && idx.is_some() {
                split = ui.add(egui::Button::new(RichText::new("Einzeln aufteilen").size(12.0)).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).on_hover_text("Für jede Kontur eine eigene Bearbeitung anlegen, z. B. um ein einzelnes Loch tiefer zu machen").clicked();
            }
            let g = op.contours.first().and_then(|&c| self.project.contours.get(c)).map_or(0, |c| c.group);
            if g != 0 && self.project.texts.iter().any(|t| t.group == g) && ui.add(egui::Button::new(RichText::new("Text ändern").size(12.0)).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).clicked() {
                self.edit_text(g);
            }
        });
        ui.add_space(3.0);
        let total = self.project.ops.len();
        let mut nr = i as u32 + 1;
        let mut info = String::new();
        let combo = 98.0;
        egui::Grid::new(("mprops", i, op.kind.label())).num_columns(4).spacing([10.0, 6.0]).min_col_width(74.0).show(ui, |ui| {
            let nr_f = |ui: &mut Ui, nr: &mut u32| {
                lab(ui, "Nr.", "Stelle in der Reihenfolge");
                fld(ui, egui::DragValue::new(nr).speed(0.03).range(1..=total.max(1) as u32), false, "Stelle in der Reihenfolge (auch unten in der Leiste ziehbar)");
            };
            let surf = |ui: &mut Ui, op: &mut Operation| {
                lab(ui, "Starttiefe", "Ebene, ab der gefräst wird");
                let mut st = if op.z_top == 0.0 { 0.0 } else { -op.z_top };
                if fld(ui, dvk(&mut st).speed(0.05).range(-500.0..=500.0).max_decimals(3).suffix(" mm"), false, "Ebene, auf der diese Bearbeitung beginnt. 0 = Oberkante Werkstück, 5 = Grund einer 5 mm tiefen Tasche. Die Tiefe zählt ab hier.").changed() {
                    op.z_top = if st == 0.0 { 0.0 } else { -st };
                }
            };
            if op.kind == OpKind::Fase {
                lab(ui, "Fasenbreite", "");
                fld(ui, dvk(&mut op.chamfer).speed(0.02).range(0.01..=50.0).max_decimals(3).suffix(" mm"), true, "Breite der Fase an der Oberfläche");
            } else {
                lab(ui, if op.kind.is_thread() { "Länge" } else if op.kind == OpKind::VCarve { "Tiefe max." } else { "Tiefe" }, "ab der Starttiefe");
                fld(ui, dvk(&mut op.depth).speed(0.05).range(0.0..=500.0).max_decimals(3).suffix(" mm"), true, "Tiefe ab der Starttiefe – gilt für alle gewählten Konturen");
            }
            if idx.is_some() {
                nr_f(ui, &mut nr);
            }
            ui.end_row();
            let entry = |ui: &mut Ui, op: &mut Operation, list: &[Entry]| {
                lab(ui, "Eintauchen", "");
                egui::ComboBox::from_id_salt("ment").selected_text(op.entry.label()).width(combo).show_ui(ui, |ui| {
                    for e in list {
                        ui.selectable_value(&mut op.entry, *e, e.label()).on_hover_text(e.help());
                    }
                }).response.on_hover_text(op.entry.help());
                if op.entry == Entry::Senkrecht {
                    ui.label("");
                    ui.label("");
                } else {
                    lab(ui, "Winkel", "beim Eintauchen");
                    fld(ui, dvk(&mut op.ramp_angle).speed(0.1).range(0.5..=45.0).max_decimals(1).suffix("°"), false, "Neigung beim Eintauchen. Alu und Stahl 2–3°, Holz und Kunststoff bis 10°.");
                }
                ui.end_row();
            };
            let step = |ui: &mut Ui, op: &mut Operation, auto: f64, tip: &str| {
                lab(ui, "Zustellung", "je Durchgang");
                let mut v = if op.stepdown > 0.0 { op.stepdown } else { auto };
                if fld(ui, dvk(&mut v).speed(0.02).range(0.02..=200.0).max_decimals(3).suffix(" mm"), true, tip).changed() {
                    op.stepdown = v;
                }
            };
            let allow = |ui: &mut Ui, op: &mut Operation| {
                lab(ui, "Aufmaß", "bleibt stehen");
                fld(ui, dvk(&mut op.allowance).speed(0.01).range(-5.0..=20.0).max_decimals(3).suffix(" mm"), false, "Bleibt an der Wand stehen. Negativ = Kontur wird größer bzw. kleiner gefräst.");
            };
            let richtung = |ui: &mut Ui, op: &mut Operation, combo: f32| {
                egui::ComboBox::from_id_salt("mdir").selected_text(if op.climb { "Gleichlauf" } else { "Gegenlauf" }).width(combo).show_ui(ui, |ui| {
                    ui.selectable_value(&mut op.climb, true, "Gleichlauf");
                    ui.selectable_value(&mut op.climb, false, "Gegenlauf");
                });
            };
            let step_tip = "Tiefe je Durchgang. Kommt vom Werkzeug, hier nur für diesen Schritt änderbar.";
            let n_of = |op: &Operation, auto: f64| ((op.depth / if op.stepdown > 0.0 { op.stepdown } else { auto }.max(0.01)) - 1e-6).ceil().max(1.0) as i64;
            match op.kind {
                OpKind::Tasche => {
                    lab(ui, "Strategie", "wie geräumt wird");
                    egui::ComboBox::from_id_salt("mstr").selected_text(op.strategy.short()).width(combo).show_ui(ui, |ui| {
                        for s in PocketStrategy::ALL {
                            ui.selectable_value(&mut op.strategy, s, s.label()).on_hover_text(s.help());
                        }
                    }).response.on_hover_text(op.strategy.help());
                    match op.strategy {
                        PocketStrategy::Adaptiv | PocketStrategy::AdaptivSpeed => {
                            lab(ui, "Eingriff", "seitlich");
                            fld(ui, dvk(&mut op.adapt_pct).speed(0.2).range(3.0..=60.0).max_decimals(0).suffix(" % Ø"), true, "So viel Material ist seitlich höchstens im Eingriff. Stahl 5–10 %, Alu 15–25 %, Holz bis 40 %.");
                        }
                        PocketStrategy::Wirbel => {
                            lab(ui, "Je Kreis", "Vorschub je Wirbel");
                            fld(ui, dvk(&mut op.troch_step).speed(0.2).range(1.0..=100.0).max_decimals(0).suffix(" % Ø"), true, "So weit rückt der Fräser je Kreis vor");
                        }
                        _ => {
                            lab(ui, "Bahnabstand", "");
                            fld(ui, dvk(&mut op.stepover_pct).speed(0.5).range(5.0..=95.0).max_decimals(0).suffix(" % Ø"), true, "Abstand der Bahnen in Prozent vom Fräserdurchmesser");
                        }
                    }
                    ui.end_row();
                    let auto = match op.strategy {
                        PocketStrategy::Adaptiv | PocketStrategy::AdaptivSpeed => fl.min(1.5 * d).min(op.depth.max(0.1)),
                        PocketStrategy::Wirbel => fl.min(op.depth.max(0.1)),
                        _ => sd,
                    };
                    let deep = op.strategy.adaptiv() || op.strategy == PocketStrategy::Wirbel;
                    step(ui, &mut op, auto, if deep { "Tiefe je Durchgang. Bei dieser Strategie darf es tief sein, weil seitlich wenig im Eingriff ist – für schwache Maschinen kleiner wählen." } else { step_tip });
                    surf(ui, &mut op);
                    ui.end_row();
                    if op.rest_tool == 0 {
                        entry(ui, &mut op, &[Entry::Helix, Entry::Rampe, Entry::Senkrecht, Entry::Vorgebohrt]);
                    }
                    allow(ui, &mut op);
                    match op.strategy {
                        PocketStrategy::Zeilen | PocketStrategy::ZeilenEinseitig => {
                            lab(ui, "Räumwinkel", "Richtung der Zeilen");
                            fld(ui, dvk(&mut op.line_angle).speed(0.5).range(-180.0..=180.0).max_decimals(1).suffix("°"), false, "0° = Zeilen entlang X");
                        }
                        PocketStrategy::Wirbel => {
                            lab(ui, "Bahnbreite", "");
                            let mut w = if op.troch_width > 0.0 { op.troch_width } else { d * 1.6 };
                            if fld(ui, dvk(&mut w).speed(0.05).range(0.1..=200.0).max_decimals(2).suffix(" mm"), false, "Breite, die ein Wirbelgang ausräumt (größer als der Fräser)").changed() {
                                op.troch_width = w;
                            }
                        }
                        _ => {}
                    }
                    ui.end_row();
                    let n = n_of(&op, auto);
                    info = format!("{} {} zu {} mm", n, if n == 1 { "Ebene" } else { "Ebenen" }, komma(op.depth / n as f64, 2));
                    let inner = op.contours.iter().filter(|&&j| op.contours.iter().any(|&o| is_inside(&self.project, j, o))).count();
                    if op.insel != Some(true) && inner > 0 {
                        info = format!("{} innere {} mit ausgeräumt – soll das stehen bleiben, „Insel“ einschalten", inner, if inner == 1 { "Kontur wird" } else { "Konturen werden" });
                    }
                    if op.insel == Some(true) && idx.is_some() {
                        let k: usize = pocket_areas(&self.project, &op).iter().map(|a| a.1.len()).sum();
                        info = if k == 0 { "Achtung: keine Insel gewählt – „Inseln wählen“ oder innere Kontur mit „Außen“ belegen".into() } else { format!("{} · {} {} stehen", info, k, if k == 1 { "Insel bleibt" } else { "Inseln bleiben" }) };
                    }
                }
                OpKind::KonturAussen | OpKind::KonturInnen => {
                    let auto = if op.troch { fl.min(op.depth.max(0.1)) } else { sd };
                    step(ui, &mut op, auto, step_tip);
                    surf(ui, &mut op);
                    ui.end_row();
                    entry(ui, &mut op, &[Entry::Rampe, Entry::Kontur, Entry::Senkrecht]);
                    allow(ui, &mut op);
                    lab(ui, "Richtung", "");
                    richtung(ui, &mut op, combo);
                    ui.end_row();
                    let n = n_of(&op, auto);
                    info = format!("{} {}{}", n, if n == 1 { "Durchgang" } else { "Durchgänge" }, if op.tabs { format!(" · Stege {} × {} mm", komma(op.tab_width, 1), komma(op.tab_height, 1)) } else { " · ohne Haltestege – Teil anders festhalten!".into() });
                }
                OpKind::AufLinie => {
                    step(ui, &mut op, sd, step_tip);
                    surf(ui, &mut op);
                    ui.end_row();
                }
                OpKind::Bohren => {
                    lab(ui, "Rückzug alle", "zum Entspanen");
                    fld(ui, dv0(&mut op.peck, "aus", " mm").speed(0.05).range(0.0..=100.0), true, "Nach so viel Tiefe zum Entspanen ganz herausfahren. 0 = in einem Zug bohren.");
                    surf(ui, &mut op);
                    ui.end_row();
                    lab(ui, "Verweilen", "am Grund");
                    fld(ui, dv0(&mut op.dwell, "aus", " s").speed(0.05).range(0.0..=60.0), false, "Wartezeit am Grund der Bohrung");
                    ui.end_row();
                }
                OpKind::Kreistasche => {
                    step(ui, &mut op, sd, step_tip);
                    surf(ui, &mut op);
                    ui.end_row();
                    entry(ui, &mut op, &[Entry::Helix, Entry::Senkrecht]);
                    allow(ui, &mut op);
                    lab(ui, "Bahnabstand", "");
                    fld(ui, dvk(&mut op.stepover_pct).speed(0.5).range(5.0..=95.0).max_decimals(0).suffix(" % Ø"), false, "Abstand der Kreisbahnen in Prozent vom Fräserdurchmesser");
                    ui.end_row();
                }
                OpKind::VCarve => {
                    step(ui, &mut op, sd, step_tip);
                    surf(ui, &mut op);
                    ui.end_row();
                    lab(ui, "Boden", "ebene Fläche");
                    ui.checkbox(&mut op.flat, "räumen").on_hover_text("Wo die Form breiter ist, als die Tiefe erlaubt, den ebenen Boden mit dem Stichel ausräumen. Bei großen Flächen besser vorher eine Tasche mit dem Schaftfräser.");
                    ui.end_row();
                    if let Some(t) = &tool {
                        info = if t.kind.is_vbit() { format!("Stichel {}° – die Tiefe folgt der Breite der Form", komma(t.angle, 0)) } else { "Achtung: Gravierstichel (V) wählen".into() };
                    }
                }
                OpKind::Schruppen3d => {
                    lab(ui, "Strategie", "wie geräumt wird");
                    egui::ComboBox::from_id_salt("m3str").selected_text(op.strategy.short()).width(combo).show_ui(ui, |ui| {
                        for s in PocketStrategy::ALL {
                            ui.selectable_value(&mut op.strategy, s, s.label()).on_hover_text(s.help());
                        }
                    }).response.on_hover_text(op.strategy.help());
                    if op.strategy.adaptiv() {
                        lab(ui, "Eingriff", "seitlich");
                        fld(ui, dvk(&mut op.adapt_pct).speed(0.2).range(3.0..=60.0).max_decimals(0).suffix(" % Ø"), true, "So viel Material ist seitlich höchstens im Eingriff");
                    } else {
                        lab(ui, "Bahnabstand", "");
                        fld(ui, dvk(&mut op.stepover_pct).speed(0.5).range(5.0..=95.0).max_decimals(0).suffix(" % Ø"), true, "Abstand der Bahnen in Prozent vom Fräserdurchmesser");
                    }
                    ui.end_row();
                    step(ui, &mut op, sd, "Höhe der Stufen. Kleinere Stufen lassen für das Schlichten weniger stehen.");
                    surf(ui, &mut op);
                    ui.end_row();
                    entry(ui, &mut op, &[Entry::Helix, Entry::Rampe, Entry::Senkrecht]);
                    lab(ui, "Aufmaß", "fürs Schlichten");
                    fld(ui, dvk(&mut op.allowance).speed(0.01).range(0.0..=20.0).max_decimals(2).suffix(" mm"), true, "So viel bleibt überall auf der Fläche für das Schlichten stehen");
                    ui.end_row();
                    let n = n_of(&op, sd);
                    info = format!("mindestens {} {}, dazu eine über jeder waagrechten Fläche", n, if n == 1 { "Ebene" } else { "Ebenen" });
                }
                OpKind::Schlichten3d => {
                    lab(ui, "Bahnen", "");
                    egui::ComboBox::from_id_salt("m3bahn").selected_text(op.bahn3d.label()).width(combo).show_ui(ui, |ui| {
                        for b in Bahn3d::ALL {
                            ui.selectable_value(&mut op.bahn3d, b, b.label()).on_hover_text(b.help());
                        }
                    }).response.on_hover_text(op.bahn3d.help());
                    surf(ui, &mut op);
                    ui.end_row();
                    // Genauigkeit: Stufen nach der Rillenhöhe, sonst freier Abstand
                    let stufen: Vec<(&str, f64, String)> = match &tool {
                        Some(t) => [("grob", 0.05, 20.0), ("mittel", 0.02, 10.0), ("fein", 0.008, 6.0), ("sehr fein", 0.003, 3.0)].into_iter().map(|(n, h, pct)| match super::super::relief::abstand_fuer(t, h) {
                            Some(a) => (n, a / t.diameter * 100.0, format!("Rillen höchstens {} mm, Abstand {} mm", komma(h, 3), komma(a, 2))),
                            None => (n, pct, format!("Abstand {} mm", komma(t.diameter * pct / 100.0, 2))),
                        }).collect(),
                        None => Vec::new(),
                    };
                    lab(ui, "Genauigkeit", "");
                    let jetzt = stufen.iter().find(|s| (s.1 - op.stepover_pct).abs() < 0.05).map_or("eigene", |s| s.0);
                    egui::ComboBox::from_id_salt("m3fein").selected_text(jetzt).width(combo).show_ui(ui, |ui| {
                        for (n, pct, tip) in &stufen {
                            if ui.selectable_label(jetzt == *n, *n).on_hover_text(tip).clicked() {
                                op.stepover_pct = *pct;
                            }
                        }
                    }).response.on_hover_text("Wie glatt die Fläche wird. Feiner heißt engere Bahnen: halber Abstand dauert doppelt so lang, die Rillen werden aber nur ein Viertel so hoch.");
                    lab(ui, "Bahnabstand", "");
                    let mut mm = op.stepover_pct * d / 100.0;
                    if fld(ui, dvk(&mut mm).speed(0.01).range(0.02..=(d * 0.5).max(0.03)).max_decimals(3).suffix(" mm"), true, "Abstand der Bahnen nebeneinander. Kleiner = glatter, dauert aber länger.").changed() {
                        op.stepover_pct = (mm / d.max(0.01) * 100.0).clamp(0.2, 50.0);
                    }
                    ui.end_row();
                    lab(ui, "Winkel", "der Zeilen");
                    fld(ui, dvk(&mut op.line_angle).speed(0.5).range(-180.0..=180.0).max_decimals(1).suffix("°"), false, "0° = Zeilen entlang X. Bei Holz am besten mit der Faser.");
                    ui.end_row();
                    lab(ui, "Nur Reste", "eines größeren");
                    let gr: Vec<(u32, String)> = self.project.tools.iter().filter(|t| t.diameter > d + 1e-6 && tool_fits(OpKind::Schlichten3d, t)).map(|t| (t.id, format!("nach T{} Ø{}", t.id, komma(t.diameter, 1)))).collect();
                    egui::ComboBox::from_id_salt("m3rest").selected_text(gr.iter().find(|g| g.0 == op.rest_tool).map_or("aus", |g| &g.1)).width(combo).show_ui(ui, |ui| {
                        ui.selectable_value(&mut op.rest_tool, 0, "aus");
                        for (id, t) in &gr {
                            ui.selectable_value(&mut op.rest_tool, *id, t);
                        }
                    }).response.on_hover_text("Nur die engen Stellen fräsen, in die der größere Fräser nicht hineingekommen ist");
                    lab(ui, "Aufmaß", "bleibt stehen");
                    fld(ui, dvk(&mut op.allowance).speed(0.01).range(0.0..=20.0).max_decimals(2).suffix(" mm"), false, "0 = genau auf Maß");
                    ui.end_row();
                    lab(ui, "Ebene Flächen", "");
                    let mut mit = !op.ohne_eben;
                    if ui.checkbox(&mut mit, "auch").on_hover_text("Waagrechte Flächen mitschlichten. Mit einem Schaftfräser als Tasche geht das viel schneller.").changed() {
                        op.ohne_eben = !mit;
                    }
                    ui.end_row();
                    if let Some(t) = &tool {
                        let a = t.diameter * op.stepover_pct / 100.0;
                        info = match super::super::relief::rille(t, a) {
                            Some(r) => format!("Rillen etwa {} mm hoch bei {} mm Abstand", komma(r, 3), komma(a, 2)),
                            None => "Mit einem Kugelfräser wird die Fläche glatt, ein Schaftfräser lässt Stufen".into(),
                        };
                    }
                }
                OpKind::Fase => {
                    lab(ui, "Spitze tiefer", "");
                    fld(ui, dvk(&mut op.chamfer_extra).speed(0.02).range(0.0..=10.0).max_decimals(3).suffix(" mm"), false, "So weit steht die Spitze unter der Fase, damit die Kante sauber wird");
                    surf(ui, &mut op);
                    ui.end_row();
                }
                OpKind::GewindeInnen | OpKind::GewindeAussen => {
                    let th = &mut op.thread;
                    lab(ui, "Gewinde", "");
                    let mut name = None;
                    egui::ComboBox::from_id_salt("mthr").selected_text(th.standard.clone()).width(combo).height(360.0).show_ui(ui, |ui| {
                        for t in thread::TABLE {
                            if ui.selectable_label(th.standard == t.name, format!("{}  P {}", t.name, komma(t.pitch, 2))).clicked() {
                                th.standard = t.name.to_string();
                                th.major = t.major;
                                th.pitch = t.pitch;
                                th.angle = t.angle;
                                name = Some(t.name);
                            }
                        }
                    });
                    lab(ui, "Durchgänge", "seitlich");
                    fld(ui, egui::DragValue::new(&mut th.passes).speed(0.03).range(1..=20), true, "Anzahl der seitlichen Zustellungen");
                    ui.end_row();
                    lab(ui, "Korrektur", "+ tiefer");
                    fld(ui, dvk(&mut th.correction).speed(0.002).range(-2.0..=2.0).max_decimals(3).suffix(" mm"), false, "Passt die Schraube zu streng: etwas ins Plus. Sitzt sie zu locker: ins Minus.");
                    lab(ui, "Leerschnitte", "");
                    fld(ui, egui::DragValue::new(&mut th.spring_passes).speed(0.03).range(0..=5), false, "Durchgänge ohne Zustellung am Ende. Machen das Gewinde maßhaltiger, kosten aber je einen vollen Durchgang.");
                    ui.end_row();
                    if let Some(n) = name {
                        op.name = format!("{} {}", op.kind.label(), n);
                    }
                    surf(ui, &mut op);
                    ui.end_row();
                    if let Some(t) = &tool {
                        let c = thread::calc(&op, t, op.kind == OpKind::GewindeInnen);
                        info = if let Some(e) = c.errors.first() { format!("Achtung: {}", e) } else if op.kind == OpKind::GewindeInnen { format!("Kernloch Ø {} mm vorbohren", komma(c.core_drill, 2)) } else { format!("Zapfen Ø {} mm", komma(c.major, 2)) };
                    }
                }
            }
        });
        if let Some(t) = tool.as_ref().filter(|t| !tool_fits(op.kind, t)) {
            info = format!("Achtung: T{} ist ein {} – oben ein passendes Werkzeug wählen", t.id, t.kind.label());
        }
        ui.add_space(3.0);
        if !info.is_empty() {
            ui.label(RichText::new(&info).size(12.5).color(if info.starts_with("Achtung") || info.contains("ohne Haltestege") { Color32::from_rgb(240, 200, 80) } else { theme::accent() }));
        }
        ui.horizontal(|ui| {
            if let Some(t) = &tool {
                ui.label(RichText::new(format!("T{} Ø{} · {} U/min · {} mm/min", t.id, komma(t.diameter, 3).trim_end_matches('0').trim_end_matches(','), komma(t.rpm, 0), komma(if op.kind == OpKind::Bohren { t.plunge } else { t.feed }, 0))).size(12.0).color(MUTED));
            } else {
                ui.label(RichText::new(format!("Werkzeug T{} fehlt – oben eines anklicken", op.tool_id)).size(12.5).color(Color32::from_rgb(255, 90, 90)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if op.stepdown > 0.0 && ui.add(egui::Button::new(RichText::new("⟲ Wert vom Werkzeug").size(12.0).color(theme::accent())).frame(false)).on_hover_text("Eigene Zustellung verwerfen").clicked() {
                    op.stepdown = 0.0;
                }
            });
        });
        // Werte für die nächste Bearbeitung dieser Art merken
        self.mu.last.retain(|o| o.kind != op.kind);
        self.mu.last.push(op.clone());
        let Some(i) = idx else {
            self.mu.neu = Some(op);
            if close {
                self.mu.neu = None;
                self.mu.pick = None;
            }
            return;
        };
        if split {
            let mut ids = std::mem::take(&mut op.contours);
            if op.kind == OpKind::Tasche {
                // mitgewählte innere Konturen bleiben bei ihrer Tasche
                let all = ids.clone();
                ids.retain(|&j| !all.iter().any(|&o| is_inside(&self.project, j, o)));
                op.islands.extend(all.into_iter().filter(|j| !ids.contains(j)));
            }
            let name = op.name.clone();
            let n = ids.len();
            self.project.ops.remove(i);
            for (k, c) in ids.into_iter().enumerate() {
                let mut o = op.clone();
                o.contours = vec![c];
                o.name = format!("{} {}", name, k + 1);
                self.project.ops.insert(i + k, o);
            }
            self.sel.clear();
            self.sel_op = None;
            self.mu.pick = None;
            self.status = format!("In {} einzelne Bearbeitungen aufgeteilt – unten in der Reihenfolge oder in der Zeichnung eine anklicken", n);
            return;
        }
        self.project.ops[i] = op;
        if nr != i as u32 + 1 {
            self.move_op(i, (nr as usize - 1).min(total - 1));
        }
        if close {
            self.sel_op = None;
            self.sel.clear();
            self.mu.pick = None;
        }
    }

    fn extras(&mut self, ui: &mut Ui, i: Option<usize>) {
        let mut open = false;
        let mut start = false;
        let sz = Vec2::new(61.0, 48.0);
        let durchm: Vec<(u32, f64)> = self.project.tools.iter().map(|t| (t.id, t.diameter)).collect();
        let Some(op) = (match i {
            Some(i) => self.project.ops.get_mut(i),
            None => self.mu.neu.as_mut(),
        }) else { return };
        let k = op.kind;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.4;
            let cont = matches!(k, OpKind::KonturAussen | OpKind::KonturInnen);
            let wall = cont || matches!(k, OpKind::Tasche | OpKind::Kreistasche);
            if fbtn(ui, Icon::Finish, "Schlichten", op.finish_pass && wall, wall, sz).on_hover_text("Zum Schluss die Wand in voller Tiefe mit einer eigenen Bahn schlichten (Zugabe unter „Erweitert“)").clicked() {
                op.finish_pass = !op.finish_pass;
            }
            if fbtn(ui, Icon::Tab, "Haltestege", op.tabs && cont, cont, sz).on_hover_text("Stege, die das Teil bis zum Schluss festhalten").clicked() {
                op.tabs = !op.tabs;
            }
            let ce = cont || k == OpKind::Tasche;
            if fbtn(ui, Icon::CornerCut, "Ecken", op.corners && ce, ce, sz).on_hover_text("Innenecken ausräumen (Dogbone), damit eckige Gegenstücke hineinpassen").clicked() {
                op.corners = !op.corners;
            }
            let tr = cont || k == OpKind::AufLinie;
            if fbtn(ui, Icon::Troch, "Wirbeln", op.troch && tr, tr, sz).on_hover_text("Wirbelfräsen: breitere Nut aus kleinen Kreisen, volle Tiefe mit wenig Belastung").clicked() {
                op.troch = !op.troch;
            }
            if fbtn(ui, Icon::Zero, "Start", op.start_pt.is_some(), i.is_some() && !matches!(k, OpKind::Bohren | OpKind::VCarve) && !k.is_thread(), sz).on_hover_text("Startpunkt auf der Kontur setzen (nochmal = automatisch)").clicked() {
                if op.start_pt.take().is_none() {
                    start = true;
                }
            }
            if fbtn(ui, Icon::More, "Erweitert", false, i.is_some(), sz).on_hover_text("Alle Einstellungen dieses Schritts").clicked() {
                open = true;
            }
        });
        {
            // Werte zu dem, was eingeschaltet ist, gleich darunter
            let cont = matches!(k, OpKind::KonturAussen | OpKind::KonturInnen);
            let wall = cont || matches!(k, OpKind::Tasche | OpKind::Kreistasche);
            let ecken = op.corners && (cont || k == OpKind::Tasche);
            let wirbel = op.troch && (cont || k == OpKind::AufLinie);
            let titel = |ui: &mut Ui, t: &str| {
                ui.add_space(5.0);
                ui.label(RichText::new(t).size(12.5).strong().color(theme::accent()));
            };
            let gitter = |id: &'static str| egui::Grid::new((id, k.label())).num_columns(4).spacing([10.0, 6.0]).min_col_width(74.0);
            if op.tabs && cont {
                titel(ui, "Haltestege");
                gitter("mtabs").show(ui, |ui| {
                    lab(ui, "Anzahl", "je Kontur");
                    if fld(ui, egui::DragValue::new(&mut op.tab_count).speed(0.03).range(1..=50), true, "Haltestege je Kontur, gleichmäßig verteilt. In der Zeichnung sind sie gelb: mit der Maus verschieben, Rechtsklick entfernt oder setzt einen.").changed() {
                        op.tab_at.clear();
                    }
                    lab(ui, "Breite", "entlang der Kontur");
                    fld(ui, dvk(&mut op.tab_width).speed(0.05).range(0.1..=100.0).max_decimals(2).suffix(" mm"), true, "Länge des Stegs entlang der Kontur");
                    ui.end_row();
                    lab(ui, "Höhe", "vom Boden");
                    fld(ui, dvk(&mut op.tab_height).speed(0.02).range(0.05..=100.0).max_decimals(2).suffix(" mm"), true, "So viel Material bleibt am Steg unten stehen");
                    lab(ui, "Form", "");
                    egui::ComboBox::from_id_salt("mtabf").selected_text(if op.tab_tri { "dreieckig" } else { "rechteckig" }).width(98.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut op.tab_tri, false, "rechteckig");
                        ui.selectable_value(&mut op.tab_tri, true, "dreieckig").on_hover_text("Der Fräser fährt schräg über den Steg: weniger Ruck, leichter herauszutrennen");
                    });
                    ui.end_row();
                });
            }
            if op.finish_pass && wall {
                titel(ui, "Schlichten");
                gitter("mfin").show(ui, |ui| {
                    lab(ui, "Zugabe", "bleibt fürs Schlichten");
                    fld(ui, dvk(&mut op.finish_allow).speed(0.01).range(0.0..=5.0).max_decimals(2).suffix(" mm"), true, "So viel lässt das Schruppen an der Wand für die Schlichtbahn stehen");
                    if k != OpKind::Kreistasche && !op.corners {
                        lab(ui, "Anfahrweg", "");
                        fld(ui, dvk(&mut op.lead).speed(0.1).range(0.0..=50.0).max_decimals(1).suffix(" mm"), false, "Auf dieser Länge fährt die Schlichtbahn schräg an die Wand heran und wieder weg, damit keine Marke bleibt. 0 = gerade an der Wand eintauchen.");
                    }
                    ui.end_row();
                });
            }
            if ecken {
                titel(ui, "Ecken räumen");
                egui::ComboBox::from_id_salt("mcorn").selected_text(op.corner_style.label()).width(200.0).show_ui(ui, |ui| {
                    for st in [CornerStyle::Diagonal, CornerStyle::X, CornerStyle::Y, CornerStyle::LangeKante] {
                        ui.selectable_value(&mut op.corner_style, st, st.label());
                    }
                });
            }
            if wirbel {
                titel(ui, "Wirbeln");
                let d = durchm.iter().find(|t| t.0 == op.tool_id).map_or(6.0, |t| t.1);
                gitter("mtroch").show(ui, |ui| {
                    lab(ui, "Nutbreite", "");
                    let mut w = if op.troch_width > 0.0 { op.troch_width } else { d * 1.6 };
                    if fld(ui, dvk(&mut w).speed(0.05).range(0.1..=200.0).max_decimals(2).suffix(" mm"), true, "Breite der Nut, größer als der Fräser").changed() {
                        op.troch_width = w;
                    }
                    lab(ui, "Je Kreis", "Vorschub je Wirbel");
                    fld(ui, dvk(&mut op.troch_step).speed(0.2).range(1.0..=100.0).max_decimals(0).suffix(" % Ø"), true, "So weit rückt der Fräser je Kreis vor");
                    ui.end_row();
                });
            }
        }
        if start {
            self.pick_start = true;
            self.mu.pick = None;
            self.view.d3 = false;
        }
        if open {
            self.mu.adv = true;
        }
    }

    // ------------------------------------------------------------- Aktionen

    /// Knöpfe und Tasten ausführen
    fn aktionen(&mut self, ctx: &egui::Context) {
        let mut act = std::mem::take(&mut self.mu.act);
        let has = self.sel_op.map_or(false, |i| i < self.project.ops.len());
        if !ctx.wants_keyboard_input() {
            ctx.input(|i| {
                for e in &i.events {
                    match e {
                        egui::Event::Copy if self.mu.ziel_kontur && !self.sel.is_empty() => act = "kcopy",
                        egui::Event::Cut if self.mu.ziel_kontur && !self.sel.is_empty() => act = "kcut",
                        egui::Event::Copy if has => act = "copy",
                        egui::Event::Paste(_) => act = if self.mu.kpaste() { "kpaste" } else { "paste" },
                        egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. } if modifiers.command => act = if self.mu.kpaste() { "kpaste" } else { "paste" },
                        _ => {}
                    }
                }
            });
        }
        match act {
            "kcopy" => self.kontext_aktion(menue::Akt::Kopieren),
            "kcut" => self.kontext_aktion(menue::Akt::Ausschneiden),
            "kpaste" => {
                self.mu.menu_pos = self.mu.cursor;
                self.kontext_aktion(menue::Akt::Einfuegen);
            }
            "dxf" => self.open_dxf_dialog(None),
            "text" => self.new_text(),
            "arrange" => self.mu.arrange = !self.mu.arrange,
            "sketch" => self.sketch_req = true,
            "umzeichnen" => self.umzeichnen(),
            "kreis" => self.dialog = Some(Dialog::Kreis { x: 0.0, y: 0.0, d: 10.0 }),
            "rechteck" => self.dialog = Some(Dialog::Rechteck { x: 0.0, y: 0.0, w: 50.0, h: 30.0 }),
            "copy" => {
                if let Some(o) = self.sel_op.and_then(|i| self.project.ops.get(i)) {
                    self.status = format!("„{}“ kopiert – Konturen wählen und einfügen, dann gelten dieselben Einstellungen", o.name);
                    self.mu.clip = Some(o.clone());
                    self.mu.ziel_kontur = false;
                }
            }
            "paste" => {
                if let Some(mut o) = self.mu.clip.clone() {
                    let ids: Vec<usize> = self.sel.iter().copied().filter(|&i| self.project.contours.get(i).map_or(false, |c| fits(o.kind, c))).collect();
                    if !ids.is_empty() {
                        o.contours = ids;
                    }
                    if self.project.ops.iter().any(|x| x.name == o.name) {
                        o.name = format!("{} (Kopie)", o.name.trim_end_matches(" (Kopie)"));
                    }
                    let at = self.sel_op.map(|i| i + 1).unwrap_or(self.project.ops.len()).min(self.project.ops.len());
                    self.project.ops.insert(at, o);
                    self.sel_op = Some(at);
                    self.mu.pick = None;
                }
            }
            "del" => {
                if let Some(i) = self.sel_op {
                    self.op_action(i, 0);
                    self.mu.pick = None;
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------- Reihenfolge

    /// Bearbeitung an Stelle `to` (Index nach dem Verschieben) bringen
    fn move_op(&mut self, from: usize, to: usize) {
        let ops = &mut self.project.ops;
        if from >= ops.len() || to >= ops.len() || from == to {
            return;
        }
        let o = ops.remove(from);
        ops.insert(to, o);
        self.sel_op = Some(to);
        self.mu.pick = None;
        self.mu.way = None;
    }

    /// Eilgang in mm und Zahl der Werkzeuge der jetzigen Reihenfolge
    fn way_of(p: &Project) -> (f64, usize) {
        let g = cam::generate(p);
        let (segs, _, _) = cam::preview(&g.moves, P3::new(0.0, 0.0, p.settings.safe_z));
        (segs.iter().filter(|s| s.rapid).map(|s| s.a.xy().dist(s.b.xy())).sum(), laufweg::tool_changes(&p.ops))
    }

    /// Reihenfolge der Bearbeitungen mit wenig Werkzeugwechseln und kurzen Wegen
    pub(super) fn optimize_way(&mut self) {
        let (w0, t0) = Self::way_of(&self.project);
        for o in self.project.ops.iter_mut() {
            o.keep_order = false;
        }
        let ord = laufweg::order_ops(&self.project);
        let mut p2 = self.project.clone();
        p2.ops = ord.iter().map(|&i| self.project.ops[i].clone()).collect();
        let (w1, t1) = Self::way_of(&p2);
        if (t1, w1) < (t0, w0 - 0.5) {
            let sel = self.sel_op;
            self.project.ops = p2.ops;
            self.sel_op = sel.and_then(|s| ord.iter().position(|&i| i == s));
            self.mu.pick = None;
            self.mu.way = Some(format!("Laufweg {} → {} mm, Werkzeuge einspannen {} → {}", komma(w0, 0), komma(w1, 0), t0, t1));
        } else {
            self.mu.way = Some(format!("Laufweg ist schon kurz: {} mm Eilgang, {} Werkzeuge", komma(w0, 0), t0));
        }
        self.status = self.mu.way.clone().unwrap_or_default();
    }

    pub(super) fn sequence_bar(&mut self, ui: &mut Ui) {
        let mut act: Option<(usize, &'static str)> = None;
        let mut mv: Option<(usize, usize)> = None;
        let mut opt = false;
        let (nerr, nwarn) = self.prog.as_ref().map_or((0, 0), |p| (p.errors.len(), p.warnings.len()));
        ui.horizontal(|ui| {
            ui.set_height(34.0);
            ui.label(RichText::new("Reihenfolge").size(12.5).color(MUTED)).on_hover_text("Bearbeitungen der Reihe nach. Ziehen ändert die Reihenfolge, Rechtsklick öffnet das Menü.");
            let teile = self.prog.as_ref().map_or(0, |p| p.teile);
            if teile > 1 && self.project.ops.iter().filter(|o| o.enabled).count() > 1 {
                let tw = &mut self.project.teilweise;
                egui::ComboBox::from_id_salt("mteilw").selected_text(if *tw { "Teil für Teil" } else { "alle Teile zusammen" }).width(142.0).show_ui(ui, |ui| {
                    ui.selectable_value(tw, false, "alle Teile zusammen").on_hover_text("Eine Bearbeitung nach der anderen: erst alle Löcher, dann alle Umrisse");
                    ui.selectable_value(tw, true, "Teil für Teil").on_hover_text("Jedes Teil fertig fräsen, dann das nächste");
                }).response.on_hover_text("Reihenfolge bei mehreren Teilen. „Teil für Teil“ gilt für Bearbeitungen, die unten nacheinander mit demselben Werkzeug stehen. Beim Werkzeugwechsel werden erst alle Teile mit dem einen Werkzeug fertig, dann kommt das nächste – es gibt also nie mehr Wechsel als sonst.");
            }
            let w = (ui.available_width() - 470.0).max(120.0);
            egui::ScrollArea::horizontal().id_salt("mseq").max_width(w).auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                if ui.rect_contains_pointer(ui.clip_rect()) {
                    let d = ui.input(|i| i.smooth_scroll_delta.y);
                    if d != 0.0 {
                        ui.scroll_with_delta(Vec2::new(d, 0.0));
                    }
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    for (i, op) in self.project.ops.iter().enumerate() {
                        let sel = self.sel_op == Some(i);
                        let col = if !op.enabled { Color32::from_gray(105) } else if sel { theme::ON_ACCENT } else { TXT };
                        let g = ui.painter().layout_no_wrap(format!("{} · {}  T{}", i + 1, op.name, op.tool_id), FontId::proportional(13.0), col);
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
                        let left = ui.input(|x| x.pointer.hover_pos().or(x.pointer.interact_pos()).map_or(true, |q| q.x < r.center().x));
                        if resp.dnd_hover_payload::<usize>().map_or(false, |s| *s != i) {
                            ui.painter().vline(if left { r.left() - 4.0 } else { r.right() + 3.0 }, r.y_range(), Stroke::new(3.0f32, theme::accent()));
                        }
                        if let Some(s) = resp.dnd_release_payload::<usize>() {
                            let d = if left { i } else { i + 1 };
                            mv = Some((*s, if d > *s { d - 1 } else { d }));
                        }
                        if resp.clicked() {
                            act = Some((i, "select"));
                        }
                        if resp.double_clicked() {
                            act = Some((i, "open"));
                        }
                        let en = op.enabled;
                        resp.context_menu(|ui| {
                            for (id, t) in [("open", "Alle Einstellungen…"), ("dup", "Duplizieren"), ("toggle", if en { "Überspringen" } else { "Wieder ausführen" }), ("del", "Löschen")] {
                                if ui.button(t).clicked() {
                                    act = Some((i, id));
                                    ui.close();
                                }
                            }
                        });
                    }
                    if self.project.ops.is_empty() {
                        ui.label(RichText::new("noch leer – links eine Funktion wählen").size(12.5).italics().color(MUTED));
                    }
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let o = self.project.zero_xyz().0;
                let pos = self.mu.cursor.filter(|_| !self.view.d3).map(|c| format!("X {}  Y {}", komma(c.x - o.x, 2), komma(c.y - o.y, 2))).unwrap_or_default();
                ui.allocate_ui_with_layout(Vec2::new(138.0, 20.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.set_min_width(138.0);
                    ui.label(RichText::new(pos).monospace().size(11.5).color(MUTED));
                });
                if let Some(p) = &self.prog {
                    let t = p.time_min;
                    ui.label(RichText::new(format!("{}:{:02} min", t.floor() as i64, ((t - t.floor()) * 60.0) as i64)).size(12.5).color(MUTED)).on_hover_text("geschätzte Laufzeit");
                }
                if nerr + nwarn > 0 {
                    let (t, c) = if nerr > 0 { (format!("⛔ {} Fehler", nerr), Color32::from_rgb(255, 90, 90)) } else { (format!("⚠ {} {}", nwarn, if nwarn == 1 { "Hinweis" } else { "Hinweise" }), Color32::from_rgb(240, 200, 80)) };
                    if ui.add(egui::Button::new(RichText::new(t).size(12.5).color(c)).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).clicked() {
                        self.mu.msg_open = !self.mu.msg_open;
                    }
                }
                if !self.project.ops.is_empty() && ui.add(egui::Button::new(RichText::new("Laufweg optimieren").size(12.5).color(theme::accent())).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).on_hover_text(self.mu.way.clone().unwrap_or("Ordnet die Bearbeitungen so, dass wenig Werkzeugwechsel und kurze Wege entstehen. Bohren bleibt vor Gewinde, Außenkonturen bleiben zuletzt. Die Löcher innerhalb eines Schritts werden immer auf kurzem Weg angefahren.".into())).clicked() {
                    opt = true;
                }
            });
        });
        if opt {
            self.optimize_way();
        }
        if let Some((s, d)) = mv {
            self.move_op(s, d.min(self.project.ops.len().saturating_sub(1)));
        }
        if let Some((i, a)) = act {
            self.mu.ziel_kontur = false;
            self.mu.pick = None;
            self.mu.fly = None;
            match a {
                "del" => self.op_action(i, 0),
                "toggle" => self.project.ops[i].enabled = !self.project.ops[i].enabled,
                "dup" => {
                    let mut o = self.project.ops[i].clone();
                    o.name = format!("{} (Kopie)", o.name.trim_end_matches(" (Kopie)"));
                    self.project.ops.insert(i + 1, o);
                    self.sel_op = Some(i + 1);
                }
                _ => {
                    self.sel_op = Some(i);
                    self.sel = self.project.ops[i].contours.iter().copied().collect();
                    if a == "open" {
                        self.mu.adv = true;
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------- Vorlagen

    fn vorlagen_menu(&mut self, ui: &mut Ui, op: &mut Operation) {
        let list = self.mu.vorl.get_or_insert_with(|| vorlagen_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
        let mut save = false;
        let mut del = None;
        let mut hinw = None;
        ui.menu_button(RichText::new("Vorlage ⏷").size(12.0), |ui| {
            ui.set_min_width(230.0);
            let mut any = false;
            let kind = op.kind;
            for (i, v) in list.iter().enumerate().filter(|(_, v)| v.kind == kind) {
                any = true;
                ui.horizontal(|ui| {
                    if ui.button(&v.name).on_hover_text("Diese Einstellungen übernehmen").clicked() {
                        // alles außer Name, Konturen und Lage
                        let old = op.clone();
                        *op = v.clone();
                        op.name = old.name;
                        op.contours = old.contours;
                        op.enabled = old.enabled;
                        op.z_top = old.z_top;
                        op.start_pt = old.start_pt;
                        op.islands = old.islands;
                        op.insel = op.insel.or(Some(false));
                        if !self.project.tools.iter().any(|t| t.id == op.tool_id) {
                            op.tool_id = old.tool_id;
                        }
                        hinw = Some(format!("Vorlage „{}“ übernommen", v.name));
                        ui.close();
                    }
                    if ui.small_button("✖").on_hover_text("Vorlage löschen").clicked() {
                        del = Some(i);
                    }
                });
            }
            if !any {
                ui.label(RichText::new(format!("noch keine Vorlage für „{}“", op.kind.label())).size(12.0).color(MUTED));
            }
            ui.separator();
            if ui.button(format!("„{}“ als Vorlage speichern", op.name)).on_hover_text("Werkzeug, Tiefe und alle Werte merken. Der Name kommt vom Schritt (unter „Erweitert“ änderbar).").clicked() {
                save = true;
                ui.close();
            }
        });
        if save {
            let mut v = op.clone();
            v.contours.clear();
            v.start_pt = None;
            v.islands.clear();
            list.retain(|x| !(x.kind == v.kind && x.name == v.name));
            hinw = Some(format!("Vorlage „{}“ gespeichert", v.name));
            list.push(v);
        }
        if let Some(i) = del {
            list.remove(i);
        }
        if save || del.is_some() {
            if let (Some(f), Ok(s)) = (vorlagen_file(), serde_json::to_string_pretty(list)) {
                if let Some(d) = f.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                if let Err(e) = std::fs::write(&f, s) {
                    hinw = Some(format!("Vorlage nicht gespeichert: {}", e));
                }
            }
        }
        if let Some(h) = hinw {
            self.status = h;
        }
    }

    // ------------------------------------------------------------- Text

    pub(super) fn new_text(&mut self) {
        self.mu.pick = None;
        self.mu.fly = None;
        self.sel_op = None;
        self.view.d3 = false;
        let g = anordnen::next_group(&self.project);
        let c = self.view.c;
        let last = self.project.texts.last().cloned().unwrap_or_default();
        let o = self.project.zero_xyz().0;
        let empty = self.project.contours.is_empty();
        let t = TextObj { group: g, text: "Text".into(), x: if empty { o.x } else { c.x.round() }, y: if empty { o.y } else { c.y.round() }, angle: 0.0, ..last };
        self.project.texts.push(t);
        self.mu.text = Some(g);
        self.apply_text(g);
        if empty {
            self.view.fitted = false;
        }
    }

    fn edit_text(&mut self, g: u32) {
        self.mu.text = Some(g);
        self.mu.pick = None;
        self.sel = self.project.contours.iter().enumerate().filter(|(_, c)| c.group == g).map(|x| x.0).collect();
    }

    /// Konturen des Textes neu erzeugen
    fn apply_text(&mut self, g: u32) {
        let Some(t) = self.project.texts.iter().find(|t| t.group == g).cloned() else { return };
        match schrift::outline(&t) {
            Ok(v) => {
                self.sel = anordnen::ersetzen(&mut self.project, g, v);
                self.status = String::new();
            }
            Err(e) => self.status = e,
        }
    }

    fn text_window(&mut self, ctx: &egui::Context, rect: Rect) {
        let Some(g) = self.mu.text else { return };
        let Some(k) = self.project.texts.iter().position(|t| t.group == g) else {
            self.mu.text = None;
            return;
        };
        let mut t = self.project.texts[k].clone();
        let zero = self.project.zero_xyz().0;
        let mut open = true;
        let (mut done, mut del) = (false, false);
        egui::Window::new("Text").id(Id::new("mill_text")).open(&mut open).collapsible(false).resizable(false).default_pos(rect.left_top() + Vec2::new(200.0, 60.0)).show(ctx, |ui| {
            ui.set_width(330.0);
            ui.add(egui::TextEdit::multiline(&mut t.text).desired_rows(2).desired_width(f32::INFINITY).font(FontId::proportional(16.0)));
            egui::Grid::new("txtg").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
                lab(ui, "Höhe", "der Großbuchstaben");
                fld(ui, dvk(&mut t.height).speed(0.1).range(0.5..=1000.0).max_decimals(2).suffix(" mm"), true, "Höhe der Großbuchstaben");
                lab(ui, "Abstand", "der Buchstaben");
                fld(ui, dvk(&mut t.spacing).speed(0.5).range(-50.0..=300.0).max_decimals(0).suffix(" %"), false, "zusätzlicher Abstand zwischen den Buchstaben, in Prozent der Höhe");
                ui.end_row();
                let (mut x, mut y) = (t.x - zero.x, t.y - zero.y);
                lab(ui, "X", "vom Nullpunkt");
                fld(ui, dvk(&mut x).speed(0.1).range(-10000.0..=10000.0).max_decimals(3).suffix(" mm"), false, "Lage der Grundlinie, bezogen auf den Nullpunkt. Den Text kannst du auch mit der Maus ziehen.");
                lab(ui, "Y", "vom Nullpunkt");
                fld(ui, dvk(&mut y).speed(0.1).range(-10000.0..=10000.0).max_decimals(3).suffix(" mm"), false, "Lage der Grundlinie, bezogen auf den Nullpunkt");
                ui.end_row();
                t.x = x + zero.x;
                t.y = y + zero.y;
                lab(ui, "Winkel", "");
                fld(ui, dvk(&mut t.angle).speed(0.5).range(-360.0..=360.0).max_decimals(1).suffix("°"), false, "Text drehen");
                lab(ui, "Zeilen", "Abstand");
                fld(ui, dvk(&mut t.line).speed(1.0).range(50.0..=500.0).max_decimals(0).suffix(" %"), false, "Zeilenabstand in Prozent der Höhe");
                ui.end_row();
            });
            ui.horizontal(|ui| {
                for (a, n) in [(Align::Links, "links"), (Align::Mitte, "mittig"), (Align::Rechts, "rechts")] {
                    ui.radio_value(&mut t.align, a, n);
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                lab(ui, "Schrift", "");
                ui.add(egui::TextEdit::singleline(&mut self.mu.font_find).desired_width(130.0).hint_text("suchen …"));
                ui.label(RichText::new(&t.font).size(12.5).color(theme::accent()));
            });
            let find = self.mu.font_find.to_lowercase();
            egui::ScrollArea::vertical().id_salt("fonts").max_height(150.0).show(ui, |ui| {
                ui.set_width(320.0);
                let names = [schrift::EINLINIG, schrift::EINGEBAUT].into_iter().chain(schrift::system_fonts().iter().map(|f| f.0.as_str()));
                for n in names.filter(|n| find.is_empty() || n.to_lowercase().contains(&find)) {
                    if ui.selectable_label(t.font == n, n).clicked() {
                        t.font = n.to_string();
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(if t.font == schrift::EINLINIG { "Danach links „Gravur › Auf Linie“ wählen." } else { "Danach links „Gravur › V-Carving“, „Tasche“ oder „Außen“ wählen." }).size(12.0).color(MUTED));
            ui.horizontal(|ui| {
                done = ui.add(egui::Button::new(RichText::new("Fertig").color(theme::ON_ACCENT)).fill(theme::accent())).clicked();
                del = ui.button("Löschen").clicked();
            });
        });
        if t != self.project.texts[k] {
            self.project.texts[k] = t;
            self.apply_text(g);
        }
        if del {
            let ids: BTreeSet<usize> = self.project.contours.iter().enumerate().filter(|(_, c)| c.group == g).map(|x| x.0).collect();
            anordnen::loeschen(&mut self.project, &ids);
            self.project.texts.retain(|t| t.group != g);
            self.sel.clear();
        }
        if del || done || !open {
            self.mu.text = None;
        }
    }

    // ------------------------------------------------------------- Anordnen

    pub(super) fn delete_contours(&mut self) {
        let n = self.sel.len();
        anordnen::loeschen(&mut self.project, &self.sel);
        self.sel.clear();
        self.sel_op = None;
        self.mu.pick = None;
        self.status = format!("{} Kontur(en) gelöscht – Strg+Z holt sie zurück", n);
    }

    fn arrange_window(&mut self, ctx: &egui::Context, rect: Rect) {
        self.platten_fenster(ctx, rect);
        if !self.mu.arrange {
            return;
        }
        use anordnen::Abb;
        self.sel.retain(|&i| i < self.project.contours.len());
        let zero = self.project.zero_xyz().0;
        let bb = anordnen::bbox_of(&self.project, &self.sel);
        let mut open = true;
        let mut abb: Option<Abb> = None;
        let mut copies: Vec<Abb> = Vec::new();
        let mut act = "";
        egui::Window::new("Anordnen").id(Id::new("mill_arr")).open(&mut open).collapsible(false).resizable(false).default_pos(rect.left_top() + Vec2::new(200.0, 60.0)).show(ctx, |ui| {
            ui.set_width(330.0);
            if !bb.is_valid() {
                ui.label(RichText::new("Konturen wählen, die bewegt oder vervielfältigt werden sollen.").color(MUTED));
                return;
            }
            let c = bb.center();
            let (w, h) = (bb.max.x - bb.min.x, bb.max.y - bb.min.y);
            ui.label(RichText::new(format!("{} Konturen, {} × {} mm – auch mit der Maus ziehbar", self.sel.len(), komma(w, 2), komma(h, 2))).size(12.5).color(theme::accent()));
            let head = |ui: &mut Ui, t: &str| {
                ui.add_space(4.0);
                ui.label(RichText::new(t).strong().size(13.0));
            };
            let go = |ui: &mut Ui, t: &str, tip: &str| ui.add(egui::Button::new(RichText::new(t).size(12.5)).fill(BTN).stroke(Stroke::new(1.0f32, LINE))).on_hover_text(tip).clicked();
            let a = &mut self.mu.arr;
            head(ui, "Lage");
            ui.horizontal(|ui| {
                let (mut x, mut y) = (bb.min.x - zero.x, bb.min.y - zero.y);
                lab(ui, "links X", "linke Kante, vom Nullpunkt");
                let cx = fld(ui, dvk(&mut x).speed(0.1).range(-10000.0..=10000.0).max_decimals(3), false, "linke Kante der Auswahl, vom Nullpunkt aus").changed();
                lab(ui, "vorne Y", "vordere Kante, vom Nullpunkt");
                let cy = fld(ui, dvk(&mut y).speed(0.1).range(-10000.0..=10000.0).max_decimals(3), false, "vordere Kante der Auswahl, vom Nullpunkt aus").changed();
                if cx || cy {
                    abb = Some(Abb::schieben(P::new(x + zero.x - bb.min.x, y + zero.y - bb.min.y)));
                }
            });
            ui.horizontal(|ui| {
                lab(ui, "um X", "");
                fld(ui, dvk(&mut a.dx).speed(0.1).range(-10000.0..=10000.0).max_decimals(3), false, "so weit nach rechts");
                lab(ui, "um Y", "");
                fld(ui, dvk(&mut a.dy).speed(0.1).range(-10000.0..=10000.0).max_decimals(3), false, "so weit nach hinten");
                if go(ui, "Verschieben", "um diese Maße verschieben") {
                    abb = Some(Abb::schieben(P::new(a.dx, a.dy)));
                }
            });
            head(ui, "Drehen und Spiegeln");
            ui.horizontal(|ui| {
                fld(ui, dvk(&mut a.grad).speed(0.5).range(-360.0..=360.0).max_decimals(3).suffix("°"), false, "Winkel, gegen den Uhrzeigersinn");
                if go(ui, "Drehen", "um die Mitte der Auswahl drehen") {
                    abb = Some(Abb::drehen(a.grad, c));
                }
                if go(ui, "90°", "um 90° gegen den Uhrzeigersinn") {
                    abb = Some(Abb::drehen(90.0, c));
                }
                if go(ui, "↔", "links und rechts vertauschen") {
                    abb = Some(Abb::spiegeln(true, c));
                }
                if go(ui, "↕", "vorne und hinten vertauschen") {
                    abb = Some(Abb::spiegeln(false, c));
                }
            });
            head(ui, "Größe");
            ui.horizontal(|ui| {
                let (mut nw, mut nh) = (w, h);
                let cw = w > 1e-6 && fld(ui, dvk(&mut nw).speed(0.1).range(0.01..=10000.0).max_decimals(3).suffix(" mm"), false, "Breite (linke vordere Ecke bleibt)").changed();
                let ch = h > 1e-6 && fld(ui, dvk(&mut nh).speed(0.1).range(0.01..=10000.0).max_decimals(3).suffix(" mm"), false, "Höhe (linke vordere Ecke bleibt)").changed();
                ui.checkbox(&mut a.ratio, "Verhältnis").on_hover_text("Breite und Höhe gemeinsam ändern");
                if cw || ch {
                    let (fx, fy) = (if cw { nw / w } else { 1.0 }, if ch { nh / h } else { 1.0 });
                    let f = if cw { fx } else { fy };
                    abb = Some(if a.ratio { Abb::skalieren(f, f, bb.min) } else { Abb::skalieren(fx, fy, bb.min) });
                }
            });
            head(ui, "Vervielfältigen");
            ui.horizontal(|ui| {
                lab(ui, "Spalten", "");
                ui.add(egui::DragValue::new(&mut a.nx).speed(0.03).range(1..=100));
                lab(ui, "Reihen", "");
                ui.add(egui::DragValue::new(&mut a.ny).speed(0.03).range(1..=100));
                lab(ui, "Luft", "zwischen den Teilen, X und Y");
                ui.add(dvk(&mut a.gap_x).speed(0.1).range(-1000.0..=1000.0).max_decimals(2)).on_hover_text("Abstand zwischen den Kopien in X (mm). Fürs Ausschneiden mindestens Fräser-Ø.");
                ui.add(dvk(&mut a.gap_y).speed(0.1).range(-1000.0..=1000.0).max_decimals(2)).on_hover_text("Abstand zwischen den Kopien in Y (mm)");
                if go(ui, "Anlegen", "Bearbeitungen gelten auch für die Kopien") {
                    for j in 0..a.ny {
                        for i in 0..a.nx {
                            if i + j > 0 {
                                copies.push(Abb::schieben(P::new(i as f64 * (w + a.gap_x), j as f64 * (h + a.gap_y))));
                            }
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                lab(ui, "im Kreis", "Anzahl gesamt");
                ui.add(egui::DragValue::new(&mut a.n).speed(0.03).range(2..=360)).on_hover_text("Anzahl mit dem Original");
                lab(ui, "um X, Y", "Mitte, vom Nullpunkt");
                ui.add(dvk(&mut a.cx).speed(0.1).range(-10000.0..=10000.0).max_decimals(3));
                ui.add(dvk(&mut a.cy).speed(0.1).range(-10000.0..=10000.0).max_decimals(3));
                ui.add(dvk(&mut a.span).speed(1.0).range(-360.0..=360.0).max_decimals(1).suffix("°")).on_hover_text("Winkel vom ersten bis zum letzten Teil (360° = rundherum)");
                if go(ui, "Anlegen ", "Kopien im Kreis, z. B. ein Lochkreis") {
                    let full = a.span.abs() > 359.9;
                    let st = a.span / if full { a.n as f64 } else { (a.n - 1).max(1) as f64 };
                    copies = (1..a.n).map(|i| Abb::drehen(st * i as f64, P::new(a.cx + zero.x, a.cy + zero.y))).collect();
                }
            });
            head(ui, "Linien");
            ui.horizontal(|ui| {
                if go(ui, "Verbinden", "offene Linien an den nächsten Enden zu einem Zug verbinden") {
                    act = "join";
                }
                if go(ui, "Schließen", "verbinden und zu einer geschlossenen Kontur machen – auch über Lücken") {
                    act = "close";
                }
                if go(ui, "Gruppieren", "ein Klick wählt danach alle zusammen") {
                    act = "group";
                }
                if go(ui, "Lösen", "Gruppe aufheben") {
                    act = "ungroup";
                }
                if go(ui, "Löschen", "gewählte Konturen entfernen (Entf)") {
                    act = "del";
                }
            });
        });
        if let Some(a) = abb {
            anordnen::anwenden(&mut self.project, &self.sel, a);
        }
        if !copies.is_empty() {
            let n = copies.len();
            let neu = anordnen::kopieren(&mut self.project, &self.sel, &copies);
            self.sel.extend(neu);
            self.view.fitted = false;
            self.status = format!("{} Kopien angelegt – die Bearbeitungen gelten auch für sie", n);
        }
        match act {
            "join" | "close" => match anordnen::verbinden(&mut self.project, &self.sel, act == "close") {
                Ok(i) => {
                    self.sel = [i].into();
                    self.status = format!("Verbunden: {}", self.project.contours[i].describe());
                }
                Err(e) => self.status = e,
            },
            "group" | "ungroup" => {
                let g = if act == "group" { anordnen::next_group(&self.project) } else { 0 };
                for &i in &self.sel {
                    self.project.contours[i].group = g;
                }
                let used: BTreeSet<u32> = self.project.contours.iter().map(|c| c.group).collect();
                self.project.texts.retain(|t| used.contains(&t.group));
            }
            "del" => self.delete_contours(),
            _ => {}
        }
        if !open {
            self.mu.arrange = false;
        }
    }

    fn mill_windows(&mut self, ctx: &egui::Context, rect: Rect) {
        self.rechnet_anzeige(ctx, rect);
        if self.mu.msg_open {
            let mut open = true;
            egui::Window::new("Hinweise").id(Id::new("mill_msgs")).open(&mut open).collapsible(false).default_width(420.0).pivot(Align2::RIGHT_BOTTOM).default_pos(rect.right_bottom() - Vec2::new(440.0, 10.0)).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    if let Some(p) = &self.prog {
                        for (err, m) in p.errors.iter().map(|m| (true, m)).chain(p.warnings.iter().map(|m| (false, m))) {
                            ui.horizontal_top(|ui| {
                                ui.label(RichText::new(if err { "⛔" } else { "⚠" }).color(if err { Color32::from_rgb(255, 90, 90) } else { Color32::from_rgb(240, 200, 80) }));
                                ui.label(RichText::new(m).size(13.0));
                            });
                            ui.add_space(4.0);
                        }
                    }
                });
            });
            self.mu.msg_open = open;
        }
        if self.mu.adv {
            let mut open = self.sel_op.map_or(false, |i| i < self.project.ops.len());
            if open {
                egui::Window::new("Alle Einstellungen").id(Id::new("mill_adv")).open(&mut open).default_width(360.0).default_pos(rect.left_top() + Vec2::new(200.0, 60.0)).show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(rect.height() - 160.0).show(ui, |ui| self.op_editor(ui));
                });
            }
            self.mu.adv = open;
        }
        if self.mu.tool_win {
            let mut open = self.sel_tool < self.project.tools.len();
            if open {
                let before = serde_json::to_string(&self.project.tools[self.sel_tool]).unwrap_or_default();
                let old = self.project.tools[self.sel_tool].id;
                egui::Window::new("Werkzeug bearbeiten").id(Id::new("mill_tool")).open(&mut open).default_width(720.0).default_pos(rect.left_top() + Vec2::new(200.0, 50.0)).show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(rect.height() - 140.0).show(ui, |ui| self.tool_editor(ui));
                });
                if let Some(t) = self.project.tools.get(self.sel_tool) {
                    let new = t.id;
                    if serde_json::to_string(t).unwrap_or_default() != before {
                        self.mu.tools_dirty = true;
                    }
                    if new != old {
                        for o in self.project.ops.iter_mut().filter(|o| o.tool_id == old) {
                            o.tool_id = new;
                        }
                    }
                }
            }
            self.mu.tool_win = open;
        }
    }
}

/// Inseln einer Tasche suchen und eintragen; zurück kommt die Meldung dazu
fn inseln_setzen(p: &Project, op: &mut Operation) -> String {
    let boden = op.z_top - op.depth;
    let mut v: Vec<usize> = op.contours.iter().filter(|&&c| !op.contours.iter().any(|&o| is_inside(p, c, o))).flat_map(|&c| super::super::relief::inseln(p, c, boden)).filter(|i| !op.contours.contains(i)).collect();
    v.sort_unstable();
    v.dedup();
    let t = match v.len() {
        0 => "Keine Inseln gefunden: In dieser Tasche bleibt nichts stehen. Kreise zählen als Bohrungen, „Inseln wählen“ nimmt sie dazu.".into(),
        1 => "1 Insel erkannt, sie bleibt stehen (grün). Anklicken nimmt sie wieder weg.".into(),
        n => format!("{n} Inseln erkannt, sie bleiben stehen (grün). Anklicken nimmt eine Insel wieder weg."),
    };
    op.insel = Some(!v.is_empty());
    op.islands = v;
    t
}
