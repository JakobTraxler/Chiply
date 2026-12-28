//! Symbole für alle Knöpfe, auf einem 24er-Raster mit einheitlicher Linienstärke und runden Enden.
//! CAM-Symbole sind eigene Zeichnungen; allgemeine Zeichen (Papierkorb, Kopieren, Zahnrad …) stammen aus
//! Lucide (https://lucide.dev, ISC-Lizenz, siehe assets/LUCIDE-LICENSE.txt).
//!
//! Jede Ebene: S = Strich, W = blasser Strich (Werkstück), F = blasse Füllung, D = volle Füllung.

use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Icon {
    Step,
    Sketch,
    Dxf,
    Flip,
    Plan,
    Rough,
    Finish,
    RoughIn,
    FinishIn,
    Groove,
    PartOff,
    Drill,
    ThreadOut,
    ThreadIn,
    Relief,
    GCode,
    Machine,
    Select,
    Line,
    Arc,
    Corner,
    Dimension,
    Done,
    Trash,
    Perp,
    Parallel,
    Equal,
    Pause,
    Measure,
    Tangent,
    MillOut,
    MillIn,
    Engrave,
    Pocket,
    DrillTop,
    ThreadMillIn,
    ThreadMillOut,
    Circle,
    Rect,
    Tools,
    Gear,
    Cube,
    Width,
    SelAll,
    SameCircles,
    CirclePocket,
    Chamfer,
    Zero,
    Play,
    Copy,
    Paste,
    Fit,
    Drop,
    Wrench,
    Text,
    Arrange,
    VCarve,
    Rough3d,
    Fine3d,
    Stock,
    Chuck,
    Tab,
    Troch,
    More,
    Auto,
    Skip,
    Range,
    Undo,
    Redo,
    First,
    Last,
    Halt,
    Pen,
    Control,
    Sun,
    Moon,
    Swap,
    Cancel,
    CornerCut,
    Laser,
    Camera,
    Layers,
    Home,
    Flame,
    Grid,
    FilePlus,
    Save,
}

