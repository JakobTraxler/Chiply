//! Gerät: Verbindung, Verfahren von Hand, G-Code, Testpuls, Programm starten, Board-Einstellungen.

use super::app::{bauraum, knopf, linie, titel, zeile, App, Ansicht, Fertig, Modus, BLAU, GELB, GRUEN, ROT};
use super::board;
use super::geraet::{Ecke, Geraet, Taste};
use super::job::{Job, Satz};
use super::sim_ui::kopf;
use super::test::{self, Fokus};
use super::zeit::dauer_text;
use crate::fraes::geom::*;
use crate::icons::Icon;
use crate::sender::{clean_line, list_ports, Cmd, Sender, Shared};
use crate::theme;
use crate::uikit::{self, dvk, fbtn, fld, komma, lab, tbtn, HOVER, LINE, MUTED, TXT};
use egui::{Align2, Color32, FontId, Id, Key, Pos2, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Programm für die Maschine
pub struct Prog {
    pub name: String,
    /// aus dem Laser-CAM
    pub fertig: Option<Arc<Fertig>>,
    /// liegt beim Start unter dem Kopf
    pub anker: Option<P>,
    /// geladene G-Code-Datei
    pub code: Option<String>,
    /// Wege zum Anzeigen
    wege: Vec<(P, P, bool)>,
    rahmen: Option<BBox>,
    /// alle Wege samt Überfahren, und die höchste Leistung
    weg: Option<BBox>,
    max: f64,
}

impl Prog {
    pub fn job(name: &str, f: Arc<Fertig>, anker: Option<P>) -> Prog {
        let mut wege = Vec::new();
        let mut pos = f.start;
        let mut an: Option<(P, P)> = None;
        // sehr viele Sätze: nur jeden n-ten zeichnen
        let n = f.job.saetze.len() / 60_000 + 1;
        let mut zahl = 0usize;
        for s in &f.job.saetze {
            match s {
                Satz::Fahr(q) => {
                    if let Some((a, b)) = an.take() {
                        wege.push((a, b, true));
                    }
                    pos = *q;
                }
                Satz::Linie { nach, s, .. } => {
                    if *s > 0.0 {
                        // kurze Stücke zusammenfassen, bei sehr vielen Punkten nur jeden n-ten zeigen
                        match &mut an {
                            Some((a, b)) if a.dist(*nach) < 0.6 => *b = *nach,
                            _ => {
                                if let Some((a, b)) = an.take() {
                                    wege.push((a, b, true));
                                }
                                an = Some((pos, *nach));
                            }
                        }
                    } else if let Some((a, b)) = an.take() {
                        zahl += 1;
                        if zahl % n == 0 || a.dist(b) > 0.4 {
                            wege.push((a, b, true));
                        }
                    }
                    pos = *nach;
                }
                _ => {}
            }
        }
        if let Some((a, b)) = an {
            wege.push((a, b, true));
        }
        let max = f.job.saetze.iter().fold(0.0f32, |m, s| if let Satz::Linie { s, .. } = s { m.max(*s) } else { m }) as f64;
        Prog { name: name.into(), rahmen: f.job.rahmen(), weg: f.job.wege(), max, fertig: Some(f), anker, code: None, wege }
    }

    pub fn datei(name: &str, code: String, _g: &Geraet) -> Prog {
        let l = super::job::lesen(&code);
        let n = l.len() / 60_000 + 1;
        let mut r = BBox::empty();
        for w in l.iter().filter(|w| w.2 > 0.0) {
            r.add(w.0);
            r.add(w.1);
        }
        let wege = l.iter().enumerate().filter(|(i, w)| i % n == 0 && w.2 > 0.0).map(|(_, w)| (w.0, w.1, true)).collect();
        Prog { name: name.into(), fertig: None, anker: None, code: Some(code), wege, rahmen: r.is_valid().then_some(r), weg: None, max: 100.0 }
    }
}

/// Verfahren mit gedrückter Taste
struct Jog {
    d: [f64; 3],
    v: f64,
    seit: Instant,
    /// so lange reichen die geschickten Stücke
    bis: Option<Instant>,
    /// Ziel nach allen geschickten Stücken (Bauraum)
    ziel: P,
}

/// laufendes Programm: Zeit je Zeile
struct Lauf {
    name: String,
    /// Endzeit je Programmzeile
    zeit: Vec<f32>,
    dauer: f64,
}

pub struct Maschine {
    sender: Sender,
    ports: Vec<String>,
    pub prog: Option<Prog>,
    pub ansicht: Ansicht,
    /// Bauraum-Koordinaten stimmen (nach Referenzfahrt oder Nullsetzen)
    referiert: bool,
    antwort: u64,
    gelesen: Option<Instant>,
    jog: Option<Jog>,
    nach: Option<Instant>,
    frei: bool,
    puls: [f64; 2],
    halten: Option<Instant>,
    /// nach Dauerfeuer erst loslassen, bevor es wieder brennen darf
    losgelassen: bool,
    eingabe: String,
    verlauf: Vec<String>,
    verlauf_i: usize,
    lauf: Option<Lauf>,
    frage: Option<Frage>,
    fokus: Option<(Fokus, usize, bool)>,
    /// Spiegel einstellen: Schritt
    spiegel: Option<usize>,
    zielen: bool,
    aendern: std::collections::BTreeMap<u32, String>,
    kal: [f64; 2],
    kal_achse: usize,
    tasten_offen: bool,
    war_verbunden: bool,
    suchen: Option<(Vec<String>, Instant)>,
}

enum Frage {
    Start,
    Schreiben(Vec<(u32, String, String)>),
}

fn zustand(s: &str) -> (&'static str, Color32) {
    let s = s.split(':').next().unwrap_or("");
    match s {
        "Idle" => ("Bereit", GRUEN),
        "Run" => ("Läuft", BLAU),
        "Jog" => ("Fährt", BLAU),
        "Home" => ("Referenzfahrt", BLAU),
        "Hold" => ("Pause", GELB),
        "Door" => ("Tür offen", GELB),
        "Alarm" => ("Gesperrt", ROT),
        "Check" => ("Prüfmodus", GELB),
        "Sleep" => ("Schläft", GELB),
        "Getrennt" => ("Nicht verbunden", MUTED),
        _ => ("Verbunden", MUTED),
    }
}

/// Strahlengang von oben, der gerade wichtige Spiegel ist hervorgehoben
fn strahl_bild(ui: &mut Ui, an: usize) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 132.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 6.0, Color32::from_rgb(24, 26, 30));
    let q = |x: f32, y: f32| r.left_top() + Vec2::new(x, y);
    let (m1, m2, m3) = (q(70.0, 24.0), q(70.0, 84.0), q(250.0, 84.0));
    p.rect_filled(egui::Rect::from_min_max(q(110.0, 14.0), q(r.width() - 90.0, 34.0)), 4.0, uikit::BTN);
    p.text(q(200.0, 24.0), Align2::CENTER_CENTER, "Röhre (hinten)", FontId::proportional(12.0), MUTED);
    let s = |a: bool| Stroke::new(if a { 3.0f32 } else { 1.5 }, ROT.gamma_multiply(if a { 1.0 } else { 0.55 }));
    p.line_segment([q(110.0, 24.0), m1], s(false));
    p.line_segment([m1, m2], s(an <= 1));
    p.line_segment([m2, m3], s(an == 2 || an == 0));
    p.line_segment([q(50.0, 100.0), q(r.width() - 60.0, 100.0)], Stroke::new(4.0f32, uikit::LINE));
    p.text(q(r.width() - 56.0, 100.0), Align2::LEFT_CENTER, "Wagen", FontId::proportional(12.0), MUTED);
    for (i, m, t, d) in [(1, m1, "1", Vec2::new(-22.0, 0.0)), (2, m2, "2", Vec2::new(-22.0, 0.0)), (3, m3, "3 Kopf", Vec2::new(34.0, 0.0))] {
        let a = i == an || an == 0;
        let c = if a { theme::accent() } else { MUTED };
        // Spiegel 1 und 2 lenken in die Gegenrichtung um
        let k = if i == 1 { Vec2::new(-9.0, 9.0) } else { Vec2::new(-9.0, -9.0) };
        p.line_segment([m + k, m - k], Stroke::new(if a { 5.0f32 } else { 3.0 }, c));
        p.text(m + d, Align2::CENTER_CENTER, t, FontId::proportional(14.0), c);
    }
    p.text(q(12.0, 118.0), Align2::LEFT_CENTER, "vorne", FontId::proportional(12.0), MUTED);
}

fn eilt(g: &Geraet) -> f64 {
    (g.v_max[0].min(g.v_max[1]) * 0.6).max(1.0)
}

