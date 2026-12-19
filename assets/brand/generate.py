#!/usr/bin/env python3
"""Builds every Litepod icon format from one squircle geometry.

The outline uses the same curve as the panel's `corner-shape: squircle`
(superellipse exponent 4) with a 44-unit corner on the 100-unit tile, and the
pill takes the softer `corner-soft` curve (superellipse(1.3), exponent ~2.46)
so it keeps reading as a capsule instead of a box.

macOS only: renders with headless Google Chrome, then ImageMagick and iconutil.
Run: python3 assets/brand/generate.py
"""

import json
import math
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

OUT = Path(__file__).resolve().parent
CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
ORANGE = '#D4410B'
TILE_N, TILE_R = 4, 44          # corner-shape: squircle
PILL_N = 2 ** 1.3               # corner-soft: superellipse(1.3)
PILL = (34, 42, 52, 36, 18)     # x, y, w, h, r on the 120 grid
ANGLE = -24


def _fmt(v):
    s = f'{v:.2f}'.rstrip('0').rstrip('.')
    return '0' if s == '-0' else s


def squircle(x, y, w, h, r, n, xf=lambda p: p, segs=4):
    """Rounded rect whose corners are quarter superellipses, as cubic Béziers.

    Each quarter is sampled at even polar angles and joined with Hermite
    cubics on the exact tangent, so the corners meet the edges with G1
    continuity. `xf` maps points (an affine transform keeps Béziers exact).
    """
    r = min(r, w / 2, h / 2)
    corners = [(x + w - r, y + h - r, 0), (x + r, y + h - r, 90),
               (x + r, y + r, 180), (x + w - r, y + r, 270)]
    d = []
    for i, (cx, cy, a0) in enumerate(corners):
        pts = []
        for k in range(segs + 1):
            phi = math.radians(a0 + 90 * k / segs)
            c, s = math.cos(phi), math.sin(phi)
            rho = r / (abs(c) ** n + abs(s) ** n) ** (1 / n)
            px, py = rho * c, rho * s
            nx = math.copysign(abs(px) ** (n - 1), px) if abs(px) > 1e-9 else 0.0
            ny = math.copysign(abs(py) ** (n - 1), py) if abs(py) > 1e-9 else 0.0
            ln = math.hypot(nx, ny)
            pts.append((cx + px, cy + py, -ny / ln, nx / ln))
        p0 = xf(pts[0][:2])
        if i == 0 or abs(pts[0][0] - last[0]) + abs(pts[0][1] - last[1]) > 1e-6:
            d.append(f'{"M" if i == 0 else "L"}{_fmt(p0[0])} {_fmt(p0[1])}')
        last = pts[-1][:2]
        for p, q in zip(pts, pts[1:]):
            h3 = math.hypot(q[0] - p[0], q[1] - p[1]) / 3
            c1 = xf((p[0] + p[2] * h3, p[1] + p[3] * h3))
            c2 = xf((q[0] - q[2] * h3, q[1] - q[3] * h3))
            e = xf(q[:2])
            d.append('C' + ' '.join(_fmt(v) for v in (*c1, *c2, *e)))
    return ''.join(d) + 'Z'


def affine(scale=1.0, rotate=0.0, center=(60, 60), to=(60, 60)):
    a = math.radians(rotate)
    ca, sa = math.cos(a), math.sin(a)

    def f(p):
        x, y = p[0] - center[0], p[1] - center[1]
        return (to[0] + scale * (x * ca - y * sa), to[1] + scale * (x * sa + y * ca))
    return f


TILE = squircle(10, 10, 100, 100, TILE_R, TILE_N)
PILL_D = squircle(*PILL, PILL_N)  # drawn with transform="rotate(-24 60 60)"


def pill_path(scale=1.0, to=(60, 60)):
    """The pill with rotation (and scale) baked in."""
    return squircle(*PILL, PILL_N, affine(scale, ANGLE, (60, 60), to))


def svg(body, view='0 0 120 120', size=120, extra=''):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}" '
            f'width="{size}" height="{size}">{extra}{body}</svg>\n')


