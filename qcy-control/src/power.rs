//! Aviso de apagado de Windows: una ventana oculta recibe WM_QUERYENDSESSION y
//! WM_ENDSESSION. Si la casilla "apagar auriculares al apagar la PC" esta activa
//! y el auricular esta conectado, manda el apagado apenas empieza el cierre de
//! sesion y espera (como maximo 2,5 s) a que el motor BLE termine de enviarlo.
//!
//! La ventana es de nivel superior aunque este oculta: las ventanas message-only
//! (HWND_MESSAGE) no reciben el broadcast de fin de sesion.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostQuitMessage,
    RegisterClassExW, TranslateMessage, ENDSESSION_LOGOFF, MSG, WINDOW_EX_STYLE, WM_DESTROY,
    WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSEXW, WS_OVERLAPPED,
};

use crate::ble::{self, Command};
use crate::config::Config;

struct State {
    config: Arc<Mutex<Config>>,
    shared: ble::Shared,
    tx: tokio::sync::mpsc::UnboundedSender<Command>,
}

static STATE: OnceLock<State> = OnceLock::new();
/// Hay un apagado pedido esperando respuesta del motor BLE.
static WAIT_FOR_POWER_OFF: AtomicBool = AtomicBool::new(false);

/// Tope de espera en WM_ENDSESSION. Windows mata procesos que se cuelgan en el
/// apagado, asi que conviene quedar bien por debajo de ese limite.
const WAIT_LIMIT: Duration = Duration::from_millis(2500);

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let logoff = (lparam.0 as u32 & ENDSESSION_LOGOFF) != 0;
    match msg {
        WM_QUERYENDSESSION => {
            WAIT_FOR_POWER_OFF.store(false, Ordering::SeqCst);
            // En un cierre de sesion normal (logoff) la PC sigue encendida: no
            // apagamos el auricular. En apagado/reinicio lParam no trae LOGOFF.
            if !logoff {
                if let Some(state) = STATE.get() {
                    let enabled = state
                        .config
                        .lock()
                        .map(|c| c.power_off_on_shutdown)
                        .unwrap_or(false);
                    let connected = enabled
                        && state.shared.lock().map(|s| s.connected).unwrap_or(false);
                    if connected {
                        ble::SHUTDOWN_POWER_OFF_DONE.store(false, Ordering::SeqCst);
                        WAIT_FOR_POWER_OFF.store(true, Ordering::SeqCst);
                        let _ = state.tx.send(Command::PowerOff);
                    }
                }
            }
            // TRUE: permitir que Windows siga con el apagado.
            LRESULT(1)
        }
        WM_ENDSESSION => {
            let ending = wparam.0 != 0;
            if ending && !logoff && WAIT_FOR_POWER_OFF.swap(false, Ordering::SeqCst) {
                let deadline = Instant::now() + WAIT_LIMIT;
                while !ble::SHUTDOWN_POWER_OFF_DONE.load(Ordering::SeqCst)
                    && Instant::now() < deadline
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Lanza el hilo que escucha el fin de sesion de Windows. No hace nada visible.
pub fn spawn(
    config: Arc<Mutex<Config>>,
    shared: ble::Shared,
    tx: tokio::sync::mpsc::UnboundedSender<Command>,
) {
    if STATE.set(State { config, shared, tx }).is_err() {
        return;
    }
    std::thread::spawn(move || unsafe {
        let hinstance: HINSTANCE = match GetModuleHandleW(None) {
            Ok(module) => HINSTANCE(module.0),
            Err(_) => HINSTANCE::default(),
        };
        let class_name: PCWSTR = w!("QCYControlShutdownWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return;
        }
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("QCY Control Shutdown"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        ) else {
            return;
        };
        if hwnd.0.is_null() {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
    });
}
