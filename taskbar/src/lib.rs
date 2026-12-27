//! Transparent Windows 11 taskbar.
//!
//! The taskbar background is drawn by XAML inside Explorer and cannot be reached from outside. So Explorer
//! loads this module through XAML Diagnostics, a documented Windows mechanism for inspecting user
//! interfaces (`xamlOM.idl` in the Windows SDK). The module finds the background rectangles and hides them.
//!
//! The program controls the module through a hidden window, [`CONTROL_CLASS`]. If the program exits or
//! crashes, the background comes back by itself. While transparency is off, the module listens to nothing.
//!
//! This code runs inside Explorer, so it must never panic: no `unwrap` and no indexing.

mod xaml;

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::core::{implement, w, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use xaml::*;

/// {6F0C2B51-6B0E-4C0B-9C57-3D1B7C4E5A10}, the program uses the same identifier.
const CLSID: GUID = GUID::from_u128(0x6f0c2b51_6b0e_4c0b_9c57_3d1b7c4e5a10);
const CONTROL_CLASS: PCWSTR = w!("GlyphwingTaskbar1");
/// `wParam`: 1 to switch on, 0 to switch off; `lParam`: process id of the program.
const SET: u32 = WM_APP;
const RESTORE: u32 = WM_APP + 1;

static STARTED: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);
/// A window on the UI thread: elements may only be touched there.
static UI_WINDOW: AtomicIsize = AtomicIsize::new(0);

fn module() -> HINSTANCE {
    let mut m = HMODULE::default();
    unsafe {
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN;
        let _ = GetModuleHandleExW(flags, PCWSTR(module as *const () as *const u16), &mut m);
    }
    m.into()
}

// ---- COM entry points ----

#[no_mangle]
unsafe extern "system" fn DllGetClassObject(clsid: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if clsid.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    if *clsid != CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    IUnknown::from(Factory).query(iid, out)
}

/// The module stays in Explorer until it restarts: unloading code that something may still wait on is dangerous.
#[no_mangle]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        unsafe { IUnknown::from(Tap).query(iid, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

/// The object XAML hands access to its tree to.
#[implement(IObjectWithSite)]
struct Tap;

impl IObjectWithSite_Impl for Tap_Impl {
    fn SetSite(&self, site: Ref<IUnknown>) -> Result<()> {
        let Some(site) = site.as_ref() else { return Ok(()) };
        let tree = Tree { service: site.cast()?, diagnostics: site.cast()? };
        if !STARTED.swap(true, Ordering::SeqCst) {
            // Subscribing right here is not possible: Explorer would hang waiting for itself.
            let _ = std::thread::Builder::new().name("glyphwing-taskbar".into()).spawn(move || {
                let tree = tree;
                control_loop(&tree)
            });
        }
        Ok(())
    }
    fn GetSite(&self, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

struct Tree {
    service: IVisualTreeService,
    diagnostics: IXamlDiagnostics,
}
// SAFETY: XAML Diagnostics is meant to be driven from a thread other than the UI one (see `SetSite`),
// and the tree moves to the control thread just once.
unsafe impl Send for Tree {}

// ---- control thread: commands from the program and a watch on its process ----

unsafe extern "system" fn plain_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(h, msg, wp, lp)
}

fn control_loop(tree: &Tree) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(plain_proc),
            hInstance: module(),
            lpszClassName: CONTROL_CLASS,
            ..Default::default()
        };
        RegisterClassW(&wc);
        if CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CONTROL_CLASS,
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module()),
            None,
        )
        .is_err()
        {
            return;
        }
        let mut owner: Option<HANDLE> = None;
        let mut watcher: Option<IVisualTreeServiceCallback> = None;
        loop {
            let handles: &[HANDLE] = owner.as_slice();
            let woke = MsgWaitForMultipleObjects(Some(handles), false, INFINITE, QS_ALLINPUT);
            // The program ended without saying goodbye.
            let mut command = (owner.is_some() && woke == WAIT_OBJECT_0).then_some((false, 0));
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == SET {
                    command = Some((msg.wParam.0 == 1, msg.lParam.0 as u32));
                } else {
                    DispatchMessageW(&msg);
                }
            }
            let Some((on, pid)) = command else { continue };
            if let Some(h) = owner.take() {
                let _ = CloseHandle(h);
            }
            if on {
                owner = OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok();
            }
            // Nobody to watch: stay off, otherwise there would be no one to bring the background back.
            let on = on && owner.is_some();
            ON.store(on, Ordering::SeqCst);
            if on && watcher.is_none() {
                let w: IVisualTreeServiceCallback2 =
                    Watcher { diagnostics: tree.diagnostics.clone(), inside: RefCell::default() }.into();
                if let Ok(w) = w.cast::<IVisualTreeServiceCallback>() {
                    let hr = tree.service.AdviseVisualTreeChange(w.as_raw());
                    log(|| format!("advise {hr:?}"));
                    if hr.is_ok() {
                        watcher = Some(w);
                    }
                }
            } else if !on {
                if let Some(w) = watcher.take() {
                    let hr = tree.service.UnadviseVisualTreeChange(w.as_raw());
                    log(|| format!("unadvise {hr:?}"));
                }
                let ui = UI_WINDOW.load(Ordering::SeqCst);
                if ui != 0 {
                    let _ =
                        SendMessageTimeoutW(HWND(ui as _), RESTORE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 2000, None);
                }
            }
        }
    }
}

