#!/usr/bin/env python3
"""Draws the Aurora Vision mark and builds the Windows resources.

Makes icon/logo.png, icon/AuroraVision.ico, icon/app.res and installer/installer.res.
The mark is a black tile with a lean white aurora arc: two round lines that rise and fall like a light in the sky.
Run it again after changing Cargo.toml's version."""
import io
import pathlib
import re
import struct
import sys

from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
TILE = (18, 18, 20, 255)
LINE = (32, 32, 36, 255)
WHITE = (255, 255, 255, 255)
GREY = (154, 154, 160, 255)
OFF = (142, 142, 148, 255)


def version() -> str:
    return re.search(r'^version = "(.+)"', (ROOT / 'Cargo.toml').read_text(), re.M).group(1)


def rounded_tile(size: int, tile=TILE, line=LINE, radius=230) -> Image.Image:
    """The black rounded square with a thin grey keyline."""
    scale = 4
    big = Image.new('RGBA', (size * scale, size * scale), (0, 0, 0, 0))
    d = ImageDraw.Draw(big)
    s = size * scale
    inset = int(s * 0.045)
    d.rounded_rectangle([inset, inset, s - inset - 1, s - inset - 1], radius=int(s * radius / 1024), fill=tile, outline=line, width=max(1, int(s * 0.018)))
    return big.resize((size, size), Image.LANCZOS)