fn data(i: Icon) -> &'static [(char, &'static str)] {
    match i {
        Icon::Step => &[('S', "M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z M12 22V12 M3.29 7 12 12 20.71 7 M7.5 4.27l9 5.15")],
        Icon::Sketch => &[('S', "M13 7 8.7 2.7a2.41 2.41 0 0 0-3.4 0L2.7 5.3a2.41 2.41 0 0 0 0 3.4L7 13 M8 6l2-2 M18 16l2-2 M17 11l4.3 4.3c.94.94.94 2.46 0 3.4l-2.6 2.6c-.94.94-2.46.94-3.4 0L11 17 M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z M15 5l4 4")],
        Icon::Dxf => &[('S', "M6 14l1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2")],
        Icon::Flip => &[('S', "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8 M21 3v5h-5 M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16 M8 16H3v5")],
        Icon::Plan => &[('F', "M3 9.5h10.5V21H3z"), ('W', "M3 9.5h10.5V21H3z"), ('S', "M17.5 3v17M14.3 16.8l3.2 3.2 3.2-3.2")],
        Icon::Rough => &[('F', "M3 21V8.5h6.5V15H21v6z"), ('W', "M3 21V8.5h6.5V15H21v6z"), ('S', "M21 4.2H13M21 9.2H13.4M16 6.6 13.4 9.2 16 11.8")],
        Icon::Finish => &[('F', "M3 21V11h7v6h11v4z"), ('W', "M3 21V11h7v6h11v4z"), ('S', "M21 12.8h-5.8a1.4 1.4 0 0 1-1.4-1.4V8.2a1.4 1.4 0 0 0-1.4-1.4H3.4M6.2 4 3.4 6.8 6.2 9.6")],
        Icon::RoughIn => &[('F', "M3 3.5h18v4H9.5v9H21v4H3z"), ('W', "M3 3.5h18v4H9.5v9H21v4H3z"), ('S', "M21 12h-7.6M16 9.4 13.4 12l2.6 2.6")],
        Icon::FinishIn => &[('F', "M3 3.5h18v3.2H8.5v10.6H21v3.2H3z"), ('W', "M3 3.5h18v3.2H8.5v10.6H21v3.2H3z"), ('S', "M21 10h-7.6a1.4 1.4 0 0 0-1.4 1.4v1.2a1.4 1.4 0 0 0 1.4 1.4H21M18.4 11.4 21 14l-2.6 2.6")],
        Icon::Groove => &[('F', "M3 21V11h5.6v6h6.8v-6H21v10z"), ('W', "M3 21V11h5.6v6h6.8v-6H21v10z"), ('D', "M10 3h4v10.6h-4z"), ('S', "M10 3h4v10.6h-4z")],
        Icon::PartOff => &[('F', "M3 9.5h6V21H3zM15 9.5h6V21h-6z"), ('W', "M3 9.5h6V21H3zM15 9.5h6V21h-6z"), ('D', "M10.9 3h2.2v14.6l-2.2-1.6z"), ('S', "M10.9 3h2.2v14.6l-2.2-1.6z")],
        Icon::Drill => &[('F', "M3 5h9.5v3.6L9 12l3.5 3.4V19H3z"), ('W', "M3 5h9.5v3.6L9 12l3.5 3.4V19H3z"), ('S', "M21 8.6h-7.4L10.3 12l3.3 3.4H21M15.4 15.4l2.4-6.8M18.9 15.4l2.1-5.9")],
        Icon::ThreadOut => &[('F', "M3 5.5h4v13H3zM7 8.5h11.5l2.5 2.2v2.6l-2.5 2.2H7z"), ('S', "M4 5.5h2a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-11a1 1 0 0 1 1-1zM7 8.5h11.5l2.5 2.2v2.6l-2.5 2.2H7M11.2 8.5l-1.2 7M14.8 8.5l-1.2 7M18.4 8.5l-1.2 7")],
        Icon::ThreadIn => &[('F', "M12 2.6 20.1 7.3v9.4L12 21.4 3.9 16.7V7.3z"), ('S', "M12 2.6 20.1 7.3v9.4L12 21.4 3.9 16.7V7.3zM8.4 12A3.6 3.6 0 0 1 15.6 12A3.6 3.6 0 0 1 8.4 12z"), ('W', "M12 6.2a5.8 5.8 0 1 1-5.8 5.8")],
        Icon::Relief => &[('F', "M3 21V6h6.5v8.6a1.9 1.9 0 0 0 1.9 1.9h1.4l2.8-3.5H21v8z"), ('W', "M3 21V6h6.5v8.6a1.9 1.9 0 0 0 1.9 1.9h1.4l2.8-3.5H21v8z"), ('S', "M9.5 6v8.6a1.9 1.9 0 0 0 1.9 1.9h1.4l2.8-3.5H21")],
        Icon::GCode => &[('S', "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z M14 2v5a1 1 0 0 0 1 1h5 M10 12.5 8 15l2 2.5 M14 12.5l2 2.5-2 2.5")],
        Icon::Machine => &[('S', "M12 17v4 M14.305 7.53l.923-.382 M15.228 4.852l-.923-.383 M16.852 3.228l-.383-.924 M16.852 8.772l-.383.923 M19.148 3.228l.383-.924 M19.53 9.696l-.382-.924 M20.772 4.852l.924-.383 M20.772 7.148l.924.383 M22 13v2a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7 M8 21h8 M15 6A3 3 0 0 1 21 6A3 3 0 0 1 15 6z")],
        Icon::Select => &[('S', "M13.97 15.76a3 3 0 0 1 1.8-1.8l5.71-2.08a1 1 0 0 0-.1-1.8l-17-7a1 1 0 0 0-1.3 1.3l7 17a1 1 0 0 0 1.86-.04z")],
        Icon::Line => &[('S', "M6.4 17.6 17.6 6.4"), ('D', "M3.4 19A1.6 1.6 0 0 1 6.6 19A1.6 1.6 0 0 1 3.4 19zM17.4 5A1.6 1.6 0 0 1 20.6 5A1.6 1.6 0 0 1 17.4 5z"), ('S', "M3.4 19A1.6 1.6 0 0 1 6.6 19A1.6 1.6 0 0 1 3.4 19zM17.4 5A1.6 1.6 0 0 1 20.6 5A1.6 1.6 0 0 1 17.4 5z")],
        Icon::Arc => &[('S', "M5 17.2A12.2 12.2 0 0 1 17.2 5"), ('D', "M3.4 19A1.6 1.6 0 0 1 6.6 19A1.6 1.6 0 0 1 3.4 19zM17.4 5A1.6 1.6 0 0 1 20.6 5A1.6 1.6 0 0 1 17.4 5z"), ('S', "M3.4 19A1.6 1.6 0 0 1 6.6 19A1.6 1.6 0 0 1 3.4 19zM17.4 5A1.6 1.6 0 0 1 20.6 5A1.6 1.6 0 0 1 17.4 5z")],
        Icon::Corner => &[('S', "M4 20.5V12a8 8 0 0 1 8-8h8.5"), ('W', "M4 8V4h4")],
        Icon::Dimension => &[('S', "M3 5v14M21 5v14M3.6 12h16.8M6.6 9 3.6 12l3 3M17.4 9l3 3-3 3")],
        Icon::Done => &[('S', "M20 6 9 17l-5-5")],
        Icon::Trash => &[('S', "M10 11v6 M14 11v6 M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6 M3 6h18 M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2")],
        Icon::Perp => &[('S', "M12 4v15.5M4 19.5h16"), ('W', "M12 14.8h4.7v4.7")],
        Icon::Parallel => &[('S', "M5.5 20 11.5 4M12.5 20l6-16")],
        Icon::Equal => &[('S', "M5 9.5h14M5 14.5h14")],
        Icon::Pause => &[('S', "M21.3 15.3a2.4 2.4 0 0 1 0 3.4l-2.6 2.6a2.4 2.4 0 0 1-3.4 0L2.7 8.7a2.41 2.41 0 0 1 0-3.4l2.6-2.6a2.41 2.41 0 0 1 3.4 0Z M14.5 12.5l2-2 M11.5 9.5l2-2 M8.5 6.5l2-2 M17.5 15.5l2-2")],
        Icon::Measure => &[('S', "M21.3 15.3a2.4 2.4 0 0 1 0 3.4l-2.6 2.6a2.4 2.4 0 0 1-3.4 0L2.7 8.7a2.41 2.41 0 0 1 0-3.4l2.6-2.6a2.41 2.41 0 0 1 3.4 0Z M14.5 12.5l2-2 M11.5 9.5l2-2 M8.5 6.5l2-2 M17.5 15.5l2-2")],
        Icon::Tangent => &[('S', "M3 20.5h18"), ('F', "M4 12.5A8 8 0 0 1 20 12.5A8 8 0 0 1 4 12.5z"), ('S', "M4 12.5A8 8 0 0 1 20 12.5A8 8 0 0 1 4 12.5z")],
        Icon::MillOut => &[('F', "M8.7 7.5h6.6a1.2 1.2 0 0 1 1.2 1.2v6.6a1.2 1.2 0 0 1 -1.2 1.2h-6.6a1.2 1.2 0 0 1 -1.2 -1.2v-6.6a1.2 1.2 0 0 1 1.2 -1.2z"), ('W', "M8.7 7.5h6.6a1.2 1.2 0 0 1 1.2 1.2v6.6a1.2 1.2 0 0 1 -1.2 1.2h-6.6a1.2 1.2 0 0 1 -1.2 -1.2v-6.6a1.2 1.2 0 0 1 1.2 -1.2z"), ('S', "M7.2 3.2h9.6a4 4 0 0 1 4 4v9.6a4 4 0 0 1 -4 4h-9.6a4 4 0 0 1 -4 -4v-9.6a4 4 0 0 1 4 -4z"), ('D', "M18.9 12A1.9 1.9 0 0 1 22.7 12A1.9 1.9 0 0 1 18.9 12z"), ('S', "M18.9 12A1.9 1.9 0 0 1 22.7 12A1.9 1.9 0 0 1 18.9 12z")],
        Icon::MillIn => &[('F', "M3 3h18v18H3zM7 7v10h10V7z"), ('W', "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2z"), ('S', "M9.6 7h4.8a2.6 2.6 0 0 1 2.6 2.6v4.8a2.6 2.6 0 0 1 -2.6 2.6h-4.8a2.6 2.6 0 0 1 -2.6 -2.6v-4.8a2.6 2.6 0 0 1 2.6 -2.6z"), ('D', "M15.1 12A1.9 1.9 0 0 1 18.9 12A1.9 1.9 0 0 1 15.1 12z"), ('S', "M15.1 12A1.9 1.9 0 0 1 18.9 12A1.9 1.9 0 0 1 15.1 12z")],
        Icon::Engrave => &[('F', "M9 3h6v7l-3 5-3-5z"), ('S', "M9 3h6v7l-3 5-3-5zM9 10h6M3 20.5c2.6-3 4.6-2.6 6.4-1.4 1.8 1.2 3.4 1.3 5.2-.1 1.9-1.5 4-1.6 6.4.4")],
        Icon::Pocket => &[('F', "M5.5 3h13a2.5 2.5 0 0 1 2.5 2.5v13a2.5 2.5 0 0 1 -2.5 2.5h-13a2.5 2.5 0 0 1 -2.5 -2.5v-13a2.5 2.5 0 0 1 2.5 -2.5z"), ('W', "M5.5 3h13a2.5 2.5 0 0 1 2.5 2.5v13a2.5 2.5 0 0 1 -2.5 2.5h-13a2.5 2.5 0 0 1 -2.5 -2.5v-13a2.5 2.5 0 0 1 2.5 -2.5z"), ('S', "M12 12h2.3v2.3H9.7V9.7h7.1v7.1H7.2V7.2h9.6")],
        Icon::DrillTop => &[('F', "M3 13.5h4.6v5h8.8v-5H21V21H3z"), ('W', "M3 13.5h4.6v5h8.8v-5H21V21H3z"), ('S', "M9.4 2.8h5.2v9.6L12 15l-2.6-2.6zM9.4 7.6l5.2-2.6M9.4 11.8l5.2-2.6")],
        Icon::ThreadMillIn => &[('F', "M12 2.6 20.1 7.3v9.4L12 21.4 3.9 16.7V7.3z"), ('S', "M12 2.6 20.1 7.3v9.4L12 21.4 3.9 16.7V7.3zM8.4 12A3.6 3.6 0 0 1 15.6 12A3.6 3.6 0 0 1 8.4 12z"), ('W', "M12 6.2a5.8 5.8 0 1 1-5.8 5.8")],
        Icon::ThreadMillOut => &[('F', "M3 5.5h4v13H3zM7 8.5h11.5l2.5 2.2v2.6l-2.5 2.2H7z"), ('S', "M4 5.5h2a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-11a1 1 0 0 1 1-1zM7 8.5h11.5l2.5 2.2v2.6l-2.5 2.2H7M11.2 8.5l-1.2 7M14.8 8.5l-1.2 7M18.4 8.5l-1.2 7")],
        Icon::Circle => &[('F', "M3.2 12A8.8 8.8 0 0 1 20.8 12A8.8 8.8 0 0 1 3.2 12z"), ('S', "M3.2 12A8.8 8.8 0 0 1 20.8 12A8.8 8.8 0 0 1 3.2 12z")],
        Icon::Rect => &[('F', "M5 5.5h14a2 2 0 0 1 2 2v9a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-9a2 2 0 0 1 2 -2z"), ('S', "M5 5.5h14a2 2 0 0 1 2 2v9a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-9a2 2 0 0 1 2 -2z")],
        Icon::Tools => &[('F', "M4 2.8h5.4v18.4H4z"), ('F', "M12.6 12 17 5.4 21.4 12 17 18.6z"), ('S', "M4 2.8h5.4v18.4H4zM4 10h5.4M4 15.2 9.4 11.6M4 20.4l5.4-3.6M12.6 12 17 5.4 21.4 12 17 18.6zM15.5 12A1.5 1.5 0 0 1 18.5 12A1.5 1.5 0 0 1 15.5 12z")],
        Icon::Gear => &[('S', "M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915 M9 12A3 3 0 0 1 15 12A3 3 0 0 1 9 12z")],
        Icon::Cube => &[('S', "M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z M3.3 7l8.7 5 8.7-5 M12 22V12")],
        Icon::Width => &[('F', "M8 6.5h8a5.5 5.5 0 0 1 5.5 5.5v0a5.5 5.5 0 0 1 -5.5 5.5h-8a5.5 5.5 0 0 1 -5.5 -5.5v-0a5.5 5.5 0 0 1 5.5 -5.5z"), ('W', "M8 6.5h8a5.5 5.5 0 0 1 5.5 5.5v0a5.5 5.5 0 0 1 -5.5 5.5h-8a5.5 5.5 0 0 1 -5.5 -5.5v-0a5.5 5.5 0 0 1 5.5 -5.5z"), ('S', "M8 12h8")],
        Icon::SelAll => &[('S', "M5 3a2 2 0 0 0-2 2 M19 3a2 2 0 0 1 2 2 M21 19a2 2 0 0 1-2 2 M5 21a2 2 0 0 1-2-2 M9 3h1 M9 21h1 M14 3h1 M14 21h1 M3 9v1 M21 9v1 M3 14v1 M21 14v1")],
        Icon::SameCircles => &[('F', "M2.8 12A4.2 4.2 0 0 1 11.2 12A4.2 4.2 0 0 1 2.8 12zM12.8 12A4.2 4.2 0 0 1 21.2 12A4.2 4.2 0 0 1 12.8 12z"), ('S', "M2.8 12A4.2 4.2 0 0 1 11.2 12A4.2 4.2 0 0 1 2.8 12zM12.8 12A4.2 4.2 0 0 1 21.2 12A4.2 4.2 0 0 1 12.8 12z")],
        Icon::CirclePocket => &[('F', "M3 12A9 9 0 0 1 21 12A9 9 0 0 1 3 12z"), ('W', "M3 12A9 9 0 0 1 21 12A9 9 0 0 1 3 12z"), ('S', "M12 12a1.7 1.7 0 0 1 3.4 0 3.4 3.4 0 0 1-6.8 0 4.7 4.7 0 0 1 9.4 0 6 6 0 0 1-6 6")],
        Icon::Chamfer => &[('F', "M3 21V8h8.5L19 15.5V21z"), ('W', "M3 21V8h8.5L19 15.5V21z"), ('S', "M11.5 8 19 15.5M21 5.2l-4.6 4.6M16.2 6.2v3.8H20")],
        Icon::Zero => &[('S', "M6 12A6 6 0 0 1 18 12A6 6 0 0 1 6 12zM12 2.5V6M12 18v3.5M2.5 12H6M18 12h3.5"), ('D', "M12 12V6a6 6 0 0 1 6 6zM12 12v6a6 6 0 0 1-6-6z")],
        Icon::Play => &[('F', "M6 4.2v15.6L19.5 12z"), ('S', "M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z")],
        Icon::Copy => &[('S', "M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-10a2 2 0 0 1 -2 -2v-10a2 2 0 0 1 2 -2z M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2")],
        Icon::Paste => &[('S', "M12 14h8 M16 4h2a2 2 0 0 1 2 2v2.37 M17 17l3-3-3-3 M8 4H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-.37 M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1 -1 1h-6a1 1 0 0 1 -1 -1v-2a1 1 0 0 1 1 -1z")],
        Icon::Fit => &[('S', "M8 3H5a2 2 0 0 0-2 2v3 M21 8V5a2 2 0 0 0-2-2h-3 M3 16v3a2 2 0 0 0 2 2h3 M16 21h3a2 2 0 0 0 2-2v-3")],
        Icon::Drop => &[('F', "M12 22a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5S5 13 5 15a7 7 0 0 0 7 7"), ('S', "M12 22a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5S5 13 5 15a7 7 0 0 0 7 7")],
        Icon::Wrench => &[('S', "M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.106-3.105c.32-.322.863-.22.983.218a6 6 0 0 1-8.259 7.057l-7.91 7.91a1 1 0 0 1-2.999-3l7.91-7.91a6 6 0 0 1 7.057-8.259c.438.12.54.662.219.984z")],
        Icon::Text => &[('S', "M12 4v16 M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2 M9 20h6")],
        Icon::Arrange => &[('S', "M12 2v20 M15 19l-3 3-3-3 M19 9l3 3-3 3 M2 12h20 M5 9l-3 3 3 3 M9 5l3-3 3 3")],
        Icon::VCarve => &[('F', "M3 10.5h4.6L12 17l4.4-6.5H21V21H3z"), ('W', "M3 10.5h4.6L12 17l4.4-6.5H21V21H3z"), ('S', "M9.4 2.8h5.2v4.4L12 11 9.4 7.2z")],
        Icon::Rough3d => &[('F', "M2.5 21v-3H6v-3.4h3.4v-3h5.2v3H18V18h3.5v3z"), ('S', "M2.5 21v-3H6v-3.4h3.4v-3h5.2v3H18V18h3.5v3z"), ('W', "M9 2.5h6v6H9z")],
        Icon::Fine3d => &[('F', "M2.5 21c3.5 0 4-8 9.5-8s6 8 9.5 8z"), ('S', "M2.5 21c3.5 0 4-8 9.5-8s6 8 9.5 8z"), ('W', "M9 2.5h6v4.2a3 3 0 0 1-6 0z")],
        Icon::Stock => &[('F', "M4.6 4h14.8a1.8 1.8 0 0 1 1.8 1.8v12.4a1.8 1.8 0 0 1 -1.8 1.8h-14.8a1.8 1.8 0 0 1 -1.8 -1.8v-12.4a1.8 1.8 0 0 1 1.8 -1.8z"), ('S', "M4.6 4h14.8a1.8 1.8 0 0 1 1.8 1.8v12.4a1.8 1.8 0 0 1 -1.8 1.8h-14.8a1.8 1.8 0 0 1 -1.8 -1.8v-12.4a1.8 1.8 0 0 1 1.8 -1.8z"), ('W', "M7.2 12A4.8 4.8 0 0 1 16.8 12A4.8 4.8 0 0 1 7.2 12z")],
        Icon::Chuck => &[('F', "M2.8 12A9.2 9.2 0 0 1 21.2 12A9.2 9.2 0 0 1 2.8 12z"), ('S', "M2.8 12A9.2 9.2 0 0 1 21.2 12A9.2 9.2 0 0 1 2.8 12zM9.4 12A2.6 2.6 0 0 1 14.6 12A2.6 2.6 0 0 1 9.4 12z"), ('S', "M12 2.8v4.6M20 16.6l-4-2.3M4 16.6l4-2.3")],
        Icon::Tab => &[('F', "M3 9h18v6H3z"), ('W', "M3 9h18v6H3z"), ('S', "M3 19.5h5.5v-4h7v4H21M9 5.5l3-3 3 3M12 2.8V8")],
        Icon::Troch => &[('S', "M3 15.5a4.2 4.2 0 1 1 5.6 2.2M8 15.5a4.2 4.2 0 1 1 5.6 2.2M13 15.5a4.2 4.2 0 1 1 5.4 2.3M15.8 4.5H21M18.6 2l2.6 2.5L18.6 7")],
        Icon::More => &[('S', "M10 5H3 M12 19H3 M14 3v4 M16 17v4 M21 12h-9 M21 19h-5 M21 5h-7 M8 10v4 M8 12H3")],
        Icon::Auto => &[('S', "M3 7V5a2 2 0 0 1 2-2h2 M17 3h2a2 2 0 0 1 2 2v2 M21 17v2a2 2 0 0 1-2 2h-2 M7 21H5a2 2 0 0 1-2-2v-2 M9 12A3 3 0 0 1 15 12A3 3 0 0 1 9 12z M16 16l-1.9-1.9")],
        Icon::Skip => &[('S', "M3 6A3 3 0 0 1 9 6A3 3 0 0 1 3 6z M8.12 8.12 12 12 M20 4 8.12 15.88 M3 18A3 3 0 0 1 9 18A3 3 0 0 1 3 18z M14.8 14.8 20 20")],
        Icon::Range => &[('S', "M3 5v14M21 5v14M3.6 12h16.8M6.6 9 3.6 12l3 3M17.4 9l3 3-3 3")],
        Icon::Undo => &[('S', "M9 14 4 9l5-5 M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5 5.5 5.5 0 0 1-5.5 5.5H11")],
        Icon::Redo => &[('S', "M15 14l5-5-5-5 M20 9H9.5A5.5 5.5 0 0 0 4 14.5 5.5 5.5 0 0 0 9.5 20H13")],
        Icon::First => &[('S', "M17.971 4.285A2 2 0 0 1 21 6v12a2 2 0 0 1-3.029 1.715l-9.997-5.998a2 2 0 0 1-.003-3.432z M3 20V4")],
        Icon::Last => &[('S', "M21 4v16 M6.029 4.285A2 2 0 0 0 3 6v12a2 2 0 0 0 3.029 1.715l9.997-5.998a2 2 0 0 0 .003-3.432z")],
        Icon::Halt => &[('S', "M15 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-16a1 1 0 0 1 1 -1z M6 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-16a1 1 0 0 1 1 -1z")],
        Icon::Pen => &[('S', "M13 21h8 M15 5l4 4 M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z")],
        Icon::Control => &[('S', "M6 11L10 11 M8 9L8 13 M15 12L15.01 12 M18 10L18.01 10 M17.32 5H6.68a4 4 0 0 0-3.978 3.59l-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258q-.01-.075-.017-.151A4 4 0 0 0 17.32 5")],
        Icon::Sun => &[('S', "M8 12A4 4 0 0 1 16 12A4 4 0 0 1 8 12z M12 2v2 M12 20v2 M4.93 4.93l1.41 1.41 M17.66 17.66l1.41 1.41 M2 12h2 M20 12h2 M6.34 17.66l-1.41 1.41 M19.07 4.93l-1.41 1.41")],
        Icon::Moon => &[('F', "M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6 6 0 0 0 8.268 8.268c.344-.215.825-.004.803.401"), ('S', "M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6 6 0 0 0 8.268 8.268c.344-.215.825-.004.803.401")],
        Icon::Swap => &[('S', "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8 M21 3v5h-5 M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16 M8 16H3v5")],
        Icon::Cancel => &[('S', "M18 6 6 18 M6 6l12 12")],
        Icon::Laser => &[('F', "M3 17h18v4H3z"), ('W', "M3 17h18v4H3z"), ('S', "M9 3h6v4.5l-3 3-3-3zM12 10.5V17M7.6 13.2l1.7 1.3M16.4 13.2l-1.7 1.3M5.6 16.4h2M16.4 16.4h2")],
        Icon::Camera => &[('S', "M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z M9 13A3 3 0 0 1 15 13A3 3 0 0 1 9 13z")],
        Icon::Layers => &[('S', "M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12 M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17")],
        Icon::Home => &[('S', "M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8 M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z")],
        Icon::Flame => &[('F', "M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"), ('S', "M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z")],
        Icon::Grid => &[('S', "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z M3 9h18 M3 15h18 M9 3v18 M15 3v18")],
        Icon::FilePlus => &[('S', "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z M14 2v5a1 1 0 0 0 1 1h5 M9 15h6 M12 18v-6")],
        Icon::Save => &[('S', "M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7 M7 3v4a1 1 0 0 0 1 1h7")],
        Icon::CornerCut => &[('S', "M4 20.5V8.2M8.2 4h12.3"), ('D', "M3.4 6A2.6 2.6 0 0 1 8.6 6A2.6 2.6 0 0 1 3.4 6z"), ('S', "M3.4 6A2.6 2.6 0 0 1 8.6 6A2.6 2.6 0 0 1 3.4 6z")],
    }
}

