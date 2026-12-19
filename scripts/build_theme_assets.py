#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate original SurfOS theme assets.

Procedural artwork only: gradients, geometry, and synthesized tones.
Nothing here is traced from another desktop's icons, wallpapers, or sounds.
"""

from __future__ import annotations

import argparse
import math
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUT = ROOT / "themes" / "share"

W, H = 1280, 720


def png(width: int, height: int, rgb: bytes) -> bytes:
    if len(rgb) != width * height * 3:
        raise ValueError("rgb size mismatch")
    raw = bytearray()
    stride = width * 3
    for y in range(height):
        raw.append(0)
        raw.extend(rgb[y * stride : (y + 1) * stride])

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(
        b"IDAT", zlib.compress(bytes(raw), 9)
    ) + chunk(b"IEND", b"")


def wav(samples: list[float], rate: int = 44100) -> bytes:
    frames = bytearray()
    for s in samples:
        v = max(-1.0, min(1.0, s))
        frames += struct.pack("<h", int(v * 32767))
    header = b"RIFF" + struct.pack("<I", 36 + len(frames)) + b"WAVE"
    fmt = struct.pack("<HHIIHH", 1, 1, rate, rate * 2, 2, 16)
    return header + b"fmt " + struct.pack("<I", 16) + fmt + b"data" + struct.pack(
        "<I", len(frames)
    ) + bytes(frames)


def tone(freqs: list[float], duration: float, volume: float = 0.28, rate: int = 44100) -> list[float]:
    n = int(rate * duration)
    out: list[float] = []
    for i in range(n):
        t = i / rate
        attack = min(1.0, t / 0.015)
        release = min(1.0, max(0.0, (duration - t) / 0.06))
        env = attack * release
        s = sum(math.sin(2 * math.pi * f * t) for f in freqs) / len(freqs)
        out.append(s * env * volume)
    return out


def seq(parts: list[list[float]]) -> list[float]:
    out: list[float] = []
    for p in parts:
        out.extend(p)
    return out


def xcursor(width: int, height: int, xhot: int, yhot: int, pixels: list[tuple[int, int, int, int]]) -> bytes:
    """pixels are (r, g, b, a) row-major, premultiplied on write."""
    if len(pixels) != width * height:
        raise ValueError("cursor pixel count")
    nominal = max(width, height)
    pixel_bytes = bytearray()
    for r, g, b, a in pixels:
        if a < 255:
            r = (r * a) // 255
            g = (g * a) // 255
            b = (b * a) // 255
        pixel_bytes += struct.pack("<I", (a << 24) | (r << 16) | (g << 8) | b)
    header_len = 16
    toc_len = 12
    position = header_len + toc_len
    image_header_len = 36
    out = bytearray()
    out += b"Xcur"
    out += struct.pack("<III", header_len, 0x00010000, 1)
    out += struct.pack("<III", 0xFFFD0002, nominal, position)
    out += struct.pack(
        "<IIIIIIIII",
        image_header_len,
        0xFFFD0002,
        nominal,
        1,
        width,
        height,
        xhot,
        yhot,
        0,
    )
    out += pixel_bytes
    return bytes(out)


def fill(width: int, height: int, color: tuple[int, int, int]) -> bytearray:
    px = bytearray()
    for _ in range(width * height):
        px.extend(color)
    return px


def put(buf: bytearray, width: int, x: int, y: int, height: int, color: tuple[int, int, int]) -> None:
    if x < 0 or y < 0 or x >= width or y >= height:
        return
    i = (y * width + x) * 3
    buf[i : i + 3] = bytes(color)


def blend(dst: tuple[int, int, int], src: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return tuple(int(dst[c] + (src[c] - dst[c]) * t) for c in range(3))  # type: ignore[return-value]


def rounded_box(
    buf: bytearray,
    width: int,
    height: int,
    x0: int,
    y0: int,
    x1: int,
    y1: int,
    radius: int,
    color: tuple[int, int, int],
) -> None:
    r = radius
    for y in range(max(0, y0), min(height, y1)):
        for x in range(max(0, x0), min(width, x1)):
            dx = 0
            dy = 0
            if x < x0 + r and y < y0 + r:
                dx, dy = x0 + r - x, y0 + r - y
            elif x >= x1 - r and y < y0 + r:
                dx, dy = x - (x1 - r - 1), y0 + r - y
            elif x < x0 + r and y >= y1 - r:
                dx, dy = x0 + r - x, y - (y1 - r - 1)
            elif x >= x1 - r and y >= y1 - r:
                dx, dy = x - (x1 - r - 1), y - (y1 - r - 1)
            if dx * dx + dy * dy <= r * r:
                put(buf, width, x, y, height, color)


def circle(
    buf: bytearray,
    width: int,
    height: int,
    cx: int,
    cy: int,
    radius: int,
    color: tuple[int, int, int],
) -> None:
    r2 = radius * radius
    for y in range(max(0, cy - radius), min(height, cy + radius + 1)):
        for x in range(max(0, cx - radius), min(width, cx + radius + 1)):
            if (x - cx) ** 2 + (y - cy) ** 2 <= r2:
                put(buf, width, x, y, height, color)


def ellipse(
    buf: bytearray,
    width: int,
    height: int,
    cx: int,
    cy: int,
    rx: int,
    ry: int,
    color: tuple[int, int, int],
) -> None:
    if rx <= 0 or ry <= 0:
        return
    for y in range(max(0, cy - ry), min(height, cy + ry + 1)):
        for x in range(max(0, cx - rx), min(width, cx + rx + 1)):
            nx = (x - cx) / rx
            ny = (y - cy) / ry
            if nx * nx + ny * ny <= 1:
                put(buf, width, x, y, height, color)


def crest_wallpaper() -> bytes:
    sky_top = (18, 96, 112)
    sky_horizon = (236, 196, 150)
    sea = (14, 68, 74)
    headland = (22, 78, 72)
    dune = (186, 132, 86)
    sun = (246, 224, 176)
    ring = (212, 120, 78)
    buf = fill(W, H, sky_top)
    horizon = int(H * 0.62)
    for y in range(H):
        if y < horizon:
            t = y / max(1, horizon - 1)
            color = blend(sky_top, sky_horizon, t)
        else:
            color = sea
        for x in range(W):
            put(buf, W, x, y, H, color)
    for y in range(horizon - 2, horizon + 3):
        for x in range(W):
            put(buf, W, x, y, H, (244, 236, 214))
    circle(buf, W, H, 980, 168, 78, sun)
    # ring: draw by skipping the inner disk
    ring_color_buf = bytearray(buf)
    circle(ring_color_buf, W, H, 980, 168, 96, ring)
    circle(ring_color_buf, W, H, 980, 168, 82, sun)
    # copy ring pixels that differ from a full sun redraw by re-doing carefully
    for y in range(168 - 96, 168 + 97):
        for x in range(980 - 96, 980 + 97):
            d2 = (x - 980) ** 2 + (y - 168) ** 2
            if 82 * 82 <= d2 <= 96 * 96:
                put(buf, W, x, y, H, ring)
    ellipse(buf, W, H, 340, 560, 460, 90, headland)
    ellipse(buf, W, H, 980, 600, 320, 70, dune)
    ellipse(buf, W, H, 180, 640, 220, 40, (12, 58, 62))
    return png(W, H, bytes(buf))


def lumen_wallpaper() -> bytes:
    paper = (246, 244, 239)
    mist = (214, 226, 222)
    glass = (63, 143, 134)
    clay = (196, 107, 74)
    buf = fill(W, H, paper)
    rounded_box(buf, W, H, 120, 90, 620, 560, 72, mist)
    circle(buf, W, H, 860, 250, 150, glass)
    circle(buf, W, H, 990, 430, 42, clay)
    rounded_box(buf, W, H, 760, 500, 1140, 620, 28, (255, 255, 255))
    return png(W, H, bytes(buf))


def drift_wallpaper() -> bytes:
    top = (232, 242, 240)
    bot = (190, 214, 208)
    buf = fill(W, H, top)
    for y in range(H):
        color = blend(top, bot, y / (H - 1))
        for x in range(W):
            put(buf, W, x, y, H, color)
    rounded_box(buf, W, H, 180, 140, 1100, 560, 36, (255, 255, 255))
    return png(W, H, bytes(buf))


def keel_wallpaper() -> bytes:
    ink = (32, 36, 42)
    buf = fill(W, H, ink)
    rounded_box(buf, W, H, 0, 520, W, H, 0, (196, 85, 58))
    rounded_box(buf, W, H, 80, 80, 420, 420, 0, (46, 50, 58))
    return png(W, H, bytes(buf))


def draw_line(
    buf: bytearray,
    x0: int,
    y0: int,
    x1: int,
    y1: int,
    color: tuple[int, int, int],
) -> None:
    dx = abs(x1 - x0)
    dy = -abs(y1 - y0)
    sx = 1 if x0 < x1 else -1
    sy = 1 if y0 < y1 else -1
    err = dx + dy
    while True:
        put(buf, W, x0, y0, H, color)
        if x0 == x1 and y0 == y1:
            break
        e2 = 2 * err
        if e2 >= dy:
            err += dy
            x0 += sx
        if e2 <= dx:
            err += dx
            y0 += sy


def nightwave_wallpaper() -> bytes:
    """Original sunset grid. Geometry only, not a traced poster."""
    buf = fill(W, H, (0, 0, 0))
    horizon = int(H * 0.46)
    magenta = (255, 46, 136)
    cyan = (0, 229, 255)
    for y in range(horizon):
        glow = (y / max(1, horizon - 1)) ** 2
        left = blend((0, 0, 0), (90, 8, 40), glow)
        right = blend((0, 0, 0), (0, 48, 64), glow)
        for x in range(W):
            put(buf, W, x, y, H, blend(left, right, x / (W - 1)))
    circle(buf, W, H, 860, horizon - 70, 92, (40, 0, 24))
    circle(buf, W, H, 860, horizon - 70, 64, magenta)
    circle(buf, W, H, 860, horizon - 70, 28, cyan)
    for step in range(16):
        y = horizon + int(((step / 15) ** 1.7) * (H - horizon - 1))
        color = cyan if step % 2 == 0 else magenta
        for x in range(W):
            put(buf, W, x, y, H, color)
    vanish_x = W // 2
    for step in range(21):
        x = int(step * (W - 1) / 20)
        color = cyan if step % 2 == 0 else magenta
        draw_line(buf, vanish_x, horizon, x, H - 1, color)
    return png(W, H, bytes(buf))


ARROW = [
    "1                       ",
    "11                      ",
    "111                     ",
    "1111                    ",
    "11111                   ",
    "111111                  ",
    "1111111                 ",
    "11111111                ",
    "111111111               ",
    "1111111111              ",
    "11111111111             ",
    "111111111111            ",
    "1111111111111           ",
    "11111111111111          ",
    "11111111111             ",
    "11111111                ",
    "11111 11                ",
    "1111  11                ",
    "111   11                ",
    "11    11                ",
    "1     11                ",
    "      11                ",
    "      11                ",
    "       1                ",
]


def cursor_pixels(fill_rgb: tuple[int, int, int], edge: tuple[int, int, int], scale: int) -> tuple[int, int, list[tuple[int, int, int, int]]]:
    rows = [row.rstrip() for row in ARROW]
    bh = len(rows)
    bw = max(len(r) for r in rows)
    width = bw * scale
    height = bh * scale
    mask = [[False] * bw for _ in range(bh)]
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            mask[y][x] = ch == "1"
    pixels: list[tuple[int, int, int, int]] = []
    for y in range(height):
        for x in range(width):
            sy, sx = y // scale, x // scale
            on = mask[sy][sx]
            edge_px = False
            if on:
                for oy in (-1, 0, 1):
                    for ox in (-1, 0, 1):
                        ny, nx = sy + oy, sx + ox
                        if ny < 0 or nx < 0 or ny >= bh or nx >= bw or not mask[ny][nx]:
                            edge_px = True
            if not on:
                pixels.append((0, 0, 0, 0))
            elif edge_px:
                pixels.append((*edge, 255))
            else:
                pixels.append((*fill_rgb, 255))
    return width, height, pixels


def svg_doc(body: str) -> str:
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48">\n'
        + body
        + "\n</svg>\n"
    )


def icons(palette: dict[str, str]) -> dict[str, str]:
    ink = palette["ink"]
    paper = palette["paper"]
    accent = palette["accent"]
    clay = palette["clay"]
    deep = palette["deep"]
    common = {
        "surfos-cove": svg_doc(
            f'<rect x="4" y="4" width="40" height="40" rx="10" fill="{deep}"/>'
            f'<path d="M10 30c6-8 10-8 14 0s8 8 14 0" fill="none" stroke="{paper}" stroke-width="3" stroke-linecap="round"/>'
        ),
        "folder": svg_doc(
            f'<path d="M6 16h12l3-4h21v24H6z" fill="{accent}"/>'
            f'<path d="M6 20h36v16H6z" fill="{deep}"/>'
        ),
        "user-trash": svg_doc(
            f'<path d="M14 18h20l-2 20H16z" fill="{clay}"/>'
            f'<path d="M12 16h24" stroke="{ink}" stroke-width="3" stroke-linecap="round"/>'
            f'<path d="M20 16c0-3 8-3 8 0" fill="none" stroke="{ink}" stroke-width="3"/>'
        ),
        "user-home": svg_doc(
            f'<path d="M8 22 L24 8 L40 22 V40 H8Z" fill="{accent}"/>'
            f'<rect x="20" y="26" width="8" height="14" fill="{paper}"/>'
        ),
        "surfos-quill": svg_doc(
            f'<path d="M12 40 L30 10" stroke="{ink}" stroke-width="3" stroke-linecap="round"/>'
            f'<path d="M30 10 l8 2 -6 6z" fill="{clay}"/>'
        ),
        "surfos-abacus": svg_doc(
            f'<rect x="8" y="6" width="32" height="36" rx="4" fill="{deep}"/>'
            + "".join(
                f'<line x1="14" y1="{y}" x2="34" y2="{y}" stroke="{paper}" stroke-width="2"/>'
                f'<circle cx="{cx}" cy="{y}" r="3" fill="{clay}"/>'
                for y, cx in ((16, 18), (24, 28), (32, 20))
            )
        ),
        "surfos-deck": svg_doc(
            f'<rect x="8" y="12" width="26" height="18" rx="2" fill="{paper}" stroke="{ink}"/>'
            f'<rect x="12" y="16" width="26" height="18" rx="2" fill="{accent}"/>'
        ),
        "surfos-brine": svg_doc(
            f'<circle cx="24" cy="24" r="16" fill="{deep}"/>'
            f'<path d="M24 12c6 8 6 12 0 24c-6-12-6-16 0-24z" fill="{paper}"/>'
        ),
        "surfos-pigment": svg_doc(
            f'<circle cx="18" cy="30" r="8" fill="{clay}"/>'
            f'<path d="M22 26 L36 10" stroke="{ink}" stroke-width="3" stroke-linecap="round"/>'
        ),
        "surfos-contour": svg_doc(
            f'<path d="M8 36 C18 8 30 8 40 20" fill="none" stroke="{accent}" stroke-width="3"/>'
            f'<rect x="8" y="30" width="6" height="6" fill="{ink}"/>'
            f'<rect x="34" y="16" width="6" height="6" fill="{clay}"/>'
        ),
        "surfos-folio": svg_doc(
            f'<rect x="10" y="8" width="22" height="30" fill="{paper}" stroke="{ink}"/>'
            f'<rect x="16" y="12" width="22" height="30" fill="{accent}"/>'
        ),
        "surfos-parchment": svg_doc(
            f'<path d="M12 6 h18 l8 8 v28 h-26z" fill="{paper}" stroke="{ink}"/>'
            f'<path d="M30 6 v8 h8" fill="none" stroke="{ink}"/>'
            f'<circle cx="24" cy="28" r="4" fill="{clay}"/>'
        ),
        "surfos-reelcut": svg_doc(
            f'<rect x="8" y="10" width="32" height="28" rx="3" fill="{deep}"/>'
            f'<circle cx="18" cy="24" r="4" fill="{paper}"/>'
            f'<circle cx="30" cy="24" r="4" fill="{paper}"/>'
        ),
        "surfos-ripple": svg_doc(
            f'<path d="M8 30c6-10 10-10 16 0" fill="none" stroke="{accent}" stroke-width="3" stroke-linecap="round"/>'
            f'<path d="M12 36c6-8 8-8 14 0" fill="none" stroke="{deep}" stroke-width="3" stroke-linecap="round"/>'
            f'<path d="M16 24c4-6 6-6 10 0" fill="none" stroke="{clay}" stroke-width="3" stroke-linecap="round"/>'
        ),
        "surfos-browser": svg_doc(
            f'<rect x="6" y="8" width="36" height="32" rx="4" fill="{deep}"/>'
            f'<rect x="6" y="8" width="36" height="8" fill="{accent}"/>'
            f'<path d="M12 30c4-6 8-6 12 0s8 6 12 0" fill="none" stroke="{paper}" stroke-width="2" stroke-linecap="round"/>'
        ),
        "surfos-marlin": svg_doc(
            f'<ellipse cx="22" cy="24" rx="12" ry="7" fill="{accent}"/>'
            f'<path d="M34 24 l10 -8 v16z" fill="{deep}"/>'
            f'<circle cx="16" cy="22" r="1.5" fill="{ink}"/>'
        ),
        "surfos-gull": svg_doc(
            f'<path d="M6 28 L24 16 L42 28" fill="none" stroke="{ink}" stroke-width="3" stroke-linecap="round"/>'
            f'<path d="M24 16 L24 34" stroke="{accent}" stroke-width="3" stroke-linecap="round"/>'
        ),
        "surfos-jot": svg_doc(
            f'<rect x="12" y="6" width="24" height="36" rx="2" fill="{paper}" stroke="{ink}"/>'
            f'<path d="M18 16h12M18 22h12M18 28h8" stroke="{accent}" stroke-width="2" stroke-linecap="round"/>'
        ),
        "surfos-daub": svg_doc(
            f'<circle cx="20" cy="26" r="10" fill="{clay}"/>'
            f'<circle cx="30" cy="18" r="6" fill="{accent}"/>'
        ),
        "surfos-cask": svg_doc(
            f'<ellipse cx="24" cy="24" rx="14" ry="16" fill="{deep}"/>'
            f'<path d="M12 18h24M12 24h24M12 30h24" stroke="{paper}" stroke-width="2"/>'
        ),
        "surfos-sounding": svg_doc(
            f'<rect x="6" y="8" width="36" height="32" rx="3" fill="{deep}"/>'
            f'<path d="M12 30 l6 -8 6 8" fill="none" stroke="{paper}" stroke-width="2"/>'
            f'<path d="M28 26 h8" stroke="{accent}" stroke-width="3" stroke-linecap="round"/>'
        ),
        "surfos-tally": svg_doc(
            f'<circle cx="24" cy="24" r="16" fill="{paper}" stroke="{ink}" stroke-width="2"/>'
            f'<path d="M24 14 v20 M14 24 h20" stroke="{accent}" stroke-width="3" stroke-linecap="round"/>'
        ),
        "surfos-spool": svg_doc(
            f'<circle cx="24" cy="24" r="14" fill="{deep}"/>'
            f'<circle cx="24" cy="24" r="5" fill="{paper}"/>'
        ),
        "surfos-helm": svg_doc(
            f'<circle cx="24" cy="24" r="16" fill="none" stroke="{ink}" stroke-width="3"/>'
            f'<circle cx="24" cy="24" r="3" fill="{clay}"/>'
            f'<path d="M24 8 v6 M24 34 v6 M8 24 h6 M34 24 h6" stroke="{accent}" stroke-width="3"/>'
        ),
        "surfos-harbor": svg_doc(
            f'<path d="M8 34 V22 h8 v12 M32 34 V18 h8 v16" fill="{deep}"/>'
            f'<path d="M6 34 h36" stroke="{ink}" stroke-width="3"/>'
            f'<path d="M16 34 V26 h16 v8" fill="none" stroke="{accent}" stroke-width="3"/>'
        ),
        "surfos-breakwater": svg_doc(
            f'<rect x="8" y="20" width="32" height="10" fill="{deep}"/>'
            f'<rect x="12" y="14" width="8" height="22" fill="{accent}"/>'
            f'<rect x="28" y="14" width="8" height="22" fill="{clay}"/>'
        ),
        "surfos-wardrobe": svg_doc(
            f'<rect x="6" y="6" width="16" height="16" fill="{accent}"/>'
            f'<rect x="26" y="6" width="16" height="16" fill="{clay}"/>'
            f'<rect x="6" y="26" width="16" height="16" fill="{deep}"/>'
            f'<rect x="26" y="26" width="16" height="16" fill="{paper}" stroke="{ink}"/>'
        ),
        "surfos-tide": svg_doc(
            f'<path d="M8 30c6-8 8-8 14 0s8 8 14 0" fill="none" stroke="{accent}" stroke-width="3" stroke-linecap="round"/>'
            f'<path d="M24 8 v10" stroke="{ink}" stroke-width="3" stroke-linecap="round"/>'
            f'<path d="M18 14 l6 -6 6 6" fill="none" stroke="{ink}" stroke-width="3"/>'
        ),
        "surfos-drydock": svg_doc(
            f'<rect x="8" y="14" width="32" height="22" rx="2" fill="{deep}"/>'
            f'<path d="M16 25 l5 5 12-12" fill="none" stroke="{paper}" stroke-width="3" stroke-linecap="round"/>'
        ),
        "start-here": svg_doc(
            f'<rect x="4" y="4" width="40" height="40" rx="10" fill="{deep}"/>'
            f'<path d="M10 30c6-8 10-8 14 0s8 8 14 0" fill="none" stroke="{paper}" stroke-width="3" stroke-linecap="round"/>'
        ),
    }
    return common


PALETTES = {
    "crest": {"ink": "#1c2428", "paper": "#f6f0e2", "accent": "#147a78", "clay": "#d4654a", "deep": "#0e4e56"},
    "lumen": {"ink": "#1a1c19", "paper": "#f6f4ef", "accent": "#3f8f86", "clay": "#c46b4a", "deep": "#243531"},
    "drift": {"ink": "#1c3f3a", "paper": "#f4faf8", "accent": "#5eaea4", "clay": "#d08a62", "deep": "#1c3f3a"},
    "keel": {"ink": "#20242a", "paper": "#f6f6f4", "accent": "#c4553a", "clay": "#e0b15a", "deep": "#2e323a"},
    "nightwave": {"ink": "#f4f7ff", "paper": "#f4f7ff", "accent": "#00e5ff", "clay": "#ff2e88", "deep": "#000000"},
}


def color_scheme(display: str, scheme_id: str, p: dict[str, tuple[int, int, int]]) -> str:
    def rgb(key: str) -> str:
        r, g, b = p[key]
        return f"{r},{g},{b}"

    groups = {
        "Button": p,
        "View": p,
        "Window": p,
        "Selection": {
            "bg": p["sel_bg"],
            "bg_alt": p["sel_bg"],
            "fg": p["sel_fg"],
            "focus": p["focus"],
            "hover": p["focus"],
        },
        "Tooltip": {"bg": p["tooltip_bg"], "fg": p["tooltip_fg"], "focus": p["focus"], "hover": p["focus"], "bg_alt": p["tooltip_bg"]},
        "Complementary": {
            "bg": p["comp_bg"],
            "bg_alt": p["comp_bg_alt"],
            "fg": p["comp_fg"],
            "focus": p["focus"],
            "hover": p["focus"],
        },
        "Header": {
            "bg": p["header_bg"],
            "bg_alt": p["header_bg"],
            "fg": p["header_fg"],
            "focus": p["focus"],
            "hover": p["focus"],
        },
    }
    # Normalize access below with explicit lines instead of the unused groups twist.
    del groups

    def block(title: str, bg: str, bg_alt: str, fg: str, focus: str) -> str:
        return f"""[{title}]
