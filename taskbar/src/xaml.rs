//! The parts of `xamlOM.idl` and `Windows.UI.Xaml.IUIElement` from the Windows SDK that are needed here.
#![allow(non_snake_case)]

use std::ffi::c_void;
use windows::core::{interface, IUnknown, IUnknown_Vtbl, HRESULT, PCWSTR};

pub const ADDED: i32 = 0;

/// A `BSTR` owned by the caller: it must not be freed here.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Borrowed(*const u16);

impl Borrowed {
    fn units(&self) -> &[u16] {
        if self.0.is_null() {
            return &[];
        }
        // SAFETY: a non-null BSTR is preceded by its length in bytes and stays valid during the callback.
        unsafe { std::slice::from_raw_parts(self.0, *(self.0 as *const u32).sub(1) as usize / 2) }
    }
    pub fn is(&self, s: &str) -> bool {
        s.encode_utf16().eq(self.units().iter().copied())
    }
    pub fn text(&self) -> String {
        String::from_utf16_lossy(self.units())
    }
}

#[repr(C)]
pub struct SourceInfo {
    file: Borrowed,
    line: u32,
    column: u32,
    position: u32,
    hash: Borrowed,
}

#[repr(C)]
pub struct ParentChildRelation {
    pub parent: u64,
    pub child: u64,
    pub index: u32,
}

#[repr(C)]
pub struct VisualElement {
    pub handle: u64,
    pub source: SourceInfo,
    pub type_name: Borrowed,
    pub name: Borrowed,
    pub children: u32,
}

#[interface("AA7A8931-80E4-4FEC-8F3B-553F87B4966E")]
pub unsafe trait IVisualTreeServiceCallback: IUnknown {
    pub unsafe fn OnVisualTreeChange(
        &self,
        relation: ParentChildRelation,
        element: VisualElement,
        change: i32,
    ) -> HRESULT;
}

/// Implementing this interface yields reports about all windows, not just the first one.
#[interface("BAD9EB88-AE77-4397-B948-5FA2DB0A19EA")]
pub unsafe trait IVisualTreeServiceCallback2: IVisualTreeServiceCallback {
    pub unsafe fn OnElementStateChanged(&self, element: u64, state: i32, context: PCWSTR) -> HRESULT;
}

#[interface("A593B11A-D17F-48BB-8F66-83910731C8A5")]
pub unsafe trait IVisualTreeService: IUnknown {
    pub unsafe fn AdviseVisualTreeChange(&self, callback: *mut c_void) -> HRESULT;
    pub unsafe fn UnadviseVisualTreeChange(&self, callback: *mut c_void) -> HRESULT;
}

#[interface("18C9E2B6-3F43-4116-9F2B-FF935D7770D2")]
pub unsafe trait IXamlDiagnostics: IUnknown {
    unsafe fn GetDispatcher(&self, out: *mut *mut c_void) -> HRESULT;
    unsafe fn GetUiLayer(&self, out: *mut *mut c_void) -> HRESULT;
    unsafe fn GetApplication(&self, out: *mut *mut c_void) -> HRESULT;
    pub unsafe fn GetIInspectableFromHandle(&self, handle: u64, out: *mut *mut c_void) -> HRESULT;
}

/// `IUIElement` inherits from `IInspectable`, so the first three methods belong to the latter.
#[interface("676D0BE9-B65C-41C6-BA40-58CF87F201C1")]
pub unsafe trait IUIElement: IUnknown {
    unsafe fn GetIids(&self, count: *mut u32, iids: *mut *mut c_void) -> HRESULT;
    unsafe fn GetRuntimeClassName(&self, name: *mut *mut c_void) -> HRESULT;
    unsafe fn GetTrustLevel(&self, level: *mut i32) -> HRESULT;
    unsafe fn get_DesiredSize(&self, size: *mut c_void) -> HRESULT;
    unsafe fn get_AllowDrop(&self, value: *mut u8) -> HRESULT;
    unsafe fn put_AllowDrop(&self, value: u8) -> HRESULT;
    pub unsafe fn get_Opacity(&self, value: *mut f64) -> HRESULT;
    pub unsafe fn put_Opacity(&self, value: f64) -> HRESULT;
}
