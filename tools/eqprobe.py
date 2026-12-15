"""Busca el EQ del H2 Pro por todos los canales conocidos. Solo lee."""
import asyncio
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import qcy_proto as proto  # noqa: E402
from bleak import BleakClient, BleakScanner  # noqa: E402

OP_GET_SYS = 0x07
OP_CUSTOM = 0xFF
OP_SET_SYS = 0x08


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


async def main() -> int:
    address = await find()
    if not address:
        print("no encontre el anuncio del QCY")
        return 1
    async with BleakClient(address, timeout=20) as client:
        link = proto.Link(client)
        await client.start_notify(proto.CHAR_NOTIFY, link.on_notify)
        await link.send(proto.OP_HANDSHAKE, bytes([0x00, 0x00]))
        print("== items custom (FE 01 xx) ==")
        for item in (0x22, 0x20, 0x21, 0x2E, 0x27, 0x45, 0x17, 0x09, 0x06):
            frame = await link.send(OP_CUSTOM, bytes([0xFE, 0x01, item]), wait=2.0)
            params = frame.params.hex(" ") if frame and frame.params else "(vacio)"
            print(f"  item 0x{item:02X}: status={frame.status if frame else '?'} params={params}")
        print("== info del sistema (07) ==")
        for function, mask in ((0xFF, 0xFFFFFFFF), (0x00, 0xFFFFFFFF), (0xFF, 0x10), (0x00, 0x10)):
            params = bytes([function]) + mask.to_bytes(4, "big")
            frame = await link.send(OP_GET_SYS, params, wait=2.5)
            body = frame.params.hex(" ") if frame and frame.params else "(vacio)"
            print(f"  funcion=0x{function:02X} mask=0x{mask:08X}: status={frame.status if frame else '?'} params={body}")
        print("== escritura del EQ (08, funcion FF, atributo 4) ==")
        for label, kind, gains in (
            ("+3 dB en todas", 0xFF, [3] * 10),
            ("plana", 0xFF, [0] * 10),
        ):
            data = bytes([kind] + [g & 0xFF for g in gains])
            params = bytes([0xFF, len(data) + 1, 0x04]) + data
            frame = await link.send(OP_SET_SYS, params, wait=2.5)
            print(f"  {label}: status={frame.status if frame else '?'}")
            await asyncio.sleep(0.4)
            check = await link.send(OP_GET_SYS, bytes([0xFF]) + (0xFFFFFFFF).to_bytes(4, "big"), wait=2.5)
            if check and check.params:
                for kind_value, value in proto.parse_ltv(check.params[1:]):
                    if kind_value == 0x04:
                        print(f"    leido attr 4 = {value.hex(' ')}")

        print("== atributos ==")
        attrs = await link.read_attrs(0xFFFFFFFF)
        for kind, value in sorted(attrs.items()):
            if kind != 2:
                print(f"  attr {kind:>2} = {value.hex(' ')}")
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
