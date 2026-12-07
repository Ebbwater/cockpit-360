#!/usr/bin/env python3
"""Generate Microsoft Store MSIX image assets for Cockpit 360 (pure stdlib).

Derives every plated tile, unplated taskbar target-size icon, wide tile, and
splash screen from the Cockpit 360 Driftmark orbital geometry in
`deploy/mac/icon_gen.py` using only the Python standard library (zero Pillow
or external image packages required).

Usage:
  python3 deploy/windows/msix/make-assets.py <output-dir>
"""

from __future__ import annotations

import importlib.util
import math
import os
import sys

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
ICON_GEN_PATH = os.path.join(REPO, "deploy", "mac", "icon_gen.py")

SCALES = {"100": 1.0, "125": 1.25, "150": 1.5, "200": 2.0, "400": 4.0}
TARGETSIZES = (16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256)

# Palette aligned with deploy/mac/icon_gen.py and CockpitDark (#121617).
TOP_RGB = (28.0, 34.0, 39.0)
BOT_RGB = (17.0, 21.0, 25.0)
SPLASH_RGB = (18, 22, 23)
TEAL_BRIGHT = (59.0, 196.0, 182.0)
TEAL_LIGHT_BG = (21.0, 154.0, 142.0)
FROST = (240.0, 245.0, 248.0)
SLATE_LIGHT_BG = (28.0, 34.0, 39.0)


def load_icon_gen():
    spec = importlib.util.spec_from_file_location("cockpit_icon_gen", ICON_GEN_PATH)
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot load icon generator from {ICON_GEN_PATH}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _fill_gradient(buf: bytearray, w: int, h: int, top: tuple[float, float, float], bot: tuple[float, float, float]) -> None:
    max_h = max(1.0, float(h - 1))
    stride = w * 4
    for y in range(h):
        g = y / max_h
        r = int(top[0] * (1.0 - g) + bot[0] * g + 0.5)
        gr = int(top[1] * (1.0 - g) + bot[1] * g + 0.5)
        b = int(top[2] * (1.0 - g) + bot[2] * g + 0.5)
        row = bytes((r, gr, b, 255)) * w
        buf[y * stride : (y + 1) * stride] = row


def _draw_mark_into(
    buf: bytearray,
    w: int,
    h: int,
    mark_size: float,
    outer_rgb: tuple[float, float, float],
    mid_rgb: tuple[float, float, float],
    core_rgb: tuple[float, float, float],
    blend_fn,
) -> None:
    """Stamp the Driftmark orbital mark centered into an RGBA bytearray."""
    cx = (w - 1) * 0.5
    cy = (h - 1) * 0.5
    aa = max(1.0, mark_size * 0.012)
    inv_aa = 1.0 / aa
    inv_aa_arc = 1.0 / (aa * 1.2)

    r_outer = mark_size * 0.30
    half_w_outer = max(1.2, mark_size * 0.042) * 0.5
    r_mid = mark_size * 0.19
    half_w_mid = max(1.0, mark_size * 0.036) * 0.5
    r_core = mark_size * 0.068

    pi = math.pi
    two_pi = 2.0 * pi
    outer_center = -pi * 0.25
    outer_span = pi * 0.72
    mid_center = pi * 0.75
    mid_span = pi * 0.62

    bound = r_outer + half_w_outer + aa + 2.0
    x0 = max(0, int(math.floor(cx - bound)))
    x1 = min(w, int(math.ceil(cx + bound)) + 1)
    y0 = max(0, int(math.floor(cy - bound)))
    y1 = min(h, int(math.ceil(cy + bound)) + 1)

    hypot = math.hypot
    atan2 = math.atan2
    stride = w * 4

    for y in range(y0, y1):
        dy = y - cy
        row_off = y * stride
        for x in range(x0, x1):
            dx = x - cx
            rad = hypot(dx, dy)
            if rad > bound:
                continue
            ang = atan2(dy, dx)

            idx = row_off + x * 4
            r = float(buf[idx])
            g = float(buf[idx + 1])
            b = float(buf[idx + 2])
            a = buf[idx + 3] / 255.0

            d_outer = abs(rad - r_outer) - half_w_outer
            if d_outer < aa:
                diff_outer = abs((ang - outer_center + pi) % two_pi - pi)
                if diff_outer <= outer_span:
                    cov = min(1.0, max(0.0, (aa - d_outer) * inv_aa_arc))
                    r, g, b, a = blend_fn(r, g, b, a, *outer_rgb, cov)

            d_mid = abs(rad - r_mid) - half_w_mid
            if d_mid < aa:
                diff_mid = abs((ang - mid_center + pi) % two_pi - pi)
                if diff_mid <= mid_span:
                    cov = min(1.0, max(0.0, (aa - d_mid) * inv_aa_arc))
                    r, g, b, a = blend_fn(r, g, b, a, *mid_rgb, cov * 0.94)

            d_core = rad - r_core
            if d_core < aa:
                cov = min(1.0, max(0.0, (aa - d_core) * inv_aa))
                r, g, b, a = blend_fn(r, g, b, a, *core_rgb, cov)

            buf[idx] = int(0 if r < 0 else (255 if r > 255 else r + 0.5))
            buf[idx + 1] = int(0 if g < 0 else (255 if g > 255 else g + 0.5))
            buf[idx + 2] = int(0 if b < 0 else (255 if b > 255 else b + 0.5))
            av = a * 255.0
            buf[idx + 3] = int(0 if av < 0 else (255 if av > 255 else av + 0.5))