BackgroundAlternate={bg_alt}
BackgroundNormal={bg}
DecorationFocus={focus}
DecorationHover={focus}
ForegroundActive={fg}
ForegroundInactive={fg}
ForegroundLink={focus}
ForegroundNegative={rgb("negative")}
ForegroundNeutral={rgb("neutral")}
ForegroundNormal={fg}
ForegroundPositive={rgb("positive")}
ForegroundVisited={focus}
"""

    body = f"""[General]
ColorScheme={scheme_id}
Name={display}
shadeSortColumn=true

[KDE]
contrast=4

[ColorEffects:Disabled]
Color=56,56,56
ColorAmount=0
ColorEffect=0
ContrastAmount=0.65
ContrastEffect=1
IntensityAmount=0.1
IntensityEffect=2

[ColorEffects:Inactive]
Color=112,111,110
ColorAmount=0.025
ColorEffect=2
ContrastAmount=0.1
ContrastEffect=2
IntensityAmount=0
IntensityEffect=0

{block("Colors:Button", rgb("button"), rgb("button_alt"), rgb("button_fg"), rgb("focus"))}
{block("Colors:View", rgb("view"), rgb("view_alt"), rgb("view_fg"), rgb("focus"))}
{block("Colors:Window", rgb("window"), rgb("window_alt"), rgb("window_fg"), rgb("focus"))}
{block("Colors:Selection", rgb("sel_bg"), rgb("sel_bg"), rgb("sel_fg"), rgb("focus"))}
{block("Colors:Tooltip", rgb("tooltip_bg"), rgb("tooltip_bg"), rgb("tooltip_fg"), rgb("focus"))}
{block("Colors:Complementary", rgb("comp_bg"), rgb("comp_bg_alt"), rgb("comp_fg"), rgb("focus"))}
{block("Colors:Header", rgb("header_bg"), rgb("header_bg"), rgb("header_fg"), rgb("focus"))}
[WM]
activeBackground={rgb("comp_bg")}
activeBlend={rgb("comp_bg")}
activeForeground={rgb("comp_fg")}
inactiveBackground={rgb("window")}
inactiveBlend={rgb("window")}
inactiveForeground={rgb("window_fg")}
"""
    return body


SCHEMES = {
    "crest": {
        "button": (232, 210, 170),
        "button_alt": (214, 186, 140),
        "button_fg": (28, 36, 40),
        "view": (246, 240, 226),
        "view_alt": (236, 226, 206),
        "view_fg": (28, 36, 40),
        "window": (20, 92, 102),
        "window_alt": (14, 72, 80),
        "window_fg": (244, 239, 228),
        "sel_bg": (20, 110, 104),
        "sel_fg": (246, 240, 226),
        "focus": (212, 120, 78),
        "tooltip_bg": (28, 36, 40),
        "tooltip_fg": (246, 240, 226),
        "comp_bg": (14, 78, 86),
        "comp_bg_alt": (18, 96, 104),
        "comp_fg": (246, 240, 226),
        "header_bg": (14, 78, 86),
        "header_fg": (246, 240, 226),
        "negative": (176, 48, 48),
        "neutral": (180, 120, 40),
        "positive": (36, 120, 72),
    },
    "lumen": {
        "button": (255, 255, 255),
        "button_alt": (236, 240, 238),
        "button_fg": (26, 28, 25),
        "view": (255, 255, 255),
        "view_alt": (246, 244, 239),
        "view_fg": (26, 28, 25),
        "window": (246, 244, 239),
        "window_alt": (232, 236, 233),
        "window_fg": (26, 28, 25),
        "sel_bg": (63, 143, 134),
        "sel_fg": (255, 255, 255),
        "focus": (63, 143, 134),
        "tooltip_bg": (26, 28, 25),
        "tooltip_fg": (246, 244, 239),
        "comp_bg": (36, 53, 49),
        "comp_bg_alt": (48, 70, 66),
        "comp_fg": (246, 244, 239),
        "header_bg": (246, 244, 239),
        "header_fg": (26, 28, 25),
        "negative": (164, 54, 48),
        "neutral": (176, 122, 48),
        "positive": (42, 122, 84),
    },
    "drift": {
        "button": (226, 240, 236),
        "button_alt": (206, 226, 220),
        "button_fg": (28, 48, 46),
        "view": (244, 250, 248),
        "view_alt": (226, 238, 234),
        "view_fg": (28, 48, 46),
        "window": (214, 230, 226),
        "window_alt": (196, 216, 210),
        "window_fg": (28, 48, 46),
        "sel_bg": (70, 140, 132),
        "sel_fg": (255, 255, 255),
        "focus": (70, 140, 132),
        "tooltip_bg": (28, 63, 58),
        "tooltip_fg": (244, 250, 248),
        "comp_bg": (28, 63, 58),
        "comp_bg_alt": (40, 90, 84),
        "comp_fg": (244, 250, 248),
        "header_bg": (232, 242, 240),
        "header_fg": (28, 48, 46),
        "negative": (164, 54, 48),
        "neutral": (180, 120, 40),
        "positive": (36, 120, 72),
    },
    "keel": {
        "button": (46, 50, 58),
        "button_alt": (58, 62, 70),
        "button_fg": (236, 236, 232),
        "view": (246, 246, 244),
        "view_alt": (230, 230, 226),
        "view_fg": (32, 36, 42),
        "window": (32, 36, 42),
        "window_alt": (40, 44, 50),
        "window_fg": (236, 236, 232),
        "sel_bg": (196, 85, 58),
        "sel_fg": (255, 255, 255),
        "focus": (196, 85, 58),
        "tooltip_bg": (24, 26, 30),
        "tooltip_fg": (236, 236, 232),
        "comp_bg": (24, 26, 30),
        "comp_bg_alt": (40, 44, 50),
        "comp_fg": (236, 236, 232),
        "header_bg": (32, 36, 42),
        "header_fg": (236, 236, 232),
        "negative": (210, 80, 70),
        "neutral": (224, 177, 90),
        "positive": (80, 170, 120),
    },
    "nightwave": {
        "button": (10, 10, 12),
        "button_alt": (22, 22, 28),
        "button_fg": (244, 247, 255),
        "view": (0, 0, 0),
        "view_alt": (14, 14, 18),
        "view_fg": (244, 247, 255),
        "window": (0, 0, 0),
        "window_alt": (10, 10, 12),
        "window_fg": (244, 247, 255),
        "sel_bg": (0, 229, 255),
        "sel_fg": (0, 0, 0),
        "focus": (0, 229, 255),
        "tooltip_bg": (0, 0, 0),
        "tooltip_fg": (244, 247, 255),
        "comp_bg": (0, 0, 0),
        "comp_bg_alt": (18, 0, 24),
        "comp_fg": (244, 247, 255),
        "header_bg": (0, 0, 0),
        "header_fg": (244, 247, 255),
        "negative": (255, 46, 136),
        "neutral": (255, 196, 220),
        "positive": (0, 229, 255),
    },
}

STYLES = {
    "crest": {
        "display": "Crest",
        "era": "early-2000s",
        "summary": "Beveled teal panels, a left-aligned Tidebar, and a warm poster wallpaper.",
        "completeness": "full",
        "launch_align": "leading",
        "thickness": 44,
        "radius": 3,
        "translucent": False,
        "scheme": "SurfOSCrest",
        "decoration_library": "org.kde.kwin.aurorae",
        "decoration_theme": "__aurorae__svg__surfos-crest",
        "cursor": "surfos-crest-cursors",
        "sound": "surfos-crest",
        "wallpaper": "SurfOSCrest",
    },
    "lumen": {
        "display": "Lumen",
        "era": "current-era",
        "summary": "Paper, sea-glass, large corners, and a centered Tidebar cluster.",
        "completeness": "full",
        "launch_align": "center",
        "thickness": 48,
        "radius": 16,
        "translucent": True,
        "scheme": "SurfOSLumen",
        "decoration_library": "org.kde.kwin.aurorae",
        "decoration_theme": "__aurorae__svg__surfos-lumen",
        "cursor": "surfos-lumen-cursors",
        "sound": "surfos-lumen",
        "wallpaper": "SurfOSLumen",
    },
    "drift": {
        "display": "Drift",
        "era": "late-2000s",
        "summary": "Scaffold of a glassy sea-glass desktop. Color and wallpaper only.",
        "completeness": "scaffold",
        "launch_align": "leading",
        "thickness": 40,
        "radius": 8,
        "translucent": True,
        "scheme": "SurfOSDrift",
        "decoration_library": "org.kde.breeze",
        "decoration_theme": "Breeze",
        "cursor": "surfos-crest-cursors",
        "sound": "surfos-crest",
        "wallpaper": "SurfOSDrift",
    },
    "keel": {
        "display": "Keel",
        "era": "mid-2010s",
        "summary": "Scaffold of a flat, dense desktop. Color and wallpaper only.",
        "completeness": "scaffold",
        "launch_align": "leading",
        "thickness": 36,
        "radius": 0,
        "translucent": False,
        "scheme": "SurfOSKeel",
        "decoration_library": "org.kde.breeze",
        "decoration_theme": "Breeze",
        "cursor": "surfos-crest-cursors",
        "sound": "surfos-crest",
        "wallpaper": "SurfOSKeel",
    },
    "nightwave": {
        "display": "Nightwave",
        "era": "1980s",
        "summary": "True-black panels, cyan and magenta neon, and a sunset grid.",
        "completeness": "full",
        "launch_align": "leading",
        "thickness": 46,
        "radius": 2,
        "translucent": False,
        "scheme": "SurfOSNightwave",
        "decoration_library": "org.kde.kwin.aurorae",
        "decoration_theme": "__aurorae__svg__surfos-nightwave",
        "cursor": "surfos-nightwave-cursors",
        "sound": "surfos-nightwave",
        "wallpaper": "SurfOSNightwave",
    },
}


def manifest(style_id: str, meta: dict) -> str:
    return f"""id = "{style_id}"
