# QCY Control

App nativa de Windows en Rust para controlar el auricular QCY H2 Pro por Bluetooth LE (protocolo RCSP de JieLi).

Vive en la bandeja del sistema con una ventana chica oscura estilo celular.

## Funciones

- **Game mode**: activar o desactivar (atributo 5).
- **Bass mode**: curva tipo 7 del auricular, la misma que la app oficial llama "New".
- **Volumen**: controla el volumen de Windows (WASAPI).
- **Balance**: atributo 12.
- **Equalizer**: EQ nativo con Stock (plano), presets Default, Pop, Bass, Rock y Soft, y una curva Custom editable de 10 bandas (31 Hz a 16 kHz).
- **Apagar auricular**.
- **Iniciar con Windows**: casilla en la ventana y en el menu de clic derecho de la bandeja.
- **Icono de bandeja**: bateria con el porcentaje adentro; blanco arriba de 50 %, naranja hasta 50 %, rojo hasta 30 %; rojo lleno sin datos.

Cada funcion tiene su casilla para aplicarse sola al conectar. Todo se guarda en `%APPDATA%\QCYControl\config.json`.

## Compilar

Requiere Rust (edicion 2024).

```bash
cd qcy-control
cargo build --release
```

El ejecutable queda en `qcy-control/target/release/qcy-control.exe`. El release no abre ventana de consola.

## Ejecutar

```bash
qcy-control.exe              # abre la ventana
qcy-control.exe --minimized  # arranca solo en la bandeja
qcy-control --eq             # abre directo en el editor del EQ
```

Clic izquierdo en el icono de bandeja muestra u oculta la ventana. Clic derecho abre el menu (Abrir, Iniciar con Windows, Salir).

Variables de entorno utiles para pruebas: `QCY_NO_BLE=1` desactiva el Bluetooth.

## Estructura

- `qcy-control/src/main.rs`: ventana, interfaz y bandeja.
- `qcy-control/src/ble.rs`: motor Bluetooth (escaneo, conexion, comandos).
- `qcy-control/src/proto.rs`: protocolo RCSP y curvas del EQ.
- `qcy-control/src/config.rs`: configuracion guardada e inicio con Windows.
- `qcy-control/src/icon.rs`: icono de bateria de la bandeja.
- `qcy-control/src/native.rs`, `winpos.rs`, `volume.rs`: ventana Win32, posicion y volumen WASAPI.
- `tools/`, `qcy_proto.py`: scripts de diagnostico usados durante el desarrollo.
