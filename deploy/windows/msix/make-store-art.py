#!/usr/bin/env python3
"""Generate Microsoft Store listing artwork for Cockpit 360.

Outputs into docs/store-art/ (or a caller-supplied directory):
  * cockpit360-store-1080x1080-box-art.png     (1:1 box art, opaque, no text)
  * cockpit360-store-app-tile-300x300.png      (1:1 listing app tile)
  * cockpit360-store-app-tile-150x150.png      (1:1 listing app tile)
  * cockpit360-store-app-tile-71x71.png        (1:1 listing app tile)
  * cockpit360-store-720x1080-poster.png       (2:3 portrait poster)
  * cockpit360-store-1440x2160-poster.png      (2:3 portrait poster)
  * cockpit360-store-1920x1080-hero.png        (16:9 title-free hero banner)
  * cockpit360-store-3840x2160-hero.png        (16:9 title-free hero banner)

Usage:
  python3 deploy/windows/msix/make-store-art.py [--squares-only] [out-dir]
"""

from __future__ import annotations

import argparse
import importlib.util
import os
import shutil
import subprocess
import sys
import tempfile

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
MSIX_ASSETS_PATH = os.path.join(REPO, "deploy", "windows", "msix", "make-assets.py")
ICON_GEN_PATH = os.path.join(REPO, "deploy", "mac", "icon_gen.py")


