//! Übergabe an die Estlcam-CNC-Steuerung („Mit Estlcam CNC fräsen“):
//! G-Code im Estlcam-Format schreiben und Estlcam12_CNC.exe mit der Datei öffnen.

use std::path::{Path, PathBuf};

/// Estlcam-Steuerprogramm in den Programmordnern suchen (neueste Version zuerst).
/// Estlcam 12 besteht aus zwei Programmen: Estlcam12_CAM.exe und Estlcam12_CNC.exe – gebraucht wird CNC.
pub fn find_exe(roots: &[PathBuf]) -> Option<PathBuf> {
    let mut found: Vec<(u32, PathBuf)> = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for d in rd.flatten() {
            let dn = d.file_name().to_string_lossy().to_lowercase();
            if !dn.starts_with("estlcam") {
                continue;
            }
            let Ok(files) = std::fs::read_dir(d.path()) else { continue };
            for f in files.flatten() {
                let n = f.file_name().to_string_lossy().to_lowercase();
                if n.starts_with("estlcam") && n.ends_with("cnc.exe") {
                    let ver = n.chars().skip(7).take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0);
                    found.push((ver, f.path()));
                }
            }
        }
    }
    found.sort();
    found.pop().map(|x| x.1)
}

pub fn program_roots() -> Vec<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "ProgramW6432"].iter().filter_map(|v| std::env::var_os(v)).map(PathBuf::from).collect()
}

/// Ordner für die übergebenen Programme
pub fn out_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)?;
    Some(home.join("Documents").join("Chiply").join("Estlcam"))
}

/// Datei mit freier Nummer schreiben (name_001.nc, name_002.nc …) – vorhandene Programme bleiben unverändert
pub fn write_numbered(dir: &Path, name: &str, code: &str) -> Result<PathBuf, String> {
    use std::io::Write;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    let clean = if clean.is_empty() { "programm".to_string() } else { clean };
    for i in 1..10000 {
        let p = dir.join(format!("{}_{:03}.nc", clean, i));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                f.write_all(code.as_bytes()).map_err(|e| e.to_string())?;
                return Ok(p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {}", p.display(), e)),
        }
    }
    Err("Keine freie Nummer für den Dateinamen".into())
}

/// Estlcam ohne Programm starten
pub fn oeffnen(exe: &Path) -> Result<(), String> {
    starten(exe, None)
}

/// Estlcam mit der Datei starten
pub fn launch(exe: &Path, file: &Path) -> Result<(), String> {
    starten(exe, Some(file))
}

fn starten(exe: &Path, file: Option<&Path>) -> Result<(), String> {
    let mut c = std::process::Command::new(exe);
    c.args(file);
    if let Some(d) = exe.parent() {
        c.current_dir(d);
    }
    match c.spawn() {
        Ok(_) => Ok(()),
        #[cfg(windows)]
        Err(e) if e.raw_os_error() == Some(740) => {
            // Programm verlangt Administratorrechte → über die Windows-Shell starten (fragt nach)
            use std::os::windows::process::CommandExt;
            std::process::Command::new("cmd")
                .raw_arg(format!("/C start \"\" \"{}\"{}", exe.display(), file.map_or(String::new(), |f| format!(" \"{}\"", f.display()))))
                .creation_flags(0x0800_0000)
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Prüft ein Programm gegen die Vorgaben des Herstellers
/// (estlcam.de/steuerung_cnc_programme_en.php). Alles andere überliest Estlcam ohne Meldung,
/// darum lieber hier abbrechen. Liefert die beanstandeten Zeilen.
pub fn check(code: &str) -> Vec<String> {
    let mut bad = Vec::new();
    let (mut x, mut y) = (f64::NAN, f64::NAN);
    for (n, raw) in code.lines().enumerate() {
        // Kommentare entfernen
        let mut l = String::new();
        let mut depth = 0;
        for c in raw.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ if depth == 0 => l.push(c),
                _ => {}
            }
        }
        let words: Vec<&str> = l.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let mut err = |m: &str| bad.push(format!("Zeile {}: {} – „{}“", n + 1, m, raw));
        if depth != 0 {
            err("Klammer nicht geschlossen");
        }
        let (mut g, mut m, mut coord) = (0, 0, false);
        let (mut arc, mut ij) = (false, false);
        let (mut nx, mut ny) = (x, y);
        for w in &words {
            let c = w.chars().next().unwrap();
            let v = w[c.len_utf8()..].parse::<f64>().ok();
            let Some(v) = v.filter(|v| v.is_finite()) else {
                err("unlesbares Wort");
                continue;
            };
            match c {
                'G' => {
                    g += 1;
                    if ![0.0, 1.0, 2.0, 3.0].contains(&v) {
                        err("G-Befehl, den Estlcam nicht kennt");
                    }
                    arc = v >= 2.0;
                }
                'M' => {
                    m += 1;
                    if ![0.0, 1.0, 3.0, 5.0, 6.0, 8.0, 9.0, 10.0, 11.0].contains(&v) {
                        err("M-Befehl, den Estlcam nicht kennt");
                    }
                }
                'X' => {
                    nx = v;
                    coord = true;
                }
                'Y' => {
                    ny = v;
                    coord = true;
                }
                'Z' => coord = true,
                'I' | 'J' => ij = true,
                'F' | 'S' => {}
                _ => err("Wort, das Estlcam nicht kennt"),
            }
        }
        if g > 1 || m > 1 {
            err("mehrere G- oder M-Befehle in einer Zeile");
        }
        if coord && g == 0 {
            err("Bewegung ohne G00–G03");
        }
        if arc && !ij {
            err("Bogen ohne I/J");
        }
        if arc && (nx - x).abs() < 1e-6 && (ny - y).abs() < 1e-6 {
            err("Vollkreis");
        }
        x = nx;
        y = ny;
    }
    bad
}
