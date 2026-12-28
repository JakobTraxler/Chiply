//! Sicherung und Wiederherstellung.
//!
//! Eine Sicherung ist eine normale ZIP-Datei (mit dem Windows-Explorer zu öffnen). Sie enthält
//! alle Einstellungen und Daten von Chiply:
//!   config/DrehCAM/…   Maschinendaten Drehmaschine, Werkzeuge, Werkstoffe, Automatik-Speicherung
//!   config/FraesCAM/…  Fräswerkzeuge, Arbeitsbereich und Daten der Fräse
//!   config/Chiply/…   Aussehen, Programmeinstellungen
//!   projekte/…         die gerade offenen Projekte und (wenn gewählt) ein Projektordner
//!   sicherung.txt      Inhaltsverzeichnis mit den ursprünglichen Pfaden
//!
//! Die Einträge werden unkomprimiert gespeichert (Projekte und Einstellungen sind klein), mit
//! CRC32-Prüfsumme. Beim Lesen werden auch mit „Deflate“ gepackte Einträge erkannt und gemeldet.

use std::path::{Path, PathBuf};

/// Konfigurationsordner (Name in der Sicherung, Pfad)
pub fn config_dirs() -> Vec<(&'static str, PathBuf)> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    let Some(base) = base else { return vec![] };
    vec![("DrehCAM", base.join("DrehCAM")), ("FraesCAM", base.join("FraesCAM")), ("SpanCAM", base.join("SpanCAM"))]
}

/// Ordner für automatische Sicherungen (vor jeder Wiederherstellung)
pub fn auto_dir() -> Option<PathBuf> {
    config_dirs().into_iter().find(|(n, _)| *n == "SpanCAM").map(|(_, p)| p.join("Sicherungen"))
}

const PROJ_EXT: [&str; 8] = ["dcam", "fcam", "lcam", "dxf", "step", "stp", "nc", "gcode"];

type Offen = [(String, Vec<u8>, Option<PathBuf>)];

/// Gleichnamige offene Projekte auseinanderhalten, damit keines verloren geht
pub fn eindeutig(l: Vec<(String, Vec<u8>, Option<PathBuf>)>) -> Vec<(String, Vec<u8>, Option<PathBuf>)> {
    let mut da = std::collections::HashSet::new();
    l.into_iter().map(|(n, d, p)| {
        let (stamm, end) = n.rsplit_once('.').map_or((n.clone(), String::new()), |(a, b)| (a.to_string(), format!(".{b}")));
        let mut neu = n.clone();
        let mut i = 2;
        while !da.insert(neu.to_lowercase()) {
            neu = format!("{stamm} ({i}){end}");
            i += 1;
        }
        (neu, d, p)
    }).collect()
}

// ------------------------------------------------------------------ Einstellungen der Sicherung

#[derive(Clone, PartialEq, Debug)]
pub struct Einst {
    /// Ordner, dessen Projekte mitgesichert werden
    pub projekte: Option<PathBuf>,
    /// Ordner für die automatische Sicherung, None = aus
    pub auto: Option<PathBuf>,
}

fn einst_datei() -> Option<PathBuf> {
    config_dirs().into_iter().find(|(n, _)| *n == "SpanCAM").map(|(_, p)| p.join("sicherung.txt"))
}

/// OneDrive, wenn es das gibt, sonst Dokumente: dort überlebt die Sicherung auch einen neuen Rechner
pub fn auto_vorschlag() -> Option<PathBuf> {
    let one = std::env::var_os("OneDrive").map(PathBuf::from).filter(|p| p.is_dir());
    one.or_else(|| std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(|h| PathBuf::from(h).join("Documents"))).map(|d| d.join("Chiply-Sicherungen"))
}

impl Einst {
    fn aus(s: &str) -> Einst {
        let f = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
        let auto = match f("automatisch=") {
            Some(v) if v.is_empty() || v == "aus" => None,
            Some(v) => Some(PathBuf::from(v)),
            None => auto_vorschlag(),
        };
        Einst { projekte: f("projektordner=").filter(|v| !v.is_empty()).map(PathBuf::from), auto }
    }
    pub fn laden() -> Einst {
        Einst::aus(&einst_datei().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default())
    }
    pub fn sichern(&self) {
        if let Some(p) = einst_datei() {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let t = |o: &Option<PathBuf>| o.as_ref().map(|d| d.display().to_string());
            let _ = std::fs::write(p, format!("projektordner={}\nautomatisch={}\n", t(&self.projekte).unwrap_or_default(), t(&self.auto).unwrap_or("aus".into())));
        }
    }
}