pub const ALL: &[Icon] = &[Icon::Step, Icon::Sketch, Icon::Dxf, Icon::Flip, Icon::Plan, Icon::Rough, Icon::Finish, Icon::RoughIn, Icon::FinishIn, Icon::Groove, Icon::PartOff, Icon::Drill, Icon::ThreadOut, Icon::ThreadIn, Icon::Relief, Icon::GCode, Icon::Machine, Icon::Select, Icon::Line, Icon::Arc, Icon::Corner, Icon::Dimension, Icon::Done, Icon::Trash, Icon::Perp, Icon::Parallel, Icon::Equal, Icon::Pause, Icon::Measure, Icon::Tangent, Icon::MillOut, Icon::MillIn, Icon::Engrave, Icon::Pocket, Icon::DrillTop, Icon::ThreadMillIn, Icon::ThreadMillOut, Icon::Circle, Icon::Rect, Icon::Tools, Icon::Gear, Icon::Cube, Icon::Width, Icon::SelAll, Icon::SameCircles, Icon::CirclePocket, Icon::Chamfer, Icon::Zero, Icon::Play, Icon::Copy, Icon::Paste, Icon::Fit, Icon::Drop, Icon::Wrench, Icon::Text, Icon::Arrange, Icon::VCarve, Icon::Rough3d, Icon::Fine3d, Icon::Stock, Icon::Chuck, Icon::Tab, Icon::Troch, Icon::More, Icon::Auto, Icon::Skip, Icon::Range, Icon::Undo, Icon::Redo, Icon::First, Icon::Last, Icon::Halt, Icon::Pen, Icon::Control, Icon::Sun, Icon::Moon, Icon::Swap, Icon::Cancel, Icon::CornerCut, Icon::Laser, Icon::Camera, Icon::Layers, Icon::Home, Icon::Flame, Icon::Grid, Icon::FilePlus, Icon::Save];

