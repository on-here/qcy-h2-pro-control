//! Motor BLE: escanea el anuncio del auricular, conecta, aplica los valores
//! guardados y atiende los comandos de la ventana.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use btleplug::api::{Central, CharPropFlags, Manager as _, Peripheral as _, ScanFilter, WriteType};
use uuid::Uuid;
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::time::{sleep, timeout};

use crate::config::Config;
use crate::proto::{self, Frame};
use crate::volume;

pub type Shared = Arc<Mutex<Snapshot>>;

/// Aviso a la ventana para que se redibuje cuando cambia el estado.
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn set_wake(f: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(f));
}

fn wake() {
    if let Some(f) = WAKE.get() {
        f();
    }
}

#[derive(Default, Clone)]
pub struct Snapshot {
    pub connected: bool,
    pub address: Option<String>,
    pub name: Option<String>,
    pub battery: Option<u8>,
    pub work_mode: Option<u8>,
    pub balance: Option<u8>,
    /// Ganancias del EQ en dB y tipo de curva.
    pub eq: Option<([i8; 10], u8)>,
    pub volume: Option<u8>,
    pub error: Option<String>,
    pub status: String,
    pub applied_at: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Command {
    ApplyNow,
    GameMode(bool),
    Balance(u8),
    Eq(Vec<i8>, u8),
    Volume(u8),
    PowerOff,
    Quit,
}

enum Step {
    Continue,
    Quit,
}

struct Link {
    peripheral: Peripheral,
    write_char: btleplug::api::Characteristic,
    frames: UnboundedReceiver<Frame>,
    sn: u8,
}

impl Link {
    async fn send(&mut self, op: u8, params: &[u8], wait: Duration) -> Option<Frame> {
        self.sn = self.sn.wrapping_add(1);
        if self.sn == 0 {
            self.sn = 1;
        }
        let sn = self.sn;
        let raw = proto::command(op, sn, params);
        self.peripheral
            .write(&self.write_char, &raw, WriteType::WithoutResponse)
            .await
            .ok()?;
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            let frame = timeout(left, self.frames.recv()).await.ok()??;
            if !frame.is_command && frame.op == op && frame.sn == sn {
                return Some(frame);
            }
        }
    }

    async fn read_attrs(&mut self, mask: u32) -> Vec<(u8, Vec<u8>)> {
        match self.send(proto::OP_GET_ADV, &mask.to_be_bytes(), Duration::from_secs(3)).await {
            Some(frame) if frame.status == Some(0) => proto::parse_ltv(&frame.params),
            _ => Vec::new(),
        }
    }

    async fn read_work_mode(&mut self) -> Option<u8> {
        let attrs = self.read_attrs(1 << proto::ATTR_WORK_MODE).await;
        attrs
            .iter()
            .find(|(kind, _)| *kind == proto::ATTR_WORK_MODE)
            .and_then(|(_, value)| value.first().copied())
    }

    async fn set_work_mode(&mut self, on: bool) -> bool {
        matches!(
            self.send(proto::OP_SET_ADV, &proto::game_mode_params(on), Duration::from_secs(2)).await,
            Some(frame) if frame.status == Some(0)
        )
    }

    async fn set_balance(&mut self, value: u8) -> bool {
        matches!(
            self.send(proto::OP_SET_ADV, &proto::balance_params(value), Duration::from_secs(2)).await,
            Some(frame) if frame.status == Some(0)
        )
    }

    async fn read_eq(&mut self) -> Option<([i8; 10], u8)> {
        let frame = self
            .send(proto::OP_GET_SYS, &proto::eq_read_params(), Duration::from_secs(3))
            .await?;
        if frame.status != Some(0) {
            return None;
        }
        proto::eq_from_sys(&frame.params)
    }

    async fn write_eq(&mut self, gains: &[i8; 10], kind: u8) -> bool {
        matches!(
            self.send(proto::OP_SET_SYS, &proto::eq_write_params(gains, kind), Duration::from_secs(3))
                .await,
            Some(frame) if frame.status == Some(0)
        )
    }

