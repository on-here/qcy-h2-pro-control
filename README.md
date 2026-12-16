# QCY Control

A small native Windows app written in Rust to control the **QCY H2 Pro** headphones over Bluetooth LE.

The official QCY app only runs on phones. This project is a desktop alternative for Windows, built for my own daily use with this specific model. It lives in the system tray and opens a compact dark window styled like a phone panel.

> **Scope and disclaimer**
>
> - **Only for the QCY H2 Pro.** It talks to the headset with JieLi's RCSP protocol using opcodes, attributes and EQ curves measured on this model. Other QCY models or other JieLi-based brands will probably not work, and some commands could behave unexpectedly.
> - **Windows only.** It uses Win32 APIs, WASAPI and the Windows Bluetooth stack through `btleplug`. There are no plans to port it to Linux, macOS or Android for now.
> - **Personal project.** Not affiliated with QCY or JieLi. Use it at your own risk.
>
> This is why some features are intentionally narrow: for example, the "Classic" EQ preset (`0x06`) was removed because sending it turned the headset off.

## Features

- **Game mode** on/off (advertisement attribute 5).
- **Bass mode** using the headset's native curve type `0x07`, the same one the official app calls "New".
- **Volume** slider that controls the Windows master volume (WASAPI).
- **Balance** (advertisement attribute 12).
- **Equalizer**: native 10-band EQ (31 Hz to 16 kHz) with Stock (flat), presets Default, Pop, Bass, Rock and Soft, plus an editable Custom curve.
- **Power off** the headset from the app.
- **Apply on connect**: each feature has a checkbox so its saved value is applied automatically every time the headset connects.
- **Start with Windows**: toggle in the window footer and in the tray right-click menu. The app starts minimized to the tray with no console window.
- **Tray icon** showing battery percentage: white above 50 %, orange at 50 % or less, red at 30 % or less, and solid red when there is no data. The battery refreshes in the background even while the window is hidden.
- **Tray behavior**: left click shows or hides the window. Right click opens the action menu (Open, Start with Windows, Quit). "Open" brings an already-open window back to the front.
- **Saved settings** in `%APPDATA%\QCYControl\config.json`. The window position is remembered too.

## Build

Requirements:

- Rust (edition 2024) with the MSVC toolchain on Windows.
- Windows SDK `rc.exe` (used by `build.rs` to embed `icon.ico` into the `.exe`; if missing, the build still succeeds with a warning and no icon).

```bash
cd qcy-control
cargo build --release
```

The executable is `qcy-control/target/release/qcy-control.exe`. Release builds use the Windows GUI subsystem, so no console window opens.

## Run

```bash
qcy-control.exe              # open the window
qcy-control.exe --minimized  # start in the tray only
qcy-control.exe --eq         # open directly in the EQ editor
qcy-control.exe --icon-preview  # write a BMP preview of the tray icon to %TEMP%
```

- Turn on the headset and keep it near the PC. The app finds it through BLE advertisements, connects and applies the saved "apply on connect" settings.
- Bluetooth scanning runs in short 5-second windows with 5-second pauses and listens to adapter events, so idle CPU stays near zero when the headset is off.
- Test helper: set `QCY_NO_BLE=1` to run the UI without Bluetooth.

## Configuration file

`%APPDATA%\QCYControl\config.json` stores each feature's enabled flag and value, the EQ curve and kind, the custom curve, the window position and the start-with-Windows flag. The app writes it automatically from the UI.

## Diagnostics

Connection and apply timings are logged to `%APPDATA%\QCYControl\ble.log` (only slow or failed commands and connection phases). The file is trimmed automatically when it grows past ~100 KB.

## Project layout

| Path | Purpose |
| --- | --- |
| `qcy-control/src/main.rs` | egui window, UI widgets, tray thread and app state |
| `qcy-control/src/ble.rs` | BLE engine: event-based scanning, connection, commands, saved-config apply, reconnect loop |
| `qcy-control/src/proto.rs` | RCSP frames, attributes, LTV parsing and EQ curves |
| `qcy-control/src/config.rs` | Saved config and Windows startup registry entry |
| `qcy-control/src/icon.rs` | Battery tray icon generator and `--icon-preview` |
| `qcy-control/src/native.rs`, `winpos.rs` | Win32 window helpers (show at position, hide, bring to front) and default position |
| `qcy-control/src/volume.rs` | Windows master volume via WASAPI |
| `qcy-control/build.rs` | Embeds `icon.ico` into the `.exe` with `rc.exe` |
| `qcy-control/icon.ico` | App and window icon (orange battery with a bolt) |
| `tools/make_icon.py` | Dependency-free generator for `icon.ico` |
| `tools/*.py`, `tools/*.ps1`, `qcy_proto.py` | Development probes, diagnostic scripts and window/tray helpers (require Python with `bleak` for the BLE scripts) |

## Technical notes

- Control channel: BLE service `0xA002`, write characteristic `00000001-…`, notify characteristic `00000002-…`.
- RCSP frame: `FE DC BA | flag | opcode | length (2 bytes, big endian) | sn | params | EF`.
- The headset is matched by QCY's Bluetooth company ID `0x521C` in the manufacturer data, with the name containing "QCY" when a name is present.
- Scanning is event-driven (`CentralEvent`), not polled, to keep CPU usage low.
- The tray icon and menu live on their own thread with a Win32 message pump, because `eframe` does not run `update` while the window is hidden.
