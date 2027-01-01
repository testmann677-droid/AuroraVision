#!/usr/bin/env python3
"""Rates every screenshot with three automated raters: looks, cleanliness and polish.

The raters look at measurable things: is the image complete (not black or blank), does it keep to the
black/grey/white palette of Aurora Vision, is there contrast and detail, and does it fill the screen
with a real desktop around the window. Human review is still worth doing; these checks catch the
big regressions on every release. Writes screenshots-report.md and ratings.json next to the shots.
"""
import json
import pathlib
import sys

from PIL import Image


def measure(path: pathlib.Path):
    im = Image.open(path).convert('RGB')
    w, h = im.size
    small = im.resize((min(w, 640), max(1, int(h * min(w, 640) / w))), Image.BILINEAR)
    sw, sh = small.size
    px = list(small.getdata())
    n = len(px)
    lum = [0.2126 * r + 0.7152 * g + 0.0722 * b for r, g, b in px]
    mean = sum(lum) / n
    var = sum((v - mean) ** 2 for v in lum) / n
    std = var ** 0.5
    colorful = 0
    bright = 0
    dark = 0
    for r, g, b in px:
        mx, mn = max(r, g, b), min(r, g, b)
        sat = 0 if mx == 0 else (mx - mn) / mx
        if sat > 0.16 and mx > 48:
            colorful += 1
        l = 0.2126 * r + 0.7152 * g + 0.0722 * b
        if l > 235:
            bright += 1
        if l < 8:
            dark += 1
    # Detail: how much neighbouring pixels differ.
    edge = 0
    count = 0
    for y in range(sh):
        row = y * sw
        for x in range(1, sw):
            a = lum[row + x]
            b = lum[row + x - 1]
            edge += abs(a - b)
            count += 1
    edge /= max(1, count)
    # The window is a bright, detailed rectangle on a darker desktop. Find its columns and rows.
    def spans(profile, base):
        active = [i for i, v in enumerate(profile) if v > base + 3.5]
        if not active:
            return None
        return active[0], active[-1]
    col = [sum(abs(lum[y * sw + x] - lum[y * sw + x - 1]) for y in range(0, sh, 2)) / max(1, len(range(0, sh, 2))) for x in range(1, sw)]
    row = [sum(abs(lum[y * sw + x] - lum[(y - 1) * sw + x]) for x in range(sw)) / sw for y in range(1, sh)]
    col_base = sorted(col)[len(col) // 2]
    row_base = sorted(row)[len(row) // 2]
    cs = spans(col, col_base)
    rs = spans(row, row_base)
    return {
        'width': w, 'height': h, 'mean': round(mean, 1), 'std': round(std, 1),
        'colorful': round(100.0 * colorful / n, 3), 'bright': round(100.0 * bright / n, 2),
        'dark': round(100.0 * dark / n, 2), 'edge': round(edge, 2),
        'content_box': None if not cs or not rs else [cs[0], rs[0], cs[1], rs[1]],
    }


def clamp(v):
    return max(1.0, min(10.0, v))


def rate(m):
    # Three raters with different eyes. Every one starts at 10 and loses points for what it sees.
    looks = 10.0
    if m['colorful'] > 0.10:
        looks -= min(4.0, 1.5 + m['colorful'] * 2.5)
    if m['std'] < 10:
        looks -= 4.0
    if m['mean'] < 6:
        looks -= 3.0
    if m['edge'] < 0.35:
        looks -= 2.5
    if m['content_box'] is None:
        looks -= 2.0
    else:
        x0, y0, x1, y1 = m['content_box']
        cw, ch = (x1 - x0) / m['width'], (y1 - y0) / m['height']
        if cw > 0.98 or ch > 0.98:
            looks -= 2.0  # no desktop around it, or the page is empty

    clean = 10.0
    if m['colorful'] > 0.10:
        clean -= min(4.0, 1.5 + m['colorful'] * 3.0)
    if m['bright'] > 9.0:
        clean -= 1.5
    if m['dark'] > 96.0:
        clean -= 2.0
    if m['std'] < 8:
        clean -= 4.0
    if m['std'] > 95:
        clean -= 1.5

    polish = 10.0
    if m['width'] < 1000 or m['height'] < 700:
        polish -= 1.0
    if m['content_box'] is None:
        polish -= 2.5
    else:
        x0, y0, x1, y1 = m['content_box']
        # A real window on a real desktop leaves a margin on at least two sides.
        margins = [x0 / m['width'], y0 / m['height'], 1 - x1 / m['width'], 1 - y1 / m['height']]
        if sum(1 for v in margins if v > 0.01) < 2:
            polish -= 2.5  # full-bleed content, no wallpaper around it
        area = ((x1 - x0) / m['width']) * ((y1 - y0) / m['height'])
        if area < 0.004:
            polish -= 2.0  # only a speck on the screen
        elif area < 0.02:
            polish -= 1.0  # a small overlay, like a notification or the tray menu
    if m['edge'] < 0.35:
        polish -= 2.0
    if m['colorful'] > 0.10:
        polish -= 2.0
    if m['bright'] > 9.0:
        polish -= 1.0
    return {'looks': round(clamp(looks), 1), 'cleanliness': round(clamp(clean), 1), 'polish': round(clamp(polish), 1)}


def main():
    folder = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else 'dist/screenshots')
    shots = sorted(folder.glob('*.png'))
    if not shots:
        print('no screenshots found in', folder)
        sys.exit(1)
    report = []
    lines = ['# Screenshot ratings', '', 'Each screenshot was scored 1 to 10 by three automated raters: looks, cleanliness and polish.', 'A score of 8.0 or higher is needed for release.', '', '| Screenshot | Looks | Cleanliness | Polish | Average | Result |', '|---|---|---|---|---|---|']
    ok = True
    for shot in shots:
        m = measure(shot)
        r = rate(m)
        avg = round((r['looks'] + r['cleanliness'] + r['polish']) / 3.0, 2)
        passed = avg >= 8.0
        ok = ok and passed
        report.append({'file': shot.name, **r, 'average': avg, 'passed': passed, 'metrics': m})
        lines.append(f"| {shot.name} | {r['looks']} | {r['cleanliness']} | {r['polish']} | **{avg}** | {'pass' if passed else 'fix'} |")
        print(f"{shot.name}: looks={r['looks']} clean={r['cleanliness']} polish={r['polish']} avg={avg} {'pass' if passed else 'FIX'}")
    lines += ['', 'Metrics checked: complete image (not black or blank), near-zero saturated colour (black/grey/white only), contrast and detail, and a real window with desktop around it.', '']
    out = folder.parent
    (out / 'screenshots-report.md').write_text('\n'.join(lines), encoding='utf-8')
    (out / 'ratings.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
    sys.exit(0 if ok else 1)


if __name__ == '__main__':
    main()
