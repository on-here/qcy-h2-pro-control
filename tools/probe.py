"""Sonda RCSP para QCY H2 Pro (chip JieLi, servicio 0xA002).

Responde tres preguntas antes de escribir una app:
  1. Con el audio de Windows conectado, se puede abrir el canal BLE de control?
  2. El game mode queda guardado en el auricular tras apagarlo y encenderlo?
  3. El comando de escritura funciona (SET_ADV_INFO, atributo 5)?

Uso:
  python tools/probe.py                  # escanea, conecta y lee todo
  python tools/probe.py --adv-only       # solo escucha anuncios BLE
  python tools/probe.py --game on        # ademas escribe game mode = 2 (encendido)
  python tools/probe.py --game off       # escribe game mode = 1 (normal)

Solo lee, salvo que se pase --game.
"""
import argparse
import asyncio
import sys
import time

from bleak import BleakClient, BleakScanner

QCY_COMPANY_ID = 0x521C
SERVICE_RCSP = "0000a002-0000-1000-8000-00805f9b34fb"
CHAR_WRITE = "00000001-0000-1000-8000-00805f9b34fb"
CHAR_NOTIFY = "00000002-0000-1000-8000-00805f9b34fb"

HEADER = bytes([0xFE, 0xDC, 0xBA])
FOOTER = 0xEF

OP_HANDSHAKE = 0x0B
OP_SET_ADV = 0xC0
OP_GET_ADV = 0xC1

ADV_NAMES = {0: "bateria", 5: "work mode", 8: "deteccion oido", 10: "sleep mode", 12: "balance"}


class Frame:
    """Un frame RCSP ya completo."""

    def __init__(self, raw: bytes):
        self.raw = raw
        self.is_command = bool(raw[3] & 0x80)
        self.op = raw[4]
        length = (raw[5] << 8) | raw[6]
        end = 7 + length
        if self.is_command:
            self.status = None
            self.sn = raw[7]
            self.params = raw[8:end]
        else:
            self.status = raw[7]
            self.sn = raw[8]
            self.params = raw[9:end]

    def __str__(self) -> str:
        kind = "cmd" if self.is_command else f"resp status={self.status}"
        return f"op=0x{self.op:02X} {kind} sn={self.sn} params={self.params.hex(' ')}"


class Link:
    """Cliente RCSP con buffer de frames (un frame puede venir en varios notify)."""

    def __init__(self, client: BleakClient):
        self.client = client
        self.buf = bytearray()
        self.frames: list[Frame] = []
        self.sn = 0

    def on_notify(self, _char, data: bytearray) -> None:
        self.buf.extend(data)
        while True:
            idx = self.buf.find(HEADER)
            if idx < 0:
                if len(self.buf) > 4096:
                    self.buf.clear()
                return
            del self.buf[:idx]
            if len(self.buf) < 8:
                return
            length = (self.buf[5] << 8) | self.buf[6]
            total = 7 + length + 1
            if len(self.buf) < total:
                return
            if self.buf[total - 1] != FOOTER:
                del self.buf[:1]
                continue
            frame = Frame(bytes(self.buf[:total]))
            del self.buf[:total]
            self.frames.append(frame)
            print(f"  <- {frame}")

    async def send(self, op: int, params: bytes, wait: float = 2.0) -> Frame | None:
        self.sn = (self.sn + 1) & 0xFF
        body = bytes([self.sn]) + params
        packet = (
            HEADER
            + bytes([0xC0, op, (len(body) >> 8) & 0xFF, len(body) & 0xFF])
            + body
            + bytes([FOOTER])
        )
        print(f"  -> op=0x{op:02X} sn={self.sn} {params.hex(' ')}")
        await self.client.write_gatt_char(CHAR_WRITE, packet, response=False)
        deadline = time.monotonic() + wait
        while time.monotonic() < deadline:
            for f in self.frames:
                if not f.is_command and f.op == op and f.sn == self.sn:
                    return f
            await asyncio.sleep(0.1)
        return None


def parse_ltv(data: bytes) -> list[tuple[int, bytes]]:
    out = []
    while data:
        size = data[0]
        if size < 1 or size + 1 > len(data):
            break
        out.append((data[1], data[2 : size + 1]))
        data = data[size + 1 :]
    return out