def draw_mark(size: int, kind: str) -> Image.Image:
    """kind: app, logo, on, off, recording."""
    scale = 4
    s = size * scale
    img = Image.new('RGBA', (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    def point(x: float, y: float):
        # Draw on a 1024 grid, centred.
        return ((x / 1024.0) * s, (y / 1024.0) * s)

    main = WHITE
    inner = GREY
    if kind == 'off':
        main = inner = OFF
    elif kind == 'recording':
        main = WHITE
        inner = WHITE

    def stroke(points, color, width, n=72):
        pts = []
        # Cubic bezier through the points.
        a, b, c, e = points
        for i in range(n + 1):
            t = i / n
            u = 1 - t
            x = u * u * u * a[0] + 3 * u * u * t * b[0] + 3 * u * t * t * c[0] + t * t * t * e[0]
            y = u * u * u * a[1] + 3 * u * u * t * b[1] + 3 * u * t * t * c[1] + t * t * t * e[1]
            pts.append(point(x, y))
        w = max(2, int(width / 1024.0 * s))
        d.line(pts, fill=color, width=w, joint='curve')
        r = w / 2.0
        for p in (pts[0], pts[-1]):
            d.ellipse([p[0] - r, p[1] - r, p[0] + r, p[1] + r], fill=color)

    # The outer arc: an aurora that rises from the left horizon and comes down on the right.
    stroke([(218, 668), (352, 372), (672, 372), (806, 668)], main, 74)
    # The inner light, a shorter arc below it.
    if kind != 'recording':
        stroke([(392, 700), (458, 566), (566, 566), (632, 700)], inner, 48)
    # A small star above the arc: the northern light.
    cx, cy = point(512, 292)
    r = 46 / 1024.0 * s
    if kind == 'recording':
        r = 72 / 1024.0 * s
        d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=WHITE)
    else:
        # Four point star with soft inner corners.
        pts = []
        for i in range(8):
            ang = i * 3.141592653589793 / 4
            rr = r if i % 2 == 0 else r * 0.30
            pts.append((cx + rr * __import__('math').sin(ang), cy - rr * __import__('math').cos(ang)))
        d.polygon(pts, fill=main)

    img = img.resize((size, size), Image.LANCZOS)
    if kind in ('app', 'recording'):
        tile = rounded_tile(size, line=WHITE if kind == 'recording' else LINE)
        return Image.alpha_composite(tile, img)
    return img


def ico_bytes(kind: str, sizes=ICO_SIZES) -> bytes:
    big = draw_mark(1024, kind)
    buf = io.BytesIO()
    big.save(buf, format='ICO', sizes=[(n, n) for n in sizes])
    return buf.getvalue()


def parse_ico(data: bytes):
    _, typ, count = struct.unpack_from('<HHH', data, 0)
    assert typ == 1
    images = []
    for i in range(count):
        w, h, colors, reserved, planes, bpp, size, offset = struct.unpack_from('<BBBBHHII', data, 6 + i * 16)
        images.append((w or 256, h or 256, planes, bpp, data[offset:offset + size]))
    return images


def align4(buf: bytearray):
    while len(buf) % 4:
        buf.append(0)


def resource(buf: bytearray, rtype: int, rid: int, data: bytes):
    align4(buf)
    # DataSize, HeaderSize, type ordinal, name ordinal, data version, memory flags, language, version, characteristics
    buf += struct.pack('<IIHHHHIHHII', len(data), 32, 0xFFFF, rtype, 0xFFFF, rid, 0, 0x1010, 0x409, 0, 0)
    buf += data
    align4(buf)


def utf16z(text: str) -> bytes:
    return (text + '\0').encode('utf-16le')


def pad4(b: bytes) -> bytes:
    return b + b'\0' * ((4 - len(b) % 4) % 4)


def version_piece(name: str, value: bytes, length: int, text: bool, children=()):
    b = bytearray(struct.pack('<HHH', 0, length, 1 if text else 0))
    b += utf16z(name)
    while len(b) % 4:
        b.append(0)
    b += value
    for c in children:
        while len(b) % 4:
            b.append(0)
        b += c
    while len(b) % 4:
        b.append(0)
    struct.pack_into('<H', b, 0, len(b))
    return bytes(b)


def version_resource(strings: dict, version_text: str) -> bytes:
    items = [version_piece(k, utf16z(v), len(v) + 1, True) for k, v in strings.items()]
    table = version_piece('040904B0', b'', 0, False, items)
    texts = version_piece('StringFileInfo', b'', 0, False, [table])
    trans = version_piece('Translation', struct.pack('<HH', 0x409, 1200), 4, False)
    langs = version_piece('VarFileInfo', b'', 0, False, [trans])
    nums = version_text.split('.')
    n = [int(x) for x in (nums + ['0', '0', '0'])[:3]]
    fixed = struct.pack(
        '<IIIIIIIIIIIII',
        0xFEEF04BD, 0x00010000, (n[0] << 16) + n[1], n[2] << 16,
        (n[0] << 16) + n[1], n[2] << 16, 0x3F, 0, 0x40004, 1, 0, 0, 0,
    )
    return version_piece('VS_VERSION_INFO', fixed, 52, False, [texts, langs])


def build_res(path: pathlib.Path, version_text: str, strings: dict, manifest: str | None = None, icons=('app', 'recording', 'on', 'off', 'logo')):
    buf = bytearray()
    resource(buf, 0, 0, b'')  # empty first entry, like the resource compiler writes
    next_id = 1
    for group_id, kind in enumerate(icons, start=1):
        images = parse_ico(ico_bytes(kind))
        entries = []
        for w, h, planes, bpp, data in images:
            resource(buf, 3, next_id, data)
            entries.append((w, h, planes, bpp, data, next_id))
            next_id += 1
        # GRPICONDIR
        grp = bytearray(struct.pack('<HHH', 0, 1, len(entries)))
        for w, h, planes, bpp, data, rid in entries:
            grp += struct.pack('<BBBBHHIH', w % 256, h % 256, 0, 0, planes, bpp, len(data), rid)
        resource(buf, 14, group_id, bytes(grp))
    resource(buf, 16, 1, version_resource(strings, version_text))
    if manifest is not None:
        resource(buf, 24, 1, manifest.encode('utf-8'))
    path.write_bytes(bytes(buf))
    print('wrote', path, len(buf), 'bytes')


def main():
    icon_dir = ROOT / 'icon'
    icon_dir.mkdir(exist_ok=True)
    v = version()
    # The multi-size icon file: 16 to 256 pixels.
    app = draw_mark(1024, 'app')
    app.save(icon_dir / 'AuroraVision.ico', format='ICO', sizes=[(n, n) for n in ICO_SIZES])
    draw_mark(512, 'app').save(icon_dir / 'logo.png')
    strings = {
        'CompanyName': 'Aurora Technologies',
        'FileDescription': 'Aurora Vision',
        'FileVersion': v,
        'InternalName': 'AuroraVision',
        'LegalCopyright': 'Copyright (c) 2026 kleo6647 and Aurora Technologies. MIT License.',
        'OriginalFilename': 'AuroraVision.exe',
        'ProductName': 'Aurora Vision',
        'ProductVersion': v,
    }
    build_res(icon_dir / 'app.res', v, strings)

    manifest = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="*" name="AuroraTechnologies.AuroraVision.Setup" type="win32"/>
  <description>Aurora Vision Setup</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">permonitorv2,permonitor</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
'''
    inst_dir = ROOT / 'installer'
    inst_dir.mkdir(exist_ok=True)
    inst_strings = {
        'CompanyName': 'Aurora Technologies',
        'FileDescription': 'Aurora Vision Setup',
        'FileVersion': v,
        'InternalName': 'AuroraVision-Setup',
        'LegalCopyright': 'Copyright (c) 2026 kleo6647 and Aurora Technologies. MIT License.',
        'OriginalFilename': 'AuroraVision-Setup.exe',
        'ProductName': 'Aurora Vision',
        'ProductVersion': v,
    }
    build_res(inst_dir / 'installer.res', v, inst_strings, manifest)


if __name__ == '__main__':
    main()
