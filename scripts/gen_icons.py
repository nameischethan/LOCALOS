#!/usr/bin/env python3
"""Generate placeholder LOCAL OS app icons using only the Python standard library.

Writes src-tauri/icons/{32x32,128x128,128x128@2x,icon}.png, icon.ico, icon.icns.
Replace with real artwork any time:  npm run tauri icon path/to/logo.png
"""
import math
import os
import struct
import sys
import zlib

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src-tauri", "icons")


def render(size: int) -> bytes:
    """Rounded dark square with a soft indigo ring and a centre dot, 4x4 supersampled."""
    ss = 4
    rows = []
    r_corner = size * 0.22
    cx = cy = size / 2
    for y in range(size):
        row = bytearray([0])  # PNG filter type 0
        for x in range(size):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sy in range(ss):
                for sx in range(ss):
                    px = x + (sx + 0.5) / ss
                    py = y + (sy + 0.5) / ss
                    # rounded-rect signed distance
                    dx = abs(px - cx) - (size / 2 - r_corner)
                    dy = abs(py - cy) - (size / 2 - r_corner)
                    outside = math.hypot(max(dx, 0), max(dy, 0)) + min(max(dx, dy), 0) - r_corner
                    if outside > 0:
                        continue
                    t = py / size
                    r, g, b = 24 + 10 * t, 26 + 8 * t, 34 + 14 * t  # charcoal gradient
                    d = math.hypot(px - cx, py - cy) / size
                    if 0.255 <= d <= 0.315:  # ring
                        r, g, b = 129, 140, 248
                    elif d <= 0.085:  # centre dot
                        r, g, b = 199, 210, 254
                    acc[0] += r
                    acc[1] += g
                    acc[2] += b
                    acc[3] += 255
            n = ss * ss
            a = acc[3] / n
            if acc[3] == 0:
                row += bytes([0, 0, 0, 0])
            else:
                row += bytes([int(acc[0] / (acc[3] / 255)), int(acc[1] / (acc[3] / 255)), int(acc[2] / (acc[3] / 255)), int(a)])
        rows.append(bytes(row))
    return png(size, size, b"".join(rows))


def png(w: int, h: int, raw: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico(images: dict) -> bytes:
    """ICO container holding PNG-compressed images (Windows Vista+)."""
    sizes = sorted(images)
    header = struct.pack("<HHH", 0, 1, len(sizes))
    offset = 6 + 16 * len(sizes)
    entries, blobs = b"", b""
    for s in sizes:
        data = images[s]
        entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
        blobs += data
        offset += len(data)
    return header + entries + blobs


def icns(images: dict) -> bytes:
    kinds = {128: b"ic07", 256: b"ic08", 512: b"ic09"}
    body = b""
    for s, tag in kinds.items():
        if s in images:
            body += tag + struct.pack(">I", 8 + len(images[s])) + images[s]
    return b"icns" + struct.pack(">I", 8 + len(body)) + body


def main() -> int:
    os.makedirs(OUT, exist_ok=True)
    imgs = {s: render(s) for s in (32, 128, 256, 512)}
    files = {
        "32x32.png": imgs[32],
        "128x128.png": imgs[128],
        "128x128@2x.png": imgs[256],
        "icon.png": imgs[512],
        "icon.ico": ico({32: imgs[32], 128: imgs[128], 256: imgs[256]}),
        "icon.icns": icns({128: imgs[128], 256: imgs[256], 512: imgs[512]}),
    }
    for name, data in files.items():
        with open(os.path.join(OUT, name), "wb") as f:
            f.write(data)
        print(f"wrote {name} ({len(data)} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
