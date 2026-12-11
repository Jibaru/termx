#!/usr/bin/env python3
"""Generates the termx app icon ("Island Prompt", Graphite design).

Usage, from the repository root:

    python3 scripts/icons/generate.py sources    the SVG sources and Icon.icon
    python3 scripts/icons/generate.py platform   every icon Tauri bundles
    python3 scripts/icons/generate.py verify     lists what icon.icns and icon.ico hold
    python3 scripts/icons/generate.py            all three, in that order

`sources` writes, under apps/desktop/src-tauri/icons/:

- source/icon.svg: the master, a 1024 canvas with an 824 superellipse body
  centred on Apple's macOS icon grid, in three groups (#background, #glass,
  #foreground). The README banner (scripts/readme-assets) inlines it too.
- source/icon-small.svg: the same art simplified for 16 and 32 px: a bigger
  amber dot, a thicker chevron and cursor, no title line on the island.
- source/appearances/icon-{light,dark,clear,tinted}.svg: the macOS 26
  appearances, for reference and for future use. Light is the master.
- source/layers/{1-background,2-glass,3-foreground}.svg: flat layers without
  fake shadows or highlights, for Apple's Icon Composer.
- Icon.icon/: an Icon Composer document made from those layers, which the
  Tauri bundler compiles with `actool` (Xcode 26 or newer) into the
  Liquid Glass icon of macOS 26. See "App icon" in CONTRIBUTING.md.

`platform` runs `pnpm tauri icon` on the master, writes app-icon.png,
deletes the Android, iOS and Microsoft Store outputs, then rebuilds the small
sizes from the small art: 32x32.png, the 16 and 32 pt entries of icon.icns
(with `iconutil`) and the 16, 24 and 32 px entries of icon.ico.

Needs python3 (standard library only), rsvg-convert (librsvg), ImageMagick 7
(`magick`), and on macOS `iconutil` for icon.icns.
"""

import json
import math
import os
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
TAURI = os.path.join(ROOT, "apps", "desktop", "src-tauri")
ICONS = os.path.join(TAURI, "icons")
SOURCE = os.path.join(ICONS, "source")
MASTER = os.path.join(SOURCE, "icon.svg")
SMALL = os.path.join(SOURCE, "icon-small.svg")
ICON_COMPOSER = os.path.join(ICONS, "Icon.icon")

# --- geometry -----------------------------------------------------------------

C, A = 512, 412  # centre and half size of the 824 body


def squircle(cx=C, cy=C, a=A, n=5.0, steps=360):
    """A superellipse |x|^n + |y|^n = a^n: the shape of a macOS icon."""
    pts = []
    for i in range(steps):
        t = 2 * math.pi * i / steps
        ct, st = math.cos(t), math.sin(t)
        x = cx + a * math.copysign(abs(ct) ** (2 / n), ct)
        y = cy + a * math.copysign(abs(st) ** (2 / n), st)
        pts.append(f"{x:.2f},{y:.2f}")
    return "M" + " L".join(pts) + " Z"


BODY = squircle()

# --- palettes, one per macOS 26 appearance ------------------------------------
# Graphite (apps/desktop/src/theme/palette.ts): a graphite tile, white glyphs,
# the system blue for the cursor and amber, the colour of attention, for the
# dot on the island.

BLUE = ("#5aa8ff", "#0a84ff")
AMBER = "#ff9f0a"
PAL = {
    "light": dict(t0="#50555d", t1="#26292e", top=.22, glyph="#ffffff", g2="#e4e8ee",
                  acc=BLUE, amber=AMBER, pane=.13, rim=.55, glow=.35, shadow=.30, tile_op=1),
    "dark": dict(t0="#2a2c30", t1="#0e0f11", top=.12, glyph="#f5f6f8", g2="#d5d9e0",
                 acc=("#62adff", "#3d96ff"), amber=AMBER, pane=.10, rim=.42, glow=.6, shadow=.45,
                 tile_op=1),
    "clear": dict(t0="#ffffff", t1="#ffffff", top=.30, glyph="#ffffff", g2="#f0f2f5",
                  acc=("#ffffff", "#eef1f5"), amber="#ffffff", pane=.16, rim=.7, glow=0, shadow=.18,
                  tile_op=.16),
    "tinted": dict(t0="#1d3a5c", t1="#0d1b2c", top=.10, glyph="#cfe4ff", g2="#a9cbf2",
                   acc=("#9ccaff", "#7fb6f5"), amber="#cfe4ff", pane=.10, rim=.4, glow=0, shadow=.35,
                   tile_op=1),
}