    async fn power_off(&mut self) -> bool {
        matches!(
            self.send(proto::OP_CUSTOM, &proto::power_off_params(), Duration::from_secs(2)).await,
            Some(frame) if frame.status == Some(0)
        )
    }
}

fn set_status(shared: &Shared, text: impl Into<String>) {
    if let Ok(mut state) = shared.lock() {
        state.status = text.into();
    }
    wake();
}

fn set_error(shared: &Shared, text: impl Into<String>) {
    if let Ok(mut state) = shared.lock() {
        state.error = Some(text.into());
    }
    wake();
}

fn snapshot(shared: &Shared) -> Snapshot {
    shared.lock().map(|s| s.clone()).unwrap_or_default()
}

pub fn spawn(shared: Shared, config: Arc<Mutex<Config>>) -> UnboundedSender<Command> {
    let (tx, mut rx) = unbounded_channel();
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(err) => {
                set_error(&shared, format!("sin runtime: {err}"));
                return;
            }
        };
        runtime.block_on(async move {
            loop {
                match session(&shared, &config, &mut rx).await {
                    Ok(Step::Continue) => sleep(Duration::from_secs(2)).await,
                    Ok(Step::Quit) => break,
                    Err(err) => {
                        set_error(&shared, err);
                        sleep(Duration::from_secs(3)).await;
                    }
                }
            }
        });
    });
    tx
}

async fn find_device(
    adapter: &Adapter,
    rx: &mut UnboundedReceiver<Command>,
    shared: &Shared,
) -> Result<Option<(Peripheral, Option<u8>)>, Step> {
    for _ in 0..120 {
        let peripherals = adapter.peripherals().await.unwrap_or_default();
        for peripheral in peripherals {
            let Ok(Some(props)) = peripheral.properties().await else {
                continue;
            };
            let Some(manufacturer) = props.manufacturer_data.get(&proto::QCY_COMPANY_ID) else {
                continue;
            };
            let named_qcy = props
                .local_name
                .as_deref()
                .map(|name| name.to_uppercase().contains("QCY"))
                .unwrap_or(true);
            if !named_qcy {
                continue;
            }
            let (_, battery) = proto::advert_info(manufacturer);
            if let Ok(mut state) = shared.lock() {
                state.address = Some(peripheral.address().to_string());
                state.name = props.local_name.clone();
                if battery.is_some() {
                    state.battery = battery;
                }
            }
            wake();
            return Ok(Some((peripheral, battery)));
        }
        tokio::select! {
            cmd = rx.recv() => {
                if matches!(cmd, None | Some(Command::Quit)) {
                    return Err(Step::Quit);
                }
            }
            _ = sleep(Duration::from_millis(600)) => {}
        }
    }
    Ok(None)
}