SVGS = {
    # Padded squircle on transparent: favicon, app icon, avatars.
    'litepod': svg(f'<path d="{TILE}" fill="{ORANGE}"/>'
                   f'<path d="{PILL_D}" fill="#FFFFFF" transform="rotate({ANGLE} 60 60)"/>'),
    # Full-bleed square: for platforms that apply their own mask (iOS, Play, maskable).
    'litepod-full-bleed': svg(f'<rect width="120" height="120" fill="{ORANGE}"/>'
                              f'<path d="{pill_path(1.2)}" fill="#FFFFFF"/>'),
    # One-colour mark with the pill cut out (evenodd), for monochrome uses.
    'litepod-mono': svg(f'<path d="{TILE}{pill_path()}" fill="#000000" fill-rule="evenodd"/>'),
    # Android legacy round icon.
    'litepod-round': svg(f'<circle cx="60" cy="60" r="50" fill="{ORANGE}"/>'
                         f'<path d="{pill_path()}" fill="#FFFFFF"/>'),
    # macOS: 824pt tile on the 1024 grid with the standard drop shadow.
    'litepod-macos': svg(
        f'<path d="{squircle(100, 100, 824, 824, TILE_R * 8.24, TILE_N)}" fill="{ORANGE}" filter="url(#s)"/>'
        f'<path d="{pill_path(8.24, (512, 512))}" fill="#FFFFFF"/>',
        view='0 0 1024 1024', size=1024,
        extra='<defs><filter id="s" x="-10%" y="-10%" width="120%" height="125%">'
              '<feDropShadow dx="0" dy="10" stdDeviation="12" flood-opacity=".3"/></filter></defs>'),
    # Android adaptive foreground: 108dp canvas, the 100-unit tile maps to the 72dp viewport.
    'android-foreground': svg(f'<path d="{pill_path(0.72, (54, 54))}" fill="#FFFFFF"/>',
                              view='0 0 108 108', size=108),
}


def run(*cmd):
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def render(svg_file, png_file, size=1024):
    with tempfile.TemporaryDirectory() as tmp:
        page = Path(tmp) / 'r.html'
        page.write_text(f'<html><body style="margin:0;background:transparent">'
                        f'<img src="{svg_file.as_uri()}" style="display:block;width:{size}px;height:{size}px">'
                        f'</body></html>')
        run(CHROME, '--headless', '--disable-gpu', '--hide-scrollbars',
            '--default-background-color=00000000', f'--window-size={size},{size}',
            f'--screenshot={png_file}', f'--user-data-dir={tmp}/profile', page.as_uri())


def resize(src, dst, size, *, flatten=None, canvas=None):
    cmd = ['magick', str(src), '-filter', 'Lanczos', '-resize', f'{size}x{size}']
    if canvas:  # centre on a wider transparent canvas (Windows wide tile)
        cmd += ['-background', 'none', '-gravity', 'center', '-extent', canvas]
    if flatten:
        cmd += ['-background', flatten, '-alpha', 'remove', '-alpha', 'off']
    dst.parent.mkdir(parents=True, exist_ok=True)
    run(*cmd, str(dst))


