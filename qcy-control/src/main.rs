//! QCY Control: ventana chica pegada a la bandeja para el QCY H2 Pro.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ble;
mod config;
mod i18n;
mod icon;
mod native;
mod power;
mod proto;
mod volume;
mod winpos;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem};
use std::sync::mpsc::{self, Receiver, Sender as MsgSender};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    QS_ALLINPUT,
};

use ble::{Command, Snapshot};
use config::Config;

const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 159, 28);
const BG: egui::Color32 = egui::Color32::from_rgb(14, 15, 18);
const CARD: egui::Color32 = egui::Color32::from_rgb(24, 25, 30);
const TEXT_DIM: egui::Color32 = egui::Color32::from_rgb(150, 152, 160);
const TEXT: egui::Color32 = egui::Color32::from_rgb(236, 238, 242);
const WIDTH: f32 = 344.0;
const HEIGHT: f32 = 672.0;
const MARGIN: i8 = 16;
const TITLE: &str = "QCY Control";

type Sender = tokio::sync::mpsc::UnboundedSender<Command>;
type Position = Arc<Mutex<Option<(i32, i32)>>>;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Main,
    Eq,
}

struct App {
    config: Arc<Mutex<Config>>,
    shared: ble::Shared,
    tx: Sender,
    pos: Position,
    placed: bool,
    start_minimized: bool,
    /// eframe muestra la ventana al pintar el primer cuadro; la volvemos a ocultar
    /// durante este rato si la app arranco minimizada.
    hide_guard: Option<Instant>,
    last_eq_send: Instant,
    screen: Screen,
}

fn show_at_saved(pos: &Position) {
    let saved = pos.lock().ok().and_then(|p| *p);
    let (x, y) = saved.unwrap_or_else(|| winpos::default_pos(WIDTH, HEIGHT));
    let (x, y) = winpos::clamp_to_work_area(x, y, WIDTH, HEIGHT);
    native::show_at(TITLE, x, y);
}

enum TrayMsg {
    Menu(MenuId),
    Tray(TrayIconEvent),
}

fn update_tray(tray: &TrayIcon, last: &mut Option<u8>, battery: Option<u8>) {
    if battery == *last {
        return;
    }
    *last = battery;
    let _ = tray.set_icon(Some(icon::battery_icon(battery)));
    let text = match battery {
        Some(value) => format!("QCY H2 Pro - {value}%"),
        None => "QCY H2 Pro".to_string(),
    };
    let _ = tray.set_tooltip(Some(text));
}