display_name = "{meta["display"]}"
era = "{meta["era"]}"
summary = "{meta["summary"]}"
completeness = "{meta["completeness"]}"
bar_edge = "bottom"
launch_align = "{meta["launch_align"]}"
panel_thickness = {meta["thickness"]}
corner_radius = {meta["radius"]}
translucent = {"true" if meta["translucent"] else "false"}
color_scheme = "{meta["scheme"]}"
plasma_theme = "surfos-{style_id}"
decoration_library = "{meta["decoration_library"]}"
decoration_theme = "{meta["decoration_theme"]}"
icon_theme = "surfos-{style_id}"
cursor_theme = "{meta["cursor"]}"
sound_theme = "{meta["sound"]}"
wallpaper = "wallpapers/{meta["wallpaper"]}/contents/images/1280x720.png"
"""


def plasma_metadata(style_id: str, display: str) -> str:
    return f"""{{
  "KPlugin": {{
    "Authors": [{{"Name": "SurfOS contributors"}}],
    "Category": "",
    "Description": "Original SurfOS {display} desktop theme",
    "Id": "surfos-{style_id}",
    "Name": "SurfOS {display}",
    "Version": "0.1.0",
    "License": "GPL-3.0-or-later"
  }},
  "X-Plasma-API": "5.0"
}}
"""


def panel_svg(style_id: str) -> str:
    if style_id == "lumen":
        return """<svg xmlns="http://www.w3.org/2000/svg" width="200" height="48">
  <rect width="200" height="48" rx="18" fill="#243531"/>
