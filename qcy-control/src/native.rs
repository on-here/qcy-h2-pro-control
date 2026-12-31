//! Mostrar, ocultar y mover la ventana con Win32, sin depender de egui.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic,
    IsWindowVisible, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetForegroundWindow, SetWindowPos, ShowWindow,
};
use windows::core::HSTRING;

/// Ultimo estado conocido de visibilidad. Lo mantienen hide()/show_at() para que
/// el motor BLE y la bandeja puedan decidir si despiertan la UI sin llamar a
/// FindWindowW desde otros hilos (y sin la carrera de consultar justo al ocultar).
static VISIBLE: AtomicBool = AtomicBool::new(false);

pub fn visible_flag() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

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
    VISIBLE.store(false, Ordering::Relaxed);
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

/// Muestra la ventana en una posicion fisica y la trae al frente, aunque ya
/// este visible pero tapada por otra ventana.
pub fn show_at(title: &str, x: i32, y: i32) {
    if let Some(handle) = find(title) {
        unsafe {
            let _ = ShowWindow(handle, SW_SHOW);
            if IsIconic(handle).as_bool() {
                let _ = ShowWindow(handle, SW_RESTORE);
            }
            // Truco topmost/notopmost: Windows permite subir al frente asi.
            let _ = SetWindowPos(handle, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetWindowPos(handle, Some(HWND_NOTOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = BringWindowToTop(handle);
            let _ = SetForegroundWindow(handle);
        }
        VISIBLE.store(true, Ordering::Relaxed);
    }
}