// ------------------------------------------------------------------ automatische Sicherung

const AUTO: &str = "Chiply-Sicherung_auto_";

/// automatische Sicherungen, neueste zuerst
pub fn automatische(dir: &Path) -> Vec<PathBuf> {
    let mut l: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().map_or(false, |n| { let n = n.to_string_lossy(); n.starts_with(AUTO) && n.ends_with(".zip") })).collect();
    l.sort();
    l.reverse();
    l
}

/// was sich nur ändern muss, damit eine neue Sicherung lohnt
fn abdruck(e: &[(String, Vec<u8>)]) -> Vec<(String, u32)> {
    let mut l: Vec<(String, u32)> = e.iter().filter(|(n, _)| n != "sicherung.txt" && !n.contains("Vor dem Update/")).map(|(n, d)| (n.clone(), crc32(d))).collect();
    l.sort();
    l
}

/// Beim Beenden: sichern, wenn sich seit dem letzten Mal etwas geändert hat, und alte aufräumen.
/// Die neuesten 20 bleiben immer, ältere eine je Tag, höchstens 60 Tage.
pub fn automatisch(dir: &Path, open: &Offen) -> Result<Option<PathBuf>, String> {
    let alte = automatische(dir);
    let (y, mo, d, h, mi, s) = civil(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
    let ziel = dir.join(format!("{AUTO}{y:04}-{mo:02}-{d:02}_{h:02}{mi:02}{s:02}.zip"));
    let tmp = dir.join("Chiply-Sicherung.neu");
    create(&tmp, open, None)?;
    let gleich = std::fs::read(&tmp).ok().and_then(|n| read_zip(&n).ok()).zip(alte.first().and_then(|a| std::fs::read(a).ok()).and_then(|a| read_zip(&a).ok())).map_or(false, |(n, a)| abdruck(&n) == abdruck(&a));
    if gleich {
        let _ = std::fs::remove_file(&tmp);
        return Ok(None);
    }
    std::fs::rename(&tmp, &ziel).map_err(|e| e.to_string())?;
    let tag = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy()[AUTO.len()..].chars().take(10).collect::<String>();
    let mut tage = std::collections::BTreeSet::new();
    for (i, p) in automatische(dir).iter().enumerate() {
        let neu = tage.insert(tag(p));
        if i >= 20 && (!neu || tage.len() > 60) {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(Some(ziel))
}

// ------------------------------------------------------------------ Wiederherstellen beim nächsten Start

/// Beim Beenden schreiben alle Bereiche ihre Daten. Darum wird erst beim nächsten Start eingespielt,
/// bevor irgendetwas gelesen ist, sonst wäre das Wiederhergestellte gleich wieder überschrieben.
pub fn vormerken(zip: &Path, to_orig: bool) -> Result<(), String> {
    let d = auto_dir().ok_or("Kein Einstellungsordner")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::copy(zip, d.join("einspielen.zip")).map_err(|e| e.to_string())?;
    std::fs::write(d.join("einspielen.txt"), if to_orig { "ursprung" } else { "ordner" }).map_err(|e| e.to_string())
}

pub fn vorgemerkt() -> bool {
    auto_dir().map_or(false, |d| d.join("einspielen.txt").exists())
}

fn projekt_ziel() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default().join("Documents").join("Chiply wiederhergestellt")
}

/// Vorgemerkte Sicherung einspielen (nur einmal). Die offenen Projekte gehen danach wieder auf.
pub fn einspielen() -> Option<(bool, String)> {
    let d = auto_dir()?;
    let art = std::fs::read_to_string(d.join("einspielen.txt")).ok()?;
    let _ = std::fs::remove_file(d.join("einspielen.txt"));
    let zip = d.join("einspielen.zip");
    let r = inspect(&zip).and_then(|i| {
        let t = restore(&i, art.trim() == "ursprung", &projekt_ziel())?;
        let offen: Vec<_> = i.entries.iter().filter_map(|(n, d)| n.strip_prefix("projekte/offen/").map(|k| (k.to_string(), d.clone(), i.projects.iter().find(|p| p.0 == *n).and_then(|p| p.1.clone()).filter(|p| p.exists())))).collect();
        if let (Some(c), false) = (config_dirs().into_iter().find(|c| c.0 == "DrehCAM"), offen.is_empty()) {
            let _ = crate::update::save_open(&c.1, &offen);
        }
        Ok(t)
    });
    let _ = std::fs::remove_file(zip);
    let r = match r {
        Ok(t) => (true, t),
        Err(e) => (false, format!("Wiederherstellen fehlgeschlagen: {e}")),
    };
    let _ = std::fs::write(d.join("ergebnis.txt"), format!("{}\n{}", r.0, r.1));
    Some(r)
}

/// Ergebnis für die Anzeige nach dem Neustart (nur einmal)
pub fn ergebnis() -> Option<(bool, String)> {
    let f = auto_dir()?.join("ergebnis.txt");
    let s = std::fs::read_to_string(&f).ok()?;
    let _ = std::fs::remove_file(f);
    s.split_once('\n').map(|(a, b)| (a == "true", b.to_string()))
}

// ------------------------------------------------------------------ CRC32 / ZIP

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for i in 0..256u32 {
            let mut c = i;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            t[i as usize] = c;
        }
        t
    });
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = t[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn dos_time() -> (u16, u16) {
    // Datum/Uhrzeit für den ZIP-Eintrag aus der Systemzeit (UTC)
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, mo, d, h, mi, s) = civil(secs);
    let date = (((y.saturating_sub(1980)) as u16) << 9) | ((mo as u16) << 5) | d as u16;
    let time = ((h as u16) << 11) | ((mi as u16) << 5) | (s as u16 / 2);
    (time, date)
}