fn spawn_tray_thread(
    pos: Position,
    tx: Sender,
    config: Arc<Mutex<Config>>,
    shared: ble::Shared,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        // El icono y el menu se crean en este hilo con su propia bomba de mensajes:
        // asi la bandeja se actualiza aunque la ventana este oculta (eframe no corre
        // update cuando la ventana no es visible).
        // El menu de clic derecho queda siempre en ingles.
        let show_item = MenuItem::new("Open QCY Control", true, None);
        let initial_startup = config.lock().map(|c| c.start_with_windows).unwrap_or(false);
        let startup_item = CheckMenuItem::new("Start with Windows", true, initial_startup, None);
        let quit_item = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        let _ = menu.append(&show_item);
        let _ = menu.append(&startup_item);
        let _ = menu.append(&quit_item);
        let initial_battery = shared.lock().ok().and_then(|state| state.battery);
        let tray = match TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            // El menu de acciones (Abrir / Salir) solo con clic derecho.
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(true)
            .with_tooltip("QCY H2 Pro")
            .with_icon(icon::battery_icon(initial_battery))
            .build()
        {
            Ok(tray) => tray,
            Err(_) => return,
        };
        let show_id = show_item.id().clone();
        let quit_id = quit_item.id().clone();
        let startup_id = startup_item.id().clone();

        // Los eventos de bandeja y menu se atienden en este mismo hilo mientras se
        // bombean los mensajes de Windows; paso por un canal para no reentrar.
        let (event_tx, event_rx): (MsgSender<TrayMsg>, Receiver<TrayMsg>) = mpsc::channel();
        let menu_tx = event_tx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let _ = menu_tx.send(TrayMsg::Menu(event.id));
        })));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let _ = event_tx.send(TrayMsg::Tray(event));
        }));

        let mut last_battery = initial_battery;
        let mut startup_shown = initial_startup;
        loop {
            // Bomba de mensajes Win32. Espera hasta 1 s si no hay nada; con eso
            // alcanza para reflejar bateria y estado de inicio sin gastar CPU.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                MsgWaitForMultipleObjects(None, false, 1000, QS_ALLINPUT);
            }
            let battery = shared.lock().ok().and_then(|state| state.battery);
            update_tray(&tray, &mut last_battery, battery);
            let startup_now = config.lock().map(|c| c.start_with_windows).unwrap_or(false);
            if startup_now != startup_shown {
                startup_shown = startup_now;
                startup_item.set_checked(startup_now);
            }
            while let Ok(msg) = event_rx.try_recv() {
                match msg {
                    TrayMsg::Menu(id) => {
                        if id == quit_id {
                            let _ = tx.send(Command::Quit);
                            native::hide(TITLE);
                            std::process::exit(0);
                        } else if id == show_id {
                            show_at_saved(&pos);
                            ctx.request_repaint();
                        } else if id == startup_id {
                            let mut startup = false;
                            if let Ok(mut cfg) = config.lock() {
                                cfg.start_with_windows = !cfg.start_with_windows;
                                startup = cfg.start_with_windows;
                                cfg.save();
                            }
                            let _ = config::set_startup(startup);
                            startup_shown = startup;
                            startup_item.set_checked(startup);
                        }
                    }
                    TrayMsg::Tray(event) => {
                        // Clic izquierdo: solo mostrar u ocultar la ventana.
                        let clicked = matches!(
                            event,
                            TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            }
                        );
                        if clicked {
                            if native::is_visible(TITLE) {
                                native::hide(TITLE);
                            } else {
                                show_at_saved(&pos);
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }
        }
    });
}

impl App {
    fn new(start_minimized: bool, start_screen: Screen, ctx: egui::Context) -> Self {
        // El motor BLE avisa cuando cambia algo para redibujar solo en ese momento.
        // Pedir repintado con la ventana oculta hace que eframe/winit entre en un ciclo
        // de repintado que quema un nucleo de CPU hasta que se muestra la ventana.
        // Solo despertamos la interfaz si la ventana esta visible; al mostrarla desde
        // la bandeja se pide un repintado y update() lee el estado actual.
        let ctx_wake = ctx.clone();
        ble::set_wake(move || {
            if native::visible_flag() {
                ctx_wake.request_repaint();
            }
        });
        let mut config = Config::load();
        config.normalize();
        i18n::apply_setting(config.language.as_deref());
        // Si el inicio con Windows estaba activado, reescribo la entrada para que
        // apunte a este ejecutable (evita quedar apuntando a un build de debug).
        if config.start_with_windows && !cfg!(debug_assertions) {
            let _ = config::set_startup(true);
        }
        let config = Arc::new(Mutex::new(config));
        let shared = ble::new_shared();
        let tx = if std::env::var("QCY_NO_BLE").is_ok() {
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            tx
        } else {
            ble::spawn(shared.clone(), config.clone())
        };

        let saved_pos = config
            .lock()
            .ok()
            .and_then(|c| c.window_x.zip(c.window_y));
        let pos: Position = Arc::new(Mutex::new(saved_pos));
        power::spawn(config.clone(), shared.clone(), tx.clone());
        spawn_tray_thread(pos.clone(), tx.clone(), config.clone(), shared.clone(), ctx);

        App {
            config,
            shared,
            tx,
            pos,
            placed: false,
            start_minimized,
            hide_guard: start_minimized.then(|| Instant::now() + Duration::from_millis(600)),
            last_eq_send: Instant::now() - Duration::from_secs(1),
            screen: start_screen,
        }
    }

    fn save(&self) {
        if let Ok(cfg) = self.config.lock() {
            cfg.save();
        }
    }

    fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(until) = self.hide_guard {
            if Instant::now() < until {
                if native::is_visible(TITLE) {
                    native::hide(TITLE);
                }
                ctx.request_repaint_after(Duration::from_millis(80));
                return;
            }
            self.hide_guard = None;
        }
        if !self.placed {
            self.placed = true;
            if self.start_minimized {
                native::hide(TITLE);
            } else {
                let (x, y) = winpos::default_pos(WIDTH, HEIGHT);
                native::show_at(TITLE, x, y);
            }
        }

        let snapshot = ble::read(&self.shared);

        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            native::hide(TITLE);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            native::hide(TITLE);
        }

        if !native::is_visible(TITLE) {
            // Oculto: no se redibuja ni se despierta la CPU; el BLE avisa cuando hay cambios.
            return;
        }
        self.draw(ctx, &snapshot);
    }
}

impl App {
    fn draw(&mut self, ctx: &egui::Context, snapshot: &Snapshot) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(MARGIN)))
            .show(ctx, |ui| {
                let t = i18n::tr();
                self.header(ui, snapshot);
                ui.add_space(10.0);
                match self.screen {
                    Screen::Main => {
                        self.game_mode(ui, snapshot, t);
                        ui.add_space(8.0);
                        self.bass_mode(ui, snapshot, t);
                        ui.add_space(8.0);
                        self.volume(ui, snapshot, t);
                        ui.add_space(8.0);
                        self.balance(ui, snapshot, t);
                        ui.add_space(8.0);
                        self.eq_summary(ui, snapshot, t);
                        ui.add_space(10.0);
                        self.footer(ui, t);
                    }
                    Screen::Eq => self.eq_editor(ui, snapshot, t),
                }
            });
    }

    fn header(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        let header = ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(
                        snapshot.name.clone().unwrap_or_else(|| "QCY H2 Pro".into()),
                    )
                    .size(17.0)
                    .color(TEXT)
                    .strong(),
                );
                ui.horizontal(|ui| {
                    let text = i18n::status_text(i18n::current(), &snapshot.status);
                    let (dot, text) = if snapshot.connected {
                        (egui::Color32::from_rgb(80, 200, 120), text)
                    } else {
                        (TEXT_DIM, text)
                    };
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 3.5, dot);
                    ui.label(egui::RichText::new(text).size(12.0).color(TEXT_DIM));
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                // Un solo boton: minimiza la ventana a la bandeja. El glifo se dibuja
                // a mano (una linea) para no depender de fuentes con simbolos.
                let (rect, minimize) =
                    ui.allocate_exact_size(egui::vec2(26.0, 24.0), egui::Sense::click());
                let minimize = minimize.on_hover_text(i18n::tr().minimize_to_tray);
                if minimize.hovered() {
                    ui.painter()
                        .rect_filled(rect, 8.0, egui::Color32::from_rgb(36, 37, 44));
                }
                let glyph = if minimize.hovered() { TEXT } else { TEXT_DIM };
                ui.painter().rect_filled(
                    egui::Rect::from_center_size(
                        egui::pos2(rect.center().x, rect.center().y + 1.0),
                        egui::vec2(12.0, 2.0),
                    ),
                    1.0,
                    glyph,
                );
                if minimize.clicked() {
                    native::hide(TITLE);
                }
                ui.add_space(2.0);
                let battery = snapshot
                    .battery
                    .map(|b| format!("{b}%"))
                    .unwrap_or_else(|| "--".into());
                ui.label(egui::RichText::new(battery).size(19.0).color(ACCENT).strong());
            });
        });
        // Arrastrar desde la cabecera (menos la zona de cerrar y la bateria).
        let rect = header.response.rect;
        let drag_rect = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - 92.0, rect.bottom()));
        let drag = ui.interact(drag_rect, ui.id().with("drag-header"), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.drag_stopped() {
            if let Some((x, y, _, _)) = native::rect(TITLE) {
                if let Ok(mut pos) = self.pos.lock() {
                    *pos = Some((x, y));
                }
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.window_x = Some(x);
                    cfg.window_y = Some(y);
                }
                self.save();
            }
        }
        if let Some(error) = &snapshot.error {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(error)
                    .size(11.0)
                    .color(egui::Color32::from_rgb(255, 120, 120)),
            );
        }
    }

    fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        egui::Frame::new()
            .fill(CARD)
            .corner_radius(14)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui)
            })
            .inner
    }

    fn switch(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
        let label = if enabled { "ON" } else { "OFF" };
        let fill = if enabled { ACCENT } else { egui::Color32::from_rgb(60, 62, 70) };
        ui.add(
            egui::Button::new(
                egui::RichText::new(label)
                    .size(13.0)
                    .color(egui::Color32::BLACK)
                    .strong(),
            )
            .fill(fill)
            .corner_radius(20)
            .min_size(egui::vec2(64.0, 28.0)),
        )
    }

    fn game_mode(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, t: &'static i18n::Strings) {
        Self::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t.game_mode).size(14.0).color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let current = snapshot.work_mode == Some(proto::WORK_MODE_GAME);
                    if Self::switch(ui, current).clicked() {
                        self.send(Command::GameMode(!current));
                        if let Ok(mut cfg) = self.config.lock() {
                            cfg.game_mode.value = !current;
                        }
                        self.save();
                    }
                });
            });
            ui.add_space(2.0);
            let mut enabled = self.config.lock().map(|c| c.game_mode.enabled).unwrap_or(false);
            if ui
                .checkbox(&mut enabled, egui::RichText::new(t.apply_on_connect).size(11.0).color(TEXT_DIM))
                .changed()
            {
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.game_mode.enabled = enabled;
                    cfg.game_mode.value = true;
                }
                self.save();
            }
        });
    }

    fn volume(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, t: &'static i18n::Strings) {
        Self::card(ui, |ui| {
            let mut value = snapshot.volume.unwrap_or(0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t.volume).size(14.0).color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{value}%")).size(12.0).color(TEXT_DIM));
                });
            });
            if ui.add(egui::Slider::new(&mut value, 0..=100).show_value(false)).changed() {
                self.send(Command::Volume(value));
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.volume.value = value;
                }
                self.save();
            }
            let mut enabled = self.config.lock().map(|c| c.volume.enabled).unwrap_or(false);
            if ui
                .checkbox(&mut enabled, egui::RichText::new(t.fix_on_connect).size(11.0).color(TEXT_DIM))
                .changed()
            {
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.volume.enabled = enabled;
                    cfg.volume.value = value;
                }
                self.save();
            }
        });
    }

    fn balance(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, t: &'static i18n::Strings) {
        Self::card(ui, |ui| {
            let mut value = snapshot.balance.unwrap_or(50);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t.balance).size(14.0).color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = if value == 50 { t.center.to_string() } else { format!("{value}") };
                    ui.label(egui::RichText::new(text).size(12.0).color(TEXT_DIM));
                });
            });
            if ui.add(egui::Slider::new(&mut value, 0..=100).show_value(false)).changed() {
                self.send(Command::Balance(value));
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.balance.value = value;
                }
                self.save();
            }
            let mut enabled = self.config.lock().map(|c| c.balance.enabled).unwrap_or(false);
            if ui
                .checkbox(&mut enabled, egui::RichText::new(t.apply_on_connect).size(11.0).color(TEXT_DIM))
                .changed()
            {
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.balance.enabled = enabled;
                    cfg.balance.value = value;
                }
                self.save();
            }
        });
    }

    fn bass_mode(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, t: &'static i18n::Strings) {
        let current_kind = snapshot
            .eq
            .map(|(_, kind)| kind)
            .unwrap_or_else(|| self.config.lock().map(|c| c.eq_kind).unwrap_or(proto::EQ_CUSTOM));
        let bass_on = current_kind == proto::EQ_BASS_KIND;
        Self::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t.bass_mode).size(14.0).color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if Self::switch(ui, bass_on).clicked() {
                        let curve = proto::eq_curve(proto::EQ_BASS_KIND).unwrap_or([0; 10]);
                        if bass_on {
                            let (gains, kind) = self
                                .config
                                .lock()
                                .map(|c| (c.eq_before_bass_gains.clone(), c.eq_before_bass_kind))
                                .unwrap_or((vec![0; 10], 0x01));
                            self.send(Command::Eq(gains.clone(), kind));
                            if let Ok(mut cfg) = self.config.lock() {
                                cfg.eq.value = gains;
                                cfg.eq_kind = kind;
                            }
                        } else {
                            let (gains, kind) = self
                                .config
                                .lock()
                                .map(|c| (c.eq.value.clone(), c.eq_kind))
                                .unwrap_or((vec![0; 10], proto::EQ_CUSTOM));
                            if let Ok(mut cfg) = self.config.lock() {
                                cfg.eq_before_bass_gains = gains;
                                cfg.eq_before_bass_kind = kind;
                                cfg.eq.value = curve.to_vec();
                                cfg.eq_kind = proto::EQ_BASS_KIND;
                            }
                            self.send(Command::Eq(curve.to_vec(), proto::EQ_BASS_KIND));
                        }
                        self.save();
                    }
                });
            });
            ui.add_space(2.0);
            let mut enabled = self.config.lock().map(|c| c.eq.enabled).unwrap_or(false);
            if ui
                .checkbox(&mut enabled, egui::RichText::new(t.apply_on_connect).size(11.0).color(TEXT_DIM))
                .changed()
            {
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.eq.enabled = enabled;
                }
                self.save();
            }
        });
    }

    fn eq_summary(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, t: &'static i18n::Strings) {
        let (kind, flat) = snapshot
            .eq
            .map(|(gains, kind)| (kind, gains.iter().all(|g| *g == 0)))
            .unwrap_or_else(|| {
                let cfg = self.config.lock().ok();
                (
                    cfg.as_ref().map(|c| c.eq_kind).unwrap_or(proto::EQ_CUSTOM),
                    cfg.as_ref().map(|c| c.eq.value.iter().all(|g| *g == 0)).unwrap_or(true),
                )
            });
        let label = if kind == proto::EQ_CUSTOM && flat { "Stock".to_string() } else { proto::eq_kind_name(kind) };
        Self::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(t.equalizer).size(14.0).color(TEXT));
                    ui.label(egui::RichText::new(label).size(11.0).color(TEXT_DIM));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(t.edit).size(12.0).color(egui::Color32::BLACK))
                                .fill(ACCENT)
                                .corner_radius(10)
                                .min_size(egui::vec2(76.0, 28.0)),
                        )
                        .clicked()
                    {
                        self.screen = Screen::Eq;
                    }
                });
            });
        });
    }

    fn eq_editor(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, t: &'static i18n::Strings) {
        let (current_gains, current_kind) = snapshot
            .eq
            .map(|(gains, kind)| (gains, kind))
            .or_else(|| {
                self.config.lock().ok().map(|cfg| {
                    let source = if cfg.eq_kind == proto::EQ_CUSTOM && cfg.eq_custom.iter().any(|g| *g != 0) {
                        &cfg.eq_custom
                    } else {
                        &cfg.eq.value
                    };
                    let mut gains = [0i8; 10];
                    for (i, gain) in source.iter().take(10).enumerate() {
                        gains[i] = *gain;
                    }
                    (gains, cfg.eq_kind)
                })
            })
            .unwrap_or(([0i8; 10], proto::EQ_CUSTOM));

        Self::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t.equalizer).size(14.0).color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(t.done).size(12.0).color(egui::Color32::BLACK))
                                .fill(ACCENT)
                                .corner_radius(10)
                                .min_size(egui::vec2(64.0, 26.0)),
                        )
                        .clicked()
                    {
                        self.screen = Screen::Main;
                    }
                    let mut enabled = self.config.lock().map(|c| c.eq.enabled).unwrap_or(false);
                    if ui
                        .checkbox(&mut enabled, egui::RichText::new(t.eq_on_connect).size(11.0).color(TEXT_DIM))
                        .changed()
                    {
                        if let Ok(mut cfg) = self.config.lock() {
                            cfg.eq.enabled = enabled;
                            cfg.eq.value = current_gains.to_vec();
                            cfg.eq_kind = current_kind;
                        }
                        self.save();
                    }
                });
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                // Stock: lo que trae el auricular de fabrica (plano).
                let stock_selected = current_kind == proto::EQ_CUSTOM && current_gains.iter().all(|g| *g == 0);
                let fill = if stock_selected { ACCENT } else { egui::Color32::from_rgb(36, 37, 44) };
                let color = if stock_selected { egui::Color32::BLACK } else { TEXT_DIM };
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new("Stock").size(11.0).color(color))
                            .fill(fill)
                            .corner_radius(8)
                            .min_size(egui::vec2(48.0, 24.0)),
                    )
                    .on_hover_text(t.stock_hover)
                    .clicked()
                {
                    let flat = vec![0i8; 10];
                    self.send(Command::Eq(flat.clone(), proto::EQ_CUSTOM));
                    if let Ok(mut cfg) = self.config.lock() {
                        cfg.eq.value = flat;
                        cfg.eq_kind = proto::EQ_CUSTOM;
                    }
                    self.save();
                    self.last_eq_send = Instant::now();
                }
                for (name, kind, curve) in proto::EQ_PRESETS.iter() {
                    let selected = current_kind == *kind;
                    let fill = if selected { ACCENT } else { egui::Color32::from_rgb(36, 37, 44) };
                    let color = if selected { egui::Color32::BLACK } else { TEXT_DIM };
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(*name).size(11.0).color(color))
                                .fill(fill)
                                .corner_radius(8)
                                .min_size(egui::vec2(0.0, 24.0)),
                        )
                        .clicked()
                    {
                        self.send(Command::Eq(curve.to_vec(), *kind));
                        if let Ok(mut cfg) = self.config.lock() {
                            cfg.eq.value = curve.to_vec();
                            cfg.eq_kind = *kind;
                        }
                        self.save();
                        self.last_eq_send = Instant::now();
                    }
                }
                let custom_selected = current_kind == proto::EQ_CUSTOM && !current_gains.iter().all(|g| *g == 0);
                let fill = if custom_selected { ACCENT } else { egui::Color32::from_rgb(36, 37, 44) };
                let color = if custom_selected { egui::Color32::BLACK } else { TEXT_DIM };
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new("Custom").size(11.0).color(color))
                            .fill(fill)
                            .corner_radius(8)
                            .min_size(egui::vec2(56.0, 24.0)),
                    )
                    .clicked()
                {
                    let stored = self
                        .config
                        .lock()
                        .map(|cfg| cfg.eq_custom.clone())
                        .unwrap_or_else(|_| current_gains.to_vec());
                    let curve = if stored.len() == 10 { stored } else { current_gains.to_vec() };
                    self.send(Command::Eq(curve.clone(), proto::EQ_CUSTOM));
                    if let Ok(mut cfg) = self.config.lock() {
                        cfg.eq_kind = proto::EQ_CUSTOM;
                        cfg.eq.value = curve;
                    }
                    self.save();
                }
            });

            ui.add_space(8.0);
            let mut gains = current_gains;
            let mut touched = false;
            for (index, label) in proto::EQ_LABELS.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [40.0, 20.0],
                        egui::Label::new(egui::RichText::new(format!("{label} Hz")).size(11.0).color(TEXT_DIM)),
                    );
                    let width = (ui.available_width() - 54.0).max(60.0);
                    let mut value = gains[index] as f32;
                    if ui
                        .add_sized(
                            [width, 20.0],
                            egui::Slider::new(&mut value, -12.0..=12.0).show_value(false).step_by(1.0),
                        )
                        .changed()
                    {
                        gains[index] = value.round().clamp(proto::EQ_MIN as f32, proto::EQ_MAX as f32) as i8;
                        touched = true;
                    }
                    let color = if gains[index] == 0 { TEXT_DIM } else { ACCENT };
                    ui.label(egui::RichText::new(format!("{:+.0} dB", gains[index])).size(11.0).color(color));
                });
            }
            if touched && self.last_eq_send.elapsed() > Duration::from_millis(120) {
                self.last_eq_send = Instant::now();
                self.send(Command::Eq(gains.to_vec(), proto::EQ_CUSTOM));
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.eq.value = gains.to_vec();
                    cfg.eq_custom = gains.to_vec();
                    cfg.eq_kind = proto::EQ_CUSTOM;
                }
                self.save();
            }
        });
    }

    fn footer(&mut self, ui: &mut egui::Ui, t: &'static i18n::Strings) {
        Self::card(ui, |ui| {
            let mut startup = self.config.lock().map(|c| c.start_with_windows).unwrap_or(false);
            if ui
                .checkbox(&mut startup, egui::RichText::new(t.start_with_windows).size(12.0).color(TEXT))
                .changed()
            {
                let _ = config::set_startup(startup);
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.start_with_windows = startup;
                }
                self.save();
            }
            ui.add_space(2.0);
            let mut shutdown_off = self
                .config
                .lock()
                .map(|c| c.power_off_on_shutdown)
                .unwrap_or(false);
            if ui
                .checkbox(
                    &mut shutdown_off,
                    egui::RichText::new(t.power_off_on_shutdown).size(12.0).color(TEXT),
                )
                .changed()
            {
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.power_off_on_shutdown = shutdown_off;
                }
                self.save();
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(t.apply_now).size(12.0).color(TEXT))
                            .fill(egui::Color32::from_rgb(38, 39, 46))
                            .corner_radius(10)
                            .min_size(egui::vec2(140.0, 30.0)),
                    )
                    .clicked()
                {
                    self.send(Command::ApplyNow);
                }
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(t.power_off)
                                .size(12.0)
                                .color(egui::Color32::from_rgb(255, 130, 130)),
                        )
                        .fill(egui::Color32::from_rgb(40, 26, 26))
                        .corner_radius(10)
                        .min_size(egui::vec2(ui.available_width(), 30.0)),
                    )
                    .clicked()
                {
                    self.send(Command::PowerOff);
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t.language).size(11.0).color(TEXT_DIM));
                let mut setting = self
                    .config
                    .lock()
                    .ok()
                    .and_then(|c| c.language.clone())
                    .unwrap_or_else(|| "auto".into());
                let label = match setting.as_str() {
                    "es" => "Español",
                    "en" => "English",
                    _ => t.lang_auto,
                };
                egui::ComboBox::from_id_salt("language")
                    .selected_text(egui::RichText::new(label).size(11.0).color(TEXT))
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for (value, name) in [("auto", t.lang_auto), ("es", "Español"), ("en", "English")] {
                            if ui.selectable_label(setting == value, name).clicked() && setting != value {
                                setting = value.to_string();
                                if let Ok(mut cfg) = self.config.lock() {
                                    cfg.language = Some(setting.clone());
                                }
                                i18n::apply_setting(Some(&setting));
                                self.save();
                            }
                        }
                    });
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    if std::env::args().any(|arg| arg == "--icon-preview") {
        let path = std::env::temp_dir().join("qcy_icon_preview.bmp");
        match icon::write_preview(&path) {
            Ok(()) => println!("{}", path.display()),
            Err(err) => eprintln!("no pude escribir el preview: {err}"),
        }
        return Ok(());
    }
    let start_minimized = std::env::args().any(|arg| arg == "--minimized");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([WIDTH, HEIGHT])
            .with_resizable(false)
            .with_decorations(false)
            .with_visible(!start_minimized)
            .with_title(TITLE),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = BG;
            visuals.window_fill = CARD;
            visuals.selection.bg_fill = ACCENT.gamma_multiply(0.4);
            cc.egui_ctx.set_visuals(visuals);
            let mut style = (*cc.egui_ctx.style()).clone();
            style.spacing.slider_width = 160.0;
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            cc.egui_ctx.set_style(style);
            let start_screen = if std::env::args().any(|arg| arg == "--eq") { Screen::Eq } else { Screen::Main };
            Ok(Box::new(App::new(start_minimized, start_screen, cc.egui_ctx.clone())))
        }),
    )
}
