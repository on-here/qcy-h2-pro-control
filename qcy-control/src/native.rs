//! Mostrar, ocultar y mover la ventana con Win32, sin depender de egui.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowRect, IsWindowVisible, SW_HIDE, SW_SHOW, SetForegroundWindow,
    SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
};
use windows::core::HSTRING;

pub fn find(title: &str) -> Option<HWND> {
    unsafe {
        let handle = FindWindowW(None, &HSTRING::from(title)).ok()?;
        (!handle.0.is_null()).then_some(handle)
    }
}

pub fn is_visible(title: &str) -> bool {
    match find(title) {
        Some(handle) => unsafe { IsWindowVisible(handle).as_bool() },
        None => false,
    }
}

pub fn hide(title: &str) {
    if let Some(handle) = find(title) {
        unsafe {
            let _ = ShowWindow(handle, SW_HIDE);
        }
    }
}

pub fn rect(title: &str) -> Option<(i32, i32, i32, i32)> {
    let handle = find(title)?;
    unsafe {
        let mut rect = RECT::default();
        GetWindowRect(handle, &mut rect).ok()?;
        Some((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top))
    }
}

/// Muestra la ventana en una posicion fisica.
pub fn show_at(title: &str, x: i32, y: i32) {
    if let Some(handle) = find(title) {
        unsafe {
            let _ = ShowWindow(handle, SW_SHOW);
            let _ = SetWindowPos(handle, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = SetForegroundWindow(handle);
        }
    }
}
