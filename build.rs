// Programmsymbol (Maulwurf) in die Chiply.exe einbauen.
// assets/icon.res ist eine fertige Windows-Ressource; link.exe (MSVC) nimmt sie direkt an.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.res");
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "windows" && env == "msvc" {
        let res = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets").join("icon.res");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}