struct Layer {
    kind: char,
    /// Linienzüge ohne scharfe Ecken (für runde Verbindungen), Punkte im 24er-Raster
    lines: Vec<Vec<[f32; 2]>>,
    /// Punkte mit rundem Ende oder runder Ecke
    dots: Vec<[f32; 2]>,
    /// Füllung als Dreiecke
    tris: Vec<[f32; 2]>,
}

fn build(i: Icon) -> Vec<Layer> {
    data(i)
        .iter()
        .map(|&(kind, d)| {
            let ps = crate::fraes::svg::path(d, 0.02);
            let mut l = Layer { kind, lines: Vec::new(), dots: Vec::new(), tris: Vec::new() };
            if matches!(kind, 'F' | 'D') {
                let rings: Vec<&[crate::fraes::geom::P]> = ps.iter().map(|p| p.0.as_slice()).collect();
                l.tris = crate::fraes::bahn::triangles(&rings);
                return l;
            }
            for (pts, closed) in ps {
                let mut v: Vec<[f32; 2]> = pts.iter().map(|p| [p.x as f32, p.y as f32]).collect();
                v.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-3);
                if closed && v.first() != v.last() {
                    v.push(v[0]);
                }
                if v.len() < 2 {
                    l.dots.extend(v);
                    continue;
                }
                l.dots.push(v[0]);
                l.dots.push(v[v.len() - 1]);
                let mut cur = vec![v[0]];
                for k in 1..v.len() {
                    cur.push(v[k]);
                    if k + 1 < v.len() {
                        let (a, b, c) = (v[k - 1], v[k], v[k + 1]);
                        let (u, w) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
                        let turn = (u[0] * w[1] - u[1] * w[0]).atan2(u[0] * w[0] + u[1] * w[1]).abs();
                        if turn > 0.45 {
                            l.dots.push(b);
                            l.lines.push(std::mem::replace(&mut cur, vec![b]));
                        }
                    }
                }
                l.lines.push(cur);
            }
            l
        })
        .collect()
}

