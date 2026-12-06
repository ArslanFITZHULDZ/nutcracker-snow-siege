#!/usr/bin/env python3
"""NUTCRACKER: SNOW SIEGE — asset pipeline.

Reads the original art pack (never modified) and writes cleaned, normalised,
packed runtime assets into ./assets.

    python scripts/optimize_assets.py [PATH_TO_ART_PACK]

Steps
  1. clean every sprite: drop detached fragments of neighbouring atlas cells,
     trim to the alpha bounds, bleed edge colours into transparent pixels
     (avoids dark fringes with linear filtering)
  2. normalise character scale (concept-sheet poses are downscaled to match the
     in-game atlas poses) and compute a foot pivot for every frame
  3. pack per-category texture atlases (max 2048 px) + JSON frame tables
  4. build parallax environment layers and UI textures
  5. write assets/registry.json listing every runtime file with its size and hash
"""
import hashlib
import json
import math
import os
import random
import sys

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PACK = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.dirname(ROOT), 'Snow_Siege_Animation_Pack')
A = os.path.join(PACK, 'assets')
REF = os.path.join(PACK, 'reference')
EXTRACTED = os.path.join(ROOT, 'assets_src', 'extracted')
GENERATED = os.path.join(ROOT, 'assets_src', 'generated')  # scripts/generate_inbetweens.py
OUT = os.path.join(ROOT, 'assets')
MAX_ATLAS = 2048

random.seed(7)
np.random.seed(7)


# --------------------------------------------------------------------------- helpers

def load(path):
    return Image.open(path).convert('RGBA')


def clean(im, keep_ratio=0.02, border_ratio=0.3):
    """Remove fragments of neighbouring sprites and specks, then trim."""
    a = np.array(im)
    alpha = a[:, :, 3]
    mask = (alpha > 24).astype(np.uint8)
    num, labels, stats, _ = cv2.connectedComponentsWithStats(mask, connectivity=8)
    if num <= 1:
        return trim(im)
    areas = stats[1:, cv2.CC_STAT_AREA]
    big = int(np.argmax(areas)) + 1
    biggest = areas.max()
    h, w = mask.shape
    keep = np.zeros_like(mask)
    for i in range(1, num):
        x, y, cw, ch, area = stats[i]
        touches = x == 0 or y == 0 or x + cw >= w or y + ch >= h
        if i == big:
            keep[labels == i] = 1
            continue
        if area < biggest * keep_ratio:
            continue
        if touches and area < biggest * border_ratio:
            continue
        keep[labels == i] = 1
    # keep the soft anti-aliased edge around kept components
    grow = cv2.dilate(keep, np.ones((3, 3), np.uint8))
    a[:, :, 3] = np.where(grow > 0, alpha, 0)
    return trim(Image.fromarray(a))


def trim(im, pad=2):
    bb = im.getchannel('A').point(lambda v: 255 if v > 8 else 0).getbbox()
    if not bb:
        return im
    x0, y0, x1, y1 = bb
    im = im.crop((x0, y0, x1, y1))
    out = Image.new('RGBA', (im.width + pad * 2, im.height + pad * 2), (0, 0, 0, 0))
    out.paste(im, (pad, pad))
    return out


def bleed(im):
    """Copy colours of opaque pixels outward into fully transparent ones."""
    a = np.array(im).astype(np.float32)
    alpha = a[:, :, 3:4] / 255.0
    rgb = a[:, :, :3]
    acc = rgb * alpha
    wsum = alpha.copy()
    for _ in range(3):
        acc = cv2.blur(acc, (5, 5))
        wsum = cv2.blur(wsum, (5, 5))[:, :, None] if wsum.ndim == 3 else cv2.blur(wsum, (5, 5))[:, :, None]
    filled = acc / np.maximum(wsum, 1e-4)
    out = np.where(alpha > 0.02, rgb, filled)
    res = np.concatenate([out, a[:, :, 3:4]], axis=2)
    return Image.fromarray(np.clip(res, 0, 255).astype(np.uint8))


def scale(im, s):
    if abs(s - 1.0) < 1e-3:
        return im
    return im.resize((max(1, round(im.width * s)), max(1, round(im.height * s))), Image.LANCZOS)


def foot_pivot(im):
    """Pivot at the centre of the lowest 12% of opaque rows (the feet)."""
    a = np.array(im)[:, :, 3] > 40
    ys, xs = np.where(a)
    if len(ys) == 0:
        return im.width / 2, im.height
    bottom = ys.max()
    band = ys >= bottom - max(4, int((ys.max() - ys.min()) * 0.12))
    return float(xs[band].mean()), float(bottom)


def center_pivot(im):
    return im.width / 2, im.height / 2


def bottom_center(im):
    a = np.array(im)[:, :, 3] > 40
    ys, xs = np.where(a)
    return (float((xs.min() + xs.max()) / 2), float(ys.max())) if len(ys) else (im.width / 2, im.height)


