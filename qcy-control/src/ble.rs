//! Motor BLE: escanea el anuncio del auricular, conecta, aplica los valores
//! guardados y atiende los comandos de la ventana.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use btleplug::api::{Central, CentralEvent, CharPropFlags, Manager as _, Peripheral as _, ScanFilter, WriteType};
use uuid::Uuid;
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::time::{sleep, timeout};

use crate::config::Config;
use crate::i18n::tr;
use crate::proto::{self, Frame};
use crate::volume;

pub type Shared = Arc<Mutex<Snapshot>>;

/// La pone en true el motor BLE cuando termino de mandar el apagado pedido por
/// el cierre de sesion de Windows (asi el hilo del aviso no corta la escritura).
pub static SHUTDOWN_POWER_OFF_DONE: AtomicBool = AtomicBool::new(false);

pub fn shutdown_power_off_done() {
    SHUTDOWN_POWER_OFF_DONE.store(true, Ordering::SeqCst);
}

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
        let started = Instant::now();
        self.peripheral
            .write(&self.write_char, &raw, WriteType::WithoutResponse)
            .await
            .ok()?;
        let deadline = Instant::now() + wait;
        let result = loop {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break None;
            };
            let Some(frame) = timeout(left, self.frames.recv()).await.ok().flatten() else {
                break None;
            };
            if !frame.is_command && frame.op == op && frame.sn == sn {
                break Some(frame);
            }
        };
        let ms = started.elapsed().as_millis();
        if result.is_none() {
            log(format!("send op={op:#04x} sn={sn} sin respuesta ({ms} ms)"));
        } else if ms > 400 {
            log(format!("send op={op:#04x} sn={sn} lento ({ms} ms)"));
        }
        result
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
                set_error(&shared, format!("{}: {err}", tr().err_no_runtime));
                return;
            }
        };
        runtime.block_on(async move {
            loop {
                match session(&shared, &config, &mut rx).await {
                    Ok(Step::Continue) => sleep(Duration::from_secs(2)).await,
                    Ok(Step::Quit) => break,
                    Err(err) => {
                        log(format!("error de sesion: {err}"));
                        set_error(&shared, err);
                        sleep(Duration::from_secs(3)).await;
                    }
                }
            }
        });
    });
    tx
}

/// Ventana de escaneo y pausa entre ventanas. Se escucha por eventos del
/// adaptador (sin sondear dispositivos), asi que buscar por tandas no demora
/// tanto y el CPU sigue bajo.
const SCAN_WINDOW: Duration = Duration::from_secs(5);
const SCAN_PAUSE: Duration = Duration::from_secs(5);

async fn find_device(
    adapter: &Adapter,
    rx: &mut UnboundedReceiver<Command>,
    shared: &Shared,
) -> Result<(Peripheral, Option<u8>), Step> {
    let mut events = match adapter.events().await {
        Ok(stream) => stream,
        Err(err) => {
            set_error(shared, format!("{}: {err}", tr().err_scan));
            return Err(Step::Continue);
        }
    };
    loop {
        if let Err(err) = adapter.start_scan(ScanFilter::default()).await {
            set_error(shared, format!("{}: {err}", tr().err_scan));
            return Err(Step::Continue);
        }
        let window = Instant::now();
        let deadline = tokio::time::Instant::now() + SCAN_WINDOW;
        let mut found: Option<(Peripheral, Option<u8>)> = None;
        while found.is_none() {
            tokio::select! {
                event = events.next() => {
                    let Some(event) = event else {
                        let _ = adapter.stop_scan().await;
                        return Err(Step::Continue);
                    };
                    let id = match event {
                        CentralEvent::DeviceDiscovered(id) | CentralEvent::DeviceUpdated(id) => id,
                        _ => continue,
                    };
                    let Ok(peripheral) = adapter.peripheral(&id).await else {
                        continue;
                    };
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
                    let address = peripheral.address().to_string();
                    if let Ok(mut state) = shared.lock() {
                        state.address = Some(address);
                        state.name = props.local_name.clone();
                        if battery.is_some() {
                            state.battery = battery;
                        }
                    }
                    wake();
                    log(format!("anuncio QCY visto ({} ms en ventana)", window.elapsed().as_millis()));
                    found = Some((peripheral, battery));
                }
                cmd = rx.recv() => {
                    match cmd {
                        None | Some(Command::Quit) => {
                            let _ = adapter.stop_scan().await;
                            return Err(Step::Quit);
                        }
                        Some(Command::PowerOff) => shutdown_power_off_done(),
                        _ => {}
                    }
                }
                _ = tokio::time::sleep_until(deadline) => break,
            }
        }
        let _ = adapter.stop_scan().await;
        if let Some(device) = found {
            return Ok(device);
        }
        tokio::select! {
            cmd = rx.recv() => {
                match cmd {
                    None | Some(Command::Quit) => return Err(Step::Quit),
                    Some(Command::PowerOff) => shutdown_power_off_done(),
                    _ => {}
                }
            }
            _ = sleep(SCAN_PAUSE) => {}
        }
    }
}

