"""Que funciones tiene el H2 Pro. Solo lee: no escribe nada en el auricular.

Prueba los canales que usa la app de QCY en los modelos JieLi viejos:
  - atributos de anuncio (0xA002, opcode C1)
  - info del sistema (opcode 07) con la funcion publica FF, mascara de atributos
  - info del dispositivo (opcode 03): version de firmware
"""
import asyncio
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import qcy_proto as proto  # noqa: E402
from bleak import BleakClient, BleakScanner  # noqa: E402

OP_GET_TARGET = 0x03
OP_GET_SYS = 0x07
OP_CUSTOM = 0xFF

EQ_FREQS = [0x0037, 0x00DC, 0x01F4, 0x03E8, 0x0708, 0x0AF0, 0x1194, 0x1D4C, 0x2710, 0x55F0]
EQ_LABELS = ["55", "220", "500", "1k", "1.8k", "2.8k", "4.5k", "7.5k", "10k", "22k"+"k"]
SYS_FUNCTION_PUBLIC = 0xFF


async def find(timeout: float = 40) -> str | None:
    hit = asyncio.get_running_loop().create_future()

    def cb(device, adv):
        data = (adv.manufacturer_data or {}).get(proto.QCY_COMPANY_ID)
        name = adv.local_name or device.name or ""
        if data and "QCY" in name.upper() and not hit.done():
            hit.set_result(device.address)

    async with BleakScanner(detection_callback=cb):
        try:
            return await asyncio.wait_for(hit, timeout)
        except asyncio.TimeoutError:
            return None


def ltv_list(data: bytes) -> list[tuple[int, bytes]]:
    return proto.parse_ltv(data)


def hexs(data: bytes) -> str:
    return data.hex(" ") if data else "(vacio)"


async def main() -> int:
    addr = await find()
    if not addr:
        print("no encontre el anuncio del QCY")
        return 1
    print(f"encontrado {addr}\n")

    try:
        async with BleakClient(addr, timeout=20) as client:
            link = proto.Link(client)
            await client.start_notify(proto.CHAR_NOTIFY, link.on_notify)
            await link.send(proto.OP_HANDSHAKE, bytes([0x00, 0x00]))
            print("handshake ok\n")

            print("== atributos de anuncio (C1 ff ff ff ff) ==")
            attrs = await link.read_attrs()
            for attr, value in sorted(attrs.items()):
                name = proto.ADV_NAMES.get(attr, "")
                print(f"  attr {attr:>3} {name:<14} {hexs(value)}")

            print("\n== GET_TARGET_INFO (03): version ==")
            frame = await link.send(OP_GET_TARGET, bytes([0x00, 0x00, 0x00, 0x20, 0x00]), wait=2.5)
            print(f"  {frame}")

            print("\n== GET_SYS_INFO (07) funcion FF, todos los atributos ==")
            frame = await link.send(
                OP_GET_SYS, bytes([SYS_FUNCTION_PUBLIC, 0xFF, 0xFF, 0xFF, 0xFF]), wait=3.0
            )
            if frame and frame.status == 0:
                for kind, value in ltv_list(frame.params):
                    print(f"  attr {kind:>2} ({len(value)} bytes) {hexs(value)}")
            else:
                print(f"  sin respuesta util: {frame}")

            print("\n== GET_SYS_INFO (07) atributo 4 (EQ) solo ==")
            frame = await link.send(
                OP_GET_SYS, bytes([SYS_FUNCTION_PUBLIC, 0x00, 0x00, 0x00, 0x10]), wait=3.0
            )
            if frame and frame.status == 0:
                for kind, value in ltv_list(frame.params):
                    print(f"  attr {kind:>2} ({len(value)} bytes) {hexs(value)}")
            else:
                print(f"  sin respuesta util: {frame}")

            print("\n== EQ nativo (custom FE 01 22) ==")
            frame = await link.send(OP_CUSTOM, bytes([0xFE, 0x01, 0x22]), wait=3.0)
            if frame and frame.status == 0 and len(frame.params) >= 2 and frame.params[0] == 0x22:
                data = frame.params[2 : 2 + frame.params[1]]
                print(f"  preset={data[0] if data else '?'} bytes={data.hex(' ')}")
                bands = {}
                for i in range((len(data) - 3) // 7):
                    b = data[3 + i * 7 : 10 + i * 7]
                    freq = int.from_bytes(b[0:2], "little")
                    gain = int.from_bytes(b[2:4], "little", signed=True)
                    ref = int.from_bytes(b[4:6], "little")
                    bands[freq] = (gain, ref, b[6])
                if bands:
                    for freq, label in zip(EQ_FREQS, EQ_LABELS):
                        if freq in bands:
                            gain, ref, q = bands[freq]
                            print(f"  {label:>5} Hz  gain={gain / 100:+.2f} dB  ref={ref} Q={q}")
                else:
                    print("  no pude decodificar bandas")
            else:
                print(f"  sin EQ por este canal: {frame}")

            for item, name in ((0x14, "apagado por tiempo"), (0x16, "balance"), (0x12, "luz"), (0x10, "sleep")):
                frame = await link.send(OP_CUSTOM, bytes([0xFE, 0x01, item]), wait=2.5)
                print(f"  item 0x{item:02X} {name:<20} {frame}")

            print("\n== GET_SYS_INFO (07) atributos 8, 10, 11, 12, 13 ==")
            mask = (1 << 8) | (1 << 10) | (1 << 11) | (1 << 12) | (1 << 13)
            frame = await link.send(
                OP_GET_SYS, bytes([SYS_FUNCTION_PUBLIC]) + mask.to_bytes(4, "big"), wait=3.0
            )
            if frame and frame.status == 0:
                for kind, value in ltv_list(frame.params):
                    print(f"  attr {kind:>2} ({len(value)} bytes) {hexs(value)}")
            else:
                print(f"  sin respuesta util: {frame}")
    except Exception as exc:  # noqa: BLE001
        print(f"ERROR: {type(exc).__name__}: {exc}")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