class Atlas:
    def __init__(self, name):
        self.name = name
        self.items = []  # (key, image, pivot, draw_scale)

    def add(self, key, im, pivot=None, draw_scale=1.0):
        if pivot is None:
            pivot = foot_pivot(im)
        self.items.append((key, im, pivot, draw_scale))

    def pack(self, folder):
        pad = 2
        items = sorted(self.items, key=lambda t: -t[1].height)
        width = MAX_ATLAS
        total_area = sum((i[1].width + pad) * (i[1].height + pad) for i in items)
        # choose a width that keeps the atlas roughly square
        width = min(MAX_ATLAS, max(256, 2 ** math.ceil(math.log2(math.sqrt(total_area) * 1.15))))
        while True:
            x = y = row_h = 0
            places = []
            ok = True
            for key, im, piv, s in items:
                if im.width + pad > width:
                    ok = False
                    break
                if x + im.width + pad > width:
                    x = 0
                    y += row_h
                    row_h = 0
                places.append((x, y))
                x += im.width + pad
                row_h = max(row_h, im.height + pad)
            height = y + row_h
            if ok and height <= MAX_ATLAS:
                break
            if width >= MAX_ATLAS:
                raise SystemExit(f'atlas {self.name} does not fit in {MAX_ATLAS}px')
            width *= 2
        height = int(2 ** math.ceil(math.log2(max(height, 16)))) if height > 1024 else height
        sheet = Image.new('RGBA', (width, height), (0, 0, 0, 0))
        frames = {}
        for (key, im, piv, s), (px, py) in zip(items, places):
            sheet.paste(bleed(im), (px, py))
            frames[key] = [px, py, im.width, im.height, round(piv[0], 1), round(piv[1], 1), round(s, 3)]
        os.makedirs(os.path.join(OUT, folder), exist_ok=True)
        png = os.path.join(OUT, folder, self.name + '.png')
        sheet.save(png, optimize=True)
        meta = {'image': self.name + '.png', 'w': width, 'h': height,
                'format': 'frame = [x, y, w, h, pivot_x, pivot_y, draw_scale]', 'frames': frames}
        with open(os.path.join(OUT, folder, self.name + '.json'), 'w') as f:
            json.dump(meta, f, indent=1, ensure_ascii=False)
        print(f'  atlas {folder}/{self.name}.png {width}x{height} frames={len(frames)}')


# --------------------------------------------------------------------------- characters

def add_generated(at, group, draw_scale=1.0):
    """Pack in-between frames made by generate_inbetweens.py (if present)."""
    meta_path = os.path.join(GENERATED, 'pivots.json')
    if not os.path.exists(meta_path):
        print(f'  (no generated frames for {group}; run generate_inbetweens.py)')
        return
    with open(meta_path) as f:
        meta = json.load(f)
    for name, piv in sorted(meta.get(group, {}).items()):
        at.add(name, load(os.path.join(GENERATED, group, name + '.png')), tuple(piv), draw_scale)


def build_hero():
    at = Atlas('hero')
    for n in ['idle_a', 'idle_b', 'run_a', 'run_b', 'run_c', 'run_d', 'shoot_a', 'shoot_b', 'sword', 'crouch']:
        at.add(n, clean(load(f'{A}/hero/{n}.png')))
    # concept-sheet poses: hero_model front view is 425 px tall, atlas idle is 187 px
    for n in ['front', 'jump', 'slide', 'dash', 'hurt', 'stun', 'death', 'buried']:
        s = 187 / 425 if n == 'front' else 0.70
        im = clean(scale(load(f'{EXTRACTED}/hero_{n}.png'), s), keep_ratio=0.004, border_ratio=0.0)
        if n == 'jump':
            piv = bottom_center(im)
        else:
            piv = foot_pivot(im)
        at.add(n, im, piv)
    for n in ['idle', 'hurt', 'laugh', 'angry', 'stun', 'surprise']:
        at.add('head_' + n, clean(load(f'{A}/hero/head_{n}.png')), None)
    add_generated(at, 'hero')
    at.items = [(k, im, (piv if piv is not None else center_pivot(im)), sc) for k, im, piv, sc in at.items]
    at.pack('characters')


def build_ultimate():
    """SNOW BARRAGE frames re-cut from the storyboard (see extract_storyboard.py)."""
    at = Atlas('ultimate')
    sb = os.path.join(ROOT, 'assets_src', 'storyboard')
    with open(os.path.join(sb, 'pivots.json')) as f:
        piv = json.load(f)
    for i in list(range(1, 25)) + [28]:
        if i == 20:
            continue  # the storyboard has no frame 20 (it is numbered 19 in the cut)
        im = load(f'{sb}/sb{i:02d}.png')
        px, py = piv[str(i)]
        at.add(f'u{i:02d}', im, (px, py), 1.0)
    at.pack('ultimate')