/// Sekunden seit 1970 → (Jahr, Monat, Tag, Stunde, Minute, Sekunde)
pub fn civil(secs: u64) -> (u32, u32, u32, u32, u32, u32) {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as u32, m as u32, d as u32, (rem / 3600) as u32, ((rem % 3600) / 60) as u32, (rem % 60) as u32)
}

pub fn write_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (time, date) = dos_time();
    let mut out = Vec::new();
    let mut central = Vec::new();
    let w16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let w32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, data) in entries {
        let crc = crc32(data);
        let off = out.len() as u32;
        let nb = name.as_bytes();
        // lokaler Kopf
        w32(&mut out, 0x0403_4b50);
        w16(&mut out, 20);
        w16(&mut out, 0x0800); // UTF-8-Namen
        w16(&mut out, 0); // gespeichert
        w16(&mut out, time);
        w16(&mut out, date);
        w32(&mut out, crc);
        w32(&mut out, data.len() as u32);
        w32(&mut out, data.len() as u32);
        w16(&mut out, nb.len() as u16);
        w16(&mut out, 0);
        out.extend_from_slice(nb);
        out.extend_from_slice(data);
        // Eintrag im Inhaltsverzeichnis
        w32(&mut central, 0x0201_4b50);
        w16(&mut central, 20);
        w16(&mut central, 20);
        w16(&mut central, 0x0800);
        w16(&mut central, 0);
        w16(&mut central, time);
        w16(&mut central, date);
        w32(&mut central, crc);
        w32(&mut central, data.len() as u32);
        w32(&mut central, data.len() as u32);
        w16(&mut central, nb.len() as u16);
        w16(&mut central, 0);
        w16(&mut central, 0);
        w16(&mut central, 0);
        w16(&mut central, 0);
        w32(&mut central, 0);
        w32(&mut central, off);
        central.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    w32(&mut out, 0x0605_4b50);
    w16(&mut out, 0);
    w16(&mut out, 0);
    w16(&mut out, entries.len() as u16);
    w16(&mut out, entries.len() as u16);
    w32(&mut out, cd_len);
    w32(&mut out, cd_off);
    w16(&mut out, 0);
    out
}

