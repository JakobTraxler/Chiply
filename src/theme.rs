//! Hell/Dunkel-Ansicht.
//!
//! Das Programm ist für dunklen Hintergrund gestaltet. Im hellen Modus werden am Ende jedes Bildes
//! alle gezeichneten Farben zentral umgerechnet: Grautöne tauschen hell und dunkel (Flächen hell,
//! Schrift dunkel), dunkle Farbflächen werden hell und blass, kräftige Farben etwas dunkler, damit
//! sie auf hellem Grund lesbar bleiben. Der Farbton bleibt dabei erhalten.

use egui::epaint::{ColorMode, Shape};
use egui::layers::ShapeIdx;
use egui::{Color32, Context, LayerId, Rect, TextureId};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

static LIGHT: AtomicBool = AtomicBool::new(false);
/// 0 = Dunkel, 1 = Hell, 2 = wie das System
static MODE: AtomicU32 = AtomicU32::new(0);
/// Akzentfarbe 0xRRGGBB
static ACCENT: AtomicU32 = AtomicU32::new(0x0A84FF);
/// Größe der Abrundung von Knöpfen und Feldern in px
static ROUND: AtomicU32 = AtomicU32::new(8);
/// Schriftgröße in Prozent
static SCALE: AtomicU32 = AtomicU32::new(100);

static PROTECT: Mutex<Vec<Rect>> = Mutex::new(Vec::new());
/// Zeichenbereiche (genau dieses Clip-Rechteck), deren Farben fest bleiben
static FIXED: Mutex<Vec<Rect>> = Mutex::new(Vec::new());

/// Farbschemata zur Auswahl (Name, Farbe)
pub const SCHEMES: [(&str, u32); 9] = [
    ("Blau", 0x0A84FF),
    ("Türkis", 0x14B8A6),
    ("Grün", 0x22C55E),
    ("Orange", 0xFF8A1F),
    ("Rot", 0xEF4444),
    ("Pink", 0xEC4899),
    ("Violett", 0x8B5CF6),
    ("Indigo", 0x6366F1),
    ("Graphit", 0x64748B),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Dunkel,
    Hell,
    System,
}

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

pub fn mode() -> ThemeMode {
    match MODE.load(Ordering::Relaxed) {
        1 => ThemeMode::Hell,
        2 => ThemeMode::System,
        _ => ThemeMode::Dunkel,
    }
}

