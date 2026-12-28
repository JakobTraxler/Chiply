//! G-Code-Sender für grblHAL (funktioniert auch mit Grbl 1.1) über USB/seriell.
//! Läuft in einem eigenen Thread; Zeichenzähl-Protokoll für flüssiges Streaming.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::mpsc::{channel, Receiver, Sender as MpscSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Cmd {
    Connect { port: String, baud: u32 },
    Disconnect,
    /// Normale Befehlszeile (ohne Zeilenende)
    Line(String),
    /// Befehl ohne Eintrag im Protokoll (Verfahren in kleinen Stücken)
    Still(String),
    /// Echtzeit-Befehl (z. B. '?' '!' '~' 0x18)
    RealTime(u8),
    Start(Vec<(usize, String)>),
    Stop,
    ToolChangeDone,
    SetRxBuffer(usize),
}

#[derive(Default, Clone)]
pub struct StreamState {
    pub total: usize,
    pub sent: usize,
    pub acked: usize,
    pub running: bool,
    /// Originalzeile der zuletzt bestätigten Zeile
    pub last_line: usize,
    pub tool_change: Option<String>,
    /// Originalzeile des aktuellen Halts (M0/M1/M6)
    pub stop_line: usize,
    pub error: Option<String>,
    pub done: bool,
    pub started: Option<Instant>,
    pub finished_after: Option<Duration>,
}

#[derive(Default, Clone)]
pub struct Shared {
    pub connected: bool,
    pub port: String,
    pub state: String,
    pub mpos: [f64; 3],
    pub wco: [f64; 3],
    pub feed: f64,
    pub rpm: f64,
    pub ov: [u32; 3],
    pub console: VecDeque<String>,
    pub stream: StreamState,
    pub version: String,
    /// Einstellungen des Boards ($0 … $132), sobald sie mit $$ gelesen wurden
    pub werte: std::collections::BTreeMap<u32, String>,
    /// gemeldete Eingänge (Pn:), z. B. „D“ Tür, „XYZ“ Endschalter
    pub pins: String,
    /// beantwortete Befehle: laufende Nummer, Befehl, gelungen
    pub antworten: VecDeque<(u64, String, bool)>,
    pub antwort_nr: u64,
    /// Zeit der letzten Statusmeldung
    pub gehoert: Option<Instant>,
}

impl Shared {
    fn beantwortet(&mut self, befehl: String, gut: bool) {
        self.antwort_nr += 1;
        self.antworten.push_back((self.antwort_nr, befehl, gut));
        while self.antworten.len() > 40 {
            self.antworten.pop_front();
        }
    }
    pub fn wpos(&self) -> [f64; 3] {
        [self.mpos[0] - self.wco[0], self.mpos[1] - self.wco[1], self.mpos[2] - self.wco[2]]
    }
    fn log(&mut self, s: String) {
        self.console.push_back(s);
        while self.console.len() > 600 {
            self.console.pop_front();
        }
    }
}

pub struct Sender {
    tx: MpscSender<Cmd>,
    pub shared: Arc<Mutex<Shared>>,
}

impl Sender {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        let shared = Arc::new(Mutex::new(Shared { ov: [100, 100, 100], state: "Getrennt".into(), ..Default::default() }));
        let sh = shared.clone();
        std::thread::spawn(move || worker(rx, sh));
        Sender { tx, shared }
    }
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
    pub fn line(&self, s: &str) {
        self.send(Cmd::Line(s.to_string()));
    }
    pub fn rt(&self, b: u8) {
        self.send(Cmd::RealTime(b));
    }
    pub fn snapshot(&self) -> Shared {
        self.shared.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

pub fn list_ports() -> Vec<String> {
    match serialport::available_ports() {
        Ok(v) => v.into_iter().map(|p| p.port_name).collect(),
        Err(_) => Vec::new(),
    }
}

/// Kommentare entfernen, Leerzeichen raus – spart Puffer im Controller
pub fn clean_line(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in s.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            ';' if depth == 0 => break,
            c if depth == 0 && !c.is_whitespace() => out.push(c.to_ascii_uppercase()),
            _ => {}
        }
    }
    out
}

/// Enthält die Zeile ein M6 (Werkzeugwechsel)?
pub fn is_tool_change(clean: &str) -> bool {
    has_m(clean, &[6.0])
}

/// Hält das Programm hier an? (M0, M1 oder M6 – der Sender wartet auf „Weiter“)
pub fn is_stop(clean: &str) -> bool {
    has_m(clean, &[0.0, 1.0, 6.0])
}

