"""Protocolo RCSP de JieLi, el que usan los auriculares QCY con chip JieLi.

Servicio BLE 0xA002: se escribe en 00000001 y llegan avisos por 00000002.
Frame: FE DC BA | flag | opcode | largo (2 bytes, alto primero) | sn | params | EF
"""
from __future__ import annotations

import asyncio
import time

QCY_COMPANY_ID = 0x521C
SERVICE_RCSP = "0000a002-0000-1000-8000-00805f9b34fb"
CHAR_WRITE = "00000001-0000-1000-8000-00805f9b34fb"
CHAR_NOTIFY = "00000002-0000-1000-8000-00805f9b34fb"

HEADER = bytes([0xFE, 0xDC, 0xBA])
FOOTER = 0xEF

OP_HANDSHAKE = 0x0B
OP_SET_ADV = 0xC0
OP_GET_ADV = 0xC1

ATTR_BATTERY = 0
ATTR_NAME = 1
ATTR_WORK_MODE = 5
ATTR_BALANCE = 12

WORK_MODE_GAME = 0x02
WORK_MODE_NORMAL = 0x01

ADV_NAMES = {0: "bateria", 1: "nombre", 5: "work mode", 8: "deteccion oido", 10: "sleep mode", 12: "balance"}


class Frame:
    """Un frame RCSP completo."""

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
    """Cliente RCSP. Un frame puede venir en varios avisos, o dos en uno."""

    def __init__(self, client):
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
            self.frames.append(Frame(bytes(self.buf[:total])))
            del self.buf[:total]

    async def send(self, op: int, params: bytes, wait: float = 2.0) -> Frame | None:
        self.sn = (self.sn + 1) & 0xFF
        body = bytes([self.sn]) + params
        packet = (
            HEADER
            + bytes([0xC0, op, (len(body) >> 8) & 0xFF, len(body) & 0xFF])
            + body
            + bytes([FOOTER])
        )
        await self.client.write_gatt_char(CHAR_WRITE, packet, response=False)
        deadline = time.monotonic() + wait
        while time.monotonic() < deadline:
            for frame in self.frames:
                if not frame.is_command and frame.op == op and frame.sn == self.sn:
                    return frame
            await asyncio.sleep(0.1)
        return None

    async def read_attrs(self, mask: int = 0xFFFFFFFF) -> dict[int, bytes]:
        frame = await self.send(OP_GET_ADV, mask.to_bytes(4, "big"), wait=3.0)
        if frame is None or frame.status != 0:
            return {}
        return dict(parse_ltv(frame.params))

    async def set_work_mode(self, value: int) -> bool:
        """value: 0x02 game mode, 0x01 normal."""
        frame = await self.send(OP_SET_ADV, bytes([0x02, ATTR_WORK_MODE, value]), wait=2.0)
        return frame is not None and frame.status == 0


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
    """Texto corto del anuncio: modelo y bateria."""
    vendor = (data[0] << 8 | data[1]) if len(data) >= 2 else 0
    bits = []
    if len(data) >= 8:
        for label, value in (("L", data[5]), ("R", data[6]), ("case", data[7])):
            pct = value & 0x7F
            if 0 < pct <= 100:
                bits.append(f"{label}={pct}%{'+' if value & 0x80 else ''}")
    return f"vendorId=0x{vendor:04X} {' '.join(bits)}".strip()


def work_mode_battery(attrs: dict[int, bytes]) -> tuple[int | None, int | None]:
    work_mode = attrs.get(ATTR_WORK_MODE)
    battery = attrs.get(ATTR_BATTERY)
    return (
        work_mode[0] if work_mode else None,
        battery[0] if battery and battery[0] <= 100 else None,
    )


async def apply_work_mode(address: str, desired: int) -> dict:
    """Conecta, manda el modo y suelta el link. Devuelve el estado leido."""
    from bleak import BleakClient

    result = {"address": address, "work_mode": None, "battery": None, "wrote": False}
    async with BleakClient(address, timeout=20) as client:
        link = Link(client)
        await client.start_notify(CHAR_NOTIFY, link.on_notify)
        await link.send(OP_HANDSHAKE, bytes([0x00, 0x00]), wait=2.0)
        work_mode, battery = work_mode_battery(await link.read_attrs())
        if work_mode != desired:
            if not await link.set_work_mode(desired):
                raise RuntimeError("el auricular no acepto el comando")
            work_mode, battery = work_mode_battery(await link.read_attrs())
            result["wrote"] = True
        result["work_mode"] = work_mode
        result["battery"] = battery
    return result