pub fn read_zip(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let r16 = |o: usize| -> Result<u16, String> { data.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or_else(|| "Datei ist beschädigt (zu kurz)".to_string()) };
    let r32 = |o: usize| -> Result<u32, String> { data.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| "Datei ist beschädigt (zu kurz)".to_string()) };
    // Ende des Inhaltsverzeichnisses suchen
    if data.len() < 22 {
        return Err("Keine ZIP-Datei".into());
    }
    let mut eocd = None;
    let lo = data.len().saturating_sub(22 + 65535);
    for i in (lo..=data.len() - 22).rev() {
        if r32(i)? == 0x0605_4b50 {
            eocd = Some(i);
            break;
        }
    }
    let eocd = eocd.ok_or("Keine ZIP-Datei (Inhaltsverzeichnis fehlt)")?;
    let n = r16(eocd + 10)? as usize;
    let mut p = r32(eocd + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..n {
        if r32(p)? != 0x0201_4b50 {
            return Err("Inhaltsverzeichnis der ZIP-Datei ist beschädigt".into());
        }
        let method = r16(p + 10)?;
        let crc = r32(p + 16)?;
        let csize = r32(p + 20)? as usize;
        let nl = r16(p + 28)? as usize;
        let el = r16(p + 30)? as usize;
        let cl = r16(p + 32)? as usize;
        let off = r32(p + 42)? as usize;
        let name = String::from_utf8_lossy(data.get(p + 46..p + 46 + nl).ok_or("beschädigt")?).to_string();
        p += 46 + nl + el + cl;
        if name.ends_with('/') {
            continue;
        }
        if method != 0 {
            return Err(format!("„{}“ ist gepackt – bitte nur von Chiply erstellte Sicherungen verwenden (oder die ZIP-Datei ohne Komprimierung neu packen)", name));
        }
        let lnl = r16(off + 26)? as usize;
        let lel = r16(off + 28)? as usize;
        let start = off + 30 + lnl + lel;
        let body = data.get(start..start + csize).ok_or("Datei ist beschädigt")?.to_vec();
        if crc32(&body) != crc {
            return Err(format!("Prüfsumme von „{}“ stimmt nicht – Sicherung ist beschädigt", name));
        }
        out.push((name, body));
    }
    Ok(out)
}

// ------------------------------------------------------------------ Sicherung

#[derive(Default, Clone)]
pub struct Summary {
    pub files: usize,
    pub bytes: usize,
    pub projects: usize,
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, PathBuf)>, depth: usize, filter: &dyn Fn(&Path) -> bool) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<_> = rd.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for e in items {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            // keine alten Sicherungen in die Sicherung packen
            if depth < 6 && name != "Sicherungen" {
                walk(&p, &format!("{}{}/", rel, name), out, depth + 1, filter);
            }
        } else if filter(&p) {
            out.push((format!("{}{}", rel, name), p));
        }
    }
}

