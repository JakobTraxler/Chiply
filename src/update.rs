//! Updates über GitHub-Releases, Ablauf wie bei Quittly und Pickly.
//!
//! Jede neue Versionsnummer in Cargo.toml baut per GitHub Actions `Chiply-Setup.exe` und veröffentlicht sie.
//! Chiply sieht beim Start still nach. Auf Klick: Installer laden, Prüfsumme (SHA-256) prüfen, still
//! installieren, neu starten. Netzwerkzugriff über `curl` (ab Windows 10 dabei), damit keine
//! TLS-Bibliothek eingebaut werden muss.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES: &str = "https://github.com/JakobTraxler/Chiply/releases";
const API: &str = "https://api.github.com/repos/JakobTraxler/Chiply/releases/latest";
const LISTE: &str = "https://api.github.com/repos/JakobTraxler/Chiply/releases?per_page=30";
const DOWNLOAD: &str = "https://github.com/JakobTraxler/Chiply/releases/download/";
const SETUP: &str = "Chiply-Setup.exe";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// beim Start nachsehen
    pub auto_check: bool,
    /// diese Version nicht mehr melden
    pub skipped: String,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings { auto_check: true, skipped: String::new() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    /// Adresse des Installers; leer = kein geprüfter Installer, dann nur die Webseite öffnen
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate(Release),
    Available(Release),
    /// lädt, Anteil 0..1
    Downloading(Release, f32),
    /// geprüfter Installer liegt bereit
    Ready(Release, PathBuf),
    Error(String),
}

pub type Shared = Arc<Mutex<State>>;
/// Versionen auf GitHub, die neuer sind als diese (neueste zuerst)
pub type Neuere = Arc<Mutex<Vec<Release>>>;

/// Eine Version im Verlauf: Nummer, Datum, Änderungen
#[derive(Clone, Debug, PartialEq)]
pub struct Eintrag {
    pub version: String,
    pub datum: String,
    pub text: Vec<String>,
}

/// Versionsverlauf aus CHANGELOG.md (ist eingebaut, geht also auch ohne Internet)
pub fn verlauf() -> Vec<Eintrag> {
    parse_verlauf(include_str!("../CHANGELOG.md"))
}

fn parse_verlauf(t: &str) -> Vec<Eintrag> {
    let mut out: Vec<Eintrag> = Vec::new();
    for l in t.lines() {
        if let Some(h) = l.strip_prefix("## ") {
            let (v, d) = h.split_once(' ').unwrap_or((h, ""));
            out.push(Eintrag { version: v.trim().into(), datum: d.trim().trim_matches(['(', ')']).into(), text: Vec::new() });
        } else if let Some(e) = out.last_mut() {
            e.text.extend(plain_notes(l));
        }
    }
    out
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let p: Vec<u32> = v.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    (2..=3).contains(&p.len()).then(|| [p[0], p[1], p.get(2).copied().unwrap_or(0)])
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    matches!((numbers(remote), numbers(local)), (Some(a), Some(b)) if a > b)
}

fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn curl() -> Command {
    let mut c = Command::new("curl");
    // bricht ab, wenn 60 Sekunden lang nichts mehr kommt
    c.args(["-sSL", "--fail", "--connect-timeout", "12", "--speed-limit", "1", "--speed-time", "60", "-A"]).arg(format!("Chiply/{}", VERSION));
    quiet(&mut c);
    c
}

/// curl-Fehler in verständlichen Text übersetzen
fn friendly(code: Option<i32>, err: &str) -> String {
    match code {
        Some(5..=7) => "Keine Verbindung zu GitHub. Bitte prüfe das Internet – manchmal blockiert auch eine Firewall oder ein Firmennetz.",
        Some(28) => "GitHub hat nicht rechtzeitig geantwortet. Bitte später nochmal versuchen.",
        Some(35 | 51 | 58 | 60 | 77) => "Die sichere Verbindung zu GitHub hat nicht geklappt. Das passiert oft mit Virenscannern oder in Firmennetzen.",
        Some(23) => "Das Update konnte nicht gespeichert werden. Ist die Festplatte voll?",
        Some(22) if err.contains("403") || err.contains("429") => "GitHub hat zu viele Anfragen gezählt. In einer Stunde klappt es wieder.",
        Some(22) if err.contains("404") => "Auf GitHub wurde keine Version gefunden.",
        _ => "GitHub ist gerade nicht erreichbar. Bitte später nochmal versuchen.",
    }
    .into()
}

