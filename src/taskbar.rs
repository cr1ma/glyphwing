//! Transparent taskbar: loads `glyphwing_taskbar.dll` into Explorer and controls it.
//! What the module itself does is described in `taskbar/src/lib.rs`.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use windows::core::{s, w, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

// Must match taskbar/src/lib.rs.
const CLSID: GUID = GUID::from_u128(0x6f0c2b51_6b0e_4c0b_9c57_3d1b7c4e5a10);
const CONTROL_CLASS: PCWSTR = w!("GlyphwingTaskbar1");
const SET: u32 = WM_APP;

/// A freshly started Explorer has no UI yet, so keep trying for about a minute.
const ATTEMPTS: u32 = 30;
const PAUSE: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Taskbar {
    /// What has already been sent, and to which window.
    sent: Option<(isize, bool)>,
    /// The Explorer process the module is being loaded into, and the number of attempts so far.
    explorer: u32,
    attempts: u32,
    next: Option<Instant>,
    /// The answer of the thread that is loading the module right now.
    loading: Option<Receiver<HRESULT>>,
}

/// Full path of the module. Explorer resolves it, so it must never be relative.
fn dll() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("glyphwing_taskbar.dll"))
}

impl Taskbar {
    /// Brings the taskbar to the desired state. Called on every check, does no unnecessary work.
    /// Returns an error only when all attempts have been used up.
    pub fn sync(&mut self, on: bool) -> Result<(), HRESULT> {
        let control = unsafe { FindWindowExW(Some(HWND_MESSAGE), None, CONTROL_CLASS, None) };
        if let Ok(h) = control {
            let state = (h.0 as isize, on);
            // A new module does not need to be told that transparency is off.
            if self.sent != Some(state) && (on || self.sent.is_some()) {
                unsafe {
                    let _ = PostMessageW(Some(h), SET, WPARAM(on as usize), LPARAM(GetCurrentProcessId() as isize));
                }
                self.sent = Some(state);
            }
            return Ok(());
        }
        self.sent = None;
        if on {
            self.load()
        } else {
            Ok(())
        }
    }

    /// Loads the module into Explorer. This can take seconds, so a separate thread does it.
    fn load(&mut self) -> Result<(), HRESULT> {
        if let Some(answer) = &self.loading {
            let Ok(result) = answer.try_recv() else { return Ok(()) };
            self.loading = None;
            self.next = Some(Instant::now() + PAUSE);
            if result.is_err() && self.attempts >= ATTEMPTS {
                return Err(result);
            }
        }
        let mut pid = 0;
        unsafe {
            let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), None) else { return Ok(()) };
            GetWindowThreadProcessId(tray, Some(&mut pid));
        }
        if pid != self.explorer {
            self.explorer = pid;
            self.retry();
        }
        if pid == 0 || self.attempts >= ATTEMPTS || self.next.is_some_and(|t| Instant::now() < t) {
            return Ok(());
        }
        self.attempts += 1;
        let (tx, rx) = channel();
        self.loading = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(inject(pid));
        });
        Ok(())
    }

    /// Starts the attempts over, for example when transparency has been switched on again.
    pub fn retry(&mut self) {
        self.attempts = 0;
        self.next = None;
    }
}

fn inject(pid: u32) -> HRESULT {
    type Init = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, GUID, PCWSTR) -> HRESULT;
    let Some(path) = dll().ok().filter(|p| p.is_file()) else {
        return ERROR_FILE_NOT_FOUND.to_hresult();
    };
    unsafe {
        let xaml = match LoadLibraryExW(w!("Windows.UI.Xaml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            Ok(m) => m,
            Err(e) => return e.code(),
        };
        let mut result = ERROR_PROC_NOT_FOUND.to_hresult();
        if let Some(f) = GetProcAddress(xaml, s!("InitializeXamlDiagnosticsEx")) {
            // SAFETY: the signature is that of `InitializeXamlDiagnosticsEx` in `xamlOM.h`.
            let init: Init = std::mem::transmute(f);
            let path = HSTRING::from(path.as_os_str());
            // A connection name that is taken yields "not found": try the next one.
            for n in 1..=64 {
                let name = HSTRING::from(format!("VisualDiagConnection{n}"));
                result = init(PCWSTR(name.as_ptr()), pid, PCWSTR::null(), PCWSTR(path.as_ptr()), CLSID, PCWSTR::null());
                if result != ERROR_NOT_FOUND.to_hresult() {
                    break;
                }
            }
        }
        let _ = FreeLibrary(xaml);
        result
    }
}
