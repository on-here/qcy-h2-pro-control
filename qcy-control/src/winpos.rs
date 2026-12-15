//! Posicion de la ventana: abajo a la izquierda del area de trabajo, que es
//! donde queda la bandeja cuando la barra de tareas esta a la izquierda.

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};

/// Area de trabajo en pixeles fisicos: (izquierda, arriba, derecha, abajo).
pub fn work_area() -> Option<(f32, f32, f32, f32)> {
    unsafe {
        let mut rect = RECT::default();
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
        Some((
            rect.left as f32,
            rect.top as f32,
            rect.right as f32,
            rect.bottom as f32,
        ))
    }
}

/// Esquina inferior derecha del area de trabajo, en pixeles fisicos.
pub fn default_pos(width: f32, height: f32) -> (i32, i32) {
    match work_area() {
        Some((_, _, right, bottom)) => (
            right as i32 - width as i32 - 8,
            bottom as i32 - height as i32 - 8,
        ),
        None => (12, 12),
    }
}
