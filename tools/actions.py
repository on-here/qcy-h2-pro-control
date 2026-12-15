"""Pruebas de escritura en el QCY H2 Pro: balance y apagado.

Uso:
  python tools/actions.py read
  python tools/actions.py balance 30
  python tools/actions.py poweroff
"""
import asyncio
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import qcy_proto as proto  # noqa: E402
from bleak import BleakClient, BleakScanner  # noqa: E402

ATTR_BALANCE = 12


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
    action = sys.argv[1] if len(sys.argv) > 1 else "read"
    args = sys.argv[2:]
    address = await find()
    if not address:
        print("no encontre el anuncio del QCY")
        return 1
    async with BleakClient(address, timeout=20) as client:
        link = proto.Link(client)
        await client.start_notify(proto.CHAR_NOTIFY, link.on_notify)
        await link.send(proto.OP_HANDSHAKE, bytes([0x00, 0x00]))
        attrs = await link.read_attrs(0xFFFFFFFF)
        if action == "read":
            for kind, value in sorted(attrs.items()):
                print(f"  attr {kind:>2} = {value.hex(' ')}")
            return 0
        if action == "balance":
            value = int(args[0]) if args else 50
            print(f"balance {value} por SET_ADV_INFO")
            frame = await link.send(proto.OP_SET_ADV, bytes([0x02, ATTR_BALANCE, value & 0xFF]))
            print(f"  respuesta: {frame}")
            await asyncio.sleep(0.5)
            attrs = await link.read_attrs(1 << ATTR_BALANCE)
            print(f"  leido: {[(k, v.hex(' ')) for k, v in attrs.items()]}")
            return 0
        if action == "poweroff":
            params = bytes([0x14, 0x04, 0x00, 0x00, 0x00, 0x00])
            print("apagando con item 0x14 (0 minutos)")
            frame = await link.send(proto.OP_CUSTOM, params)
            print(f"  respuesta: {frame}")
            return 0
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