def load_module(name: str, path: str):
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def encode_fast_png(width: int, height: int, rgba: bytes) -> bytes:
    """Fast deterministic PNG encoder (level 6 zlib for large 1080px artwork)."""
    import struct
    import zlib

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack("!I", len(data)) + tag + data + struct.pack("!I", crc)

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)
        raw.extend(rgba[y * stride : (y + 1) * stride])
    ihdr = struct.pack("!IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), 6)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def magick_bin() -> str:
    for candidate in ("magick", "convert"):
        found = shutil.which(candidate)
        if found:
            return found
    raise SystemExit("ImageMagick (`magick` or `convert`) is required for poster/hero compositing")


def run_magick(cmd: list[str]) -> None:
    subprocess.run(cmd, check=True)


def render_poster(
    tool: str,
    out_path: str,
    w: int,
    h: int,
    mark_png: str,
    shot_png: str,
    work_dir: str,
) -> None:
    """Render a 2:3 Store poster with brand mark, title, overview card, and capability strip."""
    s = w / 720.0
    mark_sz = int(round(92 * s))
    shot_w = int(round(632 * s))
    shot_h = int(round(shot_w * 768.0 / 1366.0))
    border = max(1, int(round(2 * s)))

    framed_shot = os.path.join(work_dir, f"poster_shot_{w}.png")
    run_magick(
        [
            tool,
            shot_png,
            "-filter",
            "Lanczos",
            "-resize",
            f"{shot_w}x{shot_h}!",
            "-bordercolor",
            "#2B3338",
            "-border",
            f"{border}x{border}",
            framed_shot,
        ]
    )

    scaled_mark = os.path.join(work_dir, f"poster_mark_{w}.png")
    run_magick([tool, mark_png, "-filter", "Lanczos", "-resize", f"{mark_sz}x{mark_sz}!", scaled_mark])

    # Top accent bar + composition on #121617 slate ground.
    top_bar_h = max(4, int(round(6 * s)))
    shot_y = int(round(418 * s))
    shot_x = (w - (shot_w + 2 * border)) // 2

    cmd = [
        tool,
        "-size",
        f"{w}x{h}",
        "xc:#121617",
        "-fill",
        "#3BC4B6",
        "-draw",
        f"rectangle 0,0 {w},{top_bar_h}",
        # Subtle card well behind screenshot
        "-fill",
        "#161B1D",
        "-stroke",
        "#252D31",
        "-strokewidth",
        f"{max(1, int(round(s)))}",
        "-draw",
        f"roundrectangle {int(round(24*s))},{shot_y - int(round(20*s))} {w - int(round(24*s))},{shot_y + shot_h + 2*border + int(round(28*s))} {int(round(12*s))},{int(round(12*s))}",
        scaled_mark,
        "-geometry",
        f"+{(w - mark_sz) // 2}+{int(round(78 * s))}",
        "-composite",
        "-stroke",
        "none",
        "-font",
        "Exo-2-SemiBold",
        "-pointsize",
        f"{round(54 * s)}",
        "-fill",
        "#F5F7F8",
        "-gravity",
        "North",
        "-annotate",
        f"+0+{int(round(196 * s))}",
        "Cockpit 360",
        "-font",
        "Archivo-Regular",
        "-pointsize",
        f"{round(24 * s)}",
        "-fill",
        "#9AA6AD",
        "-annotate",
        f"+0+{int(round(272 * s))}",
        "Native desktop client for Linux Cockpit",
        "-gravity",
        "NorthWest",
        framed_shot,
        "-geometry",
        f"+{shot_x}+{shot_y}",
        "-composite",
        "-font",
        "Archivo-SemiBold",
        "-pointsize",
        f"{round(20 * s)}",
        "-fill",
        "#3BC4B6",
        "-gravity",
        "South",
        "-annotate",
        f"+0+{int(round(118 * s))}",
        "SSH TUNNELS   ·   WEBSOCKET   ·   TAILSCALE",
        "-font",
        "Archivo-Regular",
        "-pointsize",
        f"{round(18 * s)}",
        "-fill",
        "#7E8B93",
        "-annotate",
        f"+0+{int(round(68 * s))}",
        "Zero custom host daemons  ·  Free & open source",
        "-alpha",
        "off",
        f"PNG24:{out_path}",
    ]
    run_magick(cmd)


def render_hero(
    tool: str,
    out_path: str,
    w: int,
    h: int,
    mark_png: str,
    shot_png: str,
    work_dir: str,
) -> None:
    """Render a 16:9 title-free Store Super Hero banner (omits 'Cockpit 360' per Partner Center)."""
    s = w / 1920.0
    mark_sz = int(round(144 * s))
    scaled_mark = os.path.join(work_dir, f"hero_mark_{w}.png")
    run_magick([tool, mark_png, "-filter", "Lanczos", "-resize", f"{mark_sz}x{mark_sz}!", scaled_mark])

    # Crop top 44px masthead (and tab bottom border) so the hero is 100% title-free.
    cropped_h = 768 - 44
    shot_w = int(round(1080 * s))
    shot_h = int(round(shot_w * cropped_h / 1366.0))
    border = max(2, int(round(2 * s)))
    framed_shot = os.path.join(work_dir, f"hero_shot_{w}.png")
    run_magick(
        [
            tool,
            shot_png,
            "-crop",
            f"1366x{cropped_h}+0+44",
            "+repage",
            "-filter",
            "Lanczos",
            "-resize",
            f"{shot_w}x{shot_h}!",
            "-bordercolor",
            "#2B3338",
            "-border",
            f"{border}x{border}",
            framed_shot,
        ]
    )

    left_x = int(round(108 * s))
    shot_x = int(round(752 * s))
    shot_y = (h - (shot_h + 2 * border)) // 2

    cmd = [
        tool,
        "-size",
        f"{w}x{h}",
        "xc:#121617",
        "-fill",
        "#3BC4B6",
        "-draw",
        f"rectangle 0,0 {w},{max(4, int(round(6 * s)))}",
        scaled_mark,
        "-geometry",
        f"+{left_x}+{int(round(220 * s))}",
        "-composite",
        "-font",
        "Exo-2-SemiBold",
        "-pointsize",
        f"{round(56 * s)}",
        "-fill",
        "#F5F7F8",
        "-gravity",
        "NorthWest",
        "-annotate",
        f"+{left_x}+{int(round(410 * s))}",
        "Linux Cockpit\non your desktop",
        "-font",
        "Archivo-Regular",
        "-pointsize",
        f"{round(26 * s)}",
        "-fill",
        "#9AA6AD",
        "-annotate",
        f"+{left_x}+{int(round(585 * s))}",
        "Metrics, systemd units, journal logs,\nterminal, storage, and remote files\nover SSH, WebSocket, or Tailscale.",
        "-font",
        "Archivo-SemiBold",
        "-pointsize",
        f"{round(20 * s)}",
        "-fill",
        "#3BC4B6",
        "-annotate",
        f"+{left_x}+{int(round(740 * s))}",
        "ZERO CUSTOM DAEMONS   ·   NATIVE GPU UI",
        framed_shot,
        "-geometry",
        f"+{shot_x}+{shot_y}",
        "-composite",
        "-alpha",
        "off",
        f"PNG24:{out_path}",
    ]
    run_magick(cmd)


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--squares-only", action="store_true")
    ap.add_argument(
        "--screenshot",
        default=os.path.join(REPO, "docs", "store-screenshots", "cockpit360-store-1366x768-overview.png"),
    )
    ap.add_argument("out_dir", nargs="?", default=os.path.join(REPO, "docs", "store-art"))
    args = ap.parse_args(argv)

    os.makedirs(args.out_dir, exist_ok=True)
    ig = load_module("cockpit_icon_gen", ICON_GEN_PATH)
    assets_mod = load_module("cockpit_msix_assets", MSIX_ASSETS_PATH)

    square_targets = [
        ("cockpit360-store-1080x1080-box-art.png", 1080),
        ("cockpit360-store-app-tile-300x300.png", 300),
        ("cockpit360-store-app-tile-150x150.png", 150),
        ("cockpit360-store-app-tile-71x71.png", 71),
    ]
    for name, sz in square_targets:
        out_path = os.path.join(args.out_dir, name)
        rgba = assets_mod.render_plated_square(sz, ig.blend)
        with open(out_path, "wb") as f:
            f.write(encode_fast_png(sz, sz, rgba))
        print(f"wrote {sz}x{sz} {out_path}")

    if args.squares_only:
        return 0

    if not os.path.isfile(args.screenshot):
        raise SystemExit(
            f"missing screenshot for poster/hero compositing: {args.screenshot}\n"
            "run store_screenshots first or pass --squares-only"
        )

    tool = magick_bin()
    with tempfile.TemporaryDirectory(prefix="cockpit-store-art-") as work:
        mark_png = os.path.join(work, "mark-512.png")
        with open(mark_png, "wb") as f:
            f.write(
                encode_fast_png(
                    512,
                    512,
                    assets_mod.render_unplated_mark(
                        512,
                        assets_mod.TEAL_BRIGHT,
                        assets_mod.FROST,
                        assets_mod.TEAL_BRIGHT,
                        ig.blend,
                    ),
                )
            )

        for pw, ph in ((720, 1080), (1440, 2160)):
            p_out = os.path.join(args.out_dir, f"cockpit360-store-{pw}x{ph}-poster.png")
            render_poster(tool, p_out, pw, ph, mark_png, args.screenshot, work)
            print(f"wrote {pw}x{ph} {p_out}")

        for hw, hh in ((1920, 1080), (3840, 2160)):
            h_out = os.path.join(args.out_dir, f"cockpit360-store-{hw}x{hh}-hero.png")
            render_hero(tool, h_out, hw, hh, mark_png, args.screenshot, work)
            print(f"wrote {hw}x{hh} {h_out}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