def describe_adv(data: bytes) -> str:
    vendor = (data[0] << 8 | data[1]) if len(data) >= 2 else 0
    bits = []
    if len(data) >= 8:
        for label, value in (("L", data[5]), ("R", data[6]), ("case", data[7])):
            pct = value & 0x7F
            if 0 < pct <= 100:
                bits.append(f"{label}={pct}%{'+' if value & 0x80 else ''}")
    return f"vendorId=0x{vendor:04X} {' '.join(bits)}".strip()


async def scan(seconds: float, show_all: bool = False, stop_early: bool = False) -> list:
    found: dict[str, tuple[str, str, bytes]] = {}
    seen: dict[str, str] = {}
    hit = asyncio.Event()

    def cb(dev, adv):
        name = adv.local_name or dev.name or ""
        mfr = adv.manufacturer_data or {}
        ids = ",".join(f"0x{c:04X}" for c in mfr) or "-"
        seen[dev.address] = f"{name!r} rssi={adv.rssi} companyIds={ids}"
        if QCY_COMPANY_ID in mfr:
            found[dev.address] = ("QCY", name, mfr[QCY_COMPANY_ID])
            hit.set()
        elif name.upper().startswith(("QCY", "H2")):
            found[dev.address] = ("nombre", name, b"")

    async with BleakScanner(detection_callback=cb):
        if stop_early:
            try:
                await asyncio.wait_for(hit.wait(), seconds)
            except (asyncio.TimeoutError, TimeoutError):
                pass
        else:
            await asyncio.sleep(seconds)
    if show_all:
        print(f"  dispositivos BLE vistos: {len(seen)}")
        for addr, text in sorted(seen.items()):
            print(f"    {addr}  {text}")
    return [(a, k, n, d) for a, (k, n, d) in found.items()]  # type: ignore[misc]


def self_test() -> int:
    """Comprueba el parser con frames armados a mano."""
    fails = []

    def check(name, got, want):
        if got != want:
            fails.append(f"{name}: esperaba {want!r}, vista {got!r}")

    # Comando GET_ADV_INFO mask 0x000000FF, sn 1.
    cmd = bytes.fromhex("FEDCBAC0C10005010 00000FFEF".replace(" ", ""))
    f = Frame(cmd)
    check("cmd.is_command", f.is_command, True)
    check("cmd.op", f.op, 0xC1)
    check("cmd.sn", f.sn, 1)
    check("cmd.params", f.params, bytes.fromhex("000000FF"))
    check("cmd.status", f.status, None)

    # Respuesta: status 0, sn 1, atributo 5 = 0x02 (game mode).
    resp = bytes.fromhex("FEDCBA00C100050001020502" + "EF")
    f = Frame(resp)
    check("resp.is_command", f.is_command, False)
    check("resp.op", f.op, 0xC1)
    check("resp.status", f.status, 0)
    check("resp.sn", f.sn, 1)
    check("resp.params", f.params, bytes.fromhex("020502"))
    check("resp.ltv", parse_ltv(f.params), [(5, b"\x02")])

    # Respuesta de bateria: atributo 0 = 64 64 00.
    bat = Frame(bytes.fromhex("FEDCBA00C10007 0001 04 00 646400 EF".replace(" ", "")))
    check("bat.ltv", parse_ltv(bat.params), [(0, bytes.fromhex("646400"))])

    # Un frame partido en trozos de 3 bytes, y dos frames en un solo notify.
    link = Link(None)  # type: ignore[arg-type]
    for i in range(0, len(resp), 3):
        link.on_notify(None, bytearray(resp[i : i + 3]))
    check("trozos.frames", len(link.frames), 1)
    check("trozos.sn", link.frames[0].sn if link.frames else None, 1)

    link2 = Link(None)  # type: ignore[arg-type]
    link2.on_notify(None, bytearray(resp + cmd))
    check("dos.frames", len(link2.frames), 2)
    check("dos.nombres", [x.is_command for x in link2.frames], [False, True])

    # Basura antes del header y basura sin header.
    link3 = Link(None)  # type: ignore[arg-type]
    link3.on_notify(None, bytearray(b"\x01\x02\x03" + resp))
    check("basura.frames", len(link3.frames), 1)
    link3.on_notify(None, bytearray(b"\xAA\xBB"))
    check("basura.buf", len(link3.buf), 2)

    # Atributos agregados: bateria + work mode en una respuesta.
    multi = Frame(bytes.fromhex("FEDCBA00C1000A 0001 0400646400 020502 EF".replace(" ", "")))
    check(
        "multi.ltv",
        parse_ltv(multi.params),
        [(0, bytes.fromhex("646400")), (5, b"\x02")],
    )

    for msg in fails:
        print(f"  FALLA {msg}")
    if fails:
        return 1
    print("  parser OK: comandos, respuestas, LTV, frames partidos y juntos")
    return 0