</svg>
"""
    if style_id == "crest":
        return """<svg xmlns="http://www.w3.org/2000/svg" width="200" height="48">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#1a8a90"/>
      <stop offset="1" stop-color="#0c4a52"/>
    </linearGradient>
  </defs>
  <rect width="200" height="48" fill="url(#g)"/>
  <rect y="44" width="200" height="4" fill="#d7b07a"/>
</svg>
"""
    if style_id == "drift":
        return """<svg xmlns="http://www.w3.org/2000/svg" width="200" height="48">
  <rect width="200" height="48" fill="#d7ebe6" fill-opacity="0.92"/>
</svg>
"""
    if style_id == "nightwave":
        return """<svg xmlns="http://www.w3.org/2000/svg" width="200" height="48">
  <defs>
    <filter id="glow" x="-10%" y="-80%" width="120%" height="260%">
      <feGaussianBlur stdDeviation="1.6"/>
    </filter>
  </defs>
  <rect width="200" height="48" fill="#000000"/>
  <rect width="200" height="3" fill="#00E5FF" filter="url(#glow)"/>
  <rect y="45" width="200" height="3" fill="#FF2E88" filter="url(#glow)"/>
</svg>
"""
    return """<svg xmlns="http://www.w3.org/2000/svg" width="200" height="40">
  <rect width="200" height="40" fill="#20242a"/>
