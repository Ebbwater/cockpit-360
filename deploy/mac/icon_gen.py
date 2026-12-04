#!/usr/bin/env python3
"""Generates rounded Ebbwater Driftmark icons (.rgba, .ico, and macOS .iconset PNGs) for Cockpit 360."""

import math
import os
import struct
import sys
import zlib


def encode_png(width: int, height: int, rgba: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack("!I", len(data)) + tag + data + struct.pack("!I", crc)

    raw_rows = bytearray()
    stride = width * 4
    for y in range(height):
        raw_rows.append(0)
        raw_rows.extend(rgba[y * stride : (y + 1) * stride])

    ihdr = struct.pack("!IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw_rows), 9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def write_ico(path: str, frames: list[tuple[int, bytes]]) -> None:
    """Writes a multi-size Windows .ico using PNG-encoded frames (Vista+)."""
    count = len(frames)
    header = struct.pack("<HHH", 0, 1, count)
    entries = bytearray()
    offset = 6 + 16 * count
    payload = bytearray()
    for sz, png_bytes in frames:
        dim = 0 if sz >= 256 else sz
        entries.extend(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(png_bytes), offset))
        offset += len(png_bytes)
        payload.extend(png_bytes)
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "wb") as f:
        f.write(header)
        f.write(entries)
        f.write(payload)


def blend(dst_r: float, dst_g: float, dst_b: float, dst_a: float, src_r: float, src_g: float, src_b: float, alpha: float):
    a = 0.0 if alpha <= 0.0 else (1.0 if alpha >= 1.0 else alpha)
    inv = 1.0 - a
    r = dst_r * inv + src_r * a
    g = dst_g * inv + src_g * a
    b = dst_b * inv + src_b * a
    na = dst_a if dst_a > a else a
    return r, g, b, na


def render_icon(size: int) -> bytes:
    buf = bytearray(size * size * 4)
    half = size * 0.44
    radius = size * 0.21
    hr = half - radius
    cx = (size - 1) * 0.5
    cy = (size - 1) * 0.5
    aa = max(1.0, size * 0.012)
    inv_aa = 1.0 / aa
    inv_aa_arc = 1.0 / (aa * 1.2)

    r_outer = size * 0.30
    half_w_outer = max(1.2, size * 0.042) * 0.5
    r_mid = size * 0.19
    half_w_mid = max(1.0, size * 0.036) * 0.5
    r_core = size * 0.068

    pi = math.pi
    two_pi = 2.0 * pi
    outer_center = -pi * 0.25
    outer_span = pi * 0.72
    mid_center = pi * 0.75
    mid_span = pi * 0.62
    max_h = max(1.0, float(size - 1))

    hypot = math.hypot
    atan2 = math.atan2
    rim_lo = -aa * 2.2
    rim_mid = aa * 0.9
    inv_rim = 1.0 / (aa * 1.4)

    for y in range(size):
        dy = y - cy
        ady = abs(dy)
        qy = ady - hr
        oy = qy if qy > 0.0 else 0.0
        grad = y / max_h
        base_r = 28.0 * (1.0 - grad) + 17.0 * grad
        base_g = 34.0 * (1.0 - grad) + 21.0 * grad
        base_b = 39.0 * (1.0 - grad) + 25.0 * grad
        row_off = y * size * 4

        for x in range(size):
            dx = x - cx
            qx = abs(dx) - hr
            ox = qx if qx > 0.0 else 0.0
            mq = qx if qx > qy else qy
            dist_rect = hypot(ox, oy) + (mq if mq < 0.0 else 0.0) - radius
            if dist_rect > aa:
                continue

            tile_alpha = (aa - dist_rect) * inv_aa
            if tile_alpha > 1.0:
                tile_alpha = 1.0

            r, g, b, a = base_r, base_g, base_b, tile_alpha

            if rim_lo <= dist_rect <= 0.0:
                rim = 1.0 - abs(dist_rect + rim_mid) * inv_rim
                if rim > 0.0:
                    r, g, b, a = blend(r, g, b, a, 59.0, 196.0, 182.0, rim * 0.32 * tile_alpha)

            rad = hypot(dx, dy)
            ang = atan2(dy, dx)

            if abs(rad - r_outer) - half_w_outer < aa:
                diff_outer = abs((ang - outer_center + pi) % two_pi - pi)
                if diff_outer <= outer_span:
                    d = abs(rad - r_outer) - half_w_outer
                    cov = (aa - d) * inv_aa_arc
                    r, g, b, a = blend(r, g, b, a, 59.0, 196.0, 182.0, cov * tile_alpha)

            if abs(rad - r_mid) - half_w_mid < aa:
                diff_mid = abs((ang - mid_center + pi) % two_pi - pi)
                if diff_mid <= mid_span:
                    d = abs(rad - r_mid) - half_w_mid
                    cov = (aa - d) * inv_aa_arc
                    r, g, b, a = blend(r, g, b, a, 240.0, 245.0, 248.0, cov * 0.92 * tile_alpha)

            d_core = rad - r_core
            if d_core < aa:
                cov = (aa - d_core) * inv_aa
                r, g, b, a = blend(r, g, b, a, 59.0, 196.0, 182.0, cov * tile_alpha)

            idx = row_off + x * 4
            buf[idx] = int(0 if r < 0 else (255 if r > 255 else r + 0.5))
            buf[idx + 1] = int(0 if g < 0 else (255 if g > 255 else g + 0.5))
            buf[idx + 2] = int(0 if b < 0 else (255 if b > 255 else b + 0.5))
            av = a * 255.0
            buf[idx + 3] = int(0 if av < 0 else (255 if av > 255 else av + 0.5))
    return bytes(buf)


def main() -> int:
    args = sys.argv[1:]
    if len(args) >= 2 and args[0] == "--rgba":
        out_path = args[1]
        sz = int(args[2]) if len(args) >= 3 else 128
        os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
        with open(out_path, "wb") as f:
            f.write(render_icon(sz))
        return 0

    if len(args) == 2 and args[0] == "--ico":
        frames = [(sz, encode_png(sz, sz, render_icon(sz))) for sz in (16, 32, 48, 64, 128, 256)]
        write_ico(args[1], frames)
        return 0

    if len(args) != 1:
        print(
            "usage: icon_gen.py <iconset_dir> | --rgba <out> [size] | --ico <out>",
            file=sys.stderr,
        )
        return 1

    out_dir = args[0]
    os.makedirs(out_dir, exist_ok=True)
    specs = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ]
    cache: dict[int, bytes] = {}
    for name, sz in specs:
        if sz not in cache:
            cache[sz] = encode_png(sz, sz, render_icon(sz))
        with open(os.path.join(out_dir, name), "wb") as f:
            f.write(cache[sz])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