async def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true", help="probar el parser sin hardware")
    ap.add_argument("--adv-only", action="store_true", help="solo escuchar anuncios")
    ap.add_argument("--game", choices=["on", "off"], help="escribir game mode")
    ap.add_argument("--seconds", type=float, default=12.0, help="duracion del escaneo")
    ap.add_argument("--all", action="store_true", help="listar todos los dispositivos BLE vistos")
    ap.add_argument("--addr", help="conectar a esta direccion sin escanear")
    args = ap.parse_args()

    if args.self_test:
        print("== Autotest del parser ==")
        return self_test()

    addr = args.addr

    print(f"== 1. Escaneo BLE ({args.seconds:.0f} s) ==")
    devices = await scan(args.seconds, args.all, stop_early=True) if not addr else []
    if not addr and not devices:
        print("No se encontro ningun anuncio de QCY.")
        print("Revisa: auricular encendido, cerca del PC, y Bluetooth del PC activo.")
        return 1
    for a, kind, name, data in devices:
        extra = describe_adv(data) if data else ""
        print(f"  {a}  {name!r} [{kind}] {extra}")

    if args.adv_only:
        print("\nSolo escucha: no se conecto nada.")
        return 0

    addr = addr or devices[0][0]
    print(f"\n== 2. Conectando a {addr} (audio de Windows puede estar activo) ==")
    try:
        async with BleakClient(addr, timeout=25) as client:
            print(f"conectado={client.is_connected}")
            services = {s.uuid.lower(): s for s in client.services}
            if SERVICE_RCSP not in services:
                print("No hay servicio 0xA002. Servicios vistos:")
                for s in services:
                    print(f"  {s}")
                return 3

            link = Link(client)
            await client.start_notify(CHAR_NOTIFY, link.on_notify)

            print("\n== 3. Handshake ==")
            await link.send(OP_HANDSHAKE, bytes([0x00, 0x00]), wait=2.0)

            print("\n== 4. GET_ADV_INFO (todo) ==")
            resp = await link.send(OP_GET_ADV, bytes([0x00, 0x00, 0x00, 0xFF]), wait=3.0)
            if resp is None:
                print("  sin respuesta a C1")
            for attr, value in parse_ltv(resp.params) if resp and resp.params else []:
                name = ADV_NAMES.get(attr, "")
                if attr == 5 and len(value) >= 1:
                    state = "game mode ON" if value[0] == 2 else "normal"
                    print(f"  atributo 5 work mode = {value.hex(' ')} -> {state}")
                else:
                    print(f"  atributo {attr} {name} = {value.hex(' ')}")

            if args.game:
                value = 0x02 if args.game == "on" else 0x01
                print(f"\n== 5. SET_ADV_INFO work mode = 0x{value:02X} ({args.game}) ==")
                await link.send(OP_SET_ADV, bytes([0x02, 0x05, value]), wait=2.0)
                await asyncio.sleep(0.5)
                print("\n== 6. Releyendo ==")
                resp = await link.send(OP_GET_ADV, bytes([0x00, 0x00, 0x00, 0xFF]), wait=3.0)
                for attr, value in parse_ltv(resp.params) if resp and resp.params else []:
                    if attr == 5:
                        state = "game mode ON" if value[0] == 2 else "normal"
                        print(f"  atributo 5 work mode = {value.hex(' ')} -> {state}")
    except Exception as exc:  # noqa: BLE001
        print(f"ERROR: {type(exc).__name__}: {exc}")
        return 4
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
