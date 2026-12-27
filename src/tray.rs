//! Notification area icon and its menu.

use crate::scene::{self, SCENES};
use crate::settings::{self, Settings};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const MESSAGE: u32 = WM_APP + 1;
const FPS_CHOICES: [u32; 7] = [15, 30, 60, 100, 120, 144, 200];

pub enum Action {
    ToggleWallpaper,
    ToggleTaskbar,
    TogglePause,
    Fps(u32),
    Scene(&'static str),
    ToggleAutostart,
    Exit,
}

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        Tray { hwnd, icon: butterfly_icon().unwrap_or_default() }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: 1, ..Default::default() }
    }

    /// Adds or updates the icon. `false` if there is no taskbar yet and the call has to be repeated.
    pub fn show(&self, paused: bool) -> bool {
        let mut d = self.data();
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = MESSAGE;
        d.hIcon = self.icon;
        let tip = if paused { "Glyphwing (paused)" } else { "Glyphwing" };
        for (to, from) in d.szTip.iter_mut().zip(tip.encode_utf16()) {
            *to = from;
        }
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() || Shell_NotifyIconW(NIM_ADD, &d).as_bool() }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

/// Shows the menu at the cursor and returns the choice. Runs a message loop of its own, so it borrows nothing
/// from the application: the tray icon may be gone by the time the menu closes.
pub fn menu(hwnd: HWND, paused: bool, settings: &Settings) -> Option<Action> {
    const PAUSE: usize = 1;
    const AUTOSTART: usize = 2;
    const EXIT: usize = 3;
    const WALLPAPER: usize = 4;
    const TASKBAR: usize = 5;
    const SCENE: usize = 100;
    const FPS: usize = 1000;
    unsafe {
        let (menu, scenes, fps) = (CreatePopupMenu().ok()?, CreatePopupMenu().ok()?, CreatePopupMenu().ok()?);
        let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        let current = scene::find(&settings.scene).name;
        for (i, s) in SCENES.iter().enumerate() {
            let _ = AppendMenuW(scenes, MF_STRING | check(s.name == current), SCENE + i, &HSTRING::from(s.title));
        }
        let mut choices = FPS_CHOICES.to_vec();
        if !choices.contains(&settings.fps) {
            choices.push(settings.fps); // a custom value from the ini file
            choices.sort();
        }
        for n in choices {
            let _ =
                AppendMenuW(fps, MF_STRING | check(n == settings.fps), FPS + n as usize, &HSTRING::from(n.to_string()));
        }
        // Pause, scene and frame rate only concern the wallpaper.
        let live = if settings.wallpaper { MF_ENABLED } else { MF_GRAYED };
        let _ = AppendMenuW(menu, MF_STRING | check(settings.wallpaper), WALLPAPER, w!("Live wallpaper"));
        let _ = AppendMenuW(menu, MF_STRING | check(settings.clear_taskbar), TASKBAR, w!("Transparent taskbar"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING | check(paused) | live, PAUSE, w!("Pause"));
        let _ = AppendMenuW(menu, MF_POPUP | live, scenes.0 as usize, w!("Scene"));
        let _ = AppendMenuW(menu, MF_POPUP | live, fps.0 as usize, w!("Frames per second"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING | check(settings::autostart()), AUTOSTART, w!("Start with Windows"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, EXIT, w!("Exit"));

        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Without this the menu does not close when clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let id =
            TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None).0 as usize;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match id {
            WALLPAPER => Some(Action::ToggleWallpaper),
            TASKBAR => Some(Action::ToggleTaskbar),
            PAUSE => Some(Action::TogglePause),
            AUTOSTART => Some(Action::ToggleAutostart),
            EXIT => Some(Action::Exit),
            n if (SCENE..SCENE + SCENES.len()).contains(&n) => Some(Action::Scene(SCENES[n - SCENE].name)),
            n if n > FPS => Some(Action::Fps((n - FPS) as u32)),
            _ => None,
        }
    }
}

/// A butterfly made of 8x8 cells, 4 pixels per cell.
fn butterfly_icon() -> windows::core::Result<HICON> {
    const N: usize = 32;
    const ART: [&str; 8] =
        ["##....##", "###..###", "########", ".######.", "..####..", ".######.", ".##..##.", "........"];
    let mut color = [0u8; N * N * 4];
    let mask = [0u8; N * N / 8];
    for y in 0..N {
        for x in 0..N {
            if ART[y / 4].as_bytes()[x / 4] == b'#' && x % 4 != 3 && y % 4 != 3 {
                let k = (x + y) as u8;
                color[(y * N + x) * 4..][..4].copy_from_slice(&[255, 120 + k, 20 + k, 255]);
            }
        }
    }
    unsafe { CreateIcon(None, N as i32, N as i32, 1, 32, mask.as_ptr(), color.as_ptr()) }
}