pub fn accent() -> Color32 {
    let v = ACCENT.load(Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Akzentfarbe als blasse Fläche (für ausgewählte Einträge)
pub fn accent_soft() -> Color32 {
    let a = accent();
    Color32::from_rgb(a.r() / 3 + 10, a.g() / 3 + 12, a.b() / 3 + 16)
}

pub fn rounding() -> f32 {
    ROUND.load(Ordering::Relaxed) as f32
}

pub fn font_scale() -> f32 {
    SCALE.load(Ordering::Relaxed) as f32 / 100.0
}

pub fn set_mode(m: ThemeMode) {
    MODE.store(
        match m {
            ThemeMode::Dunkel => 0,
            ThemeMode::Hell => 1,
            ThemeMode::System => 2,
        },
        Ordering::Relaxed,
    );
    if m != ThemeMode::System {
        LIGHT.store(m == ThemeMode::Hell, Ordering::Relaxed);
    }
    save();
}

/// Umschalten und für den nächsten Start merken
pub fn set_light(v: bool) {
    set_mode(if v { ThemeMode::Hell } else { ThemeMode::Dunkel });
}

pub fn set_accent(c: Color32) {
    ACCENT.store(((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32, Ordering::Relaxed);
    save();
}

pub fn set_rounding(r: f32) {
    ROUND.store(r.clamp(0.0, 16.0).round() as u32, Ordering::Relaxed);
    save();
}

pub fn set_font_scale(f: f32) {
    SCALE.store((f.clamp(0.8, 1.4) * 100.0).round() as u32, Ordering::Relaxed);
    save();
}

fn save() {
    if let Some(p) = cfg_file() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let m = match mode() {
            ThemeMode::Dunkel => "dunkel",
            ThemeMode::Hell => "hell",
            ThemeMode::System => "system",
        };
        let txt = format!("{}\nakzent={:06X}\nrundung={}\nschrift={}\n", m, ACCENT.load(Ordering::Relaxed), ROUND.load(Ordering::Relaxed), SCALE.load(Ordering::Relaxed));
        let _ = std::fs::write(p, txt);
    }
}

/// Gespeicherte Einstellung laden (Testbetrieb: SPANCAM_HELL=1, SPANCAM_AKZENT=RRGGBB)
pub fn load() {
    let txt = cfg_file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut m = 0;
    for line in txt.lines() {
        let l = line.trim();
        match l {
            "hell" => m = 1,
            "system" => m = 2,
            "dunkel" => m = 0,
            _ => {}
        }
        if let Some(v) = l.strip_prefix("akzent=").and_then(|v| u32::from_str_radix(v.trim(), 16).ok()) {
            ACCENT.store(v & 0xFFFFFF, Ordering::Relaxed);
        }
        if let Some(v) = l.strip_prefix("rundung=").and_then(|v| v.trim().parse::<u32>().ok()) {
            ROUND.store(v.min(16), Ordering::Relaxed);
        }
        if let Some(v) = l.strip_prefix("schrift=").and_then(|v| v.trim().parse::<u32>().ok()) {
            SCALE.store(v.clamp(80, 140), Ordering::Relaxed);
        }
    }
    if let Ok(v) = std::env::var("SPANCAM_HELL") {
        m = if v == "1" { 1 } else { 0 };
    }
    if let Some(v) = std::env::var("SPANCAM_AKZENT").ok().and_then(|v| u32::from_str_radix(&v, 16).ok()) {
        ACCENT.store(v, Ordering::Relaxed);
    }
    MODE.store(m, Ordering::Relaxed);
    LIGHT.store(m == 1, Ordering::Relaxed);
}

/// Zu Bildbeginn: „wie System“ auflösen und den Stil (Abrundung, Akzent, Schrift) setzen
pub fn begin_frame(ctx: &Context) {
    PROTECT.lock().map(|mut v| v.clear()).ok();
    FIXED.lock().map(|mut v| v.clear()).ok();
    if mode() == ThemeMode::System {
        LIGHT.store(ctx.system_theme() == Some(egui::Theme::Light), Ordering::Relaxed);
    }
    let r = rounding();
    let acc = accent();
    let scale = font_scale();
    let need = ctx.style().visuals.widgets.inactive.corner_radius.nw as f32 != r || ctx.style().visuals.selection.stroke.color != acc || (ctx.zoom_factor() - scale).abs() > 0.001;
    if need {
        ctx.set_zoom_factor(scale);
        ctx.all_styles_mut(|st| {
            let cr = egui::CornerRadius::same(r as u8);
            let w = &mut st.visuals.widgets;
            for ws in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                ws.corner_radius = cr;
            }
            st.visuals.window_corner_radius = egui::CornerRadius::same((r + 4.0) as u8);
            st.visuals.menu_corner_radius = egui::CornerRadius::same((r + 2.0) as u8);
            // dunkel genug, dass der helle Modus daraus eine blasse Fläche macht
            let k = 0.38;
            st.visuals.selection.bg_fill = Color32::from_rgb((acc.r() as f32 * k) as u8, (acc.g() as f32 * k) as u8, (acc.b() as f32 * k) as u8);
            st.visuals.selection.stroke.color = acc;
            // Fenster und Menüs wie die Karten, Knöpfe und Felder einheitlich
            let (card, line, field) = (Color32::from_rgb(35, 39, 47), Color32::from_rgb(48, 53, 63), Color32::from_rgb(47, 52, 62));
            st.visuals.window_fill = card;
            st.visuals.window_stroke = egui::Stroke::new(1.0f32, line);
            let w = &mut st.visuals.widgets;
            w.inactive.weak_bg_fill = field;
            w.inactive.bg_fill = field;
            st.visuals.hyperlink_color = acc;
            st.spacing.button_padding = egui::vec2(8.0, 4.0);
            st.spacing.item_spacing = egui::vec2(8.0, 5.0);
        });
    }
}

/// Bereich, der auch im hellen Modus dunkel bleibt (z. B. die Simulation)
pub fn protect(r: Rect) {
    if let Ok(mut v) = PROTECT.lock() {
        v.push(r);
    }
}

/// Nur Formen mit genau diesem Clip-Rechteck behalten ihre Farben (z. B. Stahl und Werkstück in der hellen Zeichnung)
pub fn protect_clip(r: Rect) {
    if let Ok(mut v) = FIXED.lock() {
        v.push(r);
    }
}

fn cfg_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("SpanCAM").join("ansicht.txt"))
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let i = h.floor();
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i as i32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

/// Farbe für den hellen Modus umrechnen
/// Flächen des Programmrahmens mit festen hellen Farben (Karten heller als der Seitengrund)
/// Schrift auf Akzentflächen: bleibt auch im hellen Modus weiß
pub const ON_ACCENT: Color32 = Color32::from_rgb(255, 255, 254);

const SURFACES: [([u8; 3], [u8; 3]); 11] = [
    ([38, 43, 52], [236, 239, 244]),  // Hintergrund der 3D-Ansicht
    ([47, 52, 62], [229, 233, 239]),  // Knöpfe und Felder
    ([24, 26, 30], [252, 253, 254]),  // Zeichenfläche
    ([34, 37, 43], [233, 236, 241]),  // Raster der Zeichenfläche
    ([255, 255, 254], [255, 255, 255]), // Schrift auf Akzent
    ([19, 21, 26], [236, 239, 244]),  // linke Leiste
    ([27, 30, 36], [244, 246, 249]),  // Seitengrund
    ([35, 39, 47], [255, 255, 255]),  // Karte
    ([48, 53, 63], [222, 226, 233]),  // Kartenrand
    ([32, 35, 42], [226, 230, 237]),  // Leiste: Maus darüber
    ([44, 48, 57], [234, 237, 242]),  // Knopf: Maus darüber
];

pub fn map(c: Color32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 0 {
        return c;
    }
    for (d, l) in SURFACES {
        if [r, g, b] == d {
            return Color32::from_rgba_unmultiplied(l[0], l[1], l[2], a);
        }
    }
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let v = mx;
    let s = if mx > 1e-6 { d / mx } else { 0.0 };
    let h = if d < 1e-6 {
        0.0
    } else if mx == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if mx == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let (s2, v2) = if s < 0.22 || d < 0.08 {
        // Grautöne: hell und dunkel tauschen (Flächen hell, Schrift und Linien dunkel)
        (s.min(0.04), (1.0 - v) * 0.95 + 0.03)
    } else if v < 0.42 {
        // dunkle Farbflächen (Auswahl, Hinterlegungen) → hell und blass
        (s * 0.45, 1.0 - v * 0.55)
    } else {
        // kräftige Farben (Bahnen, Akzente, Maße): etwas dunkler für Kontrast auf hellem Grund
        (s.max(0.5), if v > 0.5 { 0.5 + (v - 0.5) * 0.4 } else { v })
    };
    let (r2, g2, b2) = hsv_to_rgb(h, s2, v2);
    let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(q(r2), q(g2), q(b2), a)
}

fn map_mode(m: &mut ColorMode) {
    if let ColorMode::Solid(c) = m {
        *c = map(*c);
    }
}

fn map_shape(s: &mut Shape) {
    match s {
        Shape::Noop | Shape::Callback(_) => {}
        Shape::Vec(v) => v.iter_mut().for_each(map_shape),
        Shape::Circle(c) => {
            c.fill = map(c.fill);
            c.stroke.color = map(c.stroke.color);
        }
        Shape::Ellipse(e) => {
            e.fill = map(e.fill);
            e.stroke.color = map(e.stroke.color);
        }
        Shape::LineSegment { stroke, .. } => stroke.color = map(stroke.color),
        Shape::Path(p) => {
            p.fill = map(p.fill);
            map_mode(&mut p.stroke.color);
        }
        Shape::Rect(r) => {
            // Bilder (Textur) behalten ihre Farben
            if r.brush.is_none() {
                r.fill = map(r.fill);
            }
            r.stroke.color = map(r.stroke.color);
        }
        Shape::Text(t) => {
            t.underline.color = map(t.underline.color);
            if let Some(c) = t.override_text_color {
                t.override_text_color = Some(map(c));
                return;
            }
            // Farben aus dem Text: eine Farbe → überschreiben, Platzhalter → Ersatzfarbe
            let mut col: Option<Color32> = None;
            let mut many = false;
            for sec in &t.galley.job.sections {
                let c = sec.format.color;
                if c == Color32::PLACEHOLDER {
                    continue;
                }
                match col {
                    None => col = Some(c),
                    Some(x) if x != c => many = true,
                    _ => {}
                }
            }
            t.fallback_color = map(t.fallback_color);
            if let (Some(c), false) = (col, many) {
                t.override_text_color = Some(map(c));
            }
        }
        Shape::Mesh(m) => {
            // nur einfarbige Flächen (Standard-Textur), keine Bilder
            if m.texture_id == TextureId::default() {
                for v in &mut Arc::make_mut(m).vertices {
                    v.color = map(v.color);
                }
            }
        }
        Shape::QuadraticBezier(b) => {
            b.fill = map(b.fill);
            map_mode(&mut b.stroke.color);
        }
        Shape::CubicBezier(b) => {
            b.fill = map(b.fill);
            map_mode(&mut b.stroke.color);
        }
    }
}

/// Am Ende des Bildes aufrufen: im hellen Modus alle Formen aller Ebenen umfärben
pub fn apply(ctx: &Context) {
    if !is_light() {
        return;
    }
    let mut ids: Vec<LayerId> = ctx.memory(|m| m.layer_ids().collect());
    for extra in [LayerId::background()] {
        if !ids.contains(&extra) {
            ids.insert(0, extra);
        }
    }
    let prot: Vec<Rect> = PROTECT.lock().map(|v| v.clone()).unwrap_or_default();
    let fixed: Vec<Rect> = FIXED.lock().map(|v| v.clone()).unwrap_or_default();
    ctx.graphics_mut(|g| {
        for id in ids {
            if let Some(pl) = g.get_mut(id) {
                let n = pl.next_idx().0;
                for i in 0..n {
                    pl.mutate_shape(ShapeIdx(i), |cs| {
                        if !prot.is_empty() && prot.iter().any(|r| r.expand(1.0).contains_rect(cs.clip_rect)) {
                            return;
                        }
                        if fixed.contains(&cs.clip_rect) {
                            return;
                        }
                        map_shape(&mut cs.shape)
                    });
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_mapping() {
        // dunkler Hintergrund → hell, weiße Schrift → dunkel, Farbton bleibt
        let bg = map(Color32::from_rgb(26, 28, 33));
        assert!(bg.r() > 200 && bg.b() >= bg.r());
        let txt = map(Color32::WHITE);
        assert!(txt.r() < 20);
        let orange = map(Color32::from_rgb(255, 150, 30));
        assert!(orange.r() > orange.g() && orange.g() > orange.b() && orange.r() < 200);
        let sel = map(Color32::from_rgb(20, 40, 70));
        assert!(sel.b() > 180 && sel.b() > sel.r());
        // durchsichtig bleibt durchsichtig
        assert_eq!(map(Color32::TRANSPARENT), Color32::TRANSPARENT);
    }
}