// ---- visual tree watcher ----

#[implement(IVisualTreeServiceCallback2, IVisualTreeServiceCallback)]
struct Watcher {
    diagnostics: IXamlDiagnostics,
    /// Elements inside the taskbar background.
    inside: RefCell<HashSet<u64>>,
}

impl IVisualTreeServiceCallback2_Impl for Watcher_Impl {
    unsafe fn OnElementStateChanged(&self, _: u64, _: i32, _: PCWSTR) -> HRESULT {
        S_OK
    }
}

impl IVisualTreeServiceCallback_Impl for Watcher_Impl {
    unsafe fn OnVisualTreeChange(&self, relation: ParentChildRelation, element: VisualElement, change: i32) -> HRESULT {
        log(|| {
            format!(
                "{} tid {} {:x} parent {:x} {} #{}",
                if change == ADDED { "+" } else { "-" },
                GetCurrentThreadId(),
                element.handle,
                relation.parent,
                element.type_name.text(),
                element.name.text()
            )
        });
        let Ok(mut inside) = self.inside.try_borrow_mut() else { return S_OK };
        if change != ADDED {
            if inside.remove(&element.handle) {
                forget(element.handle);
            }
            return S_OK;
        }
        if element.type_name.is("Taskbar.TaskbarBackground") {
            inside.insert(element.handle);
        } else if inside.contains(&relation.parent) {
            inside.insert(element.handle);
            if element.name.is("BackgroundFill") || element.name.is("BackgroundStroke") {
                drop(inside);
                hide(&self.diagnostics, element.handle);
            }
        }
        S_OK
    }
}

/// A hidden rectangle and its previous opacity.
struct Hidden {
    handle: u64,
    element: IUIElement,
    opacity: f64,
}

thread_local! {
    static HIDDEN: RefCell<Vec<Hidden>> = const { RefCell::new(Vec::new()) };
}

/// Called on the UI thread.
unsafe fn hide(diagnostics: &IXamlDiagnostics, handle: u64) {
    if cfg!(feature = "log") || !ON.load(Ordering::SeqCst) || !ensure_ui_window() {
        return;
    }
    let mut raw = std::ptr::null_mut();
    if diagnostics.GetIInspectableFromHandle(handle, &mut raw).is_err() || raw.is_null() {
        return;
    }
    let Ok(element) = IUnknown::from_raw(raw).cast::<IUIElement>() else { return };
    let mut opacity = 1.0;
    if element.get_Opacity(&mut opacity).is_err() || element.put_Opacity(0.0).is_err() {
        return;
    }
    HIDDEN.with(|h| {
        if let Ok(mut h) = h.try_borrow_mut() {
            h.push(Hidden { handle, element, opacity });
        }
    });
}

fn forget(handle: u64) {
    HIDDEN.with(|h| {
        if let Ok(mut h) = h.try_borrow_mut() {
            h.retain(|e| e.handle != handle);
        }
    });
}

unsafe fn ensure_ui_window() -> bool {
    if UI_WINDOW.load(Ordering::SeqCst) != 0 {
        return true;
    }
    let class = w!("GlyphwingTaskbarUi1");
    let wc = WNDCLASSW { lpfnWndProc: Some(ui_proc), hInstance: module(), lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc);
    match CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        None,
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        Some(module()),
        None,
    ) {
        Ok(h) => {
            UI_WINDOW.store(h.0 as isize, Ordering::SeqCst);
            true
        }
        Err(_) => false,
    }
}

unsafe extern "system" fn ui_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == RESTORE {
        let all = HIDDEN.with(|h| h.try_borrow_mut().map(|mut h| std::mem::take(&mut *h)).unwrap_or_default());
        for e in all {
            let _ = e.element.put_Opacity(e.opacity);
        }
        return LRESULT(0);
    }
    DefWindowProcW(h, msg, wp, lp)
}

fn log(line: impl FnOnce() -> String) {
    if cfg!(feature = "log") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::env::temp_dir().join("glyphwing-taskbar.log"))
        {
            let _ = writeln!(f, "{}", line());
        }
    }
}