def render_plated_square(size: int, blend_fn) -> bytes:
    """Opaque slate-gradient square tile with centered Driftmark orbital mark."""
    buf = bytearray(size * size * 4)
    _fill_gradient(buf, size, size, TOP_RGB, BOT_RGB)
    _draw_mark_into(buf, size, size, float(size) * 0.96, TEAL_BRIGHT, FROST, TEAL_BRIGHT, blend_fn)
    return bytes(buf)


def render_unplated_mark(size: int, outer_rgb, mid_rgb, core_rgb, blend_fn) -> bytes:
    """Transparent background with maximized Driftmark orbital mark for targetsize."""
    buf = bytearray(size * size * 4)
    _draw_mark_into(buf, size, size, float(size) * 1.25, outer_rgb, mid_rgb, core_rgb, blend_fn)
    return bytes(buf)


def render_wide(w: int, h: int, flat_bg: tuple[int, int, int] | None, blend_fn) -> bytes:
    """Wide tile or splash screen: centered mark on slate gradient or flat splash color."""
    if flat_bg is not None:
        buf = bytearray(bytes((flat_bg[0], flat_bg[1], flat_bg[2], 255)) * (w * h))
    else:
        buf = bytearray(w * h * 4)
        _fill_gradient(buf, w, h, TOP_RGB, BOT_RGB)
    _draw_mark_into(buf, w, h, float(min(w, h)) * 0.88, TEAL_BRIGHT, FROST, TEAL_BRIGHT, blend_fn)
    return bytes(buf)


def px(base: float, qualifier: str) -> int:
    return int(round(base * SCALES[qualifier]))


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: python3 deploy/windows/msix/make-assets.py <output-dir>", file=sys.stderr)
        return 2

    out = os.path.abspath(argv[1])
    assets = os.path.join(out, "Assets")
    os.makedirs(assets, exist_ok=True)
    ig = load_icon_gen()

    written: list[tuple[str, int, int]] = []
    square_cache: dict[int, bytes] = {}

    def plated(sz: int) -> bytes:
        if sz not in square_cache:
            square_cache[sz] = ig.encode_png(sz, sz, render_plated_square(sz, ig.blend))
        return square_cache[sz]

    def put(name: str, w: int, h: int, png_bytes: bytes) -> None:
        path = os.path.join(assets, name)
        with open(path, "wb") as f:
            f.write(png_bytes)
        written.append((name, w, h))

    for q in SCALES:
        s = px(50, q)
        put(f"StoreLogo.scale-{q}.png", s, s, plated(s))

    for q in SCALES:
        s = px(44, q)
        put(f"Square44x44Logo.scale-{q}.png", s, s, plated(s))

    for n in TARGETSIZES:
        put(f"Square44x44Logo.targetsize-{n}.png", n, n, plated(n))
        dark_unplated = ig.encode_png(
            n, n, render_unplated_mark(n, TEAL_BRIGHT, FROST, TEAL_BRIGHT, ig.blend)
        )
        put(f"Square44x44Logo.targetsize-{n}_altform-unplated.png", n, n, dark_unplated)
        light_unplated = ig.encode_png(
            n, n, render_unplated_mark(n, TEAL_LIGHT_BG, SLATE_LIGHT_BG, TEAL_LIGHT_BG, ig.blend)
        )
        put(f"Square44x44Logo.targetsize-{n}_altform-lightunplated.png", n, n, light_unplated)

    for q in SCALES:
        s = px(150, q)
        put(f"Square150x150Logo.scale-{q}.png", s, s, plated(s))

    for q, mult in SCALES.items():
        ww, wh = int(round(310 * mult)), int(round(150 * mult))
        put(
            f"Wide310x150Logo.scale-{q}.png",
            ww,
            wh,
            ig.encode_png(ww, wh, render_wide(ww, wh, None, ig.blend)),
        )
        sw, sh = int(round(620 * mult)), int(round(300 * mult))
        put(
            f"SplashScreen.scale-{q}.png",
            sw,
            sh,
            ig.encode_png(sw, sh, render_wide(sw, sh, SPLASH_RGB, ig.blend)),
        )

    for q in SCALES:
        s = px(71, q)
        put(f"SmallTile.scale-{q}.png", s, s, plated(s))
        l = px(310, q)
        put(f"LargeTile.scale-{q}.png", l, l, plated(l))

    # Base-name copies matching AppxManifest.xml verbatim paths.
    put("StoreLogo.png", 50, 50, plated(50))
    put("Square44x44Logo.png", 44, 44, plated(44))
    put("Square150x150Logo.png", 150, 150, plated(150))
    put("Wide310x150Logo.png", 310, 150, ig.encode_png(310, 150, render_wide(310, 150, None, ig.blend)))
    put(
        "SplashScreen.png",
        620,
        300,
        ig.encode_png(620, 300, render_wide(620, 300, SPLASH_RGB, ig.blend)),
    )

    for name, w, h in written:
        print(f"{w}x{h}\t{name}")
    print(f"{len(written)} assets written under {assets}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
