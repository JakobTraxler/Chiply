//! Selbst-Aktualisierung über GitHub-Releases.
//!
//! Ablauf: Jeder Push auf `main` baut per GitHub Actions eine neue Chiply.exe und legt sie als
//! Release `build-<Nummer>` ab. Das Programm fragt die neueste Release-Nummer ab, lädt die exe
//! herunter, benennt die laufende Datei in `*.old.exe` um (geht unter Windows auch im Betrieb),
//! legt die neue an ihre Stelle und startet sie neu. Netzwerkzugriff über `curl` (ab Windows 10 dabei),
//! damit keine TLS-Bibliothek eingebaut werden muss.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

/// Build-Nummer dieser exe (vom GitHub-Workflow gesetzt, lokal 0)
pub fn build_number() -> u64 {
    option_env!("DREHCAM_BUILD").and_then(|s| s.parse().ok()).unwrap_or(0)
}

pub fn version_text() -> String {
    let b = build_number();
    if b > 0 {
        format!("{} (Build {})", env!("CARGO_PKG_VERSION"), b)
    } else {
        format!("{} (selbst kompiliert)", env!("CARGO_PKG_VERSION"))
    }
}

/// Hier liegen Quellcode und fertige Versionen
pub const REPO: &str = "JakobTraxler/Chiply";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// GitHub-Repository „besitzer/name“
    pub repo: String,
    /// Zugriffstoken (nur für private Repositories)
    pub token: String,
    /// beim Start nachsehen
    pub auto_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings { repo: REPO.into(), token: String::new(), auto_check: true }
    }
}

impl UpdateSettings {
    /// Einstellungen aus der Zeit vor dem Chiply-Repository übernehmen: leere oder alte Quelle ersetzen
    pub fn migrated(mut self) -> Self {
        let r = self.repo.trim().to_lowercase();
        if r.is_empty() || r.contains("drehcam") || r.contains("spancam") {
            self.repo = REPO.into();
            self.token.clear();
        }
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct Release {
    pub build: u64,
    pub tag: String,
    pub notes: String,
    pub url: String,
    /// API-URL des Assets (für private Repos)
    pub api_url: String,
    pub size: u64,
}

#[derive(Clone, Debug, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate(u64),
    Available(Release),
    Downloading,
    /// neue exe liegt bereit – Neustart nötig
    Ready(PathBuf),
    Error(String),
}

pub type Shared = Arc<Mutex<State>>;

fn curl(args: &[&str], token: &str) -> Result<Vec<u8>, String> {
    let mut c = Command::new("curl");
    c.args(["-sSL", "--fail", "--connect-timeout", "15", "-H", "User-Agent: Chiply"]);
    if !token.trim().is_empty() {
        c.args(["-H", &format!("Authorization: Bearer {}", token.trim())]);
    }
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = c.output().map_err(|e| format!("curl nicht gefunden ({}). Ab Windows 10 ist curl dabei.", e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.contains("404") {
            "Repository oder Release nicht gefunden (Name prüfen; privates Repo braucht ein Token)".into()
        } else if err.contains("403") {
            "Zugriff verweigert (403) – GitHub-Abfragelimit erreicht oder Netzwerk blockiert. Später nochmal versuchen.".into()
        } else if err.is_empty() {
            format!("Download fehlgeschlagen (Code {:?})", out.status.code())
        } else {
            err
        });
    }
    Ok(out.stdout)
}

/// Antwort von GitHub („neuestes Release“) auswerten
pub fn parse_release(body: &[u8]) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|e| format!("Antwort unlesbar: {}", e))?;
    let tag = v["tag_name"].as_str().unwrap_or("").to_string();
    let build = tag.trim_start_matches("build-").parse::<u64>().map_err(|_| format!("Unbekannte Versionsnummer „{}“", tag))?;
    let asset = v["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str().map_or(false, |n| n.to_lowercase().ends_with(".exe"))))
        .ok_or("Im neuesten Release liegt keine .exe")?;
    Ok(Release {
        build,
        tag,
        notes: v["body"].as_str().unwrap_or("").to_string(),
        url: asset["browser_download_url"].as_str().unwrap_or("").to_string(),
        api_url: asset["url"].as_str().unwrap_or("").to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
    })
}

/// Neueste Version abfragen (im Hintergrund)
pub fn check(st: Shared, s: UpdateSettings) {
    *st.lock().unwrap() = State::Checking;
    std::thread::spawn(move || {
        let r = (|| -> Result<State, String> {
            let repo = s.repo.trim().trim_start_matches("https://github.com/").trim_end_matches('/').to_string();
            if !repo.contains('/') {
                return Err("Update-Quelle fehlt (Format: besitzer/repository)".into());
            }
            let body = curl(&["-H", "Accept: application/vnd.github+json", &format!("https://api.github.com/repos/{}/releases/latest", repo)], &s.token)?;
            let rel = parse_release(&body)?;
            Ok(if rel.build > build_number() { State::Available(rel) } else { State::UpToDate(rel.build) })
        })();
        *st.lock().unwrap() = r.unwrap_or_else(State::Error);
    });
}