def defs(p):
    a0, a1 = p["acc"]
    return f"""
  <defs>
    <clipPath id="body"><path d="{BODY}"/></clipPath>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{p['t0']}"/><stop offset="1" stop-color="{p['t1']}"/></linearGradient>
    <radialGradient id="sheen" cx=".5" cy="0" r=".9">
      <stop offset="0" stop-color="#fff" stop-opacity="{p['top']}"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
    <linearGradient id="rim" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#fff" stop-opacity="{p['rim']}"/>
      <stop offset=".35" stop-color="#fff" stop-opacity=".04"/>
      <stop offset=".8" stop-color="#fff" stop-opacity=".02"/>
      <stop offset="1" stop-color="#fff" stop-opacity="{p['rim']*.45:.2f}"/></linearGradient>
    <linearGradient id="glyph" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{p['glyph']}"/><stop offset="1" stop-color="{p['g2']}"/></linearGradient>
    <linearGradient id="acc" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{a0}"/><stop offset="1" stop-color="{a1}"/></linearGradient>
    <linearGradient id="pane" x1="0" y1="0" x2=".3" y2="1">
      <stop offset="0" stop-color="#fff" stop-opacity="{p['pane']*1.5:.3f}"/>
      <stop offset="1" stop-color="#fff" stop-opacity="{p['pane']*.6:.3f}"/></linearGradient>
    <filter id="drop" x="-20%" y="-20%" width="140%" height="150%">
      <feGaussianBlur stdDeviation="14"/></filter>
    <filter id="soft" x="-30%" y="-30%" width="160%" height="160%">
      <feGaussianBlur stdDeviation="9"/></filter>
    <filter id="glowf" x="-60%" y="-60%" width="220%" height="220%">
      <feGaussianBlur stdDeviation="22"/></filter>
  </defs>"""


def background(p):
    return f"""
  <g id="background">
    <path d="{BODY}" transform="translate(0 10)" fill="#000" opacity="{p['shadow']}" filter="url(#drop)"/>
    <path d="{BODY}" fill="url(#tile)" opacity="{p['tile_op']}"/>
    <path d="{BODY}" fill="url(#sheen)"/>
    <path d="{BODY}" fill="none" stroke="url(#rim)" stroke-width="4" clip-path="url(#body)"/>
  </g>"""


def glass_rect(x, y, w, h, r, p, fill="url(#pane)"):
    shadow = (f'<rect x="{x}" y="{y+14}" width="{w}" height="{h}" rx="{r}" fill="#000" '
              f'opacity="{p["shadow"]*.9:.2f}" filter="url(#soft)"/>') if p["shadow"] else ""
    rim = (f'\n    <rect x="{x+1.5}" y="{y+1.5}" width="{w-3}" height="{h-3}" rx="{r-1.5}" fill="none" '
           f'stroke="url(#rim)" stroke-width="3"/>') if p["rim"] else ""
    return f"""{shadow}
    <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{fill}"/>{rim}"""


def chevron(pts, w, p):
    d = "M" + " L".join(f"{a},{b}" for a, b in pts)
    shadow = (f'<path d="{d}" transform="translate(0 10)" fill="none" stroke="#000" stroke-width="{w}" '
              f'stroke-linecap="round" stroke-linejoin="round" opacity="{p["shadow"]:.2f}" '
              f'filter="url(#soft)"/>') if p["shadow"] else ""
    return f"""{shadow}
    <path d="{d}" fill="none" stroke="url(#glyph)" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/>"""