def build_mice():
    at = Atlas('mice')
    for n in ['run', 'key', 'sword_a', 'sword_b', 'drum', 'shooter', 'cannon']:
        at.add(n, clean(load(f'{A}/enemies/{n}.png')))
    for n in ['mouse', 'frozen_a', 'frozen_b']:
        at.add(n, clean(load(f'{A}/ultimate/effects/{n}.png')))
    add_generated(at, 'mice')
    at.pack('enemies')


def build_king():
    at = Atlas('king')
    for n in ['front', 'walk', 'sword', 'lunge', 'summon']:
        im = clean(load(f'{EXTRACTED}/boss_{n}.png'), keep_ratio=0.004, border_ratio=0.05)
        at.add(n, im)
    for i in range(1, 7):
        im = clean(load(f'{EXTRACTED}/boss_head_{i}.png'), keep_ratio=0.01, border_ratio=0.0)
        at.add(f'head{i}', im, (im.width / 2, im.height * 0.85))
    # the atlas poses are half the resolution of the model sheet
    for n in ['idle', 'roar', 'taunt', 'lunge']:
        at.add('a_' + n, clean(load(f'{A}/boss/{n}.png')), None, 2.0)
    for n in 'abcde':
        im = clean(load(f'{A}/boss/head_{n}.png'), border_ratio=0.6)
        at.add('ahead_' + n, im, (im.width / 2, im.height * 0.85), 1.1)
    add_generated(at, 'king', 1.0 / 0.6)
    at.items = [(k, im, (piv if piv is not None else foot_pivot(im)), sc) for k, im, piv, sc in at.items]
    at.pack('bosses')


def build_snow():
    at = Atlas('snow')
    for n in ['wall_full', 'wall_cracked', 'wall_destroyed', 'tower_full', 'tower_cracked', 'tower_destroyed',
              'tower_alt', 'snowman', 'snowman_cannon', 'snowman_destroyed']:
        at.add(n, clean(load(f'{A}/snow/{n}.png')))
    for n in ['ball_small', 'ball_medium', 'ball_large', 'ball_giant']:
        im = clean(load(f'{A}/snow/{n}.png'))
        at.add(n, im, center_pivot(im))
    for n in ['drift_small', 'drift_medium', 'drift_large']:
        at.add(n, clean(load(f'{A}/ultimate/effects/{n}.png'), border_ratio=0.0))
    for n in ['platform_a', 'platform_b', 'platform_c']:
        im = clean(load(f'{A}/environment/{n}.png'))
        at.add(n, im, (im.width / 2, 8))
    at.pack('snow')


def build_fx():
    at = Atlas('fx')
    for n in ['hit_a', 'hit_b', 'ice_shards', 'muzzle', 'puff_a', 'puff_b', 'slash', 'snow_shot', 'wind']:
        im = clean(load(f'{A}/effects/{n}.png'), keep_ratio=0.002, border_ratio=0.1)
        at.add(n, im, center_pivot(im))
    for n in ['cloud', 'ice_star', 'impact', 'projectile', 'puff', 'vortex']:
        im = clean(load(f'{A}/ultimate/effects/{n}.png'), keep_ratio=0.002, border_ratio=0.0)
        at.add('u_' + n, im, center_pivot(im) if n != 'impact' else bottom_center(im))
    for i, n in [(25, 'giant_ball'), (26, 'burst'), (27, 'spike_burst')]:
        im = clean(load(os.path.join(ROOT, 'assets_src', 'storyboard', f'sb{i:02d}.png')), keep_ratio=0.002, border_ratio=0.0)
        at.add(n, im, bottom_center(im) if n != 'giant_ball' else center_pivot(im))
    # procedural particles in ink & watercolour style
    for name, im in make_particles().items():
        at.add(name, im, center_pivot(im))
    at.pack('effects')


