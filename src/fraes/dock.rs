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
    vorn: bool,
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
    #[derive(Default, Clone, Copy)]
    struct Rect {
        l: i32,
        o: i32,
        r: i32,
        u: i32,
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

    fn eigenes() -> Hwnd {
        let p = std::process::id();
        fenster().into_iter().filter(|h| pid(*h) == p).max_by_key(|h| flaeche(*h)).unwrap_or(0)
    }

    fn suchen() -> Hwnd {
        fenster().into_iter().filter(|h| ist_cnc(&programm(pid(*h)))).max_by_key(|h| if unsafe { IsIconic(*h) } != 0 { 1 } else { flaeche(*h) }).unwrap_or(0)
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
                    self.vorn = false;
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
                let mut r = Rect::default();
                GetWindowRect(e, &mut r);
                let passt = r.l == p.x && r.o == p.y && r.r - r.l == l.b && r.u - r.o == l.h;
                // Chiply ist vorne: Estlcam knapp darüber. Sonst die Reihenfolge der Fenster in Ruhe lassen.
                let heben = vorne == ich && !self.vorn;
                self.vorn = vorne == ich;
                let mut ok = 1;
                if !passt || heben {
                    ok = SetWindowPos(e, 0, p.x, p.y, l.b, l.h, NOACTIVATE | ASYNC | NOOWNERZORDER | if heben { 0 } else { NOZORDER });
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