def cursor(x, y, w, h, r, p):
    glow = (f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{p["acc"][1]}" '
            f'opacity="{p["glow"]}" filter="url(#glowf)"/>') if p["glow"] else ""
    highlight = (f'\n    <rect x="{x+2}" y="{y+2}" width="{w-4}" height="{h*.42:.1f}" rx="{r-2}" fill="#fff" '
                 f'opacity=".22"/>') if p["rim"] else ""
    return f"""{glow}
    <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="url(#acc)"/>{highlight}"""


def dot(cx, cy, r, color):
    return f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="{color}"/>'


def island_prompt(p):
    """The Attention Island (a glass pill with an amber dot) over a prompt."""
    small = p.get("small")
    glass = glass_rect(332, 214, 360, 96, 48, p)
    title = ("" if small else
             f'<rect x="436" y="253" width="196" height="18" rx="9" fill="{p["glyph"]}" opacity=".38"/>')
    fg = (dot(392, 262, 26 if small else 20, p["amber"]) + title +
          chevron([(316, 430), (486, 572), (316, 714)], 112 if small else 96, p) +
          cursor(552, 642, 196, 96 if small else 80, 26, p))
    return glass, fg


# --- documents ----------------------------------------------------------------

MASTER_HEADER = """
<!--
  termx app icon: "Island Prompt", Graphite design. GENERATED by
  scripts/icons/generate.py; edit that script, not this file.
  1024 canvas, 824 px superellipse body (n=5) centred on the macOS icon grid,
  in three groups: #background, #glass, #foreground.
  Palette (apps/desktop/src/theme/palette.ts): graphite tile #50555d to
  #26292e, white glyphs, system blue cursor #5aa8ff to #0a84ff, amber
  attention dot #ff9f0a on a frosted glass island.
  icon-small.svg is the same art simplified for 16 and 32 px.
  Regenerate every platform icon (from the repo root):
    python3 scripts/icons/generate.py
  It writes these sources, runs `pnpm tauri icon` on this file, writes
  src-tauri/app-icon.png, deletes the mobile/Store outputs (icons/android,
  icons/ios, icons/Square*Logo.png, icons/StoreLogo.png) and rebuilds the
  16/32 px entries of 32x32.png, icon.icns and icon.ico from icon-small.svg.
  Then `pnpm readme:assets banner` for the README banner.
-->"""


def icon_svg(variant, small=False, header=None):
    p = dict(PAL[variant], small=small)
    glass, fg = island_prompt(p)
    note = header or (f"\n  <!-- termx app icon, {variant} appearance{', small sizes' if small else ''}. "
                      "GENERATED by scripts/icons/generate.py. -->")
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">{note}{defs(p)}{background(p)}
  <g id="glass">{glass}
  </g>
  <g id="foreground">{fg}
  </g>
