#!/usr/bin/env python3
"""Generates every Relay icon from one glyph definition.

The mark: a pointer with two "remote click" ripples at its tip, white on an
indigo-to-violet tile. Outputs:

- desktop/crates/relay-agent/icons/icon.{png,icns,ico}   app icons
- desktop/crates/relay-agent/icons/tray-{mac,win}.rgba   44x44 tray glyphs
- android/app/src/main/res/drawable/ic_launcher_foreground.xml
- docs/brand/relay-logo.svg                               reference artwork

Run from the repo root: python3 scripts/make_icons.py (needs Pillow; icns via
macOS iconutil).
"""

import math
import os
import shutil
import subprocess
import tempfile

from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INDIGO = (79, 70, 229)
VIOLET = (147, 51, 234)

# ---- glyph, in a 108-unit canvas (Android adaptive icon space) ------------
# Pointer outline relative to its tip, before scaling.
POINTER = [(0, 0), (0, 38), (10, 29), (17, 43.5), (23.5, 40.8), (16.5, 26.6), (29, 26.6)]
RIPPLES = [11.0, 19.0]  # radii around the tip
RIPPLE_WIDTH = 4.6
JOIN = 1.6  # rounding of the pointer corners (stroke width)
ARC_FROM, ARC_TO = 180.0, 270.0  # degrees, screen coordinates (y down)


def glyph(scale=0.84, center=(54.0, 54.0)):
    """Returns (pointer polygon, [(cx, cy, r)], ripple width, join) placed so
    the glyph's bounding box is centred on `center`."""
    # Raw bbox with the tip at the origin.
    xs = [p[0] for p in POINTER] + [-RIPPLES[-1] - RIPPLE_WIDTH / 2]
    ys = [p[1] for p in POINTER] + [-RIPPLES[-1] - RIPPLE_WIDTH / 2]
    cx_raw = (min(xs) + max(xs)) / 2
    cy_raw = (min(ys) + max(ys)) / 2
    tip = (center[0] - cx_raw * scale, center[1] - cy_raw * scale)
    pointer = [(tip[0] + x * scale, tip[1] + y * scale) for x, y in POINTER]
    ripples = [(tip[0], tip[1], r * scale) for r in RIPPLES]
    return pointer, ripples, RIPPLE_WIDTH * scale, JOIN * scale


def draw_glyph(img, unit, offset=(0, 0), color=(255, 255, 255, 255), scale=0.84, center=(54, 54)):
    """Draws the glyph onto `img`; `unit` = pixels per canvas unit."""
    d = ImageDraw.Draw(img)
    pointer, ripples, rw, join = glyph(scale, center)
    tx = lambda p: (offset[0] + p[0] * unit, offset[1] + p[1] * unit)
    pts = [tx(p) for p in pointer]
    d.polygon(pts, fill=color)
    jw = max(1, round(join * unit))
    d.line(pts + [pts[0]], fill=color, width=jw, joint="curve")
    for x, y in pts:
        d.ellipse([x - jw / 2, y - jw / 2, x + jw / 2, y + jw / 2], fill=color)
    for i, (cx, cy, r) in enumerate(ripples):
        c = color if i == 0 else color[:3] + (round(color[3] * 0.72),)
        x, y = tx((cx, cy))
        R = r * unit
        w = max(1, round(rw * unit))
        layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
        ld = ImageDraw.Draw(layer)
        ld.arc([x - R - w / 2, y - R - w / 2, x + R + w / 2, y + R + w / 2], ARC_FROM, ARC_TO, fill=c, width=w)
        for a in (ARC_FROM, ARC_TO):  # round caps
            ex = x + R * math.cos(math.radians(a))
            ey = y + R * math.sin(math.radians(a))
            ld.ellipse([ex - w / 2, ey - w / 2, ex + w / 2, ey + w / 2], fill=c)
        img.alpha_composite(layer)


def gradient(size):
    img = Image.new("RGBA", (size, size))
    px = img.load()
    for y in range(size):
        for x in range(size):
            t = (x + (size - 1 - y)) / (2 * (size - 1))  # bottom-left -> top-right
            t = 1 - t
            px[x, y] = tuple(round(INDIGO[i] + (VIOLET[i] - INDIGO[i]) * (1 - t)) for i in range(3)) + (255,)
    return img


def tile(size, inset_ratio, radius_ratio, ss=4):
    """Gradient rounded tile with the glyph, supersampled for clean edges."""
    S = size * ss
    inset = round(S * inset_ratio)
    body = S - 2 * inset
    canvas = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    grad = gradient(256).resize((body, body), Image.BICUBIC)
    mask = Image.new("L", (body, body), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, body - 1, body - 1], radius=round(body * radius_ratio), fill=255)
    canvas.paste(grad, (inset, inset), mask)
    # The glyph spans the 108-unit canvas mapped onto the tile body.
    draw_glyph(canvas, unit=body / 108, offset=(inset, inset), scale=1.1)
    return canvas.resize((size, size), Image.LANCZOS)


def glyph_only(size, color, ss=8, scale=1.32):
    S = size * ss
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw_glyph(img, unit=S / 108, color=color, scale=scale)
    return img.resize((size, size), Image.LANCZOS)


