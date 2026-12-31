[Versión en español](README.es.md) · **English**

# QCY Control

A small Windows app that keeps your **QCY H2 Pro** headphones set the way you like — automatically, every time they connect.

![QCY Control window](docs/screenshot.png)

## Why this app exists

The QCY app only runs on a phone, and the headphones do not always keep their settings between sessions or across devices (for example, when you also use them with your phone). So every time you sit at the PC you have to pick up your phone, open the QCY app and set your game mode and equalizer again.

This app fixes that for the PC:

- You set your preferences **once** in the app: game mode, equalizer, bass, volume.
- Every time the headphones connect to the PC, the app **applies them for you** — no phone needed, nothing to remember.
- It lives in the system tray, starts with Windows if you want, and shows the battery level at all times.

It was made for my own need with this exact model. It is not a replacement for the official QCY app on your phone. Everything it changes (game mode, bass, equalizer, balance) is a setting of the headphones themselves; the app only lets you control those settings from the PC.

> **A personal project with no active maintenance.** I share it in case it helps someone else adapt it to another model. I do not plan regular updates, only fixes for serious bugs. Feel free to fork it.

## What you get

- **Settings that stick**: choose which values to apply automatically when the headphones connect (each one has its own checkbox).
- **Game mode** on or off with one click.
- **Bass mode** using the headset's built-in bass curve (the one QCY calls "New").
- **Equalizer** with presets (Stock, Default, Pop, Bass, Rock, Soft) and a Custom 10-band curve you can edit. This is the headset's **own built-in equalizer**: the curve is stored and processed inside the QCY H2 Pro, not by Windows or by this app. That means it is the same EQ you would set from the official phone app, it applies to all sound from any app, and the PC does not need any audio driver or virtual device.
- **Volume** slider that moves the Windows volume.
- **Balance** control.
- **Power off** the headphones from the PC.
- **Power off on shutdown**: an optional checkbox powers the headphones off automatically when Windows shuts down or restarts (if they are connected at that moment).
- **Battery in the tray**: the tray icon shows the battery percentage with larger digits and changes color (white, orange, red) as it drops, and updates even when the window is closed.
- **Small dark phone-style window** that stays out of the way; left click on the tray icon shows or hides it, right click opens the menu (the tray menu is always in English).
- **Spanish and English**: the interface follows the Windows language by default, and you can pick Spanish or English at the bottom of the window.
- **Starts with Windows** and can start minimized to the tray, with no console window.
- **Remembers everything**: your settings are saved in `%APPDATA%\QCYControl\config.json`.

## Good to know

- **Only for the QCY H2 Pro.** It talks to this model directly over Bluetooth. Other QCY models or other brands probably will not work, and some options may behave differently.
- **Only for Windows.** It is built for Windows 10/11 and there are no plans to support Linux, macOS or Android.
- **Personal project, not affiliated with QCY.** Use it at your own risk.
- **No active maintenance.** I made this for myself and share it in case it helps someone else adapt it. I do not plan regular updates or support; it may only get fixes for serious bugs. Feel free to fork it and adapt it to another model.
- If the headphones are off or far away, the app stays idle in the tray with almost no CPU use and waits for them to appear.
- The "Classic" EQ preset is not included: sending it turned the headphones off on this model.

## Build and run

Only needed if you want to compile it yourself. Requires Rust on Windows with the MSVC toolchain (the Windows SDK `rc.exe` embeds the icon; if it is missing, the build still works but the `.exe` has no icon).

```bash
cd qcy-control
cargo build --release
```

The executable is `qcy-control/target/release/qcy-control.exe`. Release builds open no console window.

```bash
qcy-control.exe              # open the window
qcy-control.exe --minimized  # start in the tray only
qcy-control.exe --eq         # open straight to the EQ editor
```

Set `QCY_NO_BLE=1` to try the interface without connecting to Bluetooth.

## Troubleshooting

Connection and apply timings are written to `%APPDATA%\QCYControl\ble.log` (only slow or failed steps, trimmed when it gets big). Delete the file any time; the app creates it again.

## For developers

<details>
<summary>Technical notes and project layout</summary>

- **Protocol**: JieLi RCSP over BLE, service `0xA002`, write characteristic `00000001-…`, notify characteristic `00000002-…`. Frame: `FE DC BA | flag | opcode | length (2 bytes, big endian) | sn | params | EF`. Device matched by QCY company ID `0x521C` in manufacturer data.
- **Scanning**: event-driven (`CentralEvent`) in 5 s windows with 5 s pauses, no polling, to keep CPU low and still connect in ~1–3 s.
- **Tray**: its own thread with a Win32 message pump, because `eframe` does not run `update` while the window is hidden.
- **Stack**: Rust edition 2024, `eframe`/`egui`, `btleplug`, `tray-icon`, `windows`, `winreg`.

| Path | Purpose |
| --- | --- |
| `qcy-control/src/main.rs` | egui window, UI widgets, tray thread and app state |
| `qcy-control/src/ble.rs` | BLE engine: scanning, connection, commands, apply saved config, reconnect loop |
| `qcy-control/src/proto.rs` | RCSP frames, attributes, LTV parsing and EQ curves |
| `qcy-control/src/config.rs` | Saved config and Windows startup registry entry |
| `qcy-control/src/i18n.rs` | Spanish/English texts and Windows language detection |
| `qcy-control/src/icon.rs` | Battery tray icon and `--icon-preview` |
| `qcy-control/src/native.rs`, `winpos.rs` | Win32 window helpers and default position |
| `qcy-control/src/power.rs` | Hidden Win32 window that detects Windows shutdown/logoff |
| `qcy-control/vendor/eframe` | `eframe` 0.31.1 with a local backport of the hidden-window CPU spin fix (emilk/egui#8398) |
| `qcy-control/src/volume.rs` | Windows master volume via WASAPI |
| `qcy-control/build.rs`, `icon.ico` | App icon and embedding via `rc.exe` |
| `tools/make_icon.py` | Dependency-free generator for `icon.ico` |
| `tools/*.py`, `tools/*.ps1`, `qcy_proto.py` | Development probes and window/tray helper scripts |

</details>