thread_local! {
    static CACHE: RefCell<HashMap<Icon, std::rc::Rc<Vec<Layer>>>> = RefCell::new(HashMap::new());
}

/// Zeichnet ein Symbol mittig in `r`
pub fn paint(p: &egui::Painter, r: Rect, icon: Icon, col: Color32) {
    let layers = CACHE.with(|c| c.borrow_mut().entry(icon).or_insert_with(|| std::rc::Rc::new(build(icon))).clone());
    let side = (r.height() * 1.12).min(r.width());
    let k = side / 24.0;
    // auf ganze Bildpunkte setzen, damit senkrechte und waagrechte Striche scharf sind
    let ppp = p.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let o = Pos2::new(snap(r.center().x - side / 2.0), snap(r.center().y - side / 2.0));
    let at = |q: &[f32; 2]| Pos2::new(o.x + q[0] * k, o.y + q[1] * k);
    let w = (1.75 * k).max(1.25);
    for l in layers.iter() {
        let c = match l.kind {
            'F' => col.gamma_multiply(0.24),
            'W' => mix(col, 0.62),
            _ => col,
        };
        if !l.tris.is_empty() {
            let mut m = egui::Mesh::default();
            for (i, q) in l.tris.iter().enumerate() {
                m.colored_vertex(at(q), c);
                m.indices.push(i as u32);
            }
            p.add(Shape::mesh(m));
        }
        for q in &l.dots {
            p.circle_filled(at(q), w / 2.0, c);
        }
        for q in &l.lines {
            p.add(Shape::line(q.iter().map(at).collect(), Stroke::new(w, c)));
        }
    }
}