fn has_m(clean: &str, codes: &[f64]) -> bool {
    let b = clean.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'M' {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
                j += 1;
            }
            if let Ok(v) = clean[i + 1..j].parse::<f64>() {
                if codes.iter().any(|c| (v - c).abs() < 1e-9) {
                    return true;
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    false
}

fn parse3(s: &str) -> Option<[f64; 3]> {
    let v: Vec<f64> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    if v.len() >= 3 {
        Some([v[0], v[1], v[2]])
    } else {
        None
    }
}

fn parse_status(sh: &mut Shared, s: &str) {
    let inner = s.trim().trim_start_matches('<').trim_end_matches('>');
    let mut parts = inner.split('|');
    if let Some(st) = parts.next() {
        sh.state = st.to_string();
    }
    let mut wpos: Option<[f64; 3]> = None;
    sh.gehoert = Some(Instant::now());
    sh.pins.clear();
    for p in parts {
        if let Some((k, v)) = p.split_once(':') {
            match k {
                "MPos" => {
                    if let Some(a) = parse3(v) {
                        sh.mpos = a;
                    }
                }
                "WPos" => wpos = parse3(v),
                "Pn" => sh.pins = v.to_string(),
                "WCO" => {
                    if let Some(a) = parse3(v) {
                        sh.wco = a;
                    }
                }
                "FS" | "F" => {
                    let v: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                    if let Some(f) = v.first() {
                        sh.feed = *f;
                    }
                    if let Some(r) = v.get(1) {
                        sh.rpm = *r;
                    }
                }
                "Ov" => {
                    let v: Vec<u32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                    if v.len() >= 3 {
                        sh.ov = [v[0], v[1], v[2]];
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(w) = wpos {
        sh.mpos = [w[0] + sh.wco[0], w[1] + sh.wco[1], w[2] + sh.wco[2]];
    }
}

/// Alles schreiben, auch wenn der Anschluss zwischendurch nicht nachkommt (sonst käme eine Zeile halb oder doppelt an)
fn schreiben(p: &mut Box<dyn serialport::SerialPort>, mut d: &[u8]) -> bool {
    let t = Instant::now();
    while !d.is_empty() {
        match p.write(d) {
            Ok(n) if n > 0 => d = &d[n..],
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => {}
            Err(_) => return false,
        }
        if !d.is_empty() && t.elapsed() > Duration::from_secs(3) {
            return false;
        }
    }
    true
}

struct Stream {
    lines: Vec<(usize, String)>,
    next: usize,
    in_flight: VecDeque<(usize, usize)>, // (Länge inkl. \n, Originalzeile)
    waiting_tc: bool,
}

fn worker(rx: Receiver<Cmd>, sh: Arc<Mutex<Shared>>) {
    let mut port: Option<Box<dyn serialport::SerialPort>> = None;
    let mut rbuf: Vec<u8> = Vec::new();
    let mut last_poll = Instant::now();
    let mut stream: Option<Stream> = None;
    let mut rx_size: usize = 1000;
    // Befehle außerhalb des Streams, auf deren 'ok' wir warten
    let mut manual_pending: VecDeque<(String, bool)> = VecDeque::new();

    loop {
        // --- Befehle aus der Oberfläche ---
        loop {
            let cmd = match rx.try_recv() {
                Ok(c) => c,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => return,
            };
            let mut g = sh.lock().unwrap();
            match cmd {
                Cmd::Connect { port: name, baud } => {
                    match serialport::new(&name, baud).timeout(Duration::from_millis(5)).open() {
                        Ok(mut p) => {
                            let _ = p.write_data_terminal_ready(true);
                            port = Some(p);
                            g.connected = true;
                            g.werte.clear();
                            g.pins.clear();
                            g.version.clear();
                            g.stream = StreamState::default();
                            g.gehoert = None;
                            g.port = name.clone();
                            g.state = "Verbunden".into();
                            g.log(format!("> verbunden mit {} ({} Baud)", name, baud));
                            rbuf.clear();
                            manual_pending.clear();
                            // Version abfragen
                            if let Some(p) = port.as_mut() {
                                let _ = p.write_all(b"\n$I\n");
                                manual_pending.push_back(("$I".into(), true));
                            }
                        }
                        Err(e) => g.log(format!("! Verbindung fehlgeschlagen: {}", e)),
                    }
                }
                Cmd::Disconnect => {
                    port = None;
                    stream = None;
                    g.connected = false;
                    g.state = "Getrennt".into();
                    g.stream.running = false;
                    g.log("> getrennt".into());
                }
                Cmd::Line(l) => {
                    if let Some(p) = port.as_mut() {
                        if stream.is_some() && !stream.as_ref().unwrap().waiting_tc {
                            g.log("! Programm läuft – Befehl ignoriert".into());
                        } else if schreiben(p, format!("{}\n", l).as_bytes()) {
                            g.log(format!("> {}", l));
                            manual_pending.push_back((l, false));
                        }
                    }
                }
                Cmd::Still(l) => {
                    if let Some(p) = port.as_mut() {
                        if stream.is_none() && schreiben(p, format!("{}\n", l).as_bytes()) {
                            manual_pending.push_back((l, true));
                        }
                    }
                }
                Cmd::RealTime(b) => {
                    if let Some(p) = port.as_mut() {
                        let _ = p.write_all(&[b]);
                        if b == 0x18 {
                            g.log("> Reset".into());
                            stream = None;
                            manual_pending.clear();
                            g.stream.running = false;
                            g.stream.tool_change = None;
                        }
                    }
                }
                Cmd::Start(lines) => {
                    if port.is_some() {
                        let total = lines.len();
                        stream = Some(Stream { lines, next: 0, in_flight: VecDeque::new(), waiting_tc: false });
                        manual_pending.clear();
                        g.stream = StreamState { total, running: true, started: Some(Instant::now()), ..Default::default() };
                        g.log(format!("> Programmstart, {} Zeilen", total));
                    }
                }
                Cmd::Stop => {
                    if let Some(p) = port.as_mut() {
                        // Vorschub halten, dann Reset -> Puffer leer, Maschine steht
                        let _ = p.write_all(b"!");
                        std::thread::sleep(Duration::from_millis(250));
                        let _ = p.write_all(&[0x18]);
                    }
                    stream = None;
                    manual_pending.clear();
                    g.stream.running = false;
                    g.stream.tool_change = None;
                    g.log("> Programm abgebrochen (Hold + Reset)".into());
                }
                Cmd::ToolChangeDone => {
                    if let Some(s) = stream.as_mut() {
                        if s.waiting_tc {
                            s.waiting_tc = false;
                            s.next += 1; // M0/M6-Zeile überspringen
                            g.stream.tool_change = None;
                            g.log("> Weiter".into());
                        }
                    }
                }
                Cmd::SetRxBuffer(n) => rx_size = n.clamp(64, 16384),
            }
        }

        let Some(p) = port.as_mut() else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };

        // --- Status abfragen ---
        if last_poll.elapsed() > Duration::from_millis(150) {
    if !schreiben(p, b"?") {
                let mut g = sh.lock().unwrap();
                g.log("! Schreibfehler – Verbindung verloren".into());
                g.connected = false;
                g.state = "Getrennt".into();
                g.stream.running = false;
                port = None;
                stream = None;
                continue;
            }
            last_poll = Instant::now();
        }

        // --- Lesen ---
        let mut buf = [0u8; 1024];
        match p.read(&mut buf) {
            Ok(n) if n > 0 => rbuf.extend_from_slice(&buf[..n]),
            Ok(_) => {}
            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => {
                let mut g = sh.lock().unwrap();
                g.log(format!("! Lesefehler: {}", e));
                g.connected = false;
                g.state = "Getrennt".into();
                g.stream.running = false;
                port = None;
                stream = None;
                continue;
            }
        }
        while let Some(pos) = rbuf.iter().position(|&b| b == b'\n') {
            let line: String = String::from_utf8_lossy(&rbuf[..pos]).trim().to_string();
            rbuf.drain(..=pos);
            if line.is_empty() {
                continue;
            }
            let mut g = sh.lock().unwrap();
            if line.starts_with('<') {
                parse_status(&mut g, &line);
                continue;
            }
            let is_ok = line == "ok";
            let is_err = line.starts_with("error");
            if is_ok || is_err {
                let from_stream = stream.as_ref().map_or(false, |s| !s.in_flight.is_empty()) && manual_pending.is_empty();
                if from_stream {
                    let s = stream.as_mut().unwrap();
                    let (_, orig) = s.in_flight.pop_front().unwrap();
                    g.stream.acked += 1;
                    g.stream.last_line = orig;
                    if is_err {
                        let code = line.clone();
                        let text = s.lines.iter().find(|(o, _)| *o == orig).map(|x| x.1.clone()).unwrap_or_default();
                        g.stream.error = Some(format!("{} in Zeile {}: {}  – {}", code, orig + 1, text, grbl_error_text(&code)));
                        g.log(format!("! {} (Zeile {}: {})", code, orig + 1, text));
                        let _ = p.write_all(b"!");
                        stream = None;
                        g.stream.running = false;
                    }
                } else {
                    let (befehl, still) = manual_pending.pop_front().unwrap_or_default();
                    g.beantwortet(befehl, is_ok);
                    if still && is_ok {
                    } else if is_err {
                        let t = grbl_error_text(&line);
                        g.log(format!("< {} {}", line, t));
                    } else {
                        g.log("< ok".into());
                    }
                }
                continue;
            }
            if line.starts_with("ALARM") {
                // danach kommt auf offene Befehle keine Antwort mehr
                for (b, _) in std::mem::take(&mut manual_pending) {
                    g.beantwortet(b, false);
                }
                g.log(format!("< {}  – {}", line, alarm_text(&line)));
                if stream.is_some() {
                    g.stream.error = Some(format!("{} – {}", line, alarm_text(&line)));
                    stream = None;
                    g.stream.running = false;
                }
                continue;
            }
            if line.starts_with("Grbl") {
                // Startmeldung: Das Board hat neu gestartet, alles Gesendete ist weg
                manual_pending.clear();
                if stream.take().is_some() {
                    g.stream.running = false;
                    g.stream.error = Some("Das Board hat neu gestartet. Prüfe Stromversorgung und USB-Kabel.".into());
                }
            }
            if let Some((n, v)) = line.strip_prefix('$').and_then(|l| l.split_once('=')) {
                if let Ok(n) = n.parse::<u32>() {
                    // manche Boards hängen eine Erklärung in Klammern an
                    g.werte.insert(n, v.split_whitespace().next().unwrap_or_default().to_string());
                }
            }
            if line.starts_with("[VER:") {
                g.version = line.trim_matches(|c| c == '[' || c == ']').to_string();
            }
            g.log(format!("< {}", line));
        }

        // --- Streamen ---
        let mut finished = false;
        let mut verloren = false;
        if let Some(s) = stream.as_mut() {
            let mut g = sh.lock().unwrap();
            if !s.waiting_tc {
                loop {
                    if s.next >= s.lines.len() {
                        if s.in_flight.is_empty() {
                            finished = true;
                        }
                        break;
                    }
                    let (orig, text) = s.lines[s.next].clone();
                    if is_stop(&text) {
                        // erst warten, bis alles abgearbeitet ist und die Maschine steht
                        if s.in_flight.is_empty() && g.state.starts_with("Idle") {
                            s.waiting_tc = true;
                            g.stream.tool_change = Some(format!("Zeile {}: {}", orig + 1, text));
                            g.stream.stop_line = orig;
                            g.log(format!("> Halt: {}", text));
                        }
                        break;
                    }
                    let used: usize = s.in_flight.iter().map(|x| x.0).sum();
                    let len = text.len() + 1;
                    if used + len > rx_size && !s.in_flight.is_empty() {
                        break;
                    }
                    if !schreiben(p, format!("{}\n", text).as_bytes()) {
                        g.stream.error = Some("Die Verbindung nimmt nichts mehr an".into());
                        g.stream.running = false;
                        verloren = true;
                        break;
                    }
                    s.in_flight.push_back((len, orig));
                    s.next += 1;
                    g.stream.sent += 1;
                }
            }
        }
        if verloren {
            stream = None;
        }
        if finished {
            stream = None;
            let mut g = sh.lock().unwrap();
            g.stream.running = false;
            g.stream.done = true;
            g.stream.finished_after = g.stream.started.map(|t| t.elapsed());
            g.log("> Programm fertig".into());
        }
        // beim Übertragen sofort weiter, gewartet wird schon beim Lesen
        std::thread::sleep(Duration::from_micros(if stream.is_some() { 200 } else { 2000 }));
    }
}

pub fn grbl_error_text(code: &str) -> &'static str {
    let n: i32 = code.trim_start_matches("error:").trim().parse().unwrap_or(-1);
    match n {
        1 => "G-Code-Wort ohne Zahl",
        2 => "Zahlenformat ungültig",
        3 => "$-Befehl unbekannt",
        8 => "Befehl nur im Ruhezustand (Idle) erlaubt",
        9 => "G-Code gesperrt (Alarm oder Jog) – erst $X oder $H",
        5 => "Endschalter sind im Board ausgeschaltet ($21/$22)",
        15 => "Jog außerhalb des Verfahrwegs",
        20 => "Nicht unterstützter G-Code",
        22 => "Vorschub F fehlt",
        24 | 25 => "Doppelte Wörter / Achsen in der Zeile",
        33 => "Bogenziel ungültig (Radiusfehler)",
        36 => "Unbenutzte Wörter in der Zeile",
        _ => "",
    }
}

pub fn alarm_text(a: &str) -> &'static str {
    let n: i32 = a.trim_start_matches("ALARM:").trim().parse().unwrap_or(-1);
    match n {
        1 => "Endschalter ausgelöst (Hard Limit) – Position verloren, Referenzfahrt nötig",
        2 => "Ziel außerhalb des Verfahrwegs (Soft Limit)",
        3 => "Reset während der Bewegung – Position evtl. verloren",
        4 | 5 => "Fehler beim Antasten",
        6..=9 => "Referenzfahrt fehlgeschlagen",
        10 => "Not-Halt / Endschalter-Fehler",
        11 => "Referenzfahrt erforderlich ($H)",
        14 => "Spindel-Fehler",
        _ => "",
    }
}
