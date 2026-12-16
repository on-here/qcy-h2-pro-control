"""Genera qcy-control/icon.ico (bateria naranja con rayo sobre fondo oscuro).

Sin dependencias: dibuja con supermuestreo y escribe ICO con BMP (16..64) y PNG (256).
Uso: python tools/make_icon.py
"""
import math
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "qcy-control" / "icon.ico"

BG = (18, 20, 26)
ORANGE = (255, 159, 28)
EDGE = (40, 42, 52)

# Rayo dentro de la bateria (coordenadas normalizadas 0..1 sobre todo el lienzo).
BOLT = [
    (0.555, 0.225),
    (0.365, 0.545),
    (0.485, 0.545),
    (0.445, 0.780),
    (0.635, 0.460),
    (0.515, 0.460),
]


def in_round_rect(x, y, x0, y0, x1, y1, r):
    if x < x0 or x > x1 or y < y0 or y > y1:
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    dx = x - cx
    dy = y - cy
    return dx * dx + dy * dy <= r * r


def in_poly(x, y, pts):
    inside = False
    n = len(pts)
    j = n - 1
    for i in range(n):
        xi, yi = pts[i]
        xj, yj = pts[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside


def sample(u, v):
    """Color RGBA para el punto normalizado (u, v) en 0..1."""
    # Fondo: cuadrado redondeado oscuro con borde sutil.
    if not in_round_rect(u, v, 0.03, 0.03, 0.97, 0.97, 0.20):
        return (0, 0, 0, 0)
    color = BG
    if not in_round_rect(u, v, 0.075, 0.075, 0.925, 0.925, 0.165):
        return (*EDGE, 255)
    # Cuerpo de la bateria y su terminal.
    body = in_round_rect(u, v, 0.17, 0.32, 0.78, 0.68, 0.10)
    nub = in_round_rect(u, v, 0.78, 0.415, 0.86, 0.585, 0.045)
    if body or nub:
        color = ORANGE
        if body and in_poly(u, v, BOLT):
            color = BG
    return (*color, 255)


def render(size, ss=4):
    n = size * ss
    acc = [0.0] * (size * size * 4)
    for py in range(n):
        v = (py + 0.5) / n
        for px in range(n):
            u = (px + 0.5) / n
            r, g, b, a = sample(u, v)
            if a == 0:
                continue
            fx = (px * size) // n
            fy = (py * size) // n
            i = (fy * size + fx) * 4
            acc[i] += r * a
            acc[i + 1] += g * a
            acc[i + 2] += b * a
            acc[i + 3] += a
    k = ss * ss
    out = bytearray(size * size * 4)
    for i in range(0, len(acc), 4):
        a_sum = acc[i + 3]
        if a_sum <= 0:
            continue
        a = a_sum / k
        out[i] = int(round(acc[i] / a_sum))
        out[i + 1] = int(round(acc[i + 1] / a_sum))
        out[i + 2] = int(round(acc[i + 2] / a_sum))
        out[i + 3] = int(round(a))
    return bytes(out)  # RGBA top-down


def bmp_entry(size, rgba):
    # BITMAPINFOHEADER + pixeles BGRA bottom-up + mascara AND.
    mask_row = ((size + 31) // 32) * 4
    header = struct.pack(
        "<IIIHHIIIIII",
        40, size, size * 2, 1, 32, 0, size * size * 4 + mask_row * size, 0, 0, 0, 0,
    )
    pixels = bytearray()
    for y in range(size - 1, -1, -1):
        row = rgba[y * size * 4 : (y + 1) * size * 4]
        for x in range(size):
            r, g, b, a = row[x * 4 : x * 4 + 4]
            pixels += bytes((b, g, r, a))
    mask = bytes(mask_row * size)
    return header + bytes(pixels) + mask


def png_entry(size, rgba):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    raw = bytearray()
    for y in range(size):
        raw.append(0)
        raw += rgba[y * size * 4 : (y + 1) * size * 4]
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def main():
    sizes = [16, 24, 32, 48, 64, 128, 256]
    images = []
    for size in sizes:
        rgba = render(size, ss=4 if size <= 64 else 2)
        data = png_entry(size, rgba) if size >= 128 else bmp_entry(size, rgba)
        images.append((size, data))
    entries = []
    offset = 6 + 16 * len(images)
    for size, data in images:
        dim = 0 if size >= 256 else size
        entries.append(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    OUT.write_bytes(struct.pack("<HHH", 0, 1, len(images)) + b"".join(entries) + b"".join(d for _, d in images))
    print(f"escrito {OUT} ({OUT.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
