//! Estlcam-CNC-Fenster in den Reiter „Maschine“ legen.
//!
//! Estlcam bleibt ein eigenes Programm. Sein Fenster wird nur über die freie Fläche gelegt und mitbewegt,
//! nicht eingebettet und auch nicht Chiply untergeordnet: Beides würde das Estlcam-Fenster mitreißen,
//! wenn Chiply abstürzt, womöglich mitten im Fräsen.

/// Lage in Bildpunkten, bezogen auf den Inhalt des Chiply-Fensters
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lage {
    pub x: i32,
    pub y: i32,
    pub b: i32,
    pub h: i32,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Zustand {
    /// Estlcam läuft nicht
    Weg,
    Da,
    /// größer als die Fläche: Mindestgröße von Estlcam
    ZuGross,
    /// Windows lässt das Verschieben nicht zu
    Gesperrt,
}

#[derive(Default)]
pub struct Dock {
    fenster: isize,
    gesucht: Option<std::time::Instant>,
}

impl Dock {
    pub fn da(&self) -> bool {
        self.fenster != 0
    }
}

/// Gehört der Programmname zur Estlcam-Steuerung (Estlcam12_CNC.exe)?
pub fn ist_cnc(pfad: &str) -> bool {
    let n = pfad.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    n.starts_with("estlcam") && n.ends_with("cnc.exe")
}

#[test]
fn estlcam_program_name() {
    assert!(ist_cnc(r"C:\Program Files (x86)\Estlcam12\Estlcam12_CNC.exe"));
    assert!(!ist_cnc(r"C:\Program Files (x86)\Estlcam12\Estlcam12_CAM.exe"));
    assert!(!ist_cnc(r"C:\Estlcam\cnc.exe"));
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    type Hwnd = isize;

    #[repr(C)]
    #[derive(Default, Clone, Copy, Debug)]
    pub(super) struct Rect {
        pub l: i32,
        pub o: i32,
        pub r: i32,
        pub u: i32,
    }
    #[repr(C)]
    struct Punkt {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(f: extern "system" fn(Hwnd, isize) -> i32, p: isize) -> i32;
        fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
        fn IsWindowVisible(h: Hwnd) -> i32;
        fn IsWindow(h: Hwnd) -> i32;
        fn IsIconic(h: Hwnd) -> i32;
        fn IsZoomed(h: Hwnd) -> i32;
        fn GetWindow(h: Hwnd, cmd: u32) -> Hwnd;
        fn GetWindowRect(h: Hwnd, r: *mut Rect) -> i32;
        fn ClientToScreen(h: Hwnd, p: *mut Punkt) -> i32;
        fn SetWindowPos(h: Hwnd, nach: Hwnd, x: i32, y: i32, b: i32, ho: i32, f: u32) -> i32;
        fn ShowWindowAsync(h: Hwnd, c: i32) -> i32;
        fn GetForegroundWindow() -> Hwnd;
        fn GetWindowLongW(h: Hwnd, i: i32) -> i32;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(h: Hwnd, a: u32, p: *mut c_void, n: u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(a: u32, erben: i32, pid: u32) -> *mut c_void;
        fn CloseHandle(h: *mut c_void) -> i32;
        fn QueryFullProcessImageNameW(p: *mut c_void, f: u32, buf: *mut u16, n: *mut u32) -> i32;
    }

    const NOSIZE: u32 = 0x1;
    const NOMOVE: u32 = 0x2;
    const NOZORDER: u32 = 0x4;
    const NOACTIVATE: u32 = 0x10;
    const NOOWNERZORDER: u32 = 0x200;
    const ASYNC: u32 = 0x4000;

    fn pid(h: Hwnd) -> u32 {
        let mut p = 0;
        unsafe { GetWindowThreadProcessId(h, &mut p) };
        p
    }

    fn programm(pid: u32) -> String {
        unsafe {
            // nur der Name, das erlaubt Windows auch bei Programmen mit Administratorrechten
            let h = OpenProcess(0x1000, 0, pid);
            if h.is_null() {
                return String::new();
            }
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n);
            CloseHandle(h);
            if ok == 0 { String::new() } else { String::from_utf16_lossy(&b[..n as usize]) }
        }
    }

    extern "system" fn sammeln(h: Hwnd, p: isize) -> i32 {
        // sichtbare Hauptfenster, keine Dialoge
        unsafe {
            if IsWindowVisible(h) != 0 && GetWindow(h, 4) == 0 {
                (*(p as *mut Vec<Hwnd>)).push(h);
            }
        }
        1
    }

    fn fenster() -> Vec<Hwnd> {
        let mut l: Vec<Hwnd> = Vec::new();
        unsafe { EnumWindows(sammeln, &mut l as *mut _ as isize) };
        l
    }

    fn flaeche(h: Hwnd) -> i64 {
        let mut r = Rect::default();
        unsafe { GetWindowRect(h, &mut r) };
        (r.r - r.l) as i64 * (r.u - r.o) as i64
    }

    /// sichtbarer Rahmen: Windows rechnet seitlich und unten ein paar unsichtbare Punkte zum Fenster dazu
    pub(super) fn sichtbar(h: Hwnd) -> Rect {
        let mut r = Rect::default();
        unsafe {
            if DwmGetWindowAttribute(h, 9, &mut r as *mut _ as *mut c_void, std::mem::size_of::<Rect>() as u32) != 0 || r.r <= r.l {
                GetWindowRect(h, &mut r);
            }
        }
        r
    }

    /// linke obere Ecke der Fläche auf dem Bildschirm
    #[cfg(test)]
    pub(super) fn ecke(ich: Hwnd, l: Lage) -> (i32, i32) {
        let mut p = Punkt { x: l.x, y: l.y };
        unsafe { ClientToScreen(ich, &mut p) };
        (p.x, p.y)
    }

    /// liegt `a` in der Fensterreihenfolge vor `b`?
    fn davor(a: Hwnd, b: Hwnd) -> bool {
        let mut h = b;
        for _ in 0..2000 {
            h = unsafe { GetWindow(h, 3) };
            if h == a {
                return true;
            }
            if h == 0 {
                break;
            }
        }
        false
    }

    fn eigenes() -> Hwnd {
        let p = std::process::id();
        fenster().into_iter().filter(|h| pid(*h) == p).max_by_key(|h| flaeche(*h)).unwrap_or(0)
    }

    fn suchen() -> Hwnd {
        fenster()
            .into_iter()
            // das Startbild hat keinen Knopf zum Maximieren, das Hauptfenster schon
            .filter(|h| unsafe { GetWindowLongW(*h, -16) } & 0x1_0000 != 0 && ist_cnc(&programm(pid(*h))))
            .max_by_key(|h| if unsafe { IsIconic(*h) } != 0 { 1 } else { flaeche(*h) }).unwrap_or(0)
    }

    impl Dock {
        /// in jedem Bild, solange der Reiter zu sehen ist
        pub fn zeigen(&mut self, l: Lage) -> Zustand {
            unsafe {
                if self.fenster != 0 && (IsWindow(self.fenster) == 0 || IsWindowVisible(self.fenster) == 0) {
                    self.fenster = 0;
                }
                if self.fenster == 0 {
                    if self.gesucht.map_or(false, |t| t.elapsed() < Duration::from_millis(700)) {
                        return Zustand::Weg;
                    }
                    self.gesucht = Some(Instant::now());
                    self.fenster = suchen();
                    if self.fenster == 0 {
                        return Zustand::Weg;
                    }
                }
                let e = self.fenster;
                let ich = eigenes();
                if ich == 0 || IsIconic(ich) != 0 {
                    return Zustand::Da;
                }
                let vorne = GetForegroundWindow();
                if IsIconic(e) != 0 || IsZoomed(e) != 0 {
                    // 4 = normal zeigen, ohne es nach vorne zu holen
                    ShowWindowAsync(e, 4);
                }
                let mut p = Punkt { x: l.x, y: l.y };
                ClientToScreen(ich, &mut p);
                let mut g = Rect::default();
                GetWindowRect(e, &mut g);
                let r = sichtbar(e);
                // unsichtbaren Rand über die Fläche hinausstehen lassen, damit keine Lücke bleibt
                let (x, y) = (p.x - (r.l - g.l), p.y - (r.o - g.o));
                let (b, h) = (l.b + (r.l - g.l) + (g.r - r.r), l.h + (r.o - g.o) + (g.u - r.u));
                let passt = g.l == x && g.o == y && g.r - g.l == b && g.u - g.o == h;
                // Chiply ist vorne: Estlcam darüber. Sonst die Reihenfolge der Fenster in Ruhe lassen.
                let heben = vorne == ich && !davor(e, ich);
                let mut ok = 1;
                if !passt || heben {
                    ok = SetWindowPos(e, 0, x, y, b, h, NOACTIVATE | ASYNC | NOOWNERZORDER | if heben { 0 } else { NOZORDER });
                }
                // Klick in Estlcam: Chiply direkt dahinter mitnehmen
                if vorne == e && GetWindow(e, 2) != ich {
                    SetWindowPos(ich, e, 0, 0, 0, 0, NOMOVE | NOSIZE | NOACTIVATE | ASYNC);
                }
                if ok == 0 {
                    Zustand::Gesperrt
                } else if r.r - r.l > l.b + 2 || r.u - r.o > l.h + 2 {
                    Zustand::ZuGross
                } else {
                    Zustand::Da
                }
            }
        }

        /// anderer Reiter: hinter Chiply, aber nicht versteckt, damit es in der Taskleiste erreichbar bleibt
        pub fn weg(&mut self) {
            if self.fenster != 0 {
                let ich = eigenes();
                if ich != 0 {
                    unsafe { SetWindowPos(self.fenster, ich, 0, 0, 0, 0, NOMOVE | NOSIZE | NOACTIVATE | ASYNC) };
                }
                *self = Dock::default();
            }
        }

        /// Fenster freigeben: ein Stück versetzt wieder vor Chiply
        pub fn loesen(&mut self) {
            if self.fenster != 0 {
                let mut r = Rect::default();
                unsafe {
                    GetWindowRect(self.fenster, &mut r);
                    SetWindowPos(self.fenster, 0, r.l + 60, r.o + 40, 0, 0, NOSIZE | NOACTIVATE | ASYNC);
                }
                *self = Dock::default();
            }
        }

        pub fn laeuft() -> bool {
            suchen() != 0
        }
    }
}

/// Auf dem Windows-Rechner von GitHub: ein echtes fremdes Fenster andocken
#[cfg(all(windows, test))]
mod pruefung {
    use super::*;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    #[repr(C)]
    struct Msg {
        h: isize,
        m: u32,
        w: usize,
        l: isize,
        t: u32,
        x: i32,
        y: i32,
        p: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowExW(e: u32, k: *const u16, t: *const u16, s: u32, x: i32, y: i32, b: i32, h: i32, o: isize, m: isize, i: isize, p: *mut c_void) -> isize;
        fn PeekMessageW(m: *mut Msg, h: isize, a: u32, b: u32, r: u32) -> i32;
        fn DispatchMessageW(m: *const Msg) -> isize;
        fn SetForegroundWindow(h: isize) -> i32;
        fn DestroyWindow(h: isize) -> i32;
    }

    fn fenster(t: &str, x: i32, y: i32) -> isize {
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // WS_OVERLAPPEDWINDOW | WS_VISIBLE
        unsafe { CreateWindowExW(0, w("STATIC").as_ptr(), w(t).as_ptr(), 0x10CF_0000, x, y, 700, 500, 0, 0, 0, std::ptr::null_mut()) }
    }

    fn pumpen(ms: u64) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(ms) {
            unsafe {
                let mut m: Msg = std::mem::zeroed();
                while PeekMessageW(&mut m, 0, 0, 0, 1) != 0 {
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// spielt Estlcam: wird als Estlcam12_CNC.exe gestartet und hält ein Fenster offen
    #[test]
    fn halter() {
        if std::env::var_os("CHIPLY_HALTER").is_some() {
            assert!(fenster("Estlcam CNC", 300, 200) != 0);
            pumpen(25_000);
        }
    }

    #[test]
    fn dock_real_window() {
        if std::env::var_os("CHIPLY_HALTER").is_some() {
            return;
        }
        let d = std::env::temp_dir().join(format!("chiply_dock_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("Estlcam12_CNC.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let ich = fenster("Chiply", 40, 40);
        assert!(ich != 0);
        let mut dock = Dock::default();
        let l = Lage { x: 30, y: 60, b: 600, h: 380 };
        assert_eq!(dock.zeigen(l), Zustand::Weg);
        let mut kind = std::process::Command::new(&exe).args(["pruefung::halter", "--test-threads=1"]).env("CHIPLY_HALTER", "1").spawn().unwrap();
        unsafe { SetForegroundWindow(ich) };
        let warte = |dock: &mut Dock, l: Lage| {
            let t = Instant::now();
            let mut letzte = (Zustand::Weg, win::Rect::default());
            while t.elapsed() < Duration::from_secs(15) {
                pumpen(60);
                let z = dock.zeigen(l);
                if dock.fenster != 0 {
                    let r = win::sichtbar(dock.fenster);
                    let q = win::ecke(ich, l);
                    letzte = (z.clone(), r);
                    if z == Zustand::Da && r.l == q.0 && r.o == q.1 && r.r - r.l == l.b && r.u - r.o == l.h {
                        return true;
                    }
                }
            }
            eprintln!("gewollt {l:?}, zuletzt {letzte:?}");
            false
        };
        let a = warte(&mut dock, l);
        // Chiply wird größer, die Fläche auch
        let b = warte(&mut dock, Lage { b: 640, h: 400, ..l });
        dock.weg();
        pumpen(300);
        let lebt = kind.try_wait().unwrap().is_none();
        let _ = kind.kill();
        let _ = kind.wait();
        unsafe { DestroyWindow(ich) };
        let _ = std::fs::remove_dir_all(d);
        assert!(a, "erste Lage nicht erreicht");
        assert!(b, "zweite Lage nicht erreicht");
        assert!(lebt, "das fremde Programm muss weiterlaufen");
    }
}

#[cfg(not(windows))]
impl Dock {
    pub fn zeigen(&mut self, _l: Lage) -> Zustand {
        // zum Prüfen der Oberfläche ohne Windows
        match std::env::var("CHIPLY_ESTLCAM").as_deref() {
            Ok("da") => Zustand::Da,
            Ok("gross") => Zustand::ZuGross,
            Ok("gesperrt") => Zustand::Gesperrt,
            _ => Zustand::Weg,
        }
    }
    pub fn weg(&mut self) {}
    pub fn loesen(&mut self) {}
    pub fn laeuft() -> bool {
        false
    }
}