</svg>
"""


def dialog_svg(style_id: str) -> str:
    if style_id == "lumen":
        fill = "#f6f4ef"
        radius = 16
    elif style_id == "crest":
        fill = "#f6f0e2"
        radius = 4
    elif style_id == "drift":
        fill = "#f4faf8"
        radius = 10
    elif style_id == "nightwave":
        fill = "#000000"
        radius = 2
        return f"""<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80">
  <rect width="120" height="80" rx="{radius}" fill="{fill}" stroke="#00E5FF" stroke-width="2"/>
</svg>
"""
    else:
        fill = "#f6f6f4"
        radius = 0
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80">
  <rect width="120" height="80" rx="{radius}" fill="{fill}" stroke="#1c2428" stroke-opacity="0.25"/>
</svg>
"""


def aurorae_svg(active_top: str, button: str, edge: str) -> str:
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="260" height="80">
  <rect id="decoration-top" width="120" height="28" fill="{active_top}"/>
  <rect id="decoration-topleft" y="30" width="16" height="16" fill="{active_top}"/>
  <rect id="decoration-topright" x="20" y="30" width="16" height="16" fill="{active_top}"/>
  <rect id="decoration-left" x="40" y="30" width="8" height="28" fill="{edge}"/>
  <rect id="decoration-right" x="52" y="30" width="8" height="28" fill="{edge}"/>
  <rect id="decoration-bottom" x="64" y="30" width="40" height="8" fill="{edge}"/>
  <rect id="decoration-bottomleft" x="108" y="30" width="12" height="12" fill="{edge}"/>
  <rect id="decoration-bottomright" x="124" y="30" width="12" height="12" fill="{edge}"/>
  <rect id="decoration-center" x="140" y="30" width="20" height="20" fill="#00000000"/>
  <rect id="decoration-button-close-normal" x="170" y="4" width="16" height="16" rx="3" fill="{button}"/>
  <rect id="decoration-button-close-hover" x="190" y="4" width="16" height="16" rx="3" fill="#9c2f2f"/>
  <rect id="decoration-button-close-pressed" x="210" y="4" width="16" height="16" rx="3" fill="#6e2222"/>
  <rect id="decoration-button-close-deactivated" x="230" y="4" width="16" height="16" rx="3" fill="#8a8078"/>
  <rect id="decoration-button-maximize-normal" x="170" y="26" width="16" height="16" rx="3" fill="{edge}"/>
  <rect id="decoration-button-maximize-hover" x="190" y="26" width="16" height="16" rx="3" fill="#ffffff"/>
  <rect id="decoration-button-maximize-pressed" x="210" y="26" width="16" height="16" rx="3" fill="#d0d0d0"/>
  <rect id="decoration-button-maximize-deactivated" x="230" y="26" width="16" height="16" rx="3" fill="#8a8078"/>
  <rect id="decoration-button-minimize-normal" x="170" y="48" width="16" height="16" rx="3" fill="{edge}"/>
  <rect id="decoration-button-minimize-hover" x="190" y="48" width="16" height="16" rx="3" fill="#ffffff"/>
  <rect id="decoration-button-minimize-pressed" x="210" y="48" width="16" height="16" rx="3" fill="#d0d0d0"/>
  <rect id="decoration-button-minimize-deactivated" x="230" y="48" width="16" height="16" rx="3" fill="#8a8078"/>