/// abgeschwächte, aber deckende Farbe (Enden und Striche überlappen sich)
fn mix(c: Color32, f: f32) -> Color32 {
    let m = |v: u8, b: f32| (b + (v as f32 - b) * f) as u8;
    Color32::from_rgba_unmultiplied(m(c.r(), 62.0), m(c.g(), 66.0), m(c.b(), 76.0), c.a())
}

/// Großer Knopf: Symbol oben, Text darunter
pub fn big_button(ui: &mut Ui, icon: Icon, label: &str, col: Color32, enabled: bool, selected: bool) -> Response {
    let size = Vec2::new(66.0, 60.0);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let v = ui.visuals();
        let bg = if selected {
            v.selection.bg_fill
        } else if enabled && resp.is_pointer_button_down_on() {
            v.widgets.active.weak_bg_fill
        } else if enabled && resp.hovered() {
            v.widgets.hovered.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        p.rect_filled(rect, 5.0, bg);
        let ir = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 17.0), Vec2::new(30.0, 24.0));
        let c = if enabled { col } else { Color32::from_gray(90) };
        if enabled {
            paint(p, ir, icon, c);
        } else {
            paint(&p.with_clip_rect(rect).clone(), ir, icon, c);
        }
        let tc = if enabled { v.text_color() } else { Color32::from_gray(100) };
        let galley = p.layout(label.to_string(), egui::FontId::proportional(11.0), tc, size.x - 4.0);
        let gp = Pos2::new(rect.center().x - galley.size().x / 2.0, rect.top() + 32.0);
        p.galley(gp, galley, tc);
    }
    resp
}

/// Prüfblatt mit allen Symbolen (nur zum Testen: CHIPLY_PRUEFBLATT=0)
pub fn sheet(ctx: &egui::Context) {
    egui::CentralPanel::default().show(ctx, |ui| {
        let (resp, p) = ui.allocate_painter(ui.available_size(), Sense::hover());
        for (k, i) in ALL.iter().enumerate() {
            let c = resp.rect.min + Vec2::new(60.0 + (k % 14) as f32 * 110.0, 50.0 + (k / 14) as f32 * 128.0);
            paint(&p, Rect::from_center_size(c, Vec2::splat(64.0)), *i, Color32::from_rgb(226, 230, 238));
            paint(&p, Rect::from_center_size(c + Vec2::new(-14.0, 50.0), Vec2::new(26.0, 21.0)), *i, Color32::from_rgb(226, 230, 238));
            p.text(c + Vec2::new(4.0, 50.0), egui::Align2::LEFT_CENTER, format!("{:?}", i), egui::FontId::proportional(10.0), Color32::GRAY);
        }
    });
}
