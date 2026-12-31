[English version](README.md) · **Español**

# QCY Control

Una app chica para Windows que mantiene tus auriculares **QCY H2 Pro** configurados como te gustan — automáticamente, cada vez que se conectan.

![Ventana de QCY Control](docs/screenshot.png)

## Por qué existe esta app

La app de QCY solo corre en el celular, y los auriculares no siempre mantienen sus ajustes entre sesiones o entre dispositivos (por ejemplo, si también los usás con el celular). Así que cada vez que te sentás en la PC tenés que agarrar el celular, abrir la app de QCY y volver a configurar el game mode y el ecualizador.

Esta app resuelve eso para la PC:

- Configurás tus preferencias **una sola vez** en la app: game mode, ecualizador, bass, volumen.
- Cada vez que los auriculares se conectan a la PC, la app **las aplica sola** — sin celular, sin acordarte de nada.
- Vive en la bandeja del sistema, arranca con Windows si querés, y muestra la batería todo el tiempo.

La hice para mi propia necesidad con este modelo exacto. No reemplaza a la app oficial de QCY en el celular. Todo lo que cambia (game mode, bass, ecualizador, balance) es un ajuste del propio auricular; la app solo te deja controlar esos ajustes desde la PC.

> **Proyecto personal, sin mantenimiento activo.** La comparto por si le sirve a alguien más para adaptarla a otro modelo. No planeo actualizaciones regulares, solo arreglos para bugs graves. Podés hacer un fork cuando quieras.

## Qué te da

- **Ajustes que se mantienen**: elegís qué valores aplicar solos al conectar (cada uno tiene su casilla).
- **Game mode** on u off con un clic.
- **Bass mode** con la curva de graves del auricular (la que QCY llama "New").
- **Ecualizador** con presets (Stock, Default, Pop, Bass, Rock, Soft) y una curva Custom de 10 bandas editable. Es el **ecualizador integrado del auricular**: la curva se guarda y se procesa dentro del QCY H2 Pro, no en Windows ni en esta app. Es el mismo EQ que configurarías desde la app oficial del celular, afecta a todo el sonido de cualquier app, y la PC no necesita drivers de audio ni dispositivos virtuales.
- **Volumen** con una barra que mueve el volumen de Windows.
- **Balance**.
- **Apagar** los auriculares desde la PC.
- **Apagar al apagar la PC**: una casilla opcional manda apagar los auriculares automáticamente cuando Windows se apaga o reinicia (si están conectados en ese momento).
- **Batería en la bandeja**: el ícono muestra el porcentaje con dígitos grandes y cambia de color (blanco, naranja, rojo) a medida que baja, y se actualiza aunque la ventana esté cerrada.
- **Ventana chica oscura estilo celular** que no molesta; clic izquierdo en el ícono de bandeja la muestra u oculta, clic derecho abre el menú (siempre en inglés).
- **Idioma**: la interfaz sigue el idioma de Windows por defecto, y podés elegir Español o English abajo de todo en la ventana.
- **Arranca con Windows** y puede arrancar minimizada en la bandeja, sin ventana de consola.
- **Recuerda todo**: los ajustes se guardan en `%APPDATA%\QCYControl\config.json`.

## Bueno saber

- **Solo para el QCY H2 Pro.** Habla directo con este modelo por Bluetooth. Otros modelos de QCY u otras marcas probablemente no funcionen, y algunas opciones pueden comportarse distinto.
- **Solo para Windows.** Está hecho para Windows 10/11 y no hay planes de soportar Linux, macOS ni Android.
- **Proyecto personal, sin relación con QCY.** Usalo bajo tu cuenta y riesgo.
- **Sin mantenimiento activo.** No planeo actualizaciones ni soporte regulares; quizá reciba arreglos solo para bugs graves.
- Si los auriculares están apagados o lejos, la app queda inactiva en la bandeja casi sin usar CPU y espera a que aparezcan.
- El preset de EQ "Classic" no está incluido: al mandarlo, los auriculares se apagaban en este modelo.

## Compilar y correr

Solo hace falta si querés compilarla vos. Requiere Rust en Windows con el toolchain MSVC (el `rc.exe` del Windows SDK embebe el ícono; si falta, compila igual pero el `.exe` no tiene ícono).

```bash
cd qcy-control
cargo build --release
```

El ejecutable queda en `qcy-control/target/release/qcy-control.exe`. El release no abre ventana de consola.

```bash
qcy-control.exe              # abre la ventana
qcy-control.exe --minimized  # arranca solo en la bandeja
qcy-control.exe --eq         # abre directo en el editor del EQ
```

Con `QCY_NO_BLE=1` podés probar la interfaz sin conectar por Bluetooth.

## Problemas

Los tiempos de conexión y de aplicar ajustes se escriben en `%APPDATA%\QCYControl\ble.log` (solo pasos lentos o que fallan, se recorta cuando crece mucho). Podés borrar el archivo cuando quieras; la app lo vuelve a crear.

## Para desarrolladores

<details>
<summary>Notas técnicas y estructura del proyecto</summary>

- **Protocolo**: JieLi RCSP por BLE, servicio `0xA002`, característica de escritura `00000001-…`, de avisos `00000002-…`. Frame: `FE DC BA | flag | opcode | length (2 bytes, big endian) | sn | params | EF`. El dispositivo se reconoce por el company ID de QCY `0x521C` en los datos del fabricante.
- **Escaneo**: por eventos (`CentralEvent`), ventanas de 5 s con pausas de 5 s, sin sondeo, para mantener el CPU bajo y conectar igual en ~1–3 s.
- **Bandeja**: hilo propio con bomba de mensajes Win32, porque `eframe` no corre `update` con la ventana oculta.
- **Stack**: Rust edición 2024, `eframe`/`egui`, `btleplug`, `tray-icon`, `windows`, `winreg`.

| Ruta | Para qué |
| --- | --- |
| `qcy-control/src/main.rs` | ventana egui, controles, hilo de bandeja y estado de la app |
| `qcy-control/src/ble.rs` | motor BLE: escaneo, conexión, comandos, aplicar config guardada, reconexión |
| `qcy-control/src/proto.rs` | frames RCSP, atributos, LTV y curvas del EQ |
| `qcy-control/src/config.rs` | configuración guardada e inicio con Windows |
| `qcy-control/src/i18n.rs` | textos en español e inglés y detección del idioma de Windows |
| `qcy-control/src/icon.rs` | ícono de batería de la bandeja y `--icon-preview` |
| `qcy-control/src/native.rs`, `winpos.rs` | ventana Win32 y posición por defecto |
| `qcy-control/src/volume.rs` | volumen maestro de Windows por WASAPI |
| `qcy-control/build.rs`, `icon.ico` | ícono de la app embebido con `rc.exe` |
| `tools/make_icon.py` | generador de `icon.ico` sin dependencias |
| `tools/*.py`, `tools/*.ps1`, `qcy_proto.py` | sondas de desarrollo y scripts de ventana/bandeja |

</details>