def tray_windows(size=44, ss=8):
    S = size * ss
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    grad = gradient(128).resize((S, S), Image.BICUBIC)
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=round(S * 0.24), fill=255)
    img.paste(grad, (0, 0), mask)
    draw_glyph(img, unit=S / 108, scale=1.12)
    return img.resize((size, size), Image.LANCZOS)


def android_vector():
    pointer, ripples, rw, join = glyph()
    f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
    pdata = "M" + " L".join(f"{f(x)},{f(y)}" for x, y in pointer) + " Z"
    arcs = []
    for i, (cx, cy, r) in enumerate(ripples):
        sx, sy = cx + r * math.cos(math.radians(ARC_FROM)), cy + r * math.sin(math.radians(ARC_FROM))
        ex, ey = cx + r * math.cos(math.radians(ARC_TO)), cy + r * math.sin(math.radians(ARC_TO))
        alpha = "FF" if i == 0 else "B8"
        arcs.append(
            f'    <path\n        android:fillColor="#00000000"\n        android:strokeColor="#{alpha}FFFFFF"\n'
            f'        android:strokeWidth="{f(rw)}"\n        android:strokeLineCap="round"\n'
            f'        android:pathData="M{f(sx)},{f(sy)} A{f(r)},{f(r)} 0 0,1 {f(ex)},{f(ey)}" />'
        )
    return f'''<?xml version="1.0" encoding="utf-8"?>
<!-- Generated by scripts/make_icons.py: pointer + two click ripples, inside
     the 66dp safe zone of the 108dp adaptive-icon canvas. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="108dp"
    android:height="108dp"
    android:viewportWidth="108"
    android:viewportHeight="108">
    <path
        android:fillColor="#FFFFFFFF"
        android:strokeColor="#FFFFFFFF"
        android:strokeWidth="{f(join)}"
        android:strokeLineJoin="round"
        android:pathData="{pdata}" />
{chr(10).join(arcs)}
</vector>
'''


def svg():
    pointer, ripples, rw, join = glyph(scale=1.0)
    f = lambda v: f"{v:.2f}"
    pdata = "M" + " L".join(f"{f(x)},{f(y)}" for x, y in pointer) + " Z"
    arcs = ""
    for i, (cx, cy, r) in enumerate(ripples):
        sx, sy = cx + r * math.cos(math.radians(ARC_FROM)), cy + r * math.sin(math.radians(ARC_FROM))
        ex, ey = cx + r * math.cos(math.radians(ARC_TO)), cy + r * math.sin(math.radians(ARC_TO))
        op = "1" if i == 0 else "0.72"
        arcs += (f'  <path d="M{f(sx)},{f(sy)} A{f(r)},{f(r)} 0 0,1 {f(ex)},{f(ey)}" fill="none" stroke="#fff" '
                 f'stroke-opacity="{op}" stroke-width="{f(rw)}" stroke-linecap="round"/>\n')
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108" width="512" height="512">
  <defs>
    <linearGradient id="g" x1="0" y1="1" x2="1" y2="0">
      <stop offset="0" stop-color="#4F46E5"/>
      <stop offset="1" stop-color="#9333EA"/>
    </linearGradient>
  </defs>
  <rect width="108" height="108" rx="24" fill="url(#g)"/>
  <path d="{pdata}" fill="#fff" stroke="#fff" stroke-width="{f(join)}" stroke-linejoin="round"/>
{arcs}</svg>
'''


def main():
    icons = os.path.join(ROOT, "desktop/crates/relay-agent/icons")
    # macOS-style tile: body ~80% of the canvas, continuous corners.
    mac = tile(1024, inset_ratio=0.098, radius_ratio=0.225)
    mac.save(os.path.join(icons, "icon.png"))

    iconset = tempfile.mkdtemp(suffix=".iconset")
    for s in (16, 32, 128, 256, 512):
        tile(s, 0.098, 0.225).save(os.path.join(iconset, f"icon_{s}x{s}.png"))
        tile(s * 2, 0.098, 0.225).save(os.path.join(iconset, f"icon_{s}x{s}@2x.png"))
    if shutil.which("iconutil"):
        subprocess.run(["iconutil", "-c", "icns", iconset, "-o", os.path.join(icons, "icon.icns")], check=True)
    shutil.rmtree(iconset)

    # Windows: full-bleed tile.
    win = tile(256, inset_ratio=0.0, radius_ratio=0.2)
    win.save(os.path.join(icons, "icon.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])

    # Tray glyphs as raw RGBA (44x44) for tray-icon.
    with open(os.path.join(icons, "tray-mac.rgba"), "wb") as fh:
        fh.write(glyph_only(44, (0, 0, 0, 255)).tobytes())
    with open(os.path.join(icons, "tray-win.rgba"), "wb") as fh:
        fh.write(tray_windows().tobytes())

    with open(os.path.join(ROOT, "android/app/src/main/res/drawable/ic_launcher_foreground.xml"), "w") as fh:
        fh.write(android_vector())

    os.makedirs(os.path.join(ROOT, "docs/brand"), exist_ok=True)
    with open(os.path.join(ROOT, "docs/brand/relay-logo.svg"), "w") as fh:
        fh.write(svg())
    mac.resize((512, 512), Image.LANCZOS).save(os.path.join(ROOT, "docs/brand/relay-logo.png"))
    print("icons written")


if __name__ == "__main__":
    main()