async fn session(
    shared: &Shared,
    config: &Arc<Mutex<Config>>,
    rx: &mut UnboundedReceiver<Command>,
) -> Result<Step, String> {
    {
        let mut state = shared.lock().map_err(|_| tr().err_state_locked)?;
        state.connected = false;
        state.error = None;
        state.work_mode = None;
        state.status = "searching".into();
    }
    wake();
    log("sesion nueva: buscando auricular");
    let manager = Manager::new().await.map_err(|err| format!("{}: {err}", tr().err_bluetooth))?;
    let adapters = manager.adapters().await.map_err(|err| format!("{}: {err}", tr().err_adapters))?;
    let adapter = adapters.into_iter().next().ok_or(tr().err_no_adapter)?;
    let (peripheral, battery) = match find_device(&adapter, rx, shared).await {
        Ok(value) => value,
        Err(step) => return Ok(step),
    };
    set_status(shared, "connecting");
    log("encontrado, conectando");
    let connect_start = Instant::now();

    timeout(Duration::from_secs(20), peripheral.connect())
        .await
        .map_err(|_| tr().err_connect_timeout.to_string())?
        .map_err(|err| format!("{}: {err}", tr().err_connect_failed))?;
    log(format!("conectado en {} ms", connect_start.elapsed().as_millis()));
    let services_start = Instant::now();
    peripheral
        .discover_services()
        .await
        .map_err(|err| format!("{}: {err}", tr().err_services))?;
    log(format!("servicios en {} ms", services_start.elapsed().as_millis()));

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
        return Err(tr().err_no_channel.to_string());
    };

    peripheral
        .subscribe(&notify_char)
        .await
        .map_err(|err| format!("{}: {err}", tr().err_subscribe))?;
    let mut stream = peripheral
        .notifications()
        .await
        .map_err(|err| format!("{}: {err}", tr().err_notifications))?;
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

    let handshake_start = Instant::now();
    if link
        .send(proto::OP_HANDSHAKE, &[0x00, 0x00], Duration::from_secs(2))
        .await
        .is_none()
    {
        let _ = peripheral.disconnect().await;
        return Err(tr().err_handshake.to_string());
    }
    log(format!("handshake en {} ms", handshake_start.elapsed().as_millis()));

    if let Ok(mut state) = shared.lock() {
        state.connected = true;
        state.address = Some(peripheral.address().to_string());
        if state.battery.is_none() {
            state.battery = battery;
        }
        state.status = "applying".into();
    }
    wake();

    apply_config(&mut link, config, shared).await;
    refresh(&mut link, shared).await;
    set_status(shared, "ready");
    log("listo");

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
                    log("se desconecto el auricular");
                    if let Ok(mut state) = shared.lock() {
                        state.connected = false;
                        state.status = "disconnected".into();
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
    let started = Instant::now();
    if cfg.game_mode.enabled {
        let step = Instant::now();
        let ok = link.set_work_mode(cfg.game_mode.value).await;
        log(format!("aplicar game_mode={} ok={ok} ({} ms)", cfg.game_mode.value, step.elapsed().as_millis()));
    }
    if cfg.balance.enabled {
        let step = Instant::now();
        let ok = link.set_balance(cfg.balance.value).await;
        log(format!("aplicar balance={} ok={ok} ({} ms)", cfg.balance.value, step.elapsed().as_millis()));
    }
    if cfg.eq.enabled {
        let mut gains = [0i8; 10];
        for (i, gain) in cfg.eq.value.iter().take(10).enumerate() {
            gains[i] = *gain;
        }
        let step = Instant::now();
        let ok = link.write_eq(&gains, cfg.eq_kind).await;
        log(format!("aplicar eq kind={:#04x} ok={ok} ({} ms)", cfg.eq_kind, step.elapsed().as_millis()));
    }
    if cfg.volume.enabled {
        let step = Instant::now();
        let ok = volume::set_percent(cfg.volume.value);
        log(format!("aplicar volumen={} ok={ok} ({} ms)", cfg.volume.value, step.elapsed().as_millis()));
    }
    if let Ok(mut state) = shared.lock() {
        state.applied_at = Some(current_time());
    }
    log(format!("apply_config total {} ms", started.elapsed().as_millis()));
    wake();
}

async fn refresh(link: &mut Link, shared: &Shared) {
    let started = Instant::now();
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
    if started.elapsed() > Duration::from_millis(500) {
        log(format!("refresh {} ms", started.elapsed().as_millis()));
    }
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
                state.error = (!ok).then(|| tr().err_game_reject.to_string());
            }
            wake();
        }
        Command::Balance(value) => {
            let ok = link.set_balance(value).await;
            if let Ok(mut state) = shared.lock() {
                state.balance = Some(value);
                state.error = (!ok).then(|| tr().err_balance_reject.to_string());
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
                state.error = (!ok).then(|| tr().err_eq_reject.to_string());
            }
            wake();
        }
        Command::Volume(percent) => {
            let ok = volume::set_percent(percent);
            if let Ok(mut state) = shared.lock() {
                state.volume = volume::get_percent();
                state.error = (!ok).then(|| tr().err_volume_fail.to_string());
            }
            wake();
        }
        Command::PowerOff => {
            let ok = link.power_off().await;
            if let Ok(mut state) = shared.lock() {
                state.error = (!ok).then(|| tr().err_poweroff_reject.to_string());
                state.status = if ok { "powering_off".into() } else { "power_off_error".into() };
            }
            wake();
            let _ = link.peripheral.disconnect().await;
            // Avisa al hilo de apagado de Windows que ya se mando la orden.
            shutdown_power_off_done();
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

/// Log chico de tiempos para diagnosticar conexion y aplicado de ajustes.
/// Se escribe en %APPDATA%\QCYControl\ble.log y se recorta solo si crece mucho.
fn log(msg: impl AsRef<str>) {
    use std::io::Write;
    static START: OnceLock<Instant> = OnceLock::new();
    let start = START.get_or_init(Instant::now);
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    let dir = std::path::PathBuf::from(base).join("QCYControl");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("ble.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 100_000 {
            let _ = std::fs::remove_file(&path);
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{:.2}s {}", start.elapsed().as_secs_f64(), msg.as_ref());
    }
}
