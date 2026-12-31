//! Textos de la interfaz en espanol e ingles.
//!
//! El idioma se guarda en config.json ("auto", "es" o "en"). En "auto" se usa
//! el idioma de Windows: espanol si la interfaz esta en espanol, ingles si no.
//! El menu de clic derecho de la bandeja queda siempre en ingles.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Es = 0,
    En = 1,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == Lang::En as u8 {
        Lang::En
    } else {
        Lang::Es
    }
}

pub fn is_spanish() -> bool {
    current() == Lang::Es
}

/// Resuelve el ajuste guardado ("auto", "es", "en") y aplica el idioma.
pub fn apply_setting(setting: Option<&str>) -> Lang {
    let lang = match setting {
        Some("es") => Lang::Es,
        Some("en") => Lang::En,
        _ => system_lang(),
    };
    CURRENT.store(lang as u8, Ordering::Relaxed);
    lang
}

#[cfg(windows)]
fn system_lang() -> Lang {
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let primary = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
    if primary == 0x0A {
        Lang::Es
    } else {
        Lang::En
    }
}

#[cfg(not(windows))]
fn system_lang() -> Lang {
    Lang::Es
}

pub struct Strings {
    // Ventana principal
    pub apply_on_connect: &'static str,
    pub fix_on_connect: &'static str,
    pub eq_on_connect: &'static str,
    pub start_with_windows: &'static str,
    pub power_off_on_shutdown: &'static str,
    pub minimize_to_tray: &'static str,
    pub apply_now: &'static str,
    pub power_off: &'static str,
    pub volume: &'static str,
    pub balance: &'static str,
    pub center: &'static str,
    pub edit: &'static str,
    pub done: &'static str,
    pub equalizer: &'static str,
    pub game_mode: &'static str,
    pub bass_mode: &'static str,
    pub stock_hover: &'static str,
    pub language: &'static str,
    pub lang_auto: &'static str,

    // Estados del motor BLE
    pub status_searching: &'static str,
    pub status_connecting: &'static str,
    pub status_applying: &'static str,
    pub status_ready: &'static str,
    pub status_disconnected: &'static str,
    pub status_powering_off: &'static str,
    pub status_power_off_error: &'static str,

    // Errores
    pub err_no_runtime: &'static str,
    pub err_bluetooth: &'static str,
    pub err_adapters: &'static str,
    pub err_no_adapter: &'static str,
    pub err_state_locked: &'static str,
    pub err_connect_timeout: &'static str,
    pub err_connect_failed: &'static str,
    pub err_services: &'static str,
    pub err_no_channel: &'static str,
    pub err_subscribe: &'static str,
    pub err_notifications: &'static str,
    pub err_handshake: &'static str,
    pub err_scan: &'static str,
    pub err_game_reject: &'static str,
    pub err_balance_reject: &'static str,
    pub err_eq_reject: &'static str,
    pub err_volume_fail: &'static str,
    pub err_poweroff_reject: &'static str,
}

const ES: Strings = Strings {
    apply_on_connect: "aplicar al conectar",
    fix_on_connect: "fijar al conectar",
    eq_on_connect: "al conectar",
    start_with_windows: "arrancar con Windows",
    power_off_on_shutdown: "apagar auriculares al apagar la PC",
    minimize_to_tray: "Minimizar a la bandeja",
    apply_now: "Aplicar ahora",
    power_off: "Apagar",
    volume: "Volumen",
    balance: "Balance",
    center: "centro",
    edit: "Editar",
    done: "Listo",
    equalizer: "Equalizer",
    game_mode: "Game mode",
    bass_mode: "Bass mode",
    stock_hover: "EQ de fabrica, plano",
    language: "Idioma",
    lang_auto: "Automatico",
    status_searching: "buscando el auricular",
    status_connecting: "conectando",
    status_applying: "aplicando ajustes",
    status_ready: "listo",
    status_disconnected: "se desconecto",
    status_powering_off: "apagando",
    status_power_off_error: "error al apagar",
    err_no_runtime: "sin runtime",
    err_bluetooth: "Bluetooth",
    err_adapters: "adaptadores",
    err_no_adapter: "no hay adaptador Bluetooth",
    err_state_locked: "estado bloqueado",
    err_connect_timeout: "la conexion tardo demasiado",
    err_connect_failed: "no conecto",
    err_services: "servicios",
    err_no_channel: "el auricular no expone el canal de control 0xA002",
    err_subscribe: "no pude escuchar avisos",
    err_notifications: "avisos",
    err_handshake: "el auricular no contesto el handshake",
    err_scan: "escaneo",
    err_game_reject: "el auricular no acepto el game mode",
    err_balance_reject: "el auricular no acepto el balance",
    err_eq_reject: "el auricular no acepto el EQ",
    err_volume_fail: "no pude cambiar el volumen",
    err_poweroff_reject: "el auricular no acepto apagarse",
};

const EN: Strings = Strings {
    apply_on_connect: "apply on connect",
    fix_on_connect: "set on connect",
    eq_on_connect: "on connect",
    start_with_windows: "start with Windows",
    power_off_on_shutdown: "power off headphones on shutdown",
    minimize_to_tray: "Minimize to tray",
    apply_now: "Apply now",
    power_off: "Power off",
    volume: "Volume",
    balance: "Balance",
    center: "center",
    edit: "Edit",
    done: "Done",
    equalizer: "Equalizer",
    game_mode: "Game mode",
    bass_mode: "Bass mode",
    stock_hover: "Factory EQ, flat",
    language: "Language",
    lang_auto: "Automatic",
    status_searching: "looking for the headphones",
    status_connecting: "connecting",
    status_applying: "applying settings",
    status_ready: "ready",
    status_disconnected: "disconnected",
    status_powering_off: "powering off",
    status_power_off_error: "power off failed",
    err_no_runtime: "no runtime",
    err_bluetooth: "Bluetooth",
    err_adapters: "adapters",
    err_no_adapter: "no Bluetooth adapter found",
    err_state_locked: "state locked",
    err_connect_timeout: "connection took too long",
    err_connect_failed: "could not connect",
    err_services: "services",
    err_no_channel: "the headphones do not expose the 0xA002 control channel",
    err_subscribe: "could not listen for notifications",
    err_notifications: "notifications",
    err_handshake: "the headphones did not answer the handshake",
    err_scan: "scan",
    err_game_reject: "the headphones did not accept game mode",
    err_balance_reject: "the headphones did not accept balance",
    err_eq_reject: "the headphones did not accept the EQ",
    err_volume_fail: "could not change the volume",
    err_poweroff_reject: "the headphones did not accept power off",
};

pub fn tr() -> &'static Strings {
    if is_spanish() { &ES } else { &EN }
}

/// Traduce las claves que el motor BLE guarda en `Snapshot::status`.
pub fn status_text(lang: Lang, key: &str) -> String {
    let s = if lang == Lang::Es { &ES } else { &EN };
    match key {
        "searching" => s.status_searching,
        "connecting" => s.status_connecting,
        "applying" => s.status_applying,
        "ready" => s.status_ready,
        "disconnected" => s.status_disconnected,
        "powering_off" => s.status_powering_off,
        "power_off_error" => s.status_power_off_error,
        other => other,
    }
    .to_string()
}