</svg>
"""


def auroraerc(text: str, inactive: str = "180,176,168") -> str:
    return f"""[General]
ActiveTextColor={text}
InactiveTextColor={inactive}
UseTextShadow=false
TitleAlignment=Left
TitleVerticalAlignment=Center
Animation=0
DecorationPosition=0
ButtonWidth=18
ButtonHeight=18
ButtonWidthClose=18
ButtonSpacing=4
ButtonMarginTop=5
TitleEdgeLeft=8
TitleEdgeRight=8
TitleEdgeTop=0
TitleEdgeBottom=0
TitleBorderLeft=0
TitleBorderRight=0
TitleBorderTop=0
TitleBorderBottom=0
TitleHeight=28
BorderLeft=6
BorderRight=6
BorderBottom=6
PaddingLeft=6
PaddingRight=6
PaddingTop=2
PaddingBottom=2
"""


def aurorae_meta(display: str, plugin: str) -> str:
    return f"""[Desktop Entry]
Name=SurfOS {display}
Comment=Original SurfOS window decoration
X-KDE-PluginInfo-Name={plugin}
X-KDE-PluginInfo-Author=SurfOS contributors
X-KDE-PluginInfo-Version=0.1.0
X-KDE-PluginInfo-License=GPL-3.0-or-later
"""


def icon_index(display: str, inherits: str) -> str:
    return f"""[Icon Theme]