fn bad() -> String {
    "Die Antwort von GitHub war nicht lesbar. Bitte später nochmal versuchen.".into()
}

/// Antwort von GitHub („neuestes Release“) auswerten
pub fn parse_release(body: &[u8]) -> Result<Release, String> {
    release_von(&serde_json::from_slice(body).map_err(|_| bad())?)
}

/// Liste aller Releases: nur was neuer ist als `local`
fn parse_liste(body: &[u8], local: &str) -> Vec<Release> {
    let v: Vec<serde_json::Value> = serde_json::from_slice(body).unwrap_or_default();
    let mut r: Vec<Release> = v.iter().filter(|x| x["draft"] != true && x["prerelease"] != true).filter_map(|x| release_von(x).ok()).filter(|r| is_newer(&r.version, local)).collect();
    r.sort_by_key(|r| std::cmp::Reverse(numbers(&r.version)));
    r.dedup_by(|a, b| a.version == b.version);
    r
}

fn release_von(v: &serde_json::Value) -> Result<Release, String> {
    let text = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    // Die Version steht im Titel („Chiply 0.8.0“). Das Tag heißt weiter „build-<Nummer>“,
    // damit auch Chiply bis 0.7 neue Versionen noch findet.
    let version = [text(v, "name"), text(v, "tag_name")]
        .iter()
        .filter_map(|t| t.split_whitespace().last().and_then(numbers))
        .map(|n| format!("{}.{}.{}", n[0], n[1], n[2]))
        .next()
        .ok_or_else(bad)?;
    let page = Some(text(v, "html_url")).filter(|p| p.starts_with(RELEASES)).unwrap_or(RELEASES.into());
    let mut r = Release { version, notes: text(v, "body"), page, ..Default::default() };
    let asset = v["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(SETUP)));
    if let Some(a) = asset {
        let (url, sha) = (text(a, "browser_download_url"), text(a, "digest").trim_start_matches("sha256:").to_lowercase());
        if url.starts_with(DOWNLOAD) && sha.len() == 64 {
            r.url = url;
            r.sha256 = sha;
            r.size = a["size"].as_u64().unwrap_or(0);
        }
    }
    Ok(r)
}

/// Neueste Version abfragen (im Hintergrund)
pub fn check(st: Shared, neu: Neuere) {
    *st.lock().unwrap() = State::Checking;
    std::thread::spawn(move || {
        let r = (|| -> Result<State, String> {
            let out = curl().args(["--max-time", "30", "-H", "Accept: application/vnd.github+json", API]).output().map_err(|_| "Das Windows-Programm „curl“ fehlt. Neue Versionen gibt es auf der Webseite.".to_string())?;
            if !out.status.success() {
                return Err(friendly(out.status.code(), &String::from_utf8_lossy(&out.stderr)));
            }
            let rel = parse_release(&out.stdout)?;
            Ok(if is_newer(&rel.version, VERSION) { State::Available(rel) } else { State::UpToDate(rel) })
        })();
        // für den Versionsverlauf: auch übersprungene Zwischenversionen (klappt es nicht, bleibt nur die neueste)
        if let Ok(State::Available(rel)) = &r {
            let mut l = curl().args(["--max-time", "30", "-H", "Accept: application/vnd.github+json", LISTE]).output().ok().filter(|o| o.status.success()).map(|o| parse_liste(&o.stdout, VERSION)).unwrap_or_default();
            if !l.iter().any(|x| x.version == rel.version) {
                l.insert(0, rel.clone());
            }
            *neu.lock().unwrap() = l;
        }
        *st.lock().unwrap() = r.unwrap_or_else(State::Error);
    });
}

fn sha256(p: &Path) -> std::io::Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(p)?, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{:02x}", b)).collect())
}

fn update_dir() -> PathBuf {
    std::env::temp_dir().join("Chiply-Update")
}

