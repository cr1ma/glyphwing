//! Whether windows cover the whole desktop on a monitor.

use crate::desktop::Monitor;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

fn touch(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

fn inside(a: &RECT, b: &RECT) -> bool {
    a.left >= b.left && a.top >= b.top && a.right <= b.right && a.bottom <= b.bottom
}

/// Bounds of an opaque window that is really visible on one of the `works` areas.
unsafe fn solid_rect(h: HWND, works: &[RECT]) -> Option<RECT> {
    // Cheap checks first: they rule out most windows.
    if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
        return None;
    }
    let mut r = RECT::default();
    GetWindowRect(h, &mut r).ok()?;
    if !works.iter().any(|w| touch(&r, w)) {
        return None;
    }
    let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
    // Overlays (NVIDIA, Discord and the like) span the whole screen but are transparent and click-through.
    if ex.contains(WS_EX_TRANSPARENT) || ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) {
        return None;
    }
    if ex.contains(WS_EX_LAYERED) {
        let (mut alpha, mut flags) = (0, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)).ok()?;
        if flags.contains(LWA_COLORKEY) || (flags.contains(LWA_ALPHA) && alpha < 255) {
            return None;
        }
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if pid == GetCurrentProcessId() {
        return None;
    }
    // Suspended Store apps and windows on other virtual desktops are "visible" but cloaked by DWM.
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
    if cloaked != 0 {
        return None;
    }
    let mut class = [0u16; 32];
    let n = GetClassNameW(h, &mut class) as usize;
    if ["Progman", "WorkerW"].iter().any(|c| c.encode_utf16().eq(class[..n].iter().copied())) {
        return None;
    }
    let mut frame = RECT::default();
    if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut frame as *mut _ as _, size_of::<RECT>() as u32)
        .is_ok()
    {
        r = frame;
    }
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

/// For every monitor: is the whole work area covered, by one window or by several together.
/// The taskbar does not count: a maximized window covers the desktop too.
pub fn covered(monitors: &[Monitor]) -> Vec<bool> {
    struct Seen {
        /// Work areas not yet covered by a single window.
        open: Vec<RECT>,
        rects: Vec<RECT>,
    }
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        let seen = &mut *(out.0 as *mut Seen);
        if let Some(r) = solid_rect(h, &seen.open) {
            seen.open.retain(|w| !inside(w, &r));
            seen.rects.push(r);
        }
        // Windows come in top to bottom order: once everything is covered, the lower ones do not matter.
        (!seen.open.is_empty()).into()
    }
    let mut seen = Seen { open: monitors.iter().map(|m| m.work).collect(), rects: vec![] };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut seen as *mut _ as isize));
        monitors
            .iter()
            .map(|m| {
                if !seen.open.contains(&m.work) {
                    return true;
                }
                let left = CreateRectRgnIndirect(&m.work);
                let window = CreateRectRgn(0, 0, 0, 0);
                let mut empty = false;
                for r in seen.rects.iter().filter(|r| touch(r, &m.work)) {
                    let _ = SetRectRgn(window, r.left, r.top, r.right, r.bottom);
                    if CombineRgn(Some(left), Some(left), Some(window), RGN_DIFF) == NULLREGION {
                        empty = true;
                        break;
                    }
                }
                let _ = DeleteObject(left.into());
                let _ = DeleteObject(window.into());
                empty
            })
            .collect()
    }
}