Name=SurfOS {display}
Comment=Original SurfOS icons
Inherits={inherits}
Example=surfos-cove
Directories=scalable/apps,scalable/places

[scalable/apps]
Size=48
MinSize=16
MaxSize=512
Type=Scalable
Context=Applications

[scalable/places]
Size=48
MinSize=16
MaxSize=512
Type=Scalable
Context=Places
"""


def cursor_index(display: str) -> str:
    return f"""[Icon Theme]
Name=SurfOS {display} Pointers
Comment=Original SurfOS pointers
Inherits=breeze_cursors
"""


def sound_index(display: str) -> str:
    return f"""[Sound Theme]
Name=SurfOS {display}
Inherits=
Directories=stereo

[stereo]
OutputProfile=stereo
"""


def wallpaper_meta(display: str) -> str:
    return f"""{{
  "KPlugin": {{
    "Authors": [{{"Name": "SurfOS contributors"}}],
    "Id": "SurfOS{display}",
    "License": "GPL-3.0-or-later",
    "Name": "SurfOS {display}"
  }}
}}
"""


def look_and_feel(style_id: str, meta: dict) -> str:
    return f"""[kdeglobals][General]
ColorScheme={meta["scheme"]}

[kdeglobals][Icons]
Theme=surfos-{style_id}

[kwinrc][org.kde.kdecoration2]
library={meta["decoration_library"]}
theme={meta["decoration_theme"]}

[kwinrc][org.kde.kdecoration3]
library={meta["decoration_library"]}
theme={meta["decoration_theme"]}

[plasmarc][Theme]
name=surfos-{style_id}