def make_particles():
    out = {}
    # soft snowflake disc
    s = 32
    im = Image.new('RGBA', (s, s))
    d = ImageDraw.Draw(im)
    for r in range(s // 2, 0, -1):
        v = int(255 * (1 - r / (s / 2)) ** 0.6)
        d.ellipse([s / 2 - r, s / 2 - r, s / 2 + r, s / 2 + r], fill=(250, 248, 240, v))
    out['flake'] = im
    # inked snow clump
    im = Image.new('RGBA', (40, 40))
    d = ImageDraw.Draw(im)
    d.ellipse([4, 4, 36, 36], fill=(36, 35, 34, 255))
    d.ellipse([7, 7, 33, 33], fill=(240, 238, 228, 255))
    d.ellipse([12, 10, 22, 18], fill=(255, 255, 255, 255))
    out['clump'] = im
    # water drop
    im = Image.new('RGBA', (20, 30))
    d = ImageDraw.Draw(im)
    d.polygon([(10, 2), (17, 18), (3, 18)], fill=(36, 35, 34, 255))
    d.ellipse([2, 11, 18, 28], fill=(36, 35, 34, 255))
    d.polygon([(10, 5), (15, 18), (5, 18)], fill=(156, 196, 222, 255))
    d.ellipse([4, 13, 16, 26], fill=(156, 196, 222, 255))
    d.ellipse([7, 15, 10, 19], fill=(240, 250, 255, 255))
    out['drop'] = im
    # steam / smoke puff (soft)
    im = Image.new('RGBA', (64, 64))
    d = ImageDraw.Draw(im)
    for r in range(30, 0, -1):
        v = int(180 * (1 - r / 30) ** 1.4)
        d.ellipse([32 - r, 32 - r, 32 + r, 32 + r], fill=(235, 235, 235, v))
    out['steam'] = im
    # flame
    im = Image.new('RGBA', (40, 56))
    d = ImageDraw.Draw(im)
    d.polygon([(20, 2), (34, 30), (32, 46), (20, 54), (8, 46), (6, 30)], fill=(36, 35, 34, 255))
    d.polygon([(20, 6), (31, 31), (29, 44), (20, 51), (11, 44), (9, 31)], fill=(222, 96, 40, 255))
    d.polygon([(20, 20), (27, 35), (25, 45), (20, 48), (15, 45), (13, 35)], fill=(250, 200, 80, 255))
    out['flame'] = im
    # spark / glow
    im = Image.new('RGBA', (64, 64))
    d = ImageDraw.Draw(im)
    for r in range(32, 0, -1):
        v = int(255 * (1 - r / 32) ** 2.2)
        d.ellipse([32 - r, 32 - r, 32 + r, 32 + r], fill=(255, 236, 190, v))
    out['glow'] = im
    # puddle
    im = Image.new('RGBA', (96, 22))
    d = ImageDraw.Draw(im)
    d.ellipse([1, 1, 95, 21], fill=(36, 35, 34, 230))
    d.ellipse([3, 3, 93, 19], fill=(120, 160, 190, 235))
    d.ellipse([20, 6, 50, 11], fill=(210, 232, 245, 200))
    out['puddle'] = im
    # footprint
    im = Image.new('RGBA', (18, 8))
    d = ImageDraw.Draw(im)
    d.ellipse([1, 1, 17, 7], fill=(150, 170, 190, 150))
    out['footprint'] = im
    # ink snowflake (decorative, UI and ice)
    im = Image.new('RGBA', (64, 64))
    d = ImageDraw.Draw(im)
    for k in range(6):
        ang = k * math.pi / 3
        x2, y2 = 32 + 28 * math.cos(ang), 32 + 28 * math.sin(ang)
        d.line([32, 32, x2, y2], fill=(36, 35, 34, 255), width=7)
    for k in range(6):
        ang = k * math.pi / 3
        x2, y2 = 32 + 26 * math.cos(ang), 32 + 26 * math.sin(ang)
        d.line([32, 32, x2, y2], fill=(232, 240, 248, 255), width=3)
        for t in (0.5, 0.75):
            bx, by = 32 + 26 * t * math.cos(ang), 32 + 26 * t * math.sin(ang)
            for sgn in (-1, 1):
                a2 = ang + sgn * 0.7
                d.line([bx, by, bx + 8 * math.cos(a2), by + 8 * math.sin(a2)], fill=(232, 240, 248, 255), width=2)
    out['snowflake'] = im
    # fire ball (artillery / boss)
    im = Image.new('RGBA', (48, 48))
    d = ImageDraw.Draw(im)
    d.ellipse([4, 4, 44, 44], fill=(36, 35, 34, 255))
    d.ellipse([8, 8, 40, 40], fill=(70, 66, 70, 255))
    d.ellipse([13, 12, 22, 20], fill=(150, 150, 160, 255))
    out['cannonball'] = im
    # icicle spike (boss phase 3)
    im = Image.new('RGBA', (40, 120))
    d = ImageDraw.Draw(im)
    d.polygon([(4, 0), (36, 0), (20, 118)], fill=(36, 35, 34, 255))
    d.polygon([(8, 2), (32, 2), (20, 108)], fill=(190, 220, 240, 255))
    d.polygon([(12, 2), (19, 2), (19, 90)], fill=(245, 252, 255, 255))
    out['icicle'] = im
    return out


# --------------------------------------------------------------------------- environment

def noise(w, h, scale_px, seed):
    rng = np.random.RandomState(seed)
    small = rng.rand(max(2, h // scale_px + 2), max(2, w // scale_px + 2)).astype(np.float32)
    return cv2.resize(small, (w, h), interpolation=cv2.INTER_CUBIC)


def watercolor(arr_rgb, mask, seed, strength=0.10):
    """Apply paper grain and pigment blotches to an RGB array inside mask."""
    h, w = mask.shape
    n = noise(w, h, 40, seed) * 0.6 + noise(w, h, 9, seed + 1) * 0.3 + noise(w, h, 3, seed + 2) * 0.1
    n = (n - 0.5) * 2 * strength
    out = arr_rgb.astype(np.float32) * (1 + n[:, :, None])
    return np.clip(out, 0, 255)


def ink_outline(mask, width=3):
    k = np.ones((width, width), np.uint8)
    return cv2.dilate(mask, k) - mask


def compose_layer(w, h, shapes, seed, outline=3):
    """shapes: list of (mask uint8, rgb tuple top, rgb tuple bottom). Painter's order."""
    rgb = np.zeros((h, w, 3), np.float32)
    alpha = np.zeros((h, w), np.float32)
    grad = np.linspace(0, 1, h)[:, None, None]
    for i, (m, top, bot) in enumerate(shapes):
        col = np.array(top, np.float32)[None, None, :] * (1 - grad) + np.array(bot, np.float32)[None, None, :] * grad
        col = np.broadcast_to(col, (h, w, 3))
        col = watercolor(col, m, seed + i * 11)
        mm = m.astype(bool)
        rgb[mm] = col[mm]
        alpha[mm] = 255
        if outline:
            ol = ink_outline(m, outline).astype(bool)
            rgb[ol] = (36, 35, 34)
            alpha[ol] = 255
    img = np.dstack([rgb, alpha]).astype(np.uint8)
    return Image.fromarray(img, 'RGBA')


def ridge(w, base, amp, freqs, seed):
    rng = np.random.RandomState(seed)
    x = np.arange(w)
    y = np.full(w, float(base))
    for f, a in zip(freqs, amp):
        ph = rng.rand() * 2 * np.pi
        # integer periods over w so the strip tiles seamlessly
        y += a * np.sin(2 * np.pi * f * x / w + ph)
    return y


def mask_below(w, h, ys):
    m = np.zeros((h, w), np.uint8)
    for x in range(w):
        m[int(max(0, ys[x])):, x] = 1
    return m


def pine(d, x, base, hgt, fill, snow, ink=(36, 35, 34, 255)):
    tiers = 4
    for t in range(tiers):
        ty = base - hgt * (t / tiers)
        width = hgt * 0.42 * (1 - t / (tiers + 1))
        top = ty - hgt * 0.42
        pts = [(x - width, ty), (x + width, ty), (x, top)]
        d.polygon(pts, fill=fill, outline=ink)
        d.polygon([(x - width * 0.55, ty - hgt * 0.16), (x + width * 0.45, ty - hgt * 0.14), (x, top + 2)], fill=snow)
    d.rectangle([x - hgt * 0.04, base, x + hgt * 0.04, base + hgt * 0.08], fill=(70, 55, 50, 255))


def build_environment():
    env = os.path.join(OUT, 'environment')
    os.makedirs(env, exist_ok=True)
    # far backdrop: castle, village and moon from the kingdom concept (no characters in crop)
    k = Image.open(f'{REF}/reference/kingdom.png').convert('RGB')
    crop = k.crop((770, 22, 1645, 600))
    crop = crop.resize((1408, int(crop.height * 1408 / crop.width)), Image.LANCZOS)
    arr = np.array(crop).astype(np.float32)
    # cool night grade so the gameplay layer pops, keep the moon and windows warm
    lum = arr.mean(axis=2, keepdims=True)
    night = np.array([38, 60, 76], np.float32)
    arr = arr * 0.72 + night * 0.28
    warm = (arr[:, :, 0] > arr[:, :, 2] + 25) & (lum[:, :, 0] > 150)
    arr[warm] = arr[warm] * 1.12
    Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8)).save(f'{env}/bg_far.png', optimize=True)

    W = 2048
    # distant snowy hills with pines (tileable)
    H = 360
    ys = ridge(W, 150, [40, 22, 9], [2, 5, 13], 3)
    m1 = mask_below(W, H, ys)
    ys2 = ridge(W, 230, [30, 14, 6], [3, 7, 17], 4)
    m2 = mask_below(W, H, ys2)
    img = compose_layer(W, H, [(m1, (150, 170, 186), (110, 132, 150)), (m2, (176, 192, 204), (126, 146, 162))], 10, outline=2)
    d = ImageDraw.Draw(img)
    rng = random.Random(5)
    for i in range(70):
        x = rng.uniform(0, W)
        base = ys2[int(x) % W] + rng.uniform(8, 40)
        hgt = rng.uniform(50, 110)
        pine(d, x, base, hgt, (64, 92, 104, 255), (214, 224, 230, 255))
        if x < 120:
            pine(d, x + W, base, hgt, (64, 92, 104, 255), (214, 224, 230, 255))
        if x > W - 120:
            pine(d, x - W, base, hgt, (64, 92, 104, 255), (214, 224, 230, 255))
    img = img.filter(ImageFilter.GaussianBlur(0.6))
    img.save(f'{env}/hills.png', optimize=True)

    # near snow banks with toy houses (windows glow is added at runtime)
    H = 300
    ys = ridge(W, 170, [26, 12, 5], [3, 8, 19], 8)
    m = mask_below(W, H, ys)
    img = compose_layer(W, H, [(m, (224, 228, 226), (168, 182, 192))], 30, outline=3)
    d = ImageDraw.Draw(img)
    houses = []
    for hx in [160, 640, 1120, 1580, 1900]:
        base = ys[hx] + 18
        hw, hh = rng.uniform(90, 130), rng.uniform(70, 100)
        x0, x1 = hx - hw / 2, hx + hw / 2
        wall = rng.choice([(150, 70, 70, 255), (172, 130, 90, 255), (120, 90, 110, 255), (180, 150, 110, 255)])
        d.rectangle([x0, base - hh, x1, base], fill=wall, outline=(36, 35, 34, 255), width=3)
        d.polygon([(x0 - 14, base - hh), (x1 + 14, base - hh), (hx, base - hh - hw * 0.6)], fill=(90, 60, 60, 255), outline=(36, 35, 34, 255))
        # snow on roof
        d.polygon([(x0 - 16, base - hh + 2), (hx, base - hh - hw * 0.6 - 4), (x1 + 16, base - hh + 2), (x1, base - hh + 10), (hx, base - hh - hw * 0.45), (x0, base - hh + 10)], fill=(240, 240, 234, 255), outline=(36, 35, 34, 255))
        for wx in [x0 + hw * 0.22, x1 - hw * 0.22 - 22]:
            d.rectangle([wx, base - hh * 0.62, wx + 22, base - hh * 0.62 + 26], fill=(250, 200, 110, 255), outline=(36, 35, 34, 255), width=3)
            d.line([wx + 11, base - hh * 0.62, wx + 11, base - hh * 0.62 + 26], fill=(36, 35, 34, 255), width=2)
            houses.append([round(wx + 11), round(base - hh * 0.62 + 13)])
        d.rectangle([hx - 12, base - 40, hx + 12, base], fill=(80, 50, 40, 255), outline=(36, 35, 34, 255), width=3)
        # snow bank in front of house
        d.ellipse([x0 - 30, base - 18, x1 + 30, base + 30], fill=(232, 234, 230, 255), outline=(36, 35, 34, 255), width=3)
    for i in range(18):
        x = rng.uniform(0, W)
        if any(abs(x - hx) < 110 for hx in [160, 640, 1120, 1580, 1900]):
            continue
        pine(d, x, ys[int(x)] + 20, rng.uniform(80, 140), (48, 76, 84, 255), (236, 238, 234, 255))
    img.save(f'{env}/houses.png', optimize=True)

    # ground strip (tileable): snow surface with ink contour
    GW, GH = 1024, 220
    ys = ridge(GW, 14, [5, 2.5], [4, 11], 12)
    m = mask_below(GW, GH, ys)
    img = compose_layer(GW, GH, [(m, (236, 234, 226), (150, 170, 190))], 50, outline=4)
    d = ImageDraw.Draw(img)
    for i in range(60):
        x, y = rng.uniform(0, GW), rng.uniform(40, GH - 10)
        d.arc([x, y, x + rng.uniform(30, 80), y + 14], 200, 340, fill=(130, 150, 170, 160), width=2)
    for i in range(140):
        x, y = rng.uniform(0, GW), rng.uniform(26, 90)
        d.ellipse([x, y, x + 3, y + 3], fill=(255, 255, 255, 220))
    img.save(f'{env}/ground.png', optimize=True)

    # ice strip
    IW, IH = 512, 48
    img = Image.new('RGBA', (IW, IH))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([0, 6, IW - 1, IH - 6], 16, fill=(36, 35, 34, 255))
    d.rounded_rectangle([3, 9, IW - 4, IH - 9], 13, fill=(150, 196, 224, 255))
    for i in range(24):
        x = rng.uniform(10, IW - 40)
        d.line([x, 14, x + rng.uniform(15, 40), 30], fill=(235, 248, 255, 255), width=2)
    for i in range(10):
        x = rng.uniform(10, IW - 30)
        d.line([x, 30, x + 20, 26], fill=(90, 140, 170, 255), width=2)
    img.save(f'{env}/ice.png', optimize=True)

    # castle (scaled once at load time in game)
    c = clean(load(f'{A}/environment/castle.png'))
    c = scale(c, 1.5)
    bleed(c).save(f'{env}/castle.png', optimize=True)

    # lamp post
    img = Image.new('RGBA', (80, 260))
    d = ImageDraw.Draw(img)
    ink = (36, 35, 34, 255)
    d.rectangle([34, 70, 46, 258], fill=ink)
    d.rectangle([37, 72, 43, 255], fill=(70, 70, 78, 255))
    d.rectangle([24, 240, 56, 258], fill=ink)
    d.polygon([(14, 20), (66, 20), (58, 74), (22, 74)], fill=ink)
    d.polygon([(19, 24), (61, 24), (54, 70), (26, 70)], fill=(252, 214, 130, 255))
    d.line([40, 24, 40, 70], fill=ink, width=3)
    d.polygon([(8, 22), (72, 22), (40, 0)], fill=ink)
    d.polygon([(14, 19), (66, 19), (40, 4)], fill=(198, 160, 93, 255))
    d.ellipse([2, 12, 78, 30], fill=(240, 240, 234, 255), outline=ink, width=2)
    img.save(f'{env}/lamp.png', optimize=True)

    # pennant flag (deformed at runtime)
    img = Image.new('RGBA', (96, 40))
    d = ImageDraw.Draw(img)
    d.polygon([(0, 0), (95, 20), (0, 39)], fill=ink)
    d.polygon([(2, 4), (86, 20), (2, 35)], fill=(163, 45, 53, 255))
    d.polygon([(2, 14), (40, 20), (2, 26)], fill=(198, 160, 93, 255))
    img.save(f'{env}/flag.png', optimize=True)

    # foreground drift silhouettes (drawn dark & blurred at runtime)
    img = Image.new('RGBA', (1024, 160))
    ys = ridge(1024, 70, [26, 10], [3, 9], 21)
    m = mask_below(1024, 160, ys)
    a = (m * 255).astype(np.uint8)
    arr = np.zeros((160, 1024, 4), np.uint8)
    arr[:, :, :3] = (215, 222, 230)
    arr[:, :, 3] = a
    Image.fromarray(arr).filter(ImageFilter.GaussianBlur(2)).save(f'{env}/foreground.png', optimize=True)

    with open(f'{env}/layers.json', 'w') as f:
        json.dump({'house_windows': houses}, f)


# --------------------------------------------------------------------------- UI

def parchment(w, h, seed):
    base = np.zeros((h, w, 3), np.float32)
    base[:] = (232, 229, 217)
    n = noise(w, h, 30, seed) * 0.5 + noise(w, h, 6, seed + 1) * 0.35 + noise(w, h, 2, seed + 2) * 0.15
    base *= (0.88 + n[:, :, None] * 0.2)
    # warm stained edges
    yy, xx = np.mgrid[0:h, 0:w]
    edge = np.minimum(np.minimum(xx, w - 1 - xx), np.minimum(yy, h - 1 - yy)).astype(np.float32)
    stain = np.clip(1 - edge / 22, 0, 1)
    base -= stain[:, :, None] * np.array([40, 60, 80])
    return np.clip(base, 0, 255)


def build_ui():
    at = Atlas('ui')
    for n in ['heart_full', 'heart_cracked', 'heart_broken']:
        im = clean(load(f'{A}/ui/{n}.png'))
        at.add(n, im, center_pivot(im))
    for n in ['gift', 'key', 'shovel']:
        im = clean(load(f'{A}/props/{n}.png'))
        at.add(n, im, center_pivot(im))
    ink = (36, 35, 34, 255)
    # 9-slice parchment panel with double ink frame
    W = H = 192
    arr = parchment(W, H, 3)
    img = Image.fromarray(np.dstack([arr, np.full((H, W), 255)]).astype(np.uint8), 'RGBA')
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([1, 1, W - 2, H - 2], 18, outline=ink, width=5)
    d.rounded_rectangle([12, 12, W - 13, H - 13], 10, outline=(163, 45, 53, 255), width=3)
    for cx, cy in [(12, 12), (W - 13, 12), (12, H - 13), (W - 13, H - 13)]:
        d.ellipse([cx - 7, cy - 7, cx + 7, cy + 7], fill=(198, 160, 93, 255), outline=ink, width=2)
    mask = Image.new('L', (W, H), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, W - 1, H - 1], 20, fill=255)
    img.putalpha(mask)
    at.add('panel', img, (0, 0))
    # dark wooden panel (HUD plates)
    W, H = 192, 96
    arr = np.zeros((H, W, 3), np.float32)
    arr[:] = (92, 52, 40)
    grain = noise(W, H, 3, 9)
    stripes = (np.sin(np.linspace(0, 40, W))[None, :] * 0.05 + noise(W, H, 12, 10) * 0.15)
    arr *= (0.85 + grain[:, :, None] * 0.15 + stripes[:, :, None])
    img = Image.fromarray(np.dstack([np.clip(arr, 0, 255), np.full((H, W), 255)]).astype(np.uint8), 'RGBA')
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([1, 1, W - 2, H - 2], 14, outline=ink, width=4)
    d.rounded_rectangle([7, 7, W - 8, H - 8], 9, outline=(198, 160, 93, 255), width=2)
    mask = Image.new('L', (W, H), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, W - 1, H - 1], 16, fill=255)
    img.putalpha(mask)
    at.add('wood', img, (0, 0))
    # round touch button (parchment disc + ink ring)
    S = 160
    arr = parchment(S, S, 5)
    img = Image.fromarray(np.dstack([arr, np.full((S, S), 255)]).astype(np.uint8), 'RGBA')
    mask = Image.new('L', (S, S), 0)
    ImageDraw.Draw(mask).ellipse([2, 2, S - 3, S - 3], fill=255)
    img.putalpha(mask)
    d = ImageDraw.Draw(img)
    d.ellipse([2, 2, S - 3, S - 3], outline=ink, width=7)
    d.ellipse([13, 13, S - 14, S - 14], outline=(198, 160, 93, 255), width=3)
    at.add('button', img, (S / 2, S / 2))
    # joystick base ring and knob
    S = 256
    img = Image.new('RGBA', (S, S))
    d = ImageDraw.Draw(img)
    d.ellipse([4, 4, S - 5, S - 5], fill=(232, 229, 217, 70), outline=ink, width=6)
    d.ellipse([16, 16, S - 17, S - 17], outline=(232, 229, 217, 200), width=3)
    for k in range(4):
        ang = k * math.pi / 2
        cx, cy = S / 2 + 100 * math.cos(ang), S / 2 + 100 * math.sin(ang)
        d.regular_polygon((cx, cy, 10), 3, rotation=-math.degrees(ang) + 90, fill=ink)
    at.add('joy_base', img, (S / 2, S / 2))
    S = 120
    arr = parchment(S, S, 8)
    arr *= np.array([1.0, 0.55, 0.55])  # red uniform cloth
    img = Image.fromarray(np.dstack([np.clip(arr, 0, 255), np.full((S, S), 255)]).astype(np.uint8), 'RGBA')
    mask = Image.new('L', (S, S), 0)
    ImageDraw.Draw(mask).ellipse([2, 2, S - 3, S - 3], fill=255)
    img.putalpha(mask)
    d = ImageDraw.Draw(img)
    d.ellipse([2, 2, S - 3, S - 3], outline=ink, width=6)
    d.ellipse([34, 34, S - 35, S - 35], fill=(198, 160, 93, 255), outline=ink, width=4)
    at.add('joy_knob', img, (S / 2, S / 2))
    # gauge frame for the ultimate meter
    W, H = 320, 44
    img = Image.new('RGBA', (W, H))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([1, 1, W - 2, H - 2], 20, fill=(36, 35, 34, 255))
    d.rounded_rectangle([5, 5, W - 6, H - 6], 16, fill=(38, 60, 76, 255))
    at.add('gauge_bg', img, (0, 0))
    img = Image.new('RGBA', (W, H))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([1, 1, W - 2, H - 2], 20, outline=(36, 35, 34, 255), width=4)
    d.rounded_rectangle([6, 6, W - 7, H - 7], 15, outline=(198, 160, 93, 255), width=2)
    at.add('gauge_frame', img, (0, 0))
    # icons for build menu & touch buttons (inked)
    at.add('icon_jump', icon_arrow(), (32, 32))
    at.add('icon_phone', icon_phone(), (60, 100))
    at.pack('ui')