impl Maschine {
    pub fn neu() -> Self {
        Maschine {
            sender: Sender::new(),
            ports: list_ports(),
            prog: None,
            ansicht: Ansicht::neu(),
            referiert: false,
            antwort: 0,
            gelesen: None,
            jog: None,
            nach: None,
            frei: false,
            puls: [20.0, 200.0],
            halten: None,
            losgelassen: true,
            eingabe: String::new(),
            verlauf: Vec::new(),
            verlauf_i: 0,
            lauf: None,
            frage: None,
            spiegel: None,
            fokus: None,
            zielen: false,
            aendern: Default::default(),
            kal: [100.0, 0.0],
            kal_achse: 0,
            tasten_offen: false,
            war_verbunden: false,
            suchen: None,
        }
    }
    pub fn spiegel_offen(&self) -> bool {
        self.spiegel.is_some()
    }
    pub fn verbunden(&self) -> bool {
        self.sender.shared.lock().map_or(false, |s| s.connected)
    }
    pub fn kurz(&self) -> (Color32, String) {
        let s = self.sender.snapshot();
        let (t, c) = zustand(&s.state);
        (c, t.into())
    }
    /// beim Schließen des Programms: nichts brennen lassen
    pub fn beenden(&mut self) {
        let s = self.sender.snapshot();
        if s.connected && !s.state.starts_with("Idle") && !s.state.starts_with("Alarm") {
            self.sender.rt(b'!');
            std::thread::sleep(Duration::from_millis(200));
            self.sender.rt(0x18);
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn stopp(&mut self) {
        self.sender.send(Cmd::Stop);
        self.lauf = None;
        self.jog = None;
        self.halten = None;
    }
}

impl App {
    fn feld_setzen(&mut self, x: f64, y: f64) {
        let g = self.g();
        let z = if g.tisch && g.endschalter { "Z0" } else { "" };
        self.masch.sender.line(&format!("G10L20P1X{x:.3}Y{y:.3}{z}"));
        self.masch.sender.line("G54");
        self.masch.referiert = true;
    }

    /// läuft in jedem Bild, auch wenn gerade CAM oder Simulation offen ist
    pub(super) fn masch_hintergrund(&mut self, ctx: &egui::Context) {
        let st = self.masch.sender.snapshot();
        if !st.connected {
            self.masch.war_verbunden = false;
            self.masch.referiert = false;
            self.masch.frei = false;
            self.masch.gelesen = None;
            self.masch.jog = None;
            self.masch.antwort = st.antwort_nr;
            // automatische Suche: nächster Anschluss, wenn sich keiner meldet
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(80));
        if !self.masch.war_verbunden {
            self.masch.war_verbunden = true;
            self.masch.antwort = st.antwort_nr;
            self.masch.referiert = false;
        }
        // sobald sich das Board meldet, seine Einstellungen lesen
        if st.gehoert.is_some() {
            self.masch.suchen = None;
            if self.masch.gelesen.is_none() {
                self.masch.gelesen = Some(Instant::now() + Duration::from_millis(1200));
            } else if st.werte.is_empty() && !st.stream.running && self.masch.gelesen.map_or(false, |t| t < Instant::now()) {
                self.masch.sender.line("$$");
                self.masch.gelesen = Some(Instant::now() + Duration::from_secs(4));
            }
        } else if let Some((rest, seit)) = &mut self.masch.suchen {
            if seit.elapsed() > Duration::from_millis(3500) {
                if let Some(p) = rest.pop() {
                    *seit = Instant::now();
                    let b = self.daten.geraete[self.daten.aktiv].baud;
                    self.daten.geraete[self.daten.aktiv].port = p.clone();
                    self.masch.sender.send(Cmd::Disconnect);
                    self.masch.sender.send(Cmd::Connect { port: p, baud: b });
                    return;
                }
                self.masch.suchen = None;
                self.masch.sender.send(Cmd::Disconnect);
                self.meldung = Some((false, "Kein Board gefunden. Ist es eingeschaltet und das USB-Kabel angesteckt? Manche Boards brauchen den Treiber CH340. Es darf kein anderes Programm mit dem Board verbunden sein.".into()));
            }
        }
        if st.state.starts_with("Alarm") {
            self.masch.referiert = false;
            self.masch.jog = None;
        }
        // Antworten auf Befehle
        for (n, b, gut) in &st.antworten {
            if *n > self.masch.antwort {
                self.masch.antwort = *n;
                if b == "$H" && *gut {
                    let r = self.g().ref_punkt();
                    self.feld_setzen(r[0], r[1]);
                }
            }
        }
        // Programm zu Ende
        if self.masch.lauf.is_some() && !st.stream.running {
            let n = self.masch.lauf.take().map(|l| l.name).unwrap_or_default();
            if let Some(e) = &st.stream.error {
                self.masch.sender.rt(b'!');
                self.meldung = Some((false, format!("{n} wurde abgebrochen: {e}")));
            } else if st.stream.done {
                self.meldung = Some((true, format!("{n} ist fertig ({})", dauer_text(st.stream.finished_after.map_or(0.0, |d| d.as_secs_f64())))));
            }
        }
        self.jog_weiter(ctx, &st);
        // Dauerfeuer: losgelassen, Fenster verlassen oder Seite gewechselt
        if let Some(t) = self.masch.halten {
            if !ctx.input(|i| i.pointer.primary_down() && i.focused) || self.modus != Modus::Geraet || t.elapsed() > Duration::from_millis(3200) {
                self.masch.sender.rt(0x18);
                self.masch.halten = None;
            }
            ctx.request_repaint();
        }
    }

    // ------------------------------------------------------------ Verfahren

    fn jog_start(&mut self, d: [f64; 3], v: f64) {
        if self.masch.jog.is_none() {
            let st = self.masch.sender.snapshot();
            if st.connected && !st.stream.running && (st.state.starts_with("Idle") || st.state.starts_with("Jog")) {
                let w = st.wpos();
                self.masch.jog = Some(Jog { d, v, seit: Instant::now(), bis: None, ziel: P::new(w[0], w[1]) });
            }
        }
    }

    /// Stück verfahren, im Bauraum gekürzt; false = am Rand
    fn jog_stueck(&mut self, j: &mut Jog, weg: f64) -> bool {
        let g = self.g().clone();
        let mut q = j.ziel.add(P::new(j.d[0] * weg, j.d[1] * weg));
        if self.masch.referiert {
            // schon draußen: nur zurück zum Bauraum hin
            let k = |v: f64, alt: f64, hi: f64| v.clamp(0.0f64.min(alt), hi.max(alt));
            q = P::new(k(q.x, j.ziel.x, g.feld[0]), k(q.y, j.ziel.y, g.feld[1]));
        }
        let e = q.sub(j.ziel);
        let z = j.d[2] * weg;
        if e.len() < 1e-4 && z.abs() < 1e-5 {
            return false;
        }
        let mut s = String::from("$J=G91G21");
        for (a, v) in [('X', e.x), ('Y', e.y), ('Z', z)] {
            if v.abs() > 5e-5 {
                s += &format!("{a}{v:.4}");
            }
        }
        s += &format!("F{:.0}", (j.v * 60.0).max(1.0));
        self.masch.sender.send(Cmd::Still(s));
        j.ziel = q;
        true
    }

    fn jog_weiter(&mut self, ctx: &egui::Context, st: &Shared) {
        // nach dem Loslassen ein zweites Mal abbrechen: ein Stück kann noch in der Leitung gewesen sein
        if self.masch.nach.map_or(false, |t| t.elapsed() > Duration::from_millis(70)) {
            self.masch.nach = None;
            if st.state.starts_with("Jog") {
                self.masch.sender.rt(0x85);
            }
        }
        let Some(mut j) = self.masch.jog.take() else { return };
        ctx.request_repaint();
        let gehalten = self.modus == Modus::Geraet && ctx.input(|i| i.focused && (i.pointer.primary_down() || JOG_TASTEN.iter().any(|t| i.key_down(t.0))));
        if !gehalten {
            if j.bis.is_some() {
                self.masch.sender.rt(0x85);
                self.masch.nach = Some(Instant::now());
            } else {
                // nur angetippt: ein kleiner Schritt
                let s = self.g().schritt;
                self.jog_stueck(&mut j, s);
            }
            return;
        }
        if j.seit.elapsed() > Duration::from_millis(220) {
            let a = self.g().a_max[if j.d[2] != 0.0 { 2 } else { 0 }];
            // genug Vorrat zum Beschleunigen, aber so wenig, dass die Maschine steht, wenn das Programm hängt
            let vorrat = Duration::from_secs_f64((j.v / a * 0.6 + 0.2).clamp(0.2, 0.6));
            let dt = 0.08;
            let jetzt = Instant::now();
            let mut bis = j.bis.unwrap_or(jetzt).max(jetzt);
            while bis < jetzt + vorrat {
                let w = j.v * dt;
                if !self.jog_stueck(&mut j, w) {
                    break;
                }
                bis += Duration::from_secs_f64(dt);
            }
            j.bis = Some(bis);
        }
        self.masch.jog = Some(j);
    }

    /// Zu einem Punkt im Bauraum fahren
    fn hinfahren(&mut self, q: P) {
        let g = self.g().clone();
        if !self.masch.referiert {
            self.meldung = Some((true, "Erst die Referenzfahrt machen, dann weiß Chiply, wo der Kopf steht.".into()));
            return;
        }
        if g.drin(q.x, q.y) {
            self.masch.sender.line(&format!("$J=G90G21X{:.3}Y{:.3}F{:.0}", q.x, q.y, eilt(&g) * 60.0));
        }
    }

    fn jog_feld(&mut self, ui: &mut Ui, geht: bool) {
        let g = self.g().clone();
        let gr = Vec2::new(286.0, 286.0);
        let (r, _) = ui.allocate_exact_size(gr, Sense::hover());
        let c = r.center();
        let mut start: Option<([f64; 3], f64)> = None;
        let mut pfeil = |ui: &mut Ui, m: Pos2, s: f32, d: [f64; 3], v: f64, stufe: usize, von: usize, id: (usize, usize)| {
            let q = egui::Rect::from_center_size(m, Vec2::splat(s));
            let resp = ui.interact(q, Id::new(("jog", id)), if geht { Sense::click_and_drag() } else { Sense::hover() });
            let p = ui.painter();
            let an = geht && resp.is_pointer_button_down_on();
            let k = (stufe + 1) as f32 / von as f32;
            let f = if an { theme::accent() } else if geht && resp.hovered() { HOVER } else { uikit::BTN };
            p.rect(q, theme::rounding(), f, Stroke::new(1.0f32, if geht && resp.hovered() { theme::accent() } else { LINE }), StrokeKind::Inside);
            let u = Vec2::new(d[0] as f32, -(d[1] + d[2]) as f32);
            let u = u / u.length().max(1e-3);
            let n = Vec2::new(-u.y, u.x);
            let col = if an { theme::ON_ACCENT } else if geht { TXT } else { Color32::from_gray(95) };
            // je schneller, desto mehr Spitzen
            for i in 0..=stufe {
                let o = u * ((i as f32 - stufe as f32 / 2.0) * 5.0);
                let b = 4.0 + 3.0 * k;
                p.add(Shape::line(vec![m + o + n * b - u * b * 0.5, m + o + u * b * 0.5, m + o - n * b - u * b * 0.5], Stroke::new(2.0f32, col)));
            }
            if an {
                start = Some((d, v));
            }
            resp.on_hover_text(format!("{} mm/s, solange gedrückt. Kurz antippen: {} mm", komma(v, if v < 10.0 { 1 } else { 0 }), komma(g.schritt, 2)));
        };
        for (di, d) in [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]].into_iter().enumerate() {
            for (i, v) in g.stufen.iter().enumerate() {
                let s = 28.0 + i as f32 * 1.5;
                let ab = 36.0 + i as f32 * 31.0;
                pfeil(ui, c + Vec2::new(d[0] as f32 * ab, -d[1] as f32 * ab), s, d, *v, i, 4, (di, i));
            }
        }
        // Ecken: schräg, zwei Stufen
        for (di, d) in [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].into_iter().enumerate() {
            for (i, st) in [1usize, 2].into_iter().enumerate() {
                let ab = 50.0 + i as f32 * 34.0;
                let w = 0.5f64.sqrt();
                pfeil(ui, c + Vec2::new(d[0] as f32 * ab, -d[1] as f32 * ab), 30.0, [d[0] * w, d[1] * w, 0.0], g.stufen[st], i, 2, (4 + di, i));
            }
        }
        ui.painter().circle(c, 13.0, uikit::BTN, Stroke::new(1.0f32, LINE));
        ui.painter().text(c, Align2::CENTER_CENTER, "XY", FontId::proportional(11.0), MUTED);
        if g.tisch {
            ui.horizontal(|ui| {
                lab(ui, "Tisch", "Z-Achse: Bild auf / Bild ab");
                let (r, _) = ui.allocate_exact_size(Vec2::new(240.0, 34.0), Sense::hover());
                // „hoch“ heißt: Tisch näher zum Laser
                let hoch = if g.z_unten { -1.0 } else { 1.0 };
                for (i, v) in g.stufen_z.iter().enumerate() {
                    pfeil(ui, r.left_center() + Vec2::new(18.0 + i as f32 * 35.0, 0.0), 32.0, [0.0, 0.0, hoch], *v, i, 3, (8, i));
                    pfeil(ui, r.left_center() + Vec2::new(135.0 + i as f32 * 35.0, 0.0), 32.0, [0.0, 0.0, -hoch], *v, i, 3, (9, i));
                }
            });
        }
        if let Some((d, v)) = start {
            // Pfeile zeigen bei umgekehrter Z-Achse trotzdem die Richtung des Tisches
            self.jog_start(d, v);
        }
        // Tastatur
        if geht && !ui.ctx().wants_keyboard_input() {
            let (mut d, um, strg) = ([0.0f64; 3], ui.input(|i| i.modifiers.shift), ui.input(|i| i.modifiers.command));
            let hoch = if g.z_unten { -1.0 } else { 1.0 };
            ui.input(|i| {
                for (k, a, s) in JOG_TASTEN {
                    if i.key_down(k) && (a < 2 || g.tisch) {
                        d[a] += s * if a == 2 { hoch } else { 1.0 };
                    }
                }
            });
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if l > 0.0 && self.masch.jog.is_none() {
                let st = if um { 3 } else if strg { 0 } else { 2 };
                let v = if d[2] != 0.0 { g.stufen_z[(st as usize).min(2)] } else { g.stufen[st] };
                self.jog_start(d.map(|x| x / l), v);
            }
        }
    }

    // ------------------------------------------------------------ Programm

    /// Was gegen einen Start spricht
    fn start_hindernis(&self, st: &Shared) -> Option<String> {
        let g = self.g();
        let p = self.masch.prog.as_ref()?;
        if !st.connected {
            return Some("Das Board ist nicht verbunden.".into());
        }
        if st.stream.running {
            return Some("Es läuft schon ein Programm.".into());
        }
        if !st.state.starts_with("Idle") {
            return Some(format!("Die Maschine ist nicht bereit ({}).", zustand(&st.state).0));
        }
        match board::lasermodus(&st.werte) {
            Some(true) => {}
            Some(false) => return Some("Am Board ist der Lasermodus aus ($32=0). Ohne ihn bleibt der Laser beim Fahren und bei Pause an.".into()),
            None => return Some("Die Einstellungen des Boards sind noch nicht gelesen.".into()),
        }
        if let Some(s) = board::wert(&st.werte, 30) {
            if p.code.is_none() && (s - g.s_max).abs() > 0.5 {
                return Some(format!("Der S-Wert für 100 % ist am Board {}, im Geräteprofil {}. Beides muss gleich sein, sonst stimmt die Leistung nicht.", s, g.s_max));
            }
        }
        if g.wache && st.pins.contains('D') {
            return Some("Der Wächter meldet eine Störung (Kühlwasser oder Deckel).".into());
        }
        if let Some(f) = &p.fertig {
            if let Some(e) = f.job.fehler.first() {
                return Some(e.clone());
            }
            if p.anker.is_none() && !self.masch.referiert {
                return Some(if g.endschalter { "Erst die Referenzfahrt machen, dann weiß Chiply, wo der Bauraum ist.".into() } else { "Erst den Kopf nach vorne links fahren und dort „Ecke ist hier“ drücken.".into() });
            }
            if self.masch.referiert {
                let w = st.wpos();
                let d = p.anker.map_or(P::new(0.0, 0.0), |a| P::new(w[0] - a.x, w[1] - a.y));
                let b = p.weg.map(|b| BBox { min: b.min.add(d), max: b.max.add(d) });
                if let Err(e) = super::job::passt(b, g) {
                    return Some(e);
                }
            }
        }
        None
    }

    /// Programm so verschieben, dass der Anker unter dem Kopf liegt
    fn verschoben(&self, st: &Shared) -> Option<Job> {
        let p = self.masch.prog.as_ref()?;
        let j = &p.fertig.as_ref()?.job;
        Some(match p.anker {
            Some(a) if self.masch.referiert => {
                let w = st.wpos();
                j.clone().verschoben(P::new(w[0] - a.x, w[1] - a.y))
            }
            _ => j.clone(),
        })
    }

    fn starten(&mut self, st: &Shared, rahmen: bool) {
        let mut g = self.g().clone();
        let Some(p) = self.masch.prog.as_ref() else { return };
        let name = if rahmen { format!("Rahmen von {}", p.name) } else { p.name.clone() };
        let mut hier: Option<P> = None;
        let (code, zeit) = if let Some(c) = p.code.as_ref().filter(|_| !rahmen) {
            (c.clone(), Vec::new())
        } else {
            let mut j = match (self.verschoben(st), p.rahmen) {
                (Some(j), _) => j,
                // G-Code-Datei: nur ihr Rahmen ist bekannt
                (None, Some(r)) => Job { saetze: vec![Satz::Fahr(r.min), Satz::Linie { nach: r.max, s: 1.0, v: 1.0 }], ..Default::default() },
                _ => return,
            };
            if rahmen {
                let Some(r) = j.rahmen_fahren(eilt(&g).min(100.0), if self.masch.referiert { g.feld } else { [0.0; 2] }) else { return };
                j = r;
                g.parken = false;
            }
            if !self.masch.referiert {
                // Lage im Bauraum unbekannt: der Kopf steht am Anker, dorthin geht es am Ende zurück
                hier = p.anker;
                g.parken = false;
                if let Some(a) = p.anker {
                    j.saetze.push(Satz::Aus);
                    j.saetze.push(Satz::Fahr(a));
                }
            }
            let w = st.wpos();
            let start = P::new(w[0], w[1]);
            let t = super::zeit::zeiten(&j.saetze, &g, start);
            let (c, z) = j.gcode_zeilen(&g, &name);
            (c, z.iter().map(|i| t.get(*i as usize).copied().unwrap_or(0.0)).collect())
        };
        if let Some(a) = hier {
            self.masch.sender.line(&format!("G10L20P1X{:.3}Y{:.3}", a.x, a.y));
            self.masch.sender.line("G54");
        }
        let l: Vec<(usize, String)> = code.lines().enumerate().map(|(i, l)| (i, clean_line(l))).filter(|l| !l.1.is_empty() && l.1 != "%").collect();
        self.masch.sender.send(Cmd::SetRxBuffer(g.puffer));
        // Eingriffe vom letzten Mal zurücknehmen
        self.masch.sender.rt(0x90);
        self.masch.sender.rt(0x99);
        self.masch.sender.send(Cmd::Start(l));
        self.masch.lauf = Some(Lauf { name, dauer: zeit.last().copied().unwrap_or(0.0) as f64, zeit });
        // gilt sofort, auch wenn der Sender erst im nächsten Moment beginnt
        if let Ok(mut s) = self.masch.sender.shared.lock() {
            s.stream.running = true;
            s.stream.error = None;
            s.stream.done = false;
        }
    }

    // ------------------------------------------------------------ Seite

    pub(super) fn geraet_seite(&mut self, ctx: &egui::Context) {
        let st = self.masch.sender.snapshot();
        egui::SidePanel::left("laser_g_links").exact_width(318.0).resizable(false).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.g_links(ui, &st));
        });
        egui::SidePanel::right("laser_g_rechts").exact_width(318.0).resizable(false).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.g_rechts(ui, &st));
        });
        egui::TopBottomPanel::bottom("laser_g_unten").resizable(false).exact_height(190.0).show(ctx, |ui| self.g_unten(ui, &st));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(24, 26, 30))).show(ctx, |ui| self.g_mitte(ui, &st));
        self.g_fragen(ctx, &st);
        self.fokus_fenster(ctx);
        self.spiegel_fenster(ctx, &st);
    }

    fn g_links(&mut self, ui: &mut Ui, st: &Shared) {
        ui.add_space(6.0);
        titel(ui, "Verbindung");
        let mut verbinden = false;
        ui.horizontal(|ui| {
            let i = self.daten.aktiv;
            egui::ComboBox::from_id_salt("lg_port").selected_text(if self.daten.geraete[i].port.is_empty() { "Anschluss".to_string() } else { self.daten.geraete[i].port.clone() }).width(120.0).show_ui(ui, |ui| {
                for p in &self.masch.ports {
                    ui.selectable_value(&mut self.daten.geraete[i].port, p.clone(), p);
                }
            });
            if ui.button("⟳").on_hover_text("Anschlüsse neu suchen").clicked() {
                self.masch.ports = list_ports();
            }
            if !st.connected {
                verbinden = knopf(ui, "Verbinden", true).clicked();
            } else if ui.button("Trennen").clicked() {
                if st.stream.running || !st.state.starts_with("Idle") {
                    self.masch.stopp();
                }
                self.masch.suchen = None;
                self.masch.sender.send(Cmd::Disconnect);
            }
        });
        if verbinden {
            self.masch.ports = list_ports();
            let (p, b, n) = (self.g().port.clone(), self.g().baud, self.g().puffer);
            // gemerkter Anschluss zuerst, sonst der Reihe nach alle
            let mut l: Vec<String> = self.masch.ports.iter().filter(|x| **x != p).cloned().collect();
            if self.masch.ports.contains(&p) || !p.is_empty() && std::path::Path::new(&p).exists() {
                l.push(p);
            }
            match l.pop() {
                Some(p) => {
                    self.g_mut().port = p.clone();
                    self.masch.sender.send(Cmd::SetRxBuffer(n));
                    self.masch.sender.send(Cmd::Connect { port: p, baud: b });
                    self.masch.suchen = Some((l, Instant::now()));
                }
                None => self.meldung = Some((false, "Kein Anschluss gefunden. Steckt das USB-Kabel, und ist der Treiber des Boards (meist CH340) installiert?".into())),
            }
        }
        let (t, c) = zustand(&st.state);
        ui.label(RichText::new(t).size(22.0).strong().color(c));
        if st.connected && !st.version.is_empty() {
            ui.label(RichText::new(&st.version).size(11.0).color(MUTED));
        }
        let hart = st.state.starts_with("Alarm");
        if hart {
            ui.label(RichText::new(if self.g().endschalter { "Nach dem Einschalten und nach einem Stopp ist eine Referenzfahrt nötig." } else { "Nach einem Stopp zuerst entsperren." }).size(12.0).color(MUTED));
        }
        let w = st.wpos();
        egui::Grid::new("lg_dro").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
            for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
                if i == 2 && !self.g().tisch {
                    continue;
                }
                ui.label(RichText::new(*a).size(21.0).strong().color(TXT));
                ui.label(RichText::new(format!("{:>9}", if st.connected { komma(w[i], 2) } else { "–".into() })).monospace().size(21.0).color(if self.masch.referiert { TXT } else { MUTED }));
                ui.end_row();
            }
        });
        if st.connected && !self.masch.referiert {
            ui.label(RichText::new("Lage im Bauraum noch unbekannt").size(12.0).color(GELB));
        }
        let idle = st.connected && st.state.starts_with("Idle") && !st.stream.running;
        ui.horizontal_wrapped(|ui| {
            let s = Vec2::new(92.0, 46.0);
            if self.g().endschalter {
                if fbtn(ui, Icon::Home, "Referenzfahrt", false, st.connected && !st.stream.running && (idle || hart), s).on_hover_text("Fährt an die Endschalter. Danach stimmen die Positionen im Bauraum.").clicked() {
                    self.masch.referiert = false;
                    self.masch.sender.line("$H");
                }
            } else if fbtn(ui, Icon::Zero, "Ecke ist hier", false, idle, s).on_hover_text("Kopf ganz nach vorne links fahren, dann drücken").clicked() {
                self.feld_setzen(0.0, 0.0);
            }
            if fbtn(ui, Icon::Done, "Entsperren", false, hart, s).on_hover_text("Sperre aufheben ohne Referenzfahrt ($X)").clicked() {
                self.masch.sender.line("$X");
            }
            if fbtn(ui, Icon::Fit, "Parken", false, idle && self.masch.referiert, s).on_hover_text("Zur Parkposition fahren").clicked() {
                let p = self.g().park;
                self.hinfahren(P::new(p[0], p[1]));
            }
        });
        if self.g().wache && st.connected {
            let z = st.pins.contains('D');
            ui.label(RichText::new(if z { "Wächter: Störung (Kühlwasser oder Deckel)" } else { "Wächter: in Ordnung" }).color(if z { ROT } else { GRUEN }));
        }
        linie(ui);
        titel(ui, "Von Hand fahren");
        ui.label(RichText::new("Halten fährt, Antippen macht einen Schritt. Pfeiltasten gehen auch, mit Umschalt schneller, mit Strg langsam.").size(12.0).color(MUTED));
        let geht = st.connected && !st.stream.running && (idle || st.state.starts_with("Jog"));
        self.jog_feld(ui, geht);
        ui.horizontal(|ui| {
            lab(ui, "Schritt beim Antippen", "");
            for s in [0.05, 0.1, 1.0, 10.0] {
                if uikit::umschalter(ui, &komma(s, if s < 0.1 { 2 } else if s < 1.0 { 1 } else { 0 }), (self.g().schritt - s).abs() < 1e-9).clicked() {
                    self.g_mut().schritt = s;
                }
            }
        });
        ui.checkbox(&mut self.masch.zielen, "Klick ins Bild fährt den Kopf dorthin").on_hover_text("Geht nach der Referenzfahrt, auch mit eingeblendetem Kamerabild");
    }

    fn g_rechts(&mut self, ui: &mut Ui, st: &Shared) {
        ui.add_space(6.0);
        titel(ui, "Programm");
        let laeuft = st.stream.running;
        if let Some(p) = &self.masch.prog {
            ui.label(RichText::new(&p.name).size(15.0).color(TXT));
            if let Some(f) = &p.fertig {
                ui.label(RichText::new(format!("rund {}", dauer_text(f.dauer()))).color(MUTED));
            }
            if p.anker.is_some() {
                ui.label(RichText::new("Startet dort, wo der Kopf jetzt steht.").size(12.0).color(MUTED));
            }
        } else {
            ui.label(RichText::new("Oben „Aus dem CAM laden“ drücken oder eine G-Code-Datei laden.").color(MUTED));
        }
        if !laeuft {
            if ui.button("G-Code-Datei laden…").clicked() {
                self.gcode_laden();
            }
            let h = self.start_hindernis(st);
            let da = self.masch.prog.is_some();
            ui.horizontal(|ui| {
                let r = da && h.is_none();
                if ui.add_enabled(r, egui::Button::new("Rahmen abfahren").min_size(Vec2::new(0.0, 34.0))).on_hover_text("Der Kopf fährt das Rechteck um das Teil ab, der Laser bleibt aus").clicked() {
                    self.starten(st, true);
                }
                if ui.add_enabled(r, egui::Button::new(RichText::new("▶ Lasern").size(16.0).strong().color(if r { theme::ON_ACCENT } else { MUTED })).fill(if r { theme::accent() } else { uikit::BTN }).min_size(Vec2::new(120.0, 34.0))).clicked() {
                    self.masch.frage = Some(Frage::Start);
                }
            });
            if let (true, Some(h)) = (da, h) {
                ui.label(RichText::new(h).size(12.5).color(GELB));
                if board::lasermodus(&st.werte) == Some(false) && st.connected {
                    if knopf(ui, "Lasermodus einschalten", st.state.starts_with("Idle")).on_hover_text("Schreibt $32=1 ins Board").clicked() {
                        self.masch.frage = Some(Frage::Schreiben(vec![(32, "0".into(), "1".into())]));
                    }
                }
            }
        } else {
            let (a, n) = (st.stream.acked, st.stream.total.max(1));
            let (t, d) = self.masch.lauf.as_ref().map_or((0.0, 0.0), |l| (l.zeit.get(st.stream.last_line).copied().unwrap_or(0.0) as f64, l.dauer));
            let k = if d > 0.0 { t / d } else { a as f64 / n as f64 } as f32;
            ui.add(egui::ProgressBar::new(k).text(format!("{} %", (k * 100.0).round())));
            if d > 0.0 {
                ui.label(RichText::new(format!("noch rund {}", dauer_text((d - t) * 100.0 / st.ov[0].max(10) as f64))).size(15.0).color(TXT));
            }
            if let Some(h) = &st.stream.tool_change {
                ui.label(RichText::new(format!("Angehalten ({h})")).color(GELB));
                if knopf(ui, "Weiter", true).clicked() {
                    self.masch.sender.send(Cmd::ToolChangeDone);
                }
            }
            ui.horizontal(|ui| {
                let pause = st.state.starts_with("Hold") || st.state.starts_with("Door");
                if tbtn(ui, if pause { Icon::Play } else { Icon::Halt }, if pause { "Fortsetzen" } else { "Pause" }, true, true).clicked() {
                    self.masch.sender.rt(if pause { b'~' } else { b'!' });
                }
            });
            ui.add_space(4.0);
            self.eingriff(ui, st);
        }
        if st.connected {
            ui.add_space(4.0);
            if ui.add(egui::Button::new(RichText::new("STOPP").size(18.0).strong().color(theme::ON_ACCENT)).fill(Color32::from_rgb(200, 40, 40)).min_size(Vec2::new(296.0, 40.0))).on_hover_text("Hält die Maschine an, schaltet den Laser aus und bricht das Programm ab. Ersetzt keinen Not-Aus-Schalter.").clicked() {
                self.masch.stopp();
            }
        }
        linie(ui);
        titel(ui, "Laser von Hand");
        let geht = st.connected && st.state.starts_with("Idle") && !laeuft && self.masch.halten.is_none() || self.masch.halten.is_some();
        ui.add_enabled(st.connected && !laeuft, egui::Checkbox::new(&mut self.masch.frei, "Laser freigeben")).on_hover_text("Erst einschalten, wenn der Deckel zu ist und niemand hineinsehen oder hineingreifen kann.");
        let g = self.g().clone();
        self.masch.puls[0] = self.masch.puls[0].clamp(1.0, g.grenze);
        zeile(ui, "Leistung", "Höchstens so viel, wie im Geräteprofil erlaubt ist", dvk(&mut self.masch.puls[0]).speed(0.5).range(1.0..=g.grenze).suffix(" %").max_decimals(1));
        zeile(ui, "Dauer", "Länge des Testpulses", dvk(&mut self.masch.puls[1]).speed(5.0).range(5.0..=5000.0).suffix(" ms").max_decimals(0));
        ui.horizontal(|ui| {
            let an = geht && self.masch.frei;
            if ui.add_enabled(an && self.masch.halten.is_none(), egui::Button::new("Testpuls").min_size(Vec2::new(0.0, 30.0))).clicked() {
                self.puls_senden();
            }
            let r = ui.add_enabled(an, egui::Button::new(RichText::new(if self.masch.halten.is_some() { "Laser an" } else { "Halten = Laser an" }).color(if self.masch.halten.is_some() { theme::ON_ACCENT } else if an { TXT } else { MUTED })).fill(if self.masch.halten.is_some() { ROT } else { uikit::BTN }).min_size(Vec2::new(0.0, 30.0)).sense(Sense::click_and_drag())).on_hover_text("Brennt mit höchstens 25 %, solange du drückst, aber nie länger als 3 Sekunden. Zum Beispiel zum Einstellen der Spiegel.");
            if !ui.input(|i| i.pointer.primary_down()) {
                self.masch.losgelassen = true;
            }
            if an && r.is_pointer_button_down_on() && self.masch.halten.is_none() && std::mem::take(&mut self.masch.losgelassen) {
                // das Board schaltet nach drei Sekunden von selbst aus, auch wenn Chiply oder das Kabel ausfällt
                for l in test::puls(&g, self.masch.puls[0].min(25.0), 3000.0) {
                    self.masch.sender.line(&l);
                }
                self.masch.halten = Some(Instant::now());
            }
        });
        linie(ui);
        titel(ui, "Brennpunkt");
        match (g.tisch, g.fokus_da) {
            (true, true) => {
                ui.label(RichText::new(format!("Gespeichert bei Z {} mm (Tischfläche)", komma(g.fokus, 2))).color(MUTED));
                if let Some(z) = self.tisch_z(false) {
                    if ui.add_enabled(st.connected && st.state.starts_with("Idle") && self.masch.referiert, egui::Button::new(format!("Tisch für {} mm Material einstellen", komma(self.p.staerke, 1)))).clicked() {
                        self.masch.sender.line(&format!("$J=G90G21Z{z:.3}F{:.0}", g.v_max[2] * 60.0 * 0.8));
                    }
                }
            }
            (true, false) => {
                ui.label(RichText::new("Noch nicht eingemessen").color(GELB));
            }
            _ => {
                ui.label(RichText::new("Tisch von Hand: Der Test hält nach jeder Linie an, damit du ihn verstellen kannst.").size(12.0).color(MUTED));
            }
        }
        if ui.button("Brennpunkt-Test…").clicked() {
            self.fokus_start();
        }
    }

    pub(super) fn fokus_start(&mut self) {
        let g = self.g().clone();
        let mut w = self.material().linie;
        w.n = 1;
        let f = Fokus { n: if g.tisch { 20 } else { 12 }, von: if g.tisch { ((g.hub - 19.0) / 2.0).max(0.0).round() } else { 0.0 }, schritt: 1.0, ort: P::new(10.0, 10.0), laenge: 30.0, w };
        self.masch.fokus = Some((f, 0, false));
    }

    pub(super) fn gcode_laden(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("G-Code", &uikit::endungen(&["nc", "gcode", "ngc", "tap", "txt"])).pick_file() {
            match std::fs::read(&p) {
                Ok(b) => {
                    let n = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                    self.masch.prog = Some(Prog::datei(&n, String::from_utf8_lossy(&b).to_string(), self.g()));
                }
                Err(e) => self.meldung = Some((false, e.to_string())),
            }
        }
    }

    fn puls_senden(&mut self) {
        let g = self.g().clone();
        for l in test::puls(&g, self.masch.puls[0].clamp(1.0, g.grenze), self.masch.puls[1]) {
            self.masch.sender.line(&l);
        }
    }

    /// darf der Laser von Hand brennen?
    fn puls_geht(&self, st: &Shared) -> bool {
        st.connected && st.state.starts_with("Idle") && !st.stream.running && self.masch.halten.is_none()
    }

    /// Laser im Menüband: freigeben und kurzer Puls
    pub(super) fn band_laser(&mut self, ui: &mut Ui) {
        use crate::band::{gross, gruppe};
        let st = self.masch.sender.snapshot();
        let geht = self.puls_geht(&st);
        gruppe(ui, "Laser", |ui| {
            let f = self.masch.frei;
            let tip = if !st.connected { "Zuerst links mit der Maschine verbinden" } else if f { "Laser ist freigegeben. Noch einmal drücken sperrt ihn wieder." } else { "Freigeben, damit Testpuls und Dauerfeuer gehen. Erst, wenn der Deckel zu ist." };
            if gross(ui, Icon::Laser, if f { "Frei-\ngegeben" } else { "Laser\nfreigeben" }, tip, f, st.connected && !st.stream.running) {
                self.masch.frei = !f;
            }
            let t = format!("Laser kurz einschalten: {} % für {} ms, einstellbar rechts unter „Laser von Hand“", komma(self.masch.puls[0], 0), komma(self.masch.puls[1], 0));
            if gross(ui, Icon::Flame, "Test-\npuls", if f { &t } else { "Zuerst den Laser freigeben" }, false, geht && f) {
                self.puls_senden();
            }
        });
    }

    pub(super) fn spiegel_start(&mut self) {
        self.masch.spiegel = if self.masch.spiegel.is_some() { None } else { Some(0) };
    }

    /// Schritt für Schritt durch die Spiegel eines CO2-Lasers mit fester Röhre hinten
    fn spiegel_fenster(&mut self, ctx: &egui::Context, st: &Shared) {
        let Some(mut n) = self.masch.spiegel else { return };
        let g = self.g().clone();
        let (r, w, h) = (5.0f64, g.feld[0], g.feld[1]);
        let (l, re, v, hi) = (r.min(w / 2.0), (w - r).max(w / 2.0), r.min(h / 2.0), (h - r).max(h / 2.0));
        // Spiegel, Überschrift, Erklärung, Stellen zum Anfahren
        let s: [(usize, &str, &str, Vec<(&str, P)>); 4] = [
            (1, "Spiegel 1 (fest, hinten bei der Röhre)", "Kreppband vor die Öffnung von Spiegel 2 am Wagen kleben. Hinten einen Puls auslösen, dann vorne einen. Liegen die Punkte nicht übereinander, an Spiegel 1 drehen, bis der vordere Punkt den hinteren trifft. Neues Band nehmen und wiederholen.", vec![("Hinten", P::new(l, hi)), ("Vorne", P::new(l, v))]),
            (2, "Spiegel 2 (fährt mit dem Wagen)", "Kreppband jetzt auf die Öffnung am Laserkopf kleben. Links und rechts je einen Puls auslösen. An Spiegel 2 drehen, bis der rechte Punkt den linken trifft.", vec![("Links", P::new(l, h / 2.0)), ("Rechts", P::new(re, h / 2.0))]),
            (0, "Kontrolle in allen Ecken", "Kreppband auf die Öffnung am Kopf. In jeder Ecke einen Puls auslösen. Alle Punkte müssen auf derselben Stelle liegen und möglichst mittig in der Öffnung. Weicht nur vorne etwas ab, zurück zu Spiegel 1, weicht nur rechts etwas ab, zu Spiegel 2.", vec![("Hinten links", P::new(l, hi)), ("Hinten rechts", P::new(re, hi)), ("Vorne rechts", P::new(re, v)), ("Vorne links", P::new(l, v))]),
            (3, "Spiegel 3 (im Kopf)", "Der Strahl soll senkrecht durch die Linse gehen. Reststück unter den Kopf legen, einen Puls auslösen, das Stück auf gleicher Stelle etwa 1 cm höher oder tiefer legen und noch einen. Wandert der Punkt, an Spiegel 3 drehen.", vec![("Mitte", P::new(w / 2.0, h / 2.0))]),
        ];
        n = n.min(s.len() - 1);
        let (mut offen, mut hin, mut puls) = (true, None, false);
        let geht = self.puls_geht(st);
        egui::Window::new("Spiegel einstellen").id(Id::new("lg_spiegel")).open(&mut offen).collapsible(true).resizable(false).default_pos([400.0, 170.0]).show(ctx, |ui| {
            ui.set_width(440.0);
            let (spiegel, t, text, stellen) = &s[n];
            ui.label(RichText::new(format!("Schritt {} von {}", n + 1, s.len())).size(12.5).color(MUTED));
            ui.label(RichText::new(*t).size(17.0).strong().color(TXT));
            strahl_bild(ui, *spiegel);
            ui.label(*text);
            ui.add_space(6.0);
            if !st.connected {
                ui.label(RichText::new("Zuerst links mit der Maschine verbinden.").color(GELB));
            } else if !self.masch.referiert {
                ui.label(RichText::new("Zuerst die Referenzfahrt machen, damit Chiply die Stellen anfahren kann.").color(GELB));
            }
            ui.horizontal(|ui| {
                ui.label("Hinfahren:");
                for (n, q) in stellen {
                    if ui.add_enabled(geht && self.masch.referiert, egui::Button::new(*n).min_size(Vec2::new(0.0, 28.0))).clicked() {
                        hin = Some(*q);
                    }
                }
            });
            ui.add_space(4.0);
            zeile(ui, "Leistung", "So wenig, dass gerade ein Punkt zu sehen ist", dvk(&mut self.masch.puls[0]).speed(0.5).range(1.0..=g.grenze).suffix(" %").max_decimals(1));
            zeile(ui, "Dauer", "Länge des Pulses", dvk(&mut self.masch.puls[1]).speed(5.0).range(5.0..=5000.0).suffix(" ms").max_decimals(0));
            ui.horizontal(|ui| {
                ui.add_enabled(st.connected && !st.stream.running, egui::Checkbox::new(&mut self.masch.frei, "Deckel ist zu, Laser freigeben"));
                puls = knopf(ui, "Puls", geht && self.masch.frei).clicked();
            });
            ui.label(RichText::new("Nach jedem Puls ist der Laser wieder gesperrt. Zum Kleben und Drehen zusätzlich den Laser am Gerät ausschalten. Der Strahl ist unsichtbar: Schutzbrille für CO2-Laser (10 600 nm) tragen. Nicht in die Nähe der Röhre greifen, dort liegt Hochspannung an.").size(12.0).color(GELB));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(n > 0, egui::Button::new("Zurück")).clicked() {
                    n -= 1;
                }
                if n + 1 < s.len() {
                    if knopf(ui, "Weiter", true).clicked() {
                        n += 1;
                    }
                } else if knopf(ui, "Fertig", true).clicked() {
                    n = usize::MAX;
                }
            });
        });
        if let Some(q) = hin {
            self.masch.frei = false;
            self.hinfahren(q);
        }
        if puls {
            self.puls_senden();
            self.masch.frei = false;
        }
        if !offen || n == usize::MAX {
            self.masch.frei = false;
            self.masch.spiegel = None;
        } else {
            self.masch.spiegel = Some(n);
        }
    }

    fn eingriff(&mut self, ui: &mut Ui, st: &Shared) {
        // höchstens so weit hinauf, dass die Leistungsgrenze der Röhre nicht überschritten wird
        let max = self.masch.prog.as_ref().filter(|p| p.fertig.is_some()).map(|p| p.max);
        let grenze = self.g().grenze;
        for (n, i, c) in [("Tempo", 0usize, [0x92u8, 0x94, 0x90, 0x93, 0x91]), ("Leistung", 2, [0x9B, 0x9D, 0x99, 0x9C, 0x9A])] {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(60.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_width(60.0);
                    lab(ui, n, "")
                });
                let v = st.ov[i];
                for (k, t) in ["−10", "−1", "", "+1", "+10"].iter().enumerate() {
                    if k == 2 {
                        if ui.add(egui::Button::new(RichText::new(format!("{v} %")).strong()).min_size(Vec2::new(54.0, 24.0))).on_hover_text("Zurück auf 100 %").clicked() {
                            self.masch.sender.rt(c[2]);
                        }
                        continue;
                    }
                    let plus = [0u32, 0, 0, 1, 10][k];
                    let ok = i != 2 || plus == 0 || max.map_or(false, |m| m * (v + plus) as f64 / 100.0 <= grenze + 0.01);
                    if ui.add_enabled(ok, egui::Button::new(*t).min_size(Vec2::new(34.0, 24.0))).on_disabled_hover_text("Mehr erlaubt die Leistungsgrenze nicht").clicked() {
                        self.masch.sender.rt(c[k]);
                    }
                }
            });
        }
    }

    fn g_mitte(&mut self, ui: &mut Ui, st: &Shared) {
        let (resp, p) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let r = resp.rect;
        let g = self.g().clone();
        if !self.masch.ansicht.passt {
            let mut b = BBox::empty();
            b.add(P::new(0.0, 0.0));
            b.add(P::new(g.feld[0], g.feld[1]));
            self.masch.ansicht.einpassen(b, r, [24.0, 24.0, 24.0, 40.0]);
        }
        self.masch.ansicht.bedienen(ui, &resp, r);
        self.live_fenster(ui.ctx(), r);
        let a = self.masch.ansicht;
        bauraum(&p, r, &a, &g, self.kamera.draufsicht(&g));
        let w = st.wpos();
        let hier = P::new(w[0], w[1]);
        if let Some(pr) = &self.masch.prog {
            // am Kopf ausgerichtete Programme wandern mit, bis sie laufen
            let d = match pr.anker {
                Some(an) if self.masch.referiert && !st.stream.running => hier.sub(an),
                _ => P::new(0.0, 0.0),
            };
            let s: Vec<Shape> = pr.wege.iter().map(|(x, y, _)| Shape::line_segment([a.pos(r, x.add(d)), a.pos(r, y.add(d))], Stroke::new(1.3f32, ROT.gamma_multiply(0.8)))).collect();
            p.extend(s);
            if let Some(e) = pr.fertig.as_ref().and_then(|f| f.job.rahmen_ecken(g.feld)) {
                p.add(Shape::closed_line(e.iter().map(|q| a.pos(r, q.add(d))).collect(), Stroke::new(1.0f32, MUTED)));
            } else if let Some(b) = pr.rahmen {
                p.rect_stroke(egui::Rect::from_two_pos(a.pos(r, b.min.add(d)), a.pos(r, b.max.add(d))), 0.0, Stroke::new(1.0f32, MUTED), StrokeKind::Outside);
            }
        }
        if st.connected && self.masch.referiert {
            kopf(&p, a.pos(r, hier), st.rpm > 0.0 && st.state.starts_with("Run"));
        }
        if self.masch.zielen {
            if let Some(m) = resp.hover_pos() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                let q = a.feld(r, m);
                p.text(m + Vec2::new(14.0, -14.0), Align2::LEFT_BOTTOM, format!("X {}  Y {}", komma(q.x, 1), komma(q.y, 1)), FontId::proportional(12.5), TXT);
                if resp.clicked() && st.connected && st.state.starts_with("Idle") && !st.stream.running {
                    self.hinfahren(q);
                }
            }
        }
    }

    fn g_unten(&mut self, ui: &mut Ui, st: &Shared) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            titel(ui, "G-Code");
            let r = ui.add(egui::TextEdit::singleline(&mut self.masch.eingabe).hint_text("Befehl eingeben, zum Beispiel G0 X100 Y50").desired_width(330.0).font(egui::TextStyle::Monospace));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if r.has_focus() {
                let (h, n) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
                let m = &mut self.masch;
                if h && m.verlauf_i > 0 {
                    m.verlauf_i -= 1;
                    m.eingabe = m.verlauf[m.verlauf_i].clone();
                }
                if n && m.verlauf_i < m.verlauf.len() {
                    m.verlauf_i += 1;
                    m.eingabe = m.verlauf.get(m.verlauf_i).cloned().unwrap_or_default();
                }
            }
            let bereit = st.connected && !st.stream.running;
            if (ui.add_enabled(bereit, egui::Button::new("Senden")).clicked() || enter && bereit) && !self.masch.eingabe.trim().is_empty() {
                let b = self.masch.eingabe.trim().to_string();
                self.senden(&b);
                self.masch.verlauf.retain(|v| *v != b);
                self.masch.verlauf.push(b);
                self.masch.verlauf_i = self.masch.verlauf.len();
                self.masch.eingabe.clear();
                r.request_focus();
            }
            ui.separator();
            for t in self.g().tasten.clone() {
                if ui.add_enabled(bereit, egui::Button::new(&t.name)).on_hover_text(&t.befehle).clicked() {
                    self.senden(&t.befehle);
                }
            }
            if ui.button("Knöpfe…").on_hover_text("Eigene Knöpfe anlegen und ändern").clicked() {
                self.masch.tasten_offen = !self.masch.tasten_offen;
            }
        });
        egui::ScrollArea::vertical().id_salt("lg_kons").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            for l in &st.console {
                let c = if l.starts_with('!') || l.contains("error") || l.contains("ALARM") { ROT } else if l.starts_with('>') { BLAU } else { MUTED };
                ui.label(RichText::new(l).monospace().size(12.0).color(c));
            }
        });
    }

    /// Befehle von Hand: eine oder mehrere Zeilen
    fn senden(&mut self, b: &str) {
        for l in b.lines().flat_map(|l| l.split('|')).map(str::trim).filter(|l| !l.is_empty()) {
            match l {
                "?" | "!" | "~" => self.masch.sender.rt(l.as_bytes()[0]),
                _ => {
                    // eigene Nullpunkte oder Fahrten ändern die Zuordnung nicht, außer G10/G92/G53–G59
                    let c = clean_line(l);
                    if ["G10", "G92", "G55", "G56", "G57", "G58", "G59"].iter().any(|x| c.contains(x)) || c.starts_with("$RST") {
                        self.masch.referiert = false;
                    }
                    if c.starts_with('$') && c.contains('=') && !c.starts_with("$J") {
                        // geänderte Werte wieder lesen
                        if let Ok(mut s) = self.masch.sender.shared.lock() {
                            s.werte.clear();
                        }
                        self.masch.gelesen = Some(Instant::now() + Duration::from_millis(400));
                    }
                    self.masch.sender.line(l);
                }
            }
        }
    }

    fn g_fragen(&mut self, ctx: &egui::Context, st: &Shared) {
        let mut zu = false;
        let mut start = false;
        let mut schreiben: Option<Vec<(u32, String, String)>> = None;
        match &self.masch.frage {
            Some(Frage::Start) => {
                egui::Window::new("Lasern starten?").id(Id::new("lg_start")).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, -40.0]).order(egui::Order::Foreground).show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(RichText::new(self.masch.prog.as_ref().map_or("", |p| p.name.as_str())).size(15.0).strong());
                    for t in ["Kühlwasser läuft, Absaugung ist an", "Deckel ist zu, niemand schaut ohne Schutz hinein", "Du bleibst dabei, bis der Laser fertig ist, und ein Löschmittel ist griffbereit"] {
                        ui.label(format!("• {t}"));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        start = knopf(ui, "Jetzt lasern", true).clicked();
                        zu = ui.button("Abbrechen").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                    });
                });
            }
            Some(Frage::Schreiben(l)) => {
                egui::Window::new("Ins Board schreiben?").id(Id::new("lg_schr")).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, -40.0]).order(egui::Order::Foreground).show(ctx, |ui| {
                    ui.set_width(440.0);
                    egui::Grid::new("lg_sg").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                        for (n, a, b) in l {
                            ui.label(format!("${n}"));
                            ui.label(board::name(*n));
                            ui.label(RichText::new(a).color(MUTED));
                            ui.label(RichText::new(format!("neu: {b}")).strong());
                            ui.end_row();
                        }
                    });
                    ui.label(RichText::new("Die jetzigen Werte werden vorher gesichert.").size(12.0).color(MUTED));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if knopf(ui, "Schreiben", st.connected && !st.stream.running).clicked() {
                            schreiben = Some(l.clone());
                        }
                        zu = ui.button("Abbrechen").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                    });
                });
            }
            None => {}
        }
        if start {
            self.masch.frage = None;
            match self.start_hindernis(st) {
                Some(h) => self.meldung = Some((false, h)),
                None => self.starten(st, false),
            }
        }
        if let Some(l) = schreiben {
            self.masch.frage = None;
            match self.board_sichern(st) {
                Ok(_) => {
                    for (n, _, v) in &l {
                        self.senden(&format!("${n}={v}"));
                    }
                    self.masch.aendern.clear();
                    self.meldung = Some((true, format!("{} {} ins Board geschrieben", l.len(), if l.len() == 1 { "Wert" } else { "Werte" })));
                }
                Err(e) => self.meldung = Some((false, format!("Die Sicherung ist fehlgeschlagen, es wurde nichts geändert: {e}"))),
            }
        }
        if zu {
            self.masch.frage = None;
        }
        if self.masch.tasten_offen {
            let mut offen = true;
            let i = self.daten.aktiv;
            egui::Window::new("Eigene Knöpfe").id(Id::new("lg_tasten")).open(&mut offen).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new("Mehrere Befehle mit | trennen, zum Beispiel: G0 X0 Y0 | M8").color(MUTED));
                let mut weg = None;
                for (k, t) in self.daten.geraete[i].tasten.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut t.name).hint_text("Name").desired_width(130.0));
                        ui.add(egui::TextEdit::singleline(&mut t.befehle).hint_text("G-Code").desired_width(310.0).font(egui::TextStyle::Monospace));
                        if ui.button("×").clicked() {
                            weg = Some(k);
                        }
                    });
                }
                if let Some(k) = weg {
                    self.daten.geraete[i].tasten.remove(k);
                }
                if ui.button("+ Knopf").clicked() {
                    self.daten.geraete[i].tasten.push(Taste { name: "Neu".into(), befehle: String::new() });
                }
            });
            self.masch.tasten_offen = offen;
        }
    }

    fn board_sichern(&self, st: &Shared) -> Result<PathBuf, String> {
        let d = crate::app::config_path().ok_or("kein Einstellungsordner")?.join("Laser-Board");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let (y, mo, t, h, mi, s) = crate::backup::civil(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
        let p = d.join(format!("Board_{y:04}-{mo:02}-{t:02}_{h:02}{mi:02}{s:02}.txt"));
        std::fs::write(&p, board::sichern(&st.werte)).map_err(|e| e.to_string())?;
        Ok(p)
    }

    fn fokus_fenster(&mut self, ctx: &egui::Context) {
        let Some((mut f, mut beste, fein)) = self.masch.fokus.take() else { return };
        let (mut offen, mut los, mut nehmen, mut feiner) = (true, false, false, false);
        let g = self.g().clone();
        let laeuft = self.masch.sender.snapshot().stream.running;
        egui::Window::new("Brennpunkt-Test").id(Id::new("lg_fokus")).open(&mut offen).collapsible(true).resizable(false).default_pos([360.0, 130.0]).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(if g.tisch { "Lasert nummerierte Linien, jede bei einer anderen Tischhöhe. Leg dafür dünnen Karton oder Papier auf den Tisch." } else { "Lasert nummerierte Linien. Nach jeder hält das Programm an: Tisch um den Schritt verstellen, dann „Weiter“ drücken." });
            ui.add_space(4.0);
            let mut n = f.n as f64;
            zeile(ui, "Anzahl Linien", "", dvk(&mut n).speed(0.2).range(3.0..=40.0).max_decimals(0));
            f.n = n.round() as usize;
            if g.tisch {
                zeile(ui, "Erste Höhe Z", "", dvk(&mut f.von).speed(0.1).range(-500.0..=500.0).suffix(" mm").max_decimals(2));
            }
            zeile(ui, "Schritt", "Höhenunterschied von Linie zu Linie. Grob 1 mm, fein 0,1 mm.", dvk(&mut f.schritt).speed(0.05).range(-10.0..=10.0).suffix(" mm").max_decimals(2));
            zeile(ui, "Leistung", "So wenig, dass die Linie gerade gut zu sehen ist", dvk(&mut f.w.leistung).speed(0.5).range(1.0..=g.grenze).suffix(" %").max_decimals(1));
            zeile(ui, "Tempo", "", dvk(&mut f.w.tempo).speed(0.5).range(1.0..=200.0).suffix(" mm/s").max_decimals(1));
            los = knopf(ui, "Test an Maschine", !laeuft).clicked();
            ui.add_space(8.0);
            ui.label("Danach: Welche Linie ist am dünnsten und schärfsten?");
            let mut b = beste as f64;
            zeile(ui, "Beste Linie", "Nummer neben der Linie, jede fünfte ist etwas länger", dvk(&mut b).speed(0.1).range(0.0..=f.n as f64).max_decimals(0));
            beste = b.round() as usize;
            if beste > 0 {
                ui.horizontal(|ui| {
                    if g.tisch {
                        if f.schritt.abs() > 0.15 {
                            feiner = knopf(ui, "Fein nachtesten", true).on_hover_text("Noch einmal mit 0,1 mm Schritten rund um diese Linie").clicked();
                        }
                        nehmen = ui.button("Als Brennpunkt speichern").clicked();
                    } else {
                        let z = ((beste - 1) as f64 * f.schritt * 100.0).round() / 100.0;
                        ui.label(RichText::new(format!("Der Brennpunkt liegt {} mm vom Anfang des Tests entfernt.", komma(z, 2))).strong().color(TXT));
                    }
                });
                if g.tisch {
                    ui.label(RichText::new(format!("Linie {beste}: Z {} mm", komma(f.hoehe(beste), 2))).color(MUTED));
                }
            }
        });
        if feiner {
            f = f.fein(beste);
            beste = 0;
        }
        if nehmen {
            let z = f.hoehe(beste);
            // gemessen auf dünnem Papier: gilt als Tischfläche
            let d = self.g_mut();
            d.fokus = (z * 1000.0).round() / 1000.0;
            d.fokus_da = true;
            self.meldung = Some((true, format!("Brennpunkt gespeichert: Z {} mm. Der Tisch stellt sich ab jetzt nach der Materialstärke ein.", komma(z, 2))));
            return;
        }
        if los {
            let j = f.job(&g);
            self.pruefjob(if fein { "Brennpunkt-Test fein" } else { "Brennpunkt-Test" }, j);
        }
        if offen {
            let fein = f.schritt.abs() <= 0.15;
            self.masch.fokus = Some((f, beste, fein));
        }
    }

    // ------------------------------------------------------------ Geräteeinstellungen

    pub fn einstellungen(&mut self, ui: &mut Ui) {
        let st = self.masch.sender.snapshot();
        let karte_ = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui)| {
            crate::shell::card(ui, |ui| f(ui));
            ui.add_space(12.0);
        };
        karte_(ui, &mut |ui| {
            titel(ui, "Laser");
            ui.label(RichText::new("Für jeden Laser ein eigenes Profil. Alles wird sofort gespeichert.").size(12.5).color(MUTED));
            ui.horizontal(|ui| {
                let i = self.daten.aktiv;
                egui::ComboBox::from_id_salt("le_prof").selected_text(self.daten.geraete[i].name.clone()).width(200.0).show_ui(ui, |ui| {
                    for (k, n) in self.daten.geraete.iter().map(|g| g.name.clone()).enumerate().collect::<Vec<_>>() {
                        if ui.add_enabled(!st.connected || k == i, egui::Button::selectable(k == i, n)).clicked() {
                            self.daten.aktiv = k;
                        }
                    }
                });
                if ui.add_enabled(!st.connected, egui::Button::new("+ Kopie anlegen")).clicked() {
                    let mut g = self.g().clone();
                    g.name = format!("{} 2", g.name);
                    self.daten.geraete.push(g);
                    self.daten.aktiv = self.daten.geraete.len() - 1;
                }
                if ui.add_enabled(self.daten.geraete.len() > 1 && !st.connected, egui::Button::new("Löschen")).clicked() {
                    self.daten.geraete.remove(i);
                    self.daten.aktiv = i.saturating_sub(1);
                }
                ui.label("Name");
                let i = self.daten.aktiv;
                ui.add(egui::TextEdit::singleline(&mut self.daten.geraete[i].name).desired_width(160.0));
            });
        });
        karte_(ui, &mut |ui| {
            let g = self.g_mut();
            titel(ui, "Maschine");
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    zeile(ui, "Bauraum X", "So weit kann der Kopf nach links und rechts wirklich fahren", dvk(&mut g.feld[0]).speed(1.0).range(10.0..=5000.0).suffix(" mm").max_decimals(1));
                    zeile(ui, "Bauraum Y", "So weit kann der Kopf nach vorne und hinten wirklich fahren", dvk(&mut g.feld[1]).speed(1.0).range(10.0..=5000.0).suffix(" mm").max_decimals(1));
                    ui.checkbox(&mut g.endschalter, "Endschalter vorhanden (Referenzfahrt)");
                    if g.endschalter {
                        ui.horizontal(|ui| {
                            lab(ui, "Endschalter sitzen", "Ecke, in die der Kopf bei der Referenzfahrt fährt, von vorne gesehen");
                            egui::ComboBox::from_id_salt("le_ecke").selected_text(g.ecke.name()).show_ui(ui, |ui| {
                                for e in Ecke::ALLE {
                                    ui.selectable_value(&mut g.ecke, e, e.name());
                                }
                            });
                        });
                        zeile(ui, "Rückzug", "So weit fährt das Board nach dem Endschalter zurück ($27)", dvk(&mut g.rueckzug).speed(0.1).range(0.0..=50.0).suffix(" mm").max_decimals(2));
                    }
                    ui.checkbox(&mut g.parken, "Nach dem Programm parken bei");
                    if g.parken {
                        ui.horizontal(|ui| {
                            let f = g.feld;
                            lab(ui, "X", "");
                            fld(ui, dvk(&mut g.park[0]).speed(1.0).range(0.0..=f[0]).suffix(" mm").max_decimals(1), false, "");
                            lab(ui, "Y", "");
                            fld(ui, dvk(&mut g.park[1]).speed(1.0).range(0.0..=f[1]).suffix(" mm").max_decimals(1), false, "");
                        });
                    }
                });
                ui.vertical(|ui| {
                    egui::Grid::new("le_v").num_columns(3).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("");
                        lab(ui, "höchstens", "");
                        lab(ui, "Beschleunigung", "");
                        ui.end_row();
                        for (i, n) in ["X", "Y", "Tisch"].iter().enumerate() {
                            if i == 2 && !g.tisch {
                                continue;
                            }
                            ui.label(*n);
                            fld(ui, dvk(&mut g.v_max[i]).speed(1.0).range(0.05..=5000.0).suffix(" mm/s").max_decimals(1), false, "");
                            fld(ui, dvk(&mut g.a_max[i]).speed(10.0).range(1.0..=100000.0).suffix(" mm/s²").max_decimals(0), false, "");
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    lab(ui, "Stufen der Verfahrpfeile (mm/s)", "Von innen nach außen");
                    ui.horizontal(|ui| {
                        for v in &mut g.stufen {
                            ui.add_sized([62.0, 24.0], dvk(v).speed(0.5).range(0.05..=2000.0).max_decimals(1));
                        }
                    });
                    if g.tisch {
                        ui.horizontal(|ui| {
                            lab(ui, "Tisch", "");
                            for v in &mut g.stufen_z {
                                ui.add_sized([62.0, 24.0], dvk(v).speed(0.1).range(0.01..=100.0).max_decimals(2));
                            }
                        });
                    }
                });
            });
        });
        karte_(ui, &mut |ui| {
            let g = self.g_mut();
            titel(ui, "Laser und Gravur");
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    zeile(ui, "Leistungsgrenze", "Mehr gibt Chiply nie aus. 80 % schonen eine K40-Röhre deutlich.", dvk(&mut g.grenze).speed(0.5).range(1.0..=100.0).suffix(" %").max_decimals(0));
                    zeile(ui, "Zündschwelle", "Darunter leuchtet die Röhre nicht. Graustufen beginnen hier.", dvk(&mut g.zuend).speed(0.5).range(0.0..=60.0).suffix(" %").max_decimals(1));
                    zeile(ui, "S-Wert für 100 %", "Wie $30 am Board, meist 1000", dvk(&mut g.s_max).speed(1.0).range(1.0..=100000.0).max_decimals(0));
                });
                ui.vertical(|ui| {
                    ui.checkbox(&mut g.beide, "Gravieren in beide Richtungen").on_hover_text("Doppelt so schnell. Sind Kanten ausgefranst, den Versatz unten anpassen.");
                    zeile(ui, "Versatz zurück", "Verschiebt jede zweite Zeile, wenn hin und zurück nicht genau übereinander liegen", dvk(&mut g.versatz).speed(0.01).range(-5.0..=5.0).suffix(" mm").max_decimals(3));
                    ui.checkbox(&mut g.luft, "Druckluft beim Schneiden schalten (M8)");
                    ui.checkbox(&mut g.wache, "Wächter für Kühlwasser oder Deckel angeschlossen").on_hover_text("Schalter am Tür-Eingang des Boards. Das Board hält dann selbst an, und Chiply startet nicht, solange eine Störung anliegt.");
                });
            });
        });
        karte_(ui, &mut |ui| {
            let g = self.g_mut();
            titel(ui, "Tisch und Brennpunkt");
            ui.checkbox(&mut g.tisch, "Tisch mit Motor an der Z-Achse");
            if g.tisch {
                zeile(ui, "Hub", "", dvk(&mut g.hub).speed(0.5).range(0.0..=1000.0).suffix(" mm").max_decimals(1));
                ui.checkbox(&mut g.z_unten, "Z wird größer, wenn der Tisch nach unten fährt");
                ui.checkbox(&mut g.fokus_mitte, "Beim Schneiden auf die Mitte des Materials scharf stellen");
                ui.checkbox(&mut g.fokus_da, "Tischhöhe nach der Materialstärke einstellen").on_hover_text("Braucht den eingemessenen Brennpunkt (Maschine › Brennpunkt-Test)");
                if g.fokus_da {
                    zeile(ui, "Brennpunkt bei Z", "Tischhöhe, bei der die Tischfläche selbst scharf ist", dvk(&mut g.fokus).speed(0.05).range(-1000.0..=1000.0).suffix(" mm").max_decimals(3));
                }
            }
        });
        karte_(ui, &mut |ui| {
            titel(ui, "Webcam");
            ui.label(RichText::new("Zeigt den Bauraum entzerrt von oben, damit du Teile auf dem Material ausrichten kannst.").size(12.5).color(MUTED));
            self.kamera_ein(ui);
        });
        karte_(ui, &mut |ui| self.board_ein(ui, &st));
        self.g_fragen(&ui.ctx().clone(), &st);
    }

    fn board_ein(&mut self, ui: &mut Ui, st: &Shared) {
        titel(ui, "Board");
        ui.horizontal(|ui| {
            let g = self.g_mut();
            lab(ui, "Übertragung", "Baud, bei GRBL meist 115200");
            egui::ComboBox::from_id_salt("le_baud").selected_text(g.baud.to_string()).show_ui(ui, |ui| {
                for b in [115200u32, 230400, 250000, 460800, 921600] {
                    ui.selectable_value(&mut g.baud, b, b.to_string());
                }
            });
            lab(ui, "Puffer", "Empfangspuffer in Byte, bei GRBL 127");
            ui.add(egui::DragValue::new(&mut g.puffer).range(64..=16384));
        });
        if !st.connected {
            ui.label(RichText::new("Verbinde das Board im Laser-Bereich unter „Maschine“, dann stehen hier seine Einstellungen.").color(MUTED));
            return;
        }
        if st.werte.is_empty() {
            ui.label(RichText::new("Einstellungen werden gelesen …").color(MUTED));
            return;
        }
        let ruhig = !st.stream.running && (st.state.starts_with("Idle") || st.state.starts_with("Alarm"));
        ui.horizontal_wrapped(|ui| {
            if knopf(ui, "Werte vom Board ins Profil", true).on_hover_text("Übernimmt Bauraum, Geschwindigkeiten, Beschleunigung, S-Wert und Endschalter-Ecke").clicked() {
                let w = st.werte.clone();
                board::ins_profil(&w, self.g_mut());
                self.masch.ansicht.passt = false;
                self.ansicht.passt = false;
                self.meldung = Some((true, "Werte übernommen. Miss den Bauraum trotzdem einmal nach, der Eintrag am Board stimmt oft nicht.".into()));
            }
            let a = board::abweichung(&st.werte, self.g());
            if ui.add_enabled(!a.is_empty() && ruhig, egui::Button::new(format!("Profil ins Board schreiben ({})", a.len()))).clicked() {
                self.masch.frage = Some(Frage::Schreiben(a));
            }
            if ui.button("Sichern…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Board-Einstellungen", &["txt"]).set_file_name(format!("Board {}.txt", self.g().name)).save_file() {
                    self.meldung = Some(match std::fs::write(&p, board::sichern(&st.werte)) {
                        Ok(()) => (true, format!("Gesichert: {}", p.display())),
                        Err(e) => (false, e.to_string()),
                    });
                }
            }
            if ui.add_enabled(ruhig, egui::Button::new("Wiederherstellen…")).clicked() {
                let d = crate::app::config_path().map(|p| p.join("Laser-Board")).filter(|p| p.is_dir());
                let mut f = rfd::FileDialog::new().add_filter("Board-Einstellungen", &["txt"]);
                if let Some(d) = d {
                    f = f.set_directory(d);
                }
                if let Some(t) = f.pick_file().and_then(|p| std::fs::read_to_string(p).ok()) {
                    let l: Vec<(u32, String, String)> = board::lesen(&t).into_iter().filter_map(|(n, v)| {
                        let a = st.werte.get(&n)?.clone();
                        (a.parse::<f64>().ok() != v.parse::<f64>().ok()).then_some((n, a, v))
                    }).collect();
                    if l.is_empty() {
                        self.meldung = Some((true, "Am Board steht schon alles so wie in der Sicherung.".into()));
                    } else {
                        self.masch.frage = Some(Frage::Schreiben(l));
                    }
                }
            }
        });
        ui.add_space(6.0);
        egui::CollapsingHeader::new("Schritte je mm kalibrieren").show(ui, |ui| {
            ui.label(RichText::new("Kopf eine Strecke fahren lassen, nachmessen, gemessenen Wert eintragen.").color(MUTED));
            ui.horizontal(|ui| {
                for (i, n) in ["X", "Y", "Tisch"].iter().enumerate() {
                    if uikit::umschalter(ui, n, self.masch.kal_achse == i).clicked() {
                        self.masch.kal_achse = i;
                        self.masch.kal = if i == 2 { [10.0, 0.0] } else { [100.0, 0.0] };
                    }
                }
            });
            zeile(ui, "Strecke", "", dvk(&mut self.masch.kal[0]).speed(1.0).range(-1000.0..=1000.0).suffix(" mm").max_decimals(1));
            let i = self.masch.kal_achse;
            if ui.add_enabled(st.state.starts_with("Idle") && !st.stream.running, egui::Button::new("Strecke fahren")).on_hover_text("Fährt ohne Laser. Vorher Platz machen, eine negative Strecke fährt zurück.").clicked() {
                let g = self.g().clone();
                let (a, v) = (["X", "Y", "Z"][i], if i == 2 { g.v_max[2] * 0.5 } else { eilt(&g).min(50.0) });
                self.masch.sender.line(&format!("$J=G91G21{a}{:.3}F{:.0}", self.masch.kal[0], v * 60.0));
            }
            zeile(ui, "Gemessen", "", dvk(&mut self.masch.kal[1]).speed(0.05).range(0.0..=1000.0).suffix(" mm").max_decimals(2));
            let alt = board::wert(&st.werte, 100 + i as u32).unwrap_or(0.0);
            if self.masch.kal[1] > 0.0 {
                match board::kalibriert(alt, self.masch.kal[0].abs(), self.masch.kal[1]) {
                    Some(n) => {
                        ui.label(format!("Bisher {} Schritte je mm, neu {}", komma(alt, 3), komma(n, 3)));
                        if ui.add_enabled(ruhig, egui::Button::new("Ins Board schreiben…")).clicked() {
                            self.masch.frage = Some(Frage::Schreiben(vec![(100 + i as u32, alt.to_string(), n.to_string())]));
                        }
                    }
                    None => {
                        ui.label(RichText::new("Das weicht zu stark ab. Bitte Strecke und Messwert prüfen.").color(GELB));
                    }
                }
            }
        });
        egui::CollapsingHeader::new("Alle Einstellungen des Boards").show(ui, |ui| {
            egui::Grid::new("le_alle").num_columns(3).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                for (n, v) in &st.werte {
                    ui.label(RichText::new(format!("${n}")).monospace());
                    ui.label(board::name(*n));
                    let mut t = self.masch.aendern.get(n).cloned().unwrap_or_else(|| v.clone());
                    let c = if t != *v { GELB } else { TXT };
                    if ui.add(egui::TextEdit::singleline(&mut t).desired_width(90.0).text_color(c)).changed() {
                        if t == *v {
                            self.masch.aendern.remove(n);
                        } else {
                            self.masch.aendern.insert(*n, t.replace(',', "."));
                        }
                    }
                    ui.end_row();
                }
            });
            let l: Vec<(u32, String, String)> = self.masch.aendern.iter().filter(|(_, v)| v.trim().parse::<f64>().is_ok()).filter_map(|(n, v)| Some((*n, st.werte.get(n)?.clone(), v.trim().to_string()))).collect();
            if ui.add_enabled(!l.is_empty() && ruhig, egui::Button::new(format!("Geänderte Werte schreiben ({})", l.len()))).clicked() {
                self.masch.frage = Some(Frage::Schreiben(l));
            }
        });
    }
}

const JOG_TASTEN: [(Key, usize, f64); 6] = [(Key::ArrowLeft, 0, -1.0), (Key::ArrowRight, 0, 1.0), (Key::ArrowUp, 1, 1.0), (Key::ArrowDown, 1, -1.0), (Key::PageUp, 2, 1.0), (Key::PageDown, 2, -1.0)];