</svg>
"""


def flat_layers():
    """Flat layers for Icon Composer: no fake shadows or highlights, the system adds them."""
    p = dict(PAL["light"], glow=0, shadow=0, rim=0)
    glass, fg = island_prompt(p)
    head = '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">'
    d = defs(p)
    return {
        "1-background": f'{head}{d}\n  <rect width="1024" height="1024" fill="url(#tile)"/>\n</svg>\n',
        "2-glass": f'{head}{d}{glass.replace("url(#pane)", "#ffffff")}\n</svg>\n',
        "3-foreground": f'{head}{d}{fg}\n</svg>\n',
    }


# Icon Composer document. The bundler (tauri-bundler 2.10+) compiles it with
# `actool` into Assets.car and sets CFBundleIconName; icon.icns stays the
# CFBundleIconFile fallback for macOS 15 and older. Its canvas is the body of
# the icon (the system adds the margin of the grid), so the layers are cropped
# to the 824 body and the tile gradient is the fill of the document. The first
# group is the front one.
def srgb(hex_colour):
    r, g, b = (int(hex_colour[i:i + 2], 16) / 255 for i in (1, 3, 5))
    return f"srgb:{r:.5f},{g:.5f},{b:.5f},1.00000"


def icon_json():
    def group(name, image, opacity=None):
        layer = {
            "blend-mode": "normal",
            "glass": True,
            "hidden": False,
            "image-name": image,
            "name": name,
            "position": {"scale": 1, "translation-in-points": [0, 0]},
        }
        if opacity is not None:
            layer["opacity"] = opacity
        return {
            "layers": [layer],
            "name": name,
            "shadow": {"kind": "neutral", "opacity": 0.5},
            "translucency": {"enabled": True, "value": 0.5},
        }

    doc = {
        "fill": {
            "linear-gradient": [srgb(PAL["light"]["t0"]), srgb(PAL["light"]["t1"])],
            "orientation": {"start": {"x": 0.5, "y": 0}, "stop": {"x": 0.5, "y": 1}},
        },
        "groups": [group("Foreground", "foreground.png"), group("Glass", "glass.png", 0.6)],
        "supported-platforms": {"squares": "shared"},
    }
    return json.dumps(doc, indent=2) + "\n"


# --- helpers ------------------------------------------------------------------


def run(*args, cwd=ROOT):
    print("+", " ".join(args), flush=True)
    subprocess.run(args, check=True, cwd=cwd)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def render(svg, png, size):
    run("rsvg-convert", "-w", str(size), "-h", str(size), svg, "-o", png)


# PNGs without timestamps or other metadata, so a rebuild changes no bytes.
PNG_CLEAN = ["-strip", "-define", "png:exclude-chunks=date,time,tIME"]


def rel(path):
    return os.path.relpath(path, ROOT)


# --- steps --------------------------------------------------------------------


def sources():
    write(MASTER, icon_svg("light", header=MASTER_HEADER))
    write(SMALL, icon_svg("light", small=True))
    for variant in PAL:
        write(os.path.join(SOURCE, "appearances", f"icon-{variant}.svg"), icon_svg(variant))
    layers = flat_layers()
    for name, text in layers.items():
        write(os.path.join(SOURCE, "layers", f"{name}.svg"), text)

    shutil.rmtree(ICON_COMPOSER, ignore_errors=True)
    assets = os.path.join(ICON_COMPOSER, "Assets")
    os.makedirs(assets)
    write(os.path.join(ICON_COMPOSER, "icon.json"), icon_json())
    body = f'viewBox="{C - A} {C - A} {2 * A} {2 * A}"'
    with tempfile.TemporaryDirectory() as tmp:
        for name, png in (("2-glass", "glass.png"), ("3-foreground", "foreground.png")):
            cropped = os.path.join(tmp, f"{name}.svg")
            write(cropped, layers[name].replace('viewBox="0 0 1024 1024"', body, 1))
            render(cropped, os.path.join(assets, png), 1024)
    print("sources written under", rel(ICONS))


def platform():
    # The Tauri CLI resolves the path from apps/desktop.
    run("pnpm", "tauri", "icon", "src-tauri/icons/source/icon.svg")
    render(MASTER, os.path.join(TAURI, "app-icon.png"), 1024)
    for name in ("android", "ios"):
        shutil.rmtree(os.path.join(ICONS, name), ignore_errors=True)
    for name in os.listdir(ICONS):
        if (name.startswith("Square") and name.endswith("Logo.png")) or name == "StoreLogo.png":
            os.remove(os.path.join(ICONS, name))

    with tempfile.TemporaryDirectory() as tmp:
        def small(size):
            out = os.path.join(tmp, f"small-{size}.png")
            render(SMALL, out, size)
            return out

        def large(size):
            out = os.path.join(tmp, f"large-{size}.png")
            render(MASTER, out, size)
            return out

        # 32x32.png: the window icon on Linux, and a size of the .deb/AppImage.
        run("magick", small(32), *PNG_CLEAN, os.path.join(ICONS, "32x32.png"))

        # icon.icns: replace the 16 pt and 32 pt entries (16, 32, 32, 64 px).
        if shutil.which("iconutil"):
            iconset = os.path.join(tmp, "icon.iconset")
            run("iconutil", "-c", "iconset", os.path.join(ICONS, "icon.icns"), "-o", iconset)
            for name, src in (("icon_16x16.png", small(16)), ("icon_16x16@2x.png", small(32)),
                              ("icon_32x32.png", small(32)), ("icon_32x32@2x.png", large(64))):
                shutil.copyfile(src, os.path.join(iconset, name))
            run("iconutil", "-c", "icns", iconset, "-o", os.path.join(ICONS, "icon.icns"))
        else:
            print("iconutil not found (it needs macOS): icon.icns keeps the sizes `tauri icon` made",
                  file=sys.stderr)

        # icon.ico: the sizes `tauri icon` makes, as PNG entries; 16, 24 and
        # 32 px from the small art, the rest from the master.
        entries = []
        for size, art in ((16, small), (24, small), (32, small), (48, large), (64, large), (256, large)):
            png = os.path.join(tmp, f"ico-{size}.png")
            run("magick", art(size), *PNG_CLEAN, f"PNG32:{png}")
            entries.append((size, png))
        write_ico(os.path.join(ICONS, "icon.ico"), entries)
    print("platform icons written under", rel(ICONS))


def write_ico(path, entries):
    """Packs PNG files into an .ico, one entry each, in the given order."""
    blobs = []
    for size, png in entries:
        with open(png, "rb") as f:
            blobs.append((size, f.read()))
    head = struct.pack("<HHH", 0, 1, len(blobs))
    offset = 6 + 16 * len(blobs)
    directory, data = b"", b""
    for size, blob in blobs:
        dim = 0 if size >= 256 else size
        directory += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(blob), offset + len(data))
        data += blob
    with open(path, "wb") as f:
        f.write(head + directory + data)


# What the icns entry types hold (https://en.wikipedia.org/wiki/Apple_Icon_Image_format).
ICNS_TYPES = {
    "ic04": "16x16 ARGB", "ic05": "32x32 ARGB", "is32": "16x16 RGB", "s8mk": "16x16 mask",
    "il32": "32x32 RGB", "l8mk": "32x32 mask", "info": "metadata",
}


def icns_entries(path):
    with open(path, "rb") as f:
        data = f.read()
    assert data[:4] == b"icns", "not an icns file"
    out, i = [], 8
    while i < len(data):
        kind, length = data[i:i + 4].decode("ascii"), struct.unpack(">I", data[i + 4:i + 8])[0]
        body = data[i + 8:i + length]
        size = ""
        if body[:8] == b"\x89PNG\r\n\x1a\n":
            w, h = struct.unpack(">II", body[16:24])
            size = f"{w}x{h} PNG"
        else:
            size = ICNS_TYPES.get(kind, "")
        out.append(f"{kind} {length - 8} bytes {size}".rstrip())
        i += length
    return out


def ico_entries(path):
    with open(path, "rb") as f:
        data = f.read()
    _, kind, count = struct.unpack("<HHH", data[:6])
    assert kind == 1, "not an ico file"
    out = []
    for n in range(count):
        w, h, _, _, _, bpp, size, offset = struct.unpack("<BBBBHHII", data[6 + 16 * n:22 + 16 * n])
        fmt = "PNG" if data[offset:offset + 4] == b"\x89PNG" else "BMP"
        out.append(f"{w or 256}x{h or 256} {bpp} bpp {fmt} {size} bytes")
    return out


def verify():
    print("icon.icns:")
    for e in icns_entries(os.path.join(ICONS, "icon.icns")):
        print("  ", e)
    print("icon.ico:")
    for e in ico_entries(os.path.join(ICONS, "icon.ico")):
        print("  ", e)


STEPS = {"sources": sources, "platform": platform, "verify": verify}


def main(argv):
    names = argv or ["sources", "platform", "verify"]
    for name in names:
        if name not in STEPS:
            sys.exit(f"unknown step {name!r}; expected one of {', '.join(STEPS)}")
    for name in names:
        STEPS[name]()


if __name__ == "__main__":
    main(sys.argv[1:])