/// Installer laden und prüfen. Erst nach bestandener Prüfung bekommt die Datei ihren richtigen Namen.
pub fn download(st: Shared, rel: Release) {
    *st.lock().unwrap() = State::Downloading(rel.clone(), 0.0);
    std::thread::spawn(move || {
        let dir = update_dir();
        let part = dir.join(format!("{}.part", SETUP));
        let r = (|| -> Result<PathBuf, String> {
            let save = |_| "Das Update konnte nicht gespeichert werden.".to_string();
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).map_err(save)?;
            let mut child = curl().arg("-o").arg(&part).arg(&rel.url).stderr(std::process::Stdio::piped()).spawn().map_err(|_| "Das Windows-Programm „curl“ fehlt.".to_string())?;
            while child.try_wait().map_err(|e| e.to_string())?.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(150));
                let got = std::fs::metadata(&part).map_or(0, |m| m.len());
                if rel.size > 0 {
                    *st.lock().unwrap() = State::Downloading(rel.clone(), (got as f32 / rel.size as f32).min(1.0));
                }
            }
            let out = child.wait_with_output().map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err(friendly(out.status.code(), &String::from_utf8_lossy(&out.stderr)));
            }
            if sha256(&part).map_err(save)? != rel.sha256 {
                return Err("Die geladene Datei ist beschädigt (Prüfsumme stimmt nicht). Bitte nochmal versuchen.".into());
            }
            let setup = dir.join(SETUP);
            std::fs::rename(&part, &setup).map_err(save)?;
            Ok(setup)
        })();
        *st.lock().unwrap() = match r {
            Ok(p) => State::Ready(rel, p),
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                State::Error(e)
            }
        };
    });
}

/// Mit dem Installer eingerichtet? Sonst läuft eine einzelne Chiply.exe.
pub fn installed() -> bool {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("unins000.exe").exists())).unwrap_or(false)
}

/// Installer starten; danach muss sich Chiply beenden.
/// Installiertes Chiply: still aktualisieren und neu starten. Einzelne exe: normaler Installer mit seinen Fragen.
pub fn run_setup(setup: &Path) -> Result<(), String> {
    let mut c = Command::new(setup);
    if installed() {
        c.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CHIPLYUPDATE=1"]);
    }
    c.spawn().map(|_| ()).map_err(|_| "Der Installer ließ sich nicht starten. Vielleicht blockiert ihn ein Virenscanner.".into())
}

pub fn open_web(url: &str) {
    if !url.starts_with("https://github.com/") {
        return;
    }
    #[cfg(windows)]
    let _ = Command::new("explorer").arg(url).spawn();
    #[cfg(not(windows))]
    let _ = Command::new("xdg-open").arg(url).spawn();
}

/// Reste eines früheren Updates entfernen
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old.exe"));
    }
    let _ = std::fs::remove_dir_all(update_dir());
}

/// Versionshinweise ohne Markdown-Zeichen
pub fn plain_notes(t: &str) -> Vec<String> {
    t.lines()
        .map(|l| l.trim().replace("**", "").replace('`', ""))
        .map(|l| match l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            Some(r) => format!("•  {}", r),
            None => l.trim_start_matches('#').trim().to_string(),
        })
        .filter(|l| !l.is_empty())
        .collect()
}

// ------------------------------------------------------------------ offene Projekte über das Update retten

#[derive(Serialize, Deserialize)]
struct Reopen {
    copy: PathBuf,
    original: Option<PathBuf>,
}