def ico(src, dst, sizes):
    """ICO with PNG-compressed entries (valid since Windows Vista); ImageMagick
    stores them as raw bitmaps, about 40x larger."""
    with tempfile.TemporaryDirectory() as tmp:
        blobs = []
        for s in sizes:
            p = Path(tmp) / f'{s}.png'
            resize(src, p, s)
            blobs.append((s, p.read_bytes()))
    head = struct.pack('<HHH', 0, 1, len(blobs))
    offset = len(head) + 16 * len(blobs)
    entries = b''
    for s, data in blobs:
        entries += struct.pack('<BBBBHHII', s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_bytes(head + entries + b''.join(d for _, d in blobs))


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


def main():
    for d in ('svg', 'png', 'jpg', 'webp', 'macos', 'ios', 'android', 'windows', 'web', 'github'):
        shutil.rmtree(OUT / d, ignore_errors=True)

    for name, text in SVGS.items():
        write(OUT / 'svg' / f'{name}.svg', text)

    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        m = {}
        for name in SVGS:
            m[name] = tmp / f'{name}.png'
            render(OUT / 'svg' / f'{name}.svg', m[name])

        icon, bleed = m['litepod'], m['litepod-full-bleed']

        # Generic rasters.
        for s in (16, 32, 48, 64, 128, 256, 512, 1024):
            resize(icon, OUT / 'png' / f'litepod-{s}.png', s)
        resize(bleed, OUT / 'png' / 'litepod-full-bleed-1024.png', 1024)
        resize(m['litepod-mono'], OUT / 'png' / 'litepod-mono-1024.png', 1024)
        for s in (512, 1024):
            resize(icon, OUT / 'jpg' / f'litepod-{s}.jpg', s, flatten='#FFFFFF')
            resize(icon, OUT / 'webp' / f'litepod-{s}.webp', s)
        resize(bleed, OUT / 'jpg' / 'litepod-full-bleed-1024.jpg', 1024, flatten=ORANGE)

        # macOS .icns
        iconset = tmp / 'Litepod.iconset'
        iconset.mkdir()
        for s in (16, 32, 128, 256, 512):
            resize(m['litepod-macos'], iconset / f'icon_{s}x{s}.png', s)
            resize(m['litepod-macos'], iconset / f'icon_{s}x{s}@2x.png', s * 2)
        (OUT / 'macos').mkdir()
        run('iconutil', '-c', 'icns', str(iconset), '-o', str(OUT / 'macos' / 'Litepod.icns'))
        resize(m['litepod-macos'], OUT / 'macos' / 'Litepod-1024.png', 1024)

        # iOS asset catalog (single size; iOS masks it, so no alpha).
        appicon = OUT / 'ios' / 'AppIcon.appiconset'
        resize(bleed, appicon / 'AppIcon-1024.png', 1024, flatten=ORANGE)
        write(appicon / 'Contents.json', json.dumps({
            'images': [{'filename': 'AppIcon-1024.png', 'idiom': 'universal',
                        'platform': 'ios', 'size': '1024x1024'}],
            'info': {'author': 'xcode', 'version': 1}}, indent=2) + '\n')

        # Android
        res = OUT / 'android' / 'res'
        for dpi, k in (('mdpi', 1), ('hdpi', 1.5), ('xhdpi', 2), ('xxhdpi', 3), ('xxxhdpi', 4)):
            resize(icon, res / f'mipmap-{dpi}' / 'ic_launcher.png', int(48 * k))
            resize(m['litepod-round'], res / f'mipmap-{dpi}' / 'ic_launcher_round.png', int(48 * k))
            resize(m['android-foreground'], res / f'mipmap-{dpi}' / 'ic_launcher_foreground.png', int(108 * k))
        adaptive = ('<?xml version="1.0" encoding="utf-8"?>\n'
                    '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
                    '    <background android:drawable="@color/ic_launcher_background" />\n'
                    '    <foreground android:drawable="@drawable/ic_launcher_foreground" />\n'
                    '    <monochrome android:drawable="@drawable/ic_launcher_foreground" />\n'
                    '</adaptive-icon>\n')
        write(res / 'mipmap-anydpi-v26' / 'ic_launcher.xml', adaptive)
        write(res / 'mipmap-anydpi-v26' / 'ic_launcher_round.xml', adaptive)
        write(res / 'drawable' / 'ic_launcher_foreground.xml',
              '<?xml version="1.0" encoding="utf-8"?>\n'
              '<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
              '    android:width="108dp" android:height="108dp"\n'
              '    android:viewportWidth="108" android:viewportHeight="108">\n'
              f'    <path android:fillColor="#FFFFFF" android:pathData="{pill_path(0.72, (54, 54))}" />\n'
              '</vector>\n')
        write(res / 'values' / 'ic_launcher_background.xml',
              '<?xml version="1.0" encoding="utf-8"?>\n<resources>\n'
              f'    <color name="ic_launcher_background">{ORANGE}</color>\n</resources>\n')
        resize(bleed, OUT / 'android' / 'play-store-512.png', 512)

        # Windows: .ico plus MSIX tiles at scale-100 and scale-200.
        ico(icon, OUT / 'windows' / 'litepod.ico', (16, 20, 24, 32, 40, 48, 64, 256))
        for scale in (1, 2):
            sfx = f'.scale-{scale * 100}.png'
            for name, s in (('Square44x44Logo', 44), ('Square71x71Logo', 71), ('Square150x150Logo', 150),
                            ('Square310x310Logo', 310), ('StoreLogo', 50)):
                resize(icon, OUT / 'windows' / f'{name}{sfx}', s * scale)
            resize(icon, OUT / 'windows' / f'Wide310x150Logo{sfx}', 150 * scale,
                   canvas=f'{310 * scale}x{150 * scale}')

        # Web
        web = OUT / 'web'
        web.mkdir()
        shutil.copy(OUT / 'svg' / 'litepod.svg', web / 'favicon.svg')
        ico(icon, web / 'favicon.ico', (16, 32, 48))
        for s in (16, 32):
            resize(icon, web / f'favicon-{s}.png', s)
        resize(bleed, web / 'apple-touch-icon.png', 180, flatten=ORANGE)
        for s in (192, 512):
            resize(icon, web / f'icon-{s}.png', s)
        resize(bleed, web / 'icon-maskable-512.png', 512)
        write(web / 'site.webmanifest', json.dumps({
            'name': 'Litepod', 'short_name': 'Litepod',
            'icons': [
                {'src': '/icon-192.png', 'sizes': '192x192', 'type': 'image/png'},
                {'src': '/icon-512.png', 'sizes': '512x512', 'type': 'image/png'},
                {'src': '/icon-maskable-512.png', 'sizes': '512x512', 'type': 'image/png', 'purpose': 'maskable'},
            ],
            'theme_color': ORANGE, 'background_color': '#FFFFFF', 'display': 'standalone'}, indent=2) + '\n')

        # GitHub organization avatar (upload by hand: org Settings > Profile picture).
        resize(icon, OUT / 'github' / 'avatar.png', 1024)

    print(f'tile: {TILE}\npill: {PILL_D}')


if __name__ == '__main__':
    main()