async fn session(
    shared: &Shared,
    config: &Arc<Mutex<Config>>,
    rx: &mut UnboundedReceiver<Command>,
) -> Result<Step, String> {
    {
        let mut state = shared.lock().map_err(|_| "estado bloqueado")?;
        state.connected = false;
        state.error = None;
        state.work_mode = None;
        state.status = "buscando el auricular".into();
    }
    wake();
    let manager = Manager::new().await.map_err(|err| format!("Bluetooth: {err}"))?;
    let adapters = manager.adapters().await.map_err(|err| format!("adaptadores: {err}"))?;
    let adapter = adapters.into_iter().next().ok_or("no hay adaptador Bluetooth")?;
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(|err| format!("escaneo: {err}"))?;

    let found = match find_device(&adapter, rx, shared).await {
        Ok(value) => value,
        Err(step) => {
            let _ = adapter.stop_scan().await;
            return Ok(step);
        }
    };
    let _ = adapter.stop_scan().await;

    let Some((peripheral, battery)) = found else {
        return Err("no encontre el auricular. Prendelo y espera unos segundos.".into());
    };
    set_status(shared, "conectando");

    timeout(Duration::from_secs(20), peripheral.connect())
        .await
        .map_err(|_| "la conexion tardo demasiado".to_string())?
        .map_err(|err| format!("no conecto: {err}"))?;
    peripheral
        .discover_services()
        .await
        .map_err(|err| format!("servicios: {err}"))?;

    let write_uuid = Uuid::from_u128(proto::CHAR_WRITE);
    let notify_uuid = Uuid::from_u128(proto::CHAR_NOTIFY);
    let mut write_char = None;
    let mut notify_char = None;
    for characteristic in peripheral.characteristics() {
        if characteristic.uuid == write_uuid {
            write_char = Some(characteristic.clone());
        }
        if characteristic.uuid == notify_uuid {
            notify_char = Some(characteristic.clone());
        }
        if characteristic.properties.contains(CharPropFlags::NOTIFY)
            && characteristic.uuid == notify_uuid
        {
            notify_char = Some(characteristic.clone());
        }
    }
    let (Some(write_char), Some(notify_char)) = (write_char, notify_char) else {
        let _ = peripheral.disconnect().await;
        return Err("el auricular no expone el canal de control 0xA002".into());
    };

    peripheral
        .subscribe(&notify_char)
        .await
        .map_err(|err| format!("no pude escuchar avisos: {err}"))?;
    let mut stream = peripheral
        .notifications()
        .await
        .map_err(|err| format!("avisos: {err}"))?;
    let (frame_tx, frame_rx) = unbounded_channel::<Frame>();
    tokio::spawn(async move {
        let mut parser = proto::Parser::default();
        while let Some(data) = stream.next().await {
            for frame in parser.push(&data.value) {
                if frame_tx.send(frame).is_err() {
                    return;
                }
            }
        }
    });

    let mut link = Link {
        peripheral: peripheral.clone(),
        write_char,
        frames: frame_rx,
        sn: 0,
    };

    if link
        .send(proto::OP_HANDSHAKE, &[0x00, 0x00], Duration::from_secs(2))
        .await
        .is_none()
    {
        let _ = peripheral.disconnect().await;
        return Err("el auricular no contesto el handshake".into());
    }

    if let Ok(mut state) = shared.lock() {
        state.connected = true;
        state.address = Some(peripheral.address().to_string());
        if state.battery.is_none() {
            state.battery = battery;
        }
        state.status = "conectado".into();
    }
    wake();

    apply_config(&mut link, config, shared).await;
    refresh(&mut link, shared).await;
    set_status(shared, "listo");

    let mut last_poll = Instant::now();
    loop {
        tokio::select! {
            command = rx.recv() => {
                match command {
                    None | Some(Command::Quit) => {
                        let _ = peripheral.disconnect().await;
                        return Ok(Step::Quit);
                    }
                    Some(command) => run_command(command, &mut link, shared, config).await,
                }
            }
            _ = sleep(Duration::from_secs(2)) => {
                if !peripheral.is_connected().await.unwrap_or(false) {
                    if let Ok(mut state) = shared.lock() {
                        state.connected = false;
                        state.status = "se desconecto".into();
                    }
                    wake();
                    return Ok(Step::Continue);
                }
                if last_poll.elapsed() > Duration::from_secs(20) {
                    refresh(&mut link, shared).await;
                    last_poll = Instant::now();
                }
            }
        }
    }
}

async fn apply_config(link: &mut Link, config: &Arc<Mutex<Config>>, shared: &Shared) {
    let cfg = config.lock().map(|c| c.clone()).unwrap_or_default();
    if cfg.game_mode.enabled {
        link.set_work_mode(cfg.game_mode.value).await;
    }
    if cfg.balance.enabled {
        link.set_balance(cfg.balance.value).await;
    }
    if cfg.eq.enabled {
        let mut gains = [0i8; 10];
        for (i, gain) in cfg.eq.value.iter().take(10).enumerate() {
            gains[i] = *gain;
        }
        link.write_eq(&gains, cfg.eq_kind).await;
    }
    if cfg.volume.enabled {
        volume::set_percent(cfg.volume.value);
    }
    if let Ok(mut state) = shared.lock() {
        state.applied_at = Some(current_time());
    }
    wake();
}