fn is_project(p: &Path) -> bool {
    p.extension().map_or(false, |e| PROJ_EXT.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Alle zu sichernden Dateien sammeln: (Name in der Sicherung, Pfad)
pub fn collect(project_dir: Option<&Path>) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for (name, dir) in config_dirs() {
        walk(&dir, &format!("config/{}/", name), &mut out, 0, &|_| true);
    }
    if let Some(d) = project_dir {
        walk(d, "projekte/ordner/", &mut out, 0, &|p| is_project(p));
    }
    out
}

/// Sicherung schreiben. `open`: die gerade offenen Projekte (Dateiname, Inhalt, ursprünglicher Pfad)
pub fn create(target: &Path, open: &[(String, Vec<u8>, Option<PathBuf>)], project_dir: Option<&Path>) -> Result<Summary, String> {
    let files = collect(project_dir);
    let mut entries = Vec::new();
    let mut manifest = String::from("Chiply-Sicherung\nversion=1\n");
    let (y, mo, d, h, mi, _) = civil(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
    manifest += &format!("erstellt={:04}-{:02}-{:02} {:02}:{:02} UTC\n", y, mo, d, h, mi);
    if let Some(dir) = project_dir {
        manifest += &format!("projektordner={}\n", dir.display());
    }
    let mut sum = Summary::default();
    for (key, path) in &files {
        let Ok(data) = std::fs::read(path) else { continue };
        sum.files += 1;
        sum.bytes += data.len();
        if key.starts_with("projekte/") {
            sum.projects += 1;
        }
        manifest += &format!("datei={}|{}\n", key, path.display());
        entries.push((key.clone(), data));
    }
    for (name, data, orig) in open {
        let clean: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
        let key = format!("projekte/offen/{}", clean);
        if entries.iter().any(|(k, _)| *k == key) {
            continue;
        }
        sum.files += 1;
        sum.bytes += data.len();
        sum.projects += 1;
        manifest += &format!("datei={}|{}\n", key, orig.as_ref().map(|p| p.display().to_string()).unwrap_or_default());
        entries.push((key, data.clone()));
    }
    if entries.is_empty() {
        return Err("Es gibt noch nichts zu sichern".into());
    }
    entries.insert(0, ("sicherung.txt".into(), manifest.into_bytes()));
    if let Some(dir) = target.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(target, write_zip(&entries)).map_err(|e| e.to_string())?;
    Ok(sum)
}

/// Inhalt einer Sicherung prüfen (für die Anzeige vor dem Wiederherstellen)
pub struct Inspect {
    pub created: String,
    pub config: usize,
    pub projects: Vec<(String, Option<PathBuf>)>,
    entries: Vec<(String, Vec<u8>)>,
}

pub fn inspect(path: &Path) -> Result<Inspect, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let entries = read_zip(&data)?;
    let manifest = entries.iter().find(|(n, _)| n == "sicherung.txt").map(|(_, d)| String::from_utf8_lossy(d).to_string()).ok_or("Das ist keine Chiply-Sicherung (sicherung.txt fehlt)")?;
    let created = manifest.lines().find_map(|l| l.strip_prefix("erstellt=")).unwrap_or("?").to_string();
    let orig = |key: &str| -> Option<PathBuf> { manifest.lines().filter_map(|l| l.strip_prefix("datei=")).find_map(|l| l.split_once('|').filter(|(k, p)| *k == key && !p.is_empty()).map(|(_, p)| PathBuf::from(p))) };
    let config = entries.iter().filter(|(n, _)| n.starts_with("config/")).count();
    let projects = entries.iter().filter(|(n, _)| n.starts_with("projekte/")).map(|(n, _)| (n.clone(), orig(n))).collect();
    Ok(Inspect { created, config, projects, entries })
}

/// Wiederherstellen. Vorher wird der aktuelle Stand automatisch gesichert.
/// `to_orig`: Projektdateien an den ursprünglichen Ort (vorhandene werden überschrieben),
/// sonst in `proj_target` (Ordner „Chiply wiederhergestellt“).
pub fn restore(ins: &Inspect, to_orig: bool, proj_target: &Path) -> Result<String, String> {
    // 1. Sicherheitskopie des aktuellen Stands
    let mut safety = String::new();
    if let Some(dir) = auto_dir() {
        let (y, mo, d, h, mi, s) = civil(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
        let p = dir.join(format!("vor-wiederherstellung_{:04}-{:02}-{:02}_{:02}{:02}{:02}.zip", y, mo, d, h, mi, s));
        if create(&p, &[], None).is_ok() {
            safety = p.display().to_string();
        }
    }
    // 2. Einstellungen zurückschreiben
    let dirs = config_dirs();
    let mut n_cfg = 0;
    let mut n_proj = 0;
    for (key, data) in &ins.entries {
        if let Some(rest) = key.strip_prefix("config/") {
            let Some((app, file)) = rest.split_once('/') else { continue };
            if file.split('/').any(|c| c == ".." || c.is_empty()) {
                continue;
            }
            let Some((_, base)) = dirs.iter().find(|(n, _)| *n == app) else { continue };
            let dst = base.join(file);
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            std::fs::write(&dst, data).map_err(|e| format!("{}: {}", dst.display(), e))?;
            n_cfg += 1;
        } else if let Some(rest) = key.strip_prefix("projekte/") {
            if rest.split('/').any(|c| c == ".." || c.is_empty()) {
                continue;
            }
            let orig = ins.projects.iter().find(|(k, _)| k == key).and_then(|(_, p)| p.clone());
            let dst = match (to_orig, orig) {
                (true, Some(o)) => o,
                _ => proj_target.join(rest),
            };
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            std::fs::write(&dst, data).map_err(|e| format!("{}: {}", dst.display(), e))?;
            n_proj += 1;
        }
    }
    let mut msg = format!("{} Einstellungsdateien und {} Projektdateien wiederhergestellt.", n_cfg, n_proj);
    if n_proj > 0 && !to_orig {
        msg += &format!(" Projekte liegen in {}.", proj_target.display());
    }
    if !safety.is_empty() {
        msg += &format!(" Der vorherige Stand wurde gesichert: {}", safety);
    }
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_roundtrip_and_crc() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let e = vec![("a.txt".to_string(), b"Hallo".to_vec()), ("ordner/ü.json".to_string(), vec![0u8, 1, 2, 255])];
        let z = write_zip(&e);
        let back = read_zip(&z).unwrap();
        assert_eq!(back, e);
        // beschädigt → Fehler
        let mut bad = z.clone();
        bad[36] ^= 0xFF; // ein Byte im Inhalt von a.txt
        assert!(read_zip(&bad).is_err());
    }

    #[test]
    fn backup_and_restore() {
        let l = eindeutig(vec![("a.dcam".into(), vec![1], None), ("A.dcam".into(), vec![2], None), ("b".into(), vec![3], None)]);
        assert_eq!(l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["a.dcam", "A (2).dcam", "b"]);
        assert_eq!(Einst::aus("projektordner=/x\nautomatisch=aus\n"), Einst { projekte: Some("/x".into()), auto: None });
        let tmp = std::env::temp_dir().join(format!("spancam_bk_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        // eigener Konfigurationsordner nur für den Test
        std::env::set_var("APPDATA", tmp.join("appdata"));
        let cfg = tmp.join("appdata").join("DrehCAM");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("maschine.json"), "{\"name\":\"Test\"}").unwrap();
        let proj = tmp.join("welle.dcam");
        std::fs::write(&proj, "projekt").unwrap();
        let zip = tmp.join("sicherung.zip");
        let s = create(&zip, &[("welle.dcam".into(), std::fs::read(&proj).unwrap(), Some(proj.clone()))], None).unwrap();
        assert_eq!(s.projects, 1);
        // ändern, dann wiederherstellen
        std::fs::write(cfg.join("maschine.json"), "kaputt").unwrap();
        let ins = inspect(&zip).unwrap();
        assert_eq!(ins.projects.len(), 1);
        let out = tmp.join("wieder");
        restore(&ins, false, &out).unwrap();
        assert_eq!(std::fs::read_to_string(cfg.join("maschine.json")).unwrap(), "{\"name\":\"Test\"}");
        assert_eq!(std::fs::read_to_string(out.join("offen").join("welle.dcam")).unwrap(), "projekt");
        // Neuer Rechner: alles weg, beim nächsten Start aus der Sicherung wieder da
        std::env::set_var("HOME", &tmp);
        std::env::set_var("USERPROFILE", &tmp);
        for (_, d) in config_dirs() {
            let _ = std::fs::remove_dir_all(d);
        }
        assert!(einspielen().is_none());
        vormerken(&zip, false).unwrap();
        // was beim Beenden noch geschrieben wird, darf nicht gewinnen
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("maschine.json"), "alt").unwrap();
        assert!(vorgemerkt() && einspielen().unwrap().0 && !vorgemerkt());
        assert_eq!(std::fs::read_to_string(cfg.join("maschine.json")).unwrap(), "{\"name\":\"Test\"}");
        assert!(ergebnis().unwrap().0 && ergebnis().is_none());
        assert_eq!(crate::update::take_open(&cfg).len(), 1);
        // automatische Sicherung: nur, wenn sich etwas geändert hat
        let auto = tmp.join("auto");
        assert!(automatisch(&auto, &[]).unwrap().is_some());
        assert!(automatisch(&auto, &[]).unwrap().is_none());
        // aufräumen: die neuesten 20 und von älteren Tagen je eine
        for t in 1..=28 {
            for h in [10, 11] {
                std::fs::write(auto.join(format!("{AUTO}2020-01-{t:02}_{h}0000.zip")), "x").unwrap();
            }
        }
        std::fs::write(auto.join("meine Datei.zip"), "x").unwrap();
        std::fs::write(cfg.join("maschine.json"), "neu").unwrap();
        assert!(automatisch(&auto, &[]).unwrap().is_some());
        let l = automatische(&auto);
        assert!(l.len() >= 28 && l.len() < 45, "{}", l.len());
        assert!(auto.join("meine Datei.zip").exists());
        // Sicherheitskopie wurde angelegt
        assert!(auto_dir().unwrap().read_dir().unwrap().count() >= 1);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