def icon_arrow():
    im = Image.new('RGBA', (64, 64))
    d = ImageDraw.Draw(im)
    d.polygon([(32, 4), (60, 34), (44, 34), (44, 60), (20, 60), (20, 34), (4, 34)], fill=(36, 35, 34, 255))
    d.polygon([(32, 12), (51, 30), (39, 30), (39, 55), (25, 55), (25, 30), (13, 30)], fill=(232, 229, 217, 255))
    return im


def icon_phone():
    im = Image.new('RGBA', (120, 200))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([4, 4, 116, 196], 18, fill=(36, 35, 34, 255))
    d.rounded_rectangle([12, 22, 108, 172], 6, fill=(232, 229, 217, 255))
    d.ellipse([52, 178, 68, 192], fill=(198, 160, 93, 255))
    return im


# --------------------------------------------------------------------------- registry

def write_registry():
    entries = []
    seen = {}
    for root, _, files in os.walk(OUT):
        for f in sorted(files):
            p = os.path.join(root, f)
            rel = os.path.relpath(p, OUT)
            if rel == 'registry.json':
                continue
            with open(p, 'rb') as fh:
                data = fh.read()
            h = hashlib.sha1(data).hexdigest()[:12]
            if h in seen:
                print(f'  WARNING duplicate content: {rel} == {seen[h]}')
            seen[h] = rel
            entries.append({'path': rel, 'bytes': len(data), 'sha1': h})
    entries.sort(key=lambda e: e['path'])
    total = sum(e['bytes'] for e in entries)
    with open(os.path.join(OUT, 'registry.json'), 'w') as f:
        json.dump({'total_bytes': total, 'files': entries}, f, indent=1)
    print(f'  registry: {len(entries)} files, {total / 1e6:.2f} MB')


def main():
    if not os.path.isdir(A):
        raise SystemExit(f'art pack not found: {A}')
    if not os.path.isdir(EXTRACTED):
        raise SystemExit('run scripts/extract_concepts.py first')
    print('hero');      build_hero()
    print('ultimate');  build_ultimate()
    print('mice');      build_mice()
    print('king');      build_king()
    print('snow');      build_snow()
    print('fx');        build_fx()
    print('environment'); build_environment()
    print('ui');        build_ui()
    write_registry()


if __name__ == '__main__':
    main()