async fn refresh(link: &mut Link, shared: &Shared) {
    let attrs = link.read_attrs(0xFFFF_FFFF).await;
    let mut battery = None;
    let mut work_mode = None;
    let mut balance = None;
    let mut name = None;
    for (kind, value) in attrs {
        match kind {
            proto::ATTR_BATTERY => {
                if let Some(first) = value.first().filter(|v| **v <= 100) {
                    battery = Some(*first);
                }
            }
            proto::ATTR_WORK_MODE => work_mode = value.first().copied(),
            proto::ATTR_BALANCE => balance = value.first().copied(),
            proto::ATTR_NAME => name = Some(String::from_utf8_lossy(&value).trim_end_matches('\0').to_string()),
            _ => {}
        }
    }
    let eq = link.read_eq().await;
    let system_volume = volume::get_percent();
    if let Ok(mut state) = shared.lock() {
        if battery.is_some() {
            state.battery = battery;
        }
        state.work_mode = work_mode;
        state.balance = balance;
        state.eq = eq;
        state.volume = system_volume;
        if let Some(name) = name {
            state.name = Some(name);
        }
    }
    wake();
}

async fn run_command(command: Command, link: &mut Link, shared: &Shared, config: &Arc<Mutex<Config>>) {
    match command {
        Command::Quit => {}
        Command::ApplyNow => {
            apply_config(link, config, shared).await;
            refresh(link, shared).await;
        }
        Command::GameMode(on) => {
            let ok = link.set_work_mode(on).await;
            let read = link.read_work_mode().await;
            if let Ok(mut state) = shared.lock() {
                state.work_mode = read;
                state.error = (!ok).then(|| "el auricular no acepto el game mode".to_string());
            }
            wake();
        }
        Command::Balance(value) => {
            let ok = link.set_balance(value).await;
            if let Ok(mut state) = shared.lock() {
                state.balance = Some(value);
                state.error = (!ok).then(|| "el auricular no acepto el balance".to_string());
            }
            wake();
        }
        Command::Eq(values, kind) => {
            let mut gains = [0i8; 10];
            for (i, gain) in values.iter().take(10).enumerate() {
                gains[i] = *gain;
            }
            let ok = link.write_eq(&gains, kind).await;
            let read = link.read_eq().await;
            if let Ok(mut state) = shared.lock() {
                state.eq = read;
                state.error = (!ok).then(|| "el auricular no acepto el EQ".to_string());
            }
            wake();
        }
        Command::Volume(percent) => {
            let ok = volume::set_percent(percent);
            if let Ok(mut state) = shared.lock() {
                state.volume = volume::get_percent();
                state.error = (!ok).then(|| "no pude cambiar el volumen".to_string());
            }
            wake();
        }
        Command::PowerOff => {
            let ok = link.power_off().await;
            if let Ok(mut state) = shared.lock() {
                state.error = (!ok).then(|| "el auricular no acepto apagarse".to_string());
                state.status = if ok { "apagando".into() } else { "error al apagar".into() };
            }
            wake();
            let _ = link.peripheral.disconnect().await;
        }
    }
}

fn current_time() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let total = now % 86_400;
    format!("{:02}:{:02}", total / 3600, (total % 3600) / 60)
}

pub fn new_shared() -> Shared {
    Arc::new(Mutex::new(Snapshot {
        volume: volume::get_percent(),
        ..Default::default()
    }))
}

pub fn read(shared: &Shared) -> Snapshot {
    snapshot(shared)
}