/// Offene Projekte sichern und für den nächsten Start vormerken
pub fn save_open(dir: &Path, open: &[(String, Vec<u8>, Option<PathBuf>)]) -> std::io::Result<()> {
    let d = dir.join("Vor dem Update");
    std::fs::create_dir_all(&d)?;
    let mut list = Vec::new();
    for (n, data, orig) in open {
        let copy = d.join(n.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_"));
        std::fs::write(&copy, data)?;
        list.push(Reopen { copy, original: orig.clone() });
    }
    std::fs::write(d.join("offen.json"), serde_json::to_string(&list)?)
}

/// Nach dem Update: vorgemerkte Projekte (Kopie, ursprünglicher Ort) – nur einmal
pub fn take_open(dir: &Path) -> Vec<(PathBuf, Option<PathBuf>)> {
    let f = dir.join("Vor dem Update").join("offen.json");
    let l: Vec<Reopen> = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let _ = std::fs::remove_file(&f);
    l.into_iter().filter(|r| r.copy.exists()).map(|r| (r.copy, r.original)).collect()
}

/// Verlauf aus CHANGELOG.md: die laufende Version steht oben und hat Text
#[test]
fn versionsverlauf() {
    let v = verlauf();
    assert_eq!(v[0].version, VERSION, "In CHANGELOG.md fehlt der Abschnitt zu {}", VERSION);
    assert!(v.iter().all(|e| numbers(&e.version).is_some() && !e.text.is_empty()));
    assert!(v.windows(2).all(|w| is_newer(&w[0].version, &w[1].version)));
    assert_eq!(parse_verlauf("# X\nweg\n## 1.2.0 (1.1.2027)\n\n- **A:** b\n- c\n## 1.1.0\n- d"), vec![
        Eintrag { version: "1.2.0".into(), datum: "1.1.2027".into(), text: vec!["•  A: b".into(), "•  c".into()] },
        Eintrag { version: "1.1.0".into(), datum: "".into(), text: vec!["•  d".into()] },
    ]);
    let l = parse_liste(br#"[{"name":"Chiply 1.3.0","body":"x"},{"name":"Chiply 1.10.0"},{"name":"Chiply 0.9.0"},{"name":"Chiply 2.0.0","draft":true},{"name":"unsinn"}]"#, "1.2.0");
    assert_eq!(l.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), ["1.10.0", "1.3.0"]);
    assert!(parse_liste(b"kaputt", "1.0.0").is_empty());
}

#[test]
fn release_answer_and_versions() {
    let sha = "a".repeat(64);
    let js = |name: &str, tag: &str, url: &str, digest: &str| format!(r####"{{"name":"{name}","tag_name":"{tag}","body":"### Neu\n- **Eins**","html_url":"{RELEASES}/tag/x","assets":[{{"name":"Chiply.exe","browser_download_url":"{DOWNLOAD}x/Chiply.exe","digest":"sha256:{sha}"}},{{"name":"Chiply-Setup.exe","size":5,"browser_download_url":"{url}","digest":"{digest}"}}]}}"####);
    let good = format!("{DOWNLOAD}build-6/Chiply-Setup.exe");
    let r = parse_release(js("Chiply 0.8.0", "build-6", &good, &format!("sha256:{sha}")).as_bytes()).unwrap();
    assert_eq!((r.version.as_str(), r.url.as_str(), r.size), ("0.8.0", good.as_str(), 5));
    assert_eq!(plain_notes(&r.notes), ["Neu", "•  Eins"]);
    assert_eq!(parse_release(js("", "v1.2", &good, "").as_bytes()).unwrap().version, "1.2.0");
    // fremde Adresse oder fehlende Prüfsumme: nicht direkt installieren
    assert!(parse_release(js("Chiply 0.8.0", "", "https://example.com/Chiply-Setup.exe", &format!("sha256:{sha}")).as_bytes()).unwrap().url.is_empty());
    assert!(parse_release(js("Chiply 0.8.0", "", &good, "").as_bytes()).unwrap().url.is_empty());
    assert!(parse_release(js("Chiply Build 5", "build-5", &good, "").as_bytes()).is_err());
    assert!(is_newer("0.10.0", "0.9.9") && is_newer("1.0", "0.9.9") && !is_newer("0.8.0", "0.8.0") && !is_newer("0.7.9", "0.8.0"));
    // Einstellungen aus älteren Versionen
    let old: UpdateSettings = serde_json::from_str(r#"{"repo":"a/b","token":"","auto_check":false}"#).unwrap();
    assert!(!old.auto_check && old.skipped.is_empty());
}

#[test]
fn open_projects_survive_update() {
    let d = std::env::temp_dir().join(format!("chiply_offen_{}", std::process::id()));
    save_open(&d, &[("a:b.dcam".into(), b"x".to_vec(), Some("/p/a.dcam".into())), ("c.fcam".into(), b"y".to_vec(), None)]).unwrap();
    let l = take_open(&d);
    assert_eq!(l.len(), 2);
    assert_eq!((std::fs::read(&l[0].0).unwrap(), l[0].1.clone()), (b"x".to_vec(), Some("/p/a.dcam".into())));
    assert!(take_open(&d).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

/// Echter Durchlauf gegen GitHub: neueste Version abfragen, Installer laden und prüfen (braucht Internet, nur auf Wunsch)
#[test]
#[ignore]
fn live_check_and_download() {
    let st = Shared::default();
    let wait = |st: &Shared| loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let s = st.lock().unwrap().clone();
        if !matches!(s, State::Checking | State::Downloading(..)) {
            return s;
        }
    };
    check(st.clone(), Default::default());
    let (State::Available(rel) | State::UpToDate(rel)) = wait(&st) else { panic!("{:?}", st.lock().unwrap()) };
    println!("{:?}", rel);
    assert!(!rel.url.is_empty());
    download(st.clone(), rel);
    let State::Ready(_, p) = wait(&st) else { panic!("{:?}", st.lock().unwrap()) };
    println!("geladen: {} Bytes", std::fs::metadata(&p).unwrap().len());
}
