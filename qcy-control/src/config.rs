//! Configuracion guardada: que se aplica al conectar y con que valor.
//!
//! Cada funcion tiene su interruptor. Si esta apagada, no se manda nada al
//! auricular por esa funcion.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;


#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Feature<T> {
    pub enabled: bool,
    pub value: T,
}

impl<T: Default> Feature<T> {
    pub fn new(enabled: bool, value: T) -> Self {
        Self { enabled, value }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub game_mode: Feature<bool>,
    pub balance: Feature<u8>,
    pub eq: Feature<Vec<i8>>,
    pub eq_kind: u8,
    /// Curva custom del usuario, guardada aparte: no la pisan los presets.
    pub eq_custom: Vec<i8>,
    pub eq_before_bass_gains: Vec<i8>,
    pub eq_before_bass_kind: u8,
    pub volume: Feature<u8>,
    pub start_with_windows: bool,
    pub start_minimized: bool,
    /// Apagar el auricular automaticamente cuando Windows se apaga o reinicia.
    pub power_off_on_shutdown: bool,
    /// Idioma de la interfaz: ausente o "auto", "es" o "en".
    pub language: Option<String>,
    pub last_address: Option<String>,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            game_mode: Feature::new(true, true),
            balance: Feature::new(false, 50),
            eq: Feature::new(false, vec![0; 10]),
            eq_kind: 0xFF,
            eq_custom: vec![0; 10],
            eq_before_bass_gains: vec![0; 10],
            eq_before_bass_kind: 0x01,
            volume: Feature::new(false, 60),
            start_with_windows: false,
            start_minimized: true,
            power_off_on_shutdown: false,
            language: None,
            last_address: None,
            window_x: None,
            window_y: None,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(base).join("QCYControl").join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
                eprintln!("config ilegible ({err}), uso la de fabrica");
                Config::default()
            }),
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(self) {
            Ok(text) => {
                if let Err(err) = std::fs::write(&path, text) {
                    eprintln!("no pude guardar la config: {err}");
                }
            }
            Err(err) => eprintln!("no pude serializar la config: {err}"),
        }
    }

    /// Ajusta la cantidad de bandas del EQ al modelo.
    pub fn normalize(&mut self) {
        self.eq.value.resize(10, 0);
        self.eq.value.truncate(10);
        self.eq_custom.resize(10, 0);
        self.eq_custom.truncate(10);
        self.eq_before_bass_gains.resize(10, 0);
        self.eq_before_bass_gains.truncate(10);
        // El preset Classic (0x06) se saco porque apagaba el auricular: si quedo
        // guardado, pasa a Stock (plano) y no se manda al conectar.
        if self.eq_kind != crate::proto::EQ_CUSTOM && crate::proto::eq_curve(self.eq_kind).is_none() {
            self.eq_kind = crate::proto::EQ_CUSTOM;
            self.eq.value = vec![0; 10];
        }
        if self.eq_before_bass_kind != crate::proto::EQ_CUSTOM
            && crate::proto::eq_curve(self.eq_before_bass_kind).is_none()
        {
            self.eq_before_bass_kind = crate::proto::EQ_CUSTOM;
            self.eq_before_bass_gains = vec![0; 10];
        }
        self.balance.value = self.balance.value.min(100);
        self.volume.value = self.volume.value.min(100);
    }
}

pub const STARTUP_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const STARTUP_NAME: &str = "QCYControl";

pub fn set_startup(enabled: bool) -> Result<(), String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(STARTUP_KEY, winreg::enums::KEY_SET_VALUE)
        .map_err(|e| e.to_string())?;
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value = format!("\"{}\" --minimized", exe.display());
        key.set_value(STARTUP_NAME, &value).map_err(|e| e.to_string())
    } else {
        match key.delete_value(STARTUP_NAME) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.to_string()),
        }
    }
}
