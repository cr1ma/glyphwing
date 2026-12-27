//! The place underneath the desktop icons.
//!
//! Windows has two layouts:
//! * new (Windows 11 24H2 and later): `Progman` holds both the icons (`SHELLDLL_DefView`) and the
//!   wallpaper (`WorkerW`); our window becomes a child of `Progman`, between the two;
//! * old: the icons live in one window and the wallpaper in the next top-level `WorkerW` behind it;
//!   our window goes inside that `WorkerW`.

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WALLPAPER_CLASS: PCWSTR = w!("GlyphwingSurface");

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Host {
    pub parent: HWND,
    /// The icon window to stay below (new layout only).
    pub icons: Option<HWND>,
    /// Top left corner of the parent's client area on the screen.
    pub origin: (i32, i32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Monitor {
    pub rect: RECT,
    pub work: RECT,
    pub dpi: u32,
    pub hz: u32,
}

impl Monitor {
    pub fn size(&self) -> (u32, u32) {
        ((self.rect.right - self.rect.left) as u32, (self.rect.bottom - self.rect.top) as u32)
    }
}

fn child(parent: Option<HWND>, after: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(parent, after, class, None).ok().filter(|h| !h.is_invalid()) }
}

/// Finds the place below the icons. `None` if Explorer is not ready yet.
/// `ask` tells Explorer to separate the wallpaper from the icons; regular checks do not need it.
pub fn find_host(ask: bool) -> Option<Host> {
    unsafe {
        let progman = child(None, None, w!("Progman"))?;
        if ask {
            SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
        }
        let host = |parent, icons| {
            let mut p = POINT::default();
            let _ = ClientToScreen(parent, &mut p);
            Some(Host { parent, icons, origin: (p.x, p.y) })
        };
        if let Some(icons) = child(Some(progman), None, w!("SHELLDLL_DefView")) {
            let raised = GetWindowLongPtrW(progman, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0;
            // In the old layout the icons leave Progman after the request; if they are still here, it is too early.
            return if raised { host(progman, Some(icons)) } else { None };
        }
        let mut top = None;
        while let Some(w) = child(None, top, w!("WorkerW")) {
            if child(Some(w), None, w!("SHELLDLL_DefView")).is_some() {
                return host(child(None, Some(w), w!("WorkerW"))?, None);
            }
            top = Some(w);
        }
        None
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<Monitor>);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut mi as *mut _ as *mut MONITORINFO).as_bool() {
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let mut dm = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            let _ = EnumDisplaySettingsW(PCWSTR(mi.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm);
            let hz = if dm.dmDisplayFrequency > 1 { dm.dmDisplayFrequency } else { 60 };
            out.push(Monitor { rect: mi.monitorInfo.rcMonitor, work: mi.monitorInfo.rcWork, dpi: dx, hz });
        }
        true.into()
    }
    let mut v: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|m| (m.rect.left, m.rect.top));
    v
}

unsafe extern "system" fn surface_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(h, msg, w, l),
    }
}

pub fn register_surface_class() {
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(surface_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: WALLPAPER_CLASS,
            ..Default::default()
        };
        RegisterClassW(&wc);
    }
}

/// Creates a wallpaper window that fills the monitor. It receives neither mouse input nor focus.
pub fn create_surface(host: &Host, m: &Monitor) -> windows::core::Result<HWND> {
    unsafe {
        let (w, h) = m.size();
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOPARENTNOTIFY,
            WALLPAPER_CLASS,
            None,
            WS_CHILD | WS_DISABLED,
            m.rect.left - host.origin.0,
            m.rect.top - host.origin.1,
            w as i32,
            h as i32,
            Some(host.parent),
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        place_below_icons(host, hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        Ok(hwnd)
    }
}

fn place_below_icons(host: &Host, hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(host.icons.unwrap_or(HWND_TOP)),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Puts the windows back if Explorer has reordered its layers (when the regular wallpaper changes, for example).
pub fn keep_order(host: &Host, surfaces: &[HWND]) {
    unsafe {
        let Some(icons) = host.icons else { return };
        let ours = |h: HWND| surfaces.contains(&h);
        let mut h = GetWindow(icons, GW_HWNDNEXT).unwrap_or_default();
        for _ in surfaces {
            if !ours(h) {
                surfaces.iter().for_each(|&s| place_below_icons(host, s));
                return;
            }
            h = GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
        }
    }
}