/// Neue exe herunterladen und neben die laufende legen
pub fn download(st: Shared, rel: Release, s: UpdateSettings) {
    *st.lock().unwrap() = State::Downloading;
    std::thread::spawn(move || {
        let r = (|| -> Result<PathBuf, String> {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let dir = exe.parent().ok_or("Programmordner unbekannt")?.to_path_buf();
            let new = dir.join("Chiply.new.exe");
            let target = new.to_string_lossy().to_string();
            if s.token.trim().is_empty() {
                curl(&["-o", &target, &rel.url], "")?;
            } else {
                curl(&["-H", "Accept: application/octet-stream", "-o", &target, &rel.api_url], &s.token)?;
            }
            let len = std::fs::metadata(&new).map(|m| m.len()).unwrap_or(0);
            if len < 100_000 || (rel.size > 0 && len != rel.size) {
                let _ = std::fs::remove_file(&new);
                return Err(format!("Download unvollständig ({} von {} Bytes)", len, rel.size));
            }
            let mut head = [0u8; 2];
            let ok = std::fs::File::open(&new).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok() && &head == b"MZ";
            if !ok {
                let _ = std::fs::remove_file(&new);
                return Err("Die geladene Datei ist kein Windows-Programm".into());
            }
            Ok(new)
        })();
        *st.lock().unwrap() = match r {
            Ok(p) => State::Ready(p),
            Err(e) => State::Error(e),
        };
    });
}

/// Laufende Datei umbenennen und die neue an ihre Stelle legen
fn swap(exe: &std::path::Path, new: &std::path::Path) -> Result<(), String> {
    let old = exe.with_extension("old.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("Konnte das laufende Programm nicht umbenennen: {}", e))?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("Konnte die neue Version nicht einsetzen: {}", e));
    }
    Ok(())
}

/// Laufende exe gegen die neue tauschen und neu starten. Gibt Ok zurück, wenn das Programm sich beenden soll.
pub fn install_and_restart(new: &PathBuf) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    swap(&exe, new)?;
    Command::new(&exe).spawn().map_err(|e| format!("Neustart fehlgeschlagen: {}", e))?;
    Ok(())
}

/// Reste eines früheren Updates entfernen
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old.exe"));
    }
}

#[test]
fn release_answer_and_old_settings() {
    let r = parse_release(br#"{"tag_name":"build-12","body":"Neu","assets":[{"name":"liesmich.txt"},{"name":"Chiply.exe","size":5,"url":"a","browser_download_url":"b"}]}"#).unwrap();
    assert_eq!((r.build, r.url.as_str(), r.size), (12, "b", 5));
    assert!(parse_release(br#"{"tag_name":"v1","assets":[]}"#).is_err());
    assert!(parse_release(br#"{"tag_name":"build-3","assets":[]}"#).is_err());
    let old = UpdateSettings { repo: String::new(), token: "x".into(), auto_check: true }.migrated();
    assert_eq!((old.repo.as_str(), old.token.as_str()), (REPO, ""));
    let own = UpdateSettings { repo: "wer/anders".into(), token: String::new(), auto_check: false }.migrated();
    assert_eq!(own.repo, "wer/anders");
}

/// Echter Durchlauf gegen GitHub: neueste Version suchen und herunterladen (braucht Internet, deshalb nur auf Wunsch)
#[test]
#[ignore]
fn live_check_and_download() {
    let st = Shared::default();
    let wait = |st: &Shared| loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let s = st.lock().unwrap().clone();
        if !matches!(s, State::Checking | State::Downloading) {
            return s;
        }
    };
    check(st.clone(), UpdateSettings::default());
    let State::Available(rel) = wait(&st) else { panic!("{:?}", st.lock().unwrap()) };
    println!("Build {} mit {} Bytes", rel.build, rel.size);
    download(st.clone(), rel, UpdateSettings::default());
    let State::Ready(p) = wait(&st) else { panic!("{:?}", st.lock().unwrap()) };
    println!("geladen: {} Bytes", std::fs::metadata(&p).unwrap().len());
    let _ = std::fs::remove_file(p);
}

/// Windows: ein laufendes Programm lässt sich austauschen, die alte Datei bleibt als *.old.exe liegen
#[cfg(windows)]
#[test]
fn swap_running_program() {
    let dir = std::env::temp_dir().join(format!("chiply_swap_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (exe, new) = (dir.join("Chiply.exe"), dir.join("Chiply.new.exe"));
    std::fs::copy("C:\\Windows\\System32\\ping.exe", &exe).unwrap();
    std::fs::write(&new, b"MZ neu").unwrap();
    let mut run = Command::new(&exe).args(["-n", "20", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(run.try_wait().unwrap().is_none(), "Probe läuft nicht");
    swap(&exe, &new).unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"MZ neu");
    assert!(dir.join("Chiply.old.exe").exists() && !new.exists());
    let _ = run.kill();
    let _ = run.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