[kcminputrc][Mouse]
cursorTheme={meta["cursor"]}
"""


def lnf_metadata(style_id: str, display: str) -> str:
    return f"""{{
  "KPackageStructure": "Plasma/LookAndFeel",
  "KPlugin": {{
    "Authors": [{{"Name": "SurfOS contributors"}}],
    "Id": "org.surfos.{style_id}",
    "License": "GPL-3.0-or-later",
    "Name": "SurfOS {display}",
    "Version": "0.1.0"
  }}
}}
"""


def write(path: Path, data: str | bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(data, str):
        path.write_text(data, encoding="utf-8")
    else:
        path.write_bytes(data)


def crest_sounds() -> dict[str, bytes]:
    login = seq([tone([392.0], 0.16), tone([587.33], 0.22, 0.24)])
    logout = seq([tone([587.33], 0.14, 0.22), tone([329.63], 0.2, 0.22)])
    bell = tone([880.0], 0.12, 0.22)
    warning = seq([tone([220.0], 0.12, 0.3), tone([0.0], 0.04, 0.0), tone([220.0], 0.16, 0.3)])
    error = tone([146.83, 440.0], 0.22, 0.2)
    return {
        "desktop-login.wav": wav(login),
        "desktop-logout.wav": wav(logout),
        "bell.wav": wav(bell),
        "dialog-warning.wav": wav(warning),
        "dialog-error.wav": wav(error),
    }


def square_tone(freq: float, duration: float, volume: float = 0.2, rate: int = 44100) -> list[float]:
    """Soft square wave from odd harmonics. Original synthesis, not a sampled recording."""
    n = int(rate * duration)
    weights = ((1, 1.0), (3, 1.0 / 3.0), (5, 1.0 / 5.0), (7, 1.0 / 7.0))
    scale = sum(weight for _, weight in weights)
    out: list[float] = []
    for i in range(n):
        t = i / rate
        attack = min(1.0, t / 0.006)
        release = min(1.0, max(0.0, (duration - t) / 0.03))
        sample = 0.0
        for harmonic, weight in weights:
            sample += weight * math.sin(2 * math.pi * freq * harmonic * t)
        out.append(sample / scale * attack * release * volume)
    return out


def nightwave_sounds() -> dict[str, bytes]:
    gap = tone([0.0], 0.03, 0.0)
    login = seq(
        [
            square_tone(220.0, 0.09),
            gap,
            square_tone(277.18, 0.09),
            gap,
            square_tone(329.63, 0.09),
            gap,
            square_tone(440.0, 0.16, 0.18),
        ]
    )
    logout = seq(
        [
            square_tone(440.0, 0.08, 0.16),
            gap,
            square_tone(329.63, 0.08, 0.16),
            gap,
            square_tone(196.0, 0.16, 0.18),
        ]
    )
    bell = square_tone(987.77, 0.11, 0.16)
    warning = seq([square_tone(110.0, 0.1, 0.22), gap, square_tone(110.0, 0.14, 0.22)])
    error = seq([square_tone(103.83, 0.12, 0.2), square_tone(155.56, 0.16, 0.18)])
    return {
        "desktop-login.wav": wav(login),
        "desktop-logout.wav": wav(logout),
        "bell.wav": wav(bell),
        "dialog-warning.wav": wav(warning),
        "dialog-error.wav": wav(error),
    }


def lumen_sounds() -> dict[str, bytes]:
    login = tone([523.25], 0.45, 0.16)
    logout = tone([349.23], 0.4, 0.14)
    bell = tone([659.25], 0.18, 0.14)
    warning = tone([311.13], 0.28, 0.16)
    error = tone([196.0], 0.3, 0.16)
    return {
        "desktop-login.wav": wav(login),
        "desktop-logout.wav": wav(logout),
        "bell.wav": wav(bell),
        "dialog-warning.wav": wav(warning),
        "dialog-error.wav": wav(error),
    }


def generate(out: Path) -> None:
    wallpapers = {
        "crest": ("SurfOSCrest", crest_wallpaper()),
        "lumen": ("SurfOSLumen", lumen_wallpaper()),
        "drift": ("SurfOSDrift", drift_wallpaper()),
        "keel": ("SurfOSKeel", keel_wallpaper()),
        "nightwave": ("SurfOSNightwave", nightwave_wallpaper()),
    }
    for style_id, (folder, blob) in wallpapers.items():
        write(out / "wallpapers" / folder / "contents" / "images" / "1280x720.png", blob)
        write(
            out / "wallpapers" / folder / "metadata.json",
            wallpaper_meta(STYLES[style_id]["display"]),
        )

    for style_id, meta in STYLES.items():
        write(
            out / "color-schemes" / f"{meta['scheme']}.colors",
            color_scheme(f"SurfOS {meta['display']}", meta["scheme"], SCHEMES[style_id]),
        )
        write(out / "surfos" / "styles" / style_id / "manifest.toml", manifest(style_id, meta))
        if meta["completeness"] == "scaffold":
            write(
                out / "surfos" / "styles" / style_id / "SCAFFOLD",
                "Color scheme, wallpaper, and desktop-theme shell only.\n"
                "Pointers, sounds, and window decorations still fall back.\n",
            )
        theme = out / "plasma" / "desktoptheme" / f"surfos-{style_id}"
        write(theme / "metadata.json", plasma_metadata(style_id, meta["display"]))
        write(theme / "widgets" / "panel-background.svg", panel_svg(style_id))
        write(theme / "dialogs" / "background.svg", dialog_svg(style_id))
        lnf = out / "plasma" / "look-and-feel" / f"org.surfos.{style_id}"
        write(lnf / "metadata.json", lnf_metadata(style_id, meta["display"]))
        write(lnf / "contents" / "defaults", look_and_feel(style_id, meta))

    for style_id, top, button, edge, text in (
        ("crest", "#0e4e56", "#d4654a", "#147a78", "244,239,228"),
        ("lumen", "#243531", "#c46b4a", "#3f8f86", "246,244,239"),
        ("nightwave", "#000000", "#FF2E88", "#00E5FF", "244,247,255"),
    ):
        base = out / "aurorae" / "themes" / f"surfos-{style_id}"
        write(base / "decoration.svg", aurorae_svg(top, button, edge))
        if style_id == "nightwave":
            write(base / "decoration-inactive.svg", aurorae_svg("#000000", "#6e2450", "#086878"))
            write(base / "auroraerc", auroraerc(text, "210,214,220"))
        else:
            write(base / "decoration-inactive.svg", aurorae_svg("#5c6562", "#8a8078", "#6d7672"))
            write(base / "auroraerc", auroraerc(text))
        write(base / "metadata.desktop", aurorae_meta(STYLES[style_id]["display"], f"surfos-{style_id}"))

    for style_id in ("crest", "lumen", "nightwave"):
        svg_map = icons(PALETTES[style_id])
        theme = out / "icons" / f"surfos-{style_id}"
        inherits = "breeze,hicolor" if style_id == "crest" else "surfos-crest,breeze,hicolor"
        write(theme / "index.theme", icon_index(STYLES[style_id]["display"], inherits))
        for name, svg in svg_map.items():
            if name in {"folder", "user-trash", "user-home", "start-here"}:
                write(theme / "scalable" / "places" / f"{name}.svg", svg)
            else:
                write(theme / "scalable" / "apps" / f"{name}.svg", svg)
        if style_id == "crest":
            for name, svg in svg_map.items():
                if name.startswith("surfos-") or name == "start-here":
                    write(out / "icons" / "hicolor" / "scalable" / "apps" / f"{name}.svg", svg)
                if name in {"folder", "user-trash", "user-home"}:
                    write(out / "icons" / "hicolor" / "scalable" / "places" / f"{name}.svg", svg)

    for style_id, inherits in (("drift", "surfos-crest,breeze,hicolor"), ("keel", "surfos-crest,breeze,hicolor")):
        write(
            out / "icons" / f"surfos-{style_id}" / "index.theme",
            icon_index(STYLES[style_id]["display"], inherits),
        )

    for style_id, fill_rgb, edge in (
        ("crest", (230, 194, 122), (14, 78, 86)),
        ("lumen", (26, 28, 25), (63, 143, 134)),
        ("nightwave", (0, 229, 255), (255, 46, 136)),
    ):
        cdir = out / "icons" / f"surfos-{style_id}-cursors"
        write(cdir / "index.theme", cursor_index(STYLES[style_id]["display"]))
        width, height, pixels = cursor_pixels(fill_rgb, edge, 2)
        blob = xcursor(width, height, 2, 2, pixels)
        for name in ("left_ptr", "arrow", "default", "top_left_arrow", "right_ptr"):
            write(cdir / "cursors" / name, blob)

    for style_id, sounds in (
        ("crest", crest_sounds()),
        ("lumen", lumen_sounds()),
        ("nightwave", nightwave_sounds()),
    ):
        sdir = out / "sounds" / f"surfos-{style_id}"
        write(sdir / "index.theme", sound_index(STYLES[style_id]["display"]))
        for name, blob in sounds.items():
            write(sdir / "stereo" / name, blob)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if args.check:
        import filecmp
        import shutil
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            generate(Path(tmp))
            if not args.out.exists():
                print("theme output is missing", file=sys.stderr)
                return 1
            diff = filecmp.dircmp(tmp, args.out)
            mismatches: list[str] = []

            def walk(dcmp: filecmp.dircmp, prefix: str) -> None:
                for name in dcmp.left_only:
                    mismatches.append(f"missing {prefix}{name}")
                for name in dcmp.right_only:
                    mismatches.append(f"unexpected {prefix}{name}")
                for name in dcmp.funny_files:
                    mismatches.append(f"unreadable {prefix}{name}")
                for name in dcmp.diff_files:
                    mismatches.append(f"differs {prefix}{name}")
                for name, sub in dcmp.subdirs.items():
                    walk(sub, f"{prefix}{name}/")

            walk(diff, "")
            if mismatches:
                print("\n".join(mismatches), file=sys.stderr)
                return 1
        return 0
    if args.out.exists():
        import shutil

        shutil.rmtree(args.out)
    generate(args.out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
