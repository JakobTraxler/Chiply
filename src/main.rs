#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

#[cfg(not(test))]
mod app;
mod backup;
#[cfg(not(test))]
mod band;
#[cfg(not(test))]
mod bedienung;
mod drehauto;
mod dxf;
mod fraes;
mod bogen;
mod geom;
mod gewinde;
mod gl3d;
#[cfg(not(test))]
mod icons;
mod laser;
mod layout;
mod lathe;
mod profile;
mod sender;
#[cfg(not(test))]
mod shell;
mod sim;
mod simkit;
mod sketch;
mod step;
mod theme;
mod view3d;
#[cfg(not(test))]
mod uikit;
#[cfg_attr(test, allow(dead_code))]
mod update;
#[cfg(test)]
mod tests;

#[cfg(test)]
fn main() {}

/// Laptops mit zwei Grafikkarten: die starke Grafikkarte (NVIDIA/AMD) nehmen.
/// Mit der Intel-Grafik bleibt das OpenGL-Fenster bei manchen Treibern weiß.
#[cfg(all(windows, not(test)))]
#[no_mangle]
pub static NvOptimusEnablement: u32 = 1;
#[cfg(all(windows, not(test)))]
#[no_mangle]
pub static AmdPowerXpressRequestHighPerformance: u32 = 1;

/// Protokoll neben der .exe (chiply.log) – hilft, wenn das Fenster leer bleibt
#[cfg(not(test))]
pub fn log(msg: &str) {
    use std::io::Write;
    let path = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("chiply.log")));
    if let Some(p) = path {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = writeln!(f, "[{}] {}", t, msg);
        }
    }
}

#[cfg(not(test))]
fn main() -> eframe::Result<()> {
    if let Some(p) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("chiply.log"))) {
        let _ = std::fs::write(p, "");
    }
    log(&format!("Chiply {} startet", env!("CARGO_PKG_VERSION")));
    std::panic::set_hook(Box::new(|info| {
        log(&format!("ABSTURZ: {}", info));
        if format!("{}", info).contains("wgpu") && !gl3d::want_opengl() {
            gl3d::save_want_opengl(true);
            log("Nächster Start mit OpenGL");
        }
    }));
    // eine vorgemerkte Sicherung einspielen, bevor irgendetwas gelesen wird
    if let Some(m) = backup::einspielen() {
        log(&m.1);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Chiply – Drehen & Fräsen")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1000.0, 600.0])
            .with_drag_and_drop(true)
            .with_icon(std::sync::Arc::new(egui::IconData { rgba: include_bytes!("../assets/icon_256.rgba").to_vec(), width: 256, height: 256 })),
        depth_buffer: 24,
        multisampling: if gl3d::want_opengl() { 0 } else { gl3d::MSAA as u16 },
        hardware_acceleration: eframe::HardwareAcceleration::Preferred,
        renderer: if gl3d::want_opengl() { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    log(&format!("Zeichenweg: {}", if gl3d::want_opengl() { "OpenGL" } else { "wgpu (DirectX/Vulkan)" }));
    let r = eframe::run_native(
        "Chiply",
        options,
        Box::new(|cc| {
            if let Some(rs) = cc.wgpu_render_state.as_ref() {
                let i = rs.adapter.get_info();
                log(&format!("wgpu {:?} · {} ({:?})", i.backend, i.name, i.device_type));
                gl3d::init_wgpu(rs, 24);
                gl3d::set_wgpu(true);
            } else if let Some(gl) = cc.gl.as_ref() {
                use eframe::glow::HasContext;
                let (v, r) = unsafe { (gl.get_parameter_string(eframe::glow::VERSION), gl.get_parameter_string(eframe::glow::RENDERER)) };
                log(&format!("OpenGL {} · {}", v, r));
            } else {
                log("kein OpenGL-Kontext");
            }
            let s = shell::Shell::new(cc);
            log("Programm geladen");
            Ok(Box::new(s))
        }),
    );
    if let Err(e) = &r {
        log(&format!("Fehler beim Start: {}", e));
        if !gl3d::want_opengl() {
            // DirectX/Vulkan ging nicht → nächster Start mit OpenGL
            gl3d::save_want_opengl(true);
            log("Nächster Start mit OpenGL");
        }
    }
    r
}
