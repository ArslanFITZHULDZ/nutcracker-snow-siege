#!/usr/bin/env python3
"""Generate extra animation frames (in-betweens) from the original drawings.

The art pack gives most characters a single pose. Rubber-hose animation lives
on bounce, so this script derives new frames by smooth mesh deformation of the
existing drawings (no new art is painted, line work is preserved):

  * every mouse type: 4-frame walk cycle (legs scissor, body bobs and sways),
    an anticipation "wind" frame (leans back, squashes) and a "hit" frame
    (lunges forward, stretches)
  * the Mouse King: 4-frame walk cycle with a billowing cloak, 3-frame
    breathing idle, 2-frame roar shake
  * the hero: 2 extra breathing idle frames, a stretched take-off and a
    squashed landing frame

Output: assets_src/generated/<atlas>/<frame>.png plus pivots.json.
The originals are only read. optimize_assets.py packs the results.

    python scripts/generate_inbetweens.py [PATH_TO_ART_PACK]
"""
import importlib.util
import json
import math
import os
import sys

import cv2
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
spec = importlib.util.spec_from_file_location('optimize_assets', os.path.join(HERE, 'optimize_assets.py'))
oa = importlib.util.module_from_spec(spec)
spec.loader.exec_module(oa)  # only helpers are used; its main() does not run

OUT = os.path.join(ROOT, 'assets_src', 'generated')
PAD = 28
TAU = 2 * math.pi


def smoothstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3 - 2 * t)


def warp(im, pivot, disp, pad=PAD):
    """Deform `im` by a displacement field.

    disp(u, v, px, py) -> (dx, dy) in pixels, where u, v are pixel coordinates
    of the *destination* relative to the original image and (px, py) the foot
    pivot. Each destination pixel samples the source at (x - dx, y - dy).
    Returns (image, pivot) with the pivot moved into the new canvas.
    """
    a = np.array(im).astype(np.float32) / 255.0
    h, w = a.shape[:2]
    # premultiply to avoid dark halos when resampling
    a[:, :, :3] *= a[:, :, 3:4]
    a = cv2.copyMakeBorder(a, pad, pad, pad, pad, cv2.BORDER_CONSTANT, value=(0, 0, 0, 0))
    H, W = a.shape[:2]
    ys, xs = np.mgrid[0:H, 0:W].astype(np.float32)
    u = xs - pad
    v = ys - pad
    dx, dy = disp(u, v, pivot[0], pivot[1])
    mapx = (xs - dx).astype(np.float32)
    mapy = (ys - dy).astype(np.float32)
    out = cv2.remap(a, mapx, mapy, interpolation=cv2.INTER_CUBIC, borderMode=cv2.BORDER_CONSTANT, borderValue=(0, 0, 0, 0))
    out = np.clip(out, 0, 1)
    alpha = out[:, :, 3:4]
    rgb = np.where(alpha > 1e-4, out[:, :, :3] / np.maximum(alpha, 1e-4), 0)
    res = np.concatenate([np.clip(rgb, 0, 1), alpha], axis=2)
    img = Image.fromarray((res * 255 + 0.5).astype(np.uint8), 'RGBA')
    # trim, tracking the offset so the pivot stays on the ground point
    m = np.array(img)[:, :, 3] > 8
    ys_, xs_ = np.where(m)
    x0, y0 = max(0, xs_.min() - 2), max(0, ys_.min() - 2)
    x1, y1 = min(W, xs_.max() + 3), min(H, ys_.max() + 3)
    img = img.crop((x0, y0, x1, y1))
    return img, (pivot[0] + pad - x0, pivot[1] + pad - y0)


def body_bounds(im):
    a = np.array(im)[:, :, 3] > 40
    ys, xs = np.where(a)
    return xs.min(), ys.min(), xs.max(), ys.max()


# --------------------------------------------------------------------------- motions

def walk_disp(p, bounds, hip=0.70, stride=0.10, bob=0.045, sway=0.03, lean=0.04, cape=0.0, facing=1.0):
    """Walk-cycle displacement for phase p in [0, 1)."""
    x0, y0, x1, y1 = bounds
    bw, bh = x1 - x0, y1 - y0
    s = math.sin(TAU * p)
    lift = abs(math.sin(TAU * p))  # body highest when the legs pass

    def f(u, v, px, py):
        vn = (v - y0) / bh  # 0 head .. 1 feet
        upper = 1.0 - smoothstep(hip - 0.08, hip + 0.10, vn)
        legs = smoothstep(hip - 0.05, 1.0, vn)
        # which leg: left/right of the pivot (front/back in a side view)
        side = np.tanh((u - px) / (bw * 0.08))
        dx = side * legs * stride * bw * s
        # the forward leg lifts a little
        dy = -legs * np.maximum(0.0, side * s) * bh * 0.035
        # body bob + squash-and-stretch of the torso
        dy += -upper * bob * bh * lift
        dy += upper * (vn - hip) * bh * 0.04 * math.cos(2 * TAU * p)
        # sway and forward lean of the upper body
        dx += upper * (hip - vn) * bh * (sway * s + lean * facing)
        if cape:
            edge = np.clip(np.abs(u - px) / (bw * 0.5), 0, 1) ** 1.5
            dx += cape * bw * edge * np.sin(vn * 7.0 - TAU * p) * smoothstep(0.25, 0.9, vn) * np.sign(u - px)
        return dx, dy
    return f


def pose_disp(bounds, hip=0.70, lean=0.0, squash=0.0, shiver=0.0, seed=0):
    """Static pose change: lean (+ forward) of the upper body around the hip,
    squash (>0 shorter and wider) anchored at the feet."""
    x0, y0, x1, y1 = bounds
    bw, bh = x1 - x0, y1 - y0

    def f(u, v, px, py):
        vn = (v - y0) / bh
        upper = 1.0 - smoothstep(hip - 0.1, hip + 0.1, vn)
        dx = upper * (hip - vn) * bh * lean
        # vertical squash toward the feet, horizontal spread from the centre
        dy = (py - v) * -squash
        dx += (u - px) * squash * 0.6
        if shiver:
            rng = np.sin(v * 0.21 + seed) * np.cos(v * 0.13 + seed * 2.1)
            dx += rng * shiver * upper
        return dx, dy
    return f


def breathe_disp(bounds, amount, head_bob, hip=0.62, cape=0.0, phase=0.0):
    x0, y0, x1, y1 = bounds
    bw, bh = x1 - x0, y1 - y0

    def f(u, v, px, py):
        vn = (v - y0) / bh
        upper = 1.0 - smoothstep(hip - 0.15, hip + 0.15, vn)
        # chest rises: upper body stretched upward, anchored at the hips
        dy = -upper * ((hip - vn).clip(0) * bh * amount + head_bob * bh)
        dx = (u - px) * upper * amount * 0.25
        if cape:
            edge = np.clip(np.abs(u - px) / (bw * 0.5), 0, 1) ** 2
            dx += cape * bw * edge * np.sin(vn * 5.0 + phase) * smoothstep(0.3, 1.0, vn) * np.sign(u - px)
        return dx, dy
    return f


# --------------------------------------------------------------------------- builders

def save(group, name, img, pivot, meta):
    d = os.path.join(OUT, group)
    os.makedirs(d, exist_ok=True)
    img.save(os.path.join(d, name + '.png'), optimize=True)
    meta.setdefault(group, {})[name] = [round(pivot[0], 1), round(pivot[1], 1)]


# mice: (name in atlas, source file, leg stride, hip line)
MICE = [
    ('run', 'run', 0.10, 0.66),
    ('sword_a', 'sword_a', 0.10, 0.70),
    ('drum', 'drum', 0.08, 0.70),
    ('shooter', 'shooter', 0.08, 0.70),
    ('cannon', 'cannon', 0.0, 0.72),  # wheels must stay round: bob only
    ('key', 'key', 0.07, 0.70),
]


def facing_of(im):
    """Guess which way a side-view drawing faces: more mass in front of the feet."""
    a = np.array(im)[:, :, 3] > 40
    ys, xs = np.where(a)
    px, _ = oa.foot_pivot(im)
    top = ys < ys.min() + (ys.max() - ys.min()) * 0.45
    return 1.0 if xs[top].mean() >= px else -1.0


def build_mice(meta):
    for name, src, stride, hip in MICE:
        im = oa.clean(oa.load(f'{oa.A}/enemies/{src}.png'))
        piv = oa.foot_pivot(im)
        b = body_bounds(im)
        fdir = facing_of(im)
        meta.setdefault('facing', {})[name] = fdir
        for i in range(4):
            img, pv = warp(im, piv, walk_disp(i / 4, b, hip=hip, stride=stride, facing=fdir))
            save('mice', f'{name}_w{i}', img, pv, meta)
        img, pv = warp(im, piv, pose_disp(b, hip=hip, lean=-0.18 * fdir, squash=0.07))
        save('mice', f'{name}_wind', img, pv, meta)
        img, pv = warp(im, piv, pose_disp(b, hip=hip, lean=0.22 * fdir, squash=-0.05))
        save('mice', f'{name}_hit', img, pv, meta)


def build_king(meta, down=0.6):
    def ext(n):
        im = oa.clean(oa.load(f'{oa.EXTRACTED}/boss_{n}.png'), keep_ratio=0.004, border_ratio=0.05)
        return oa.scale(im, down)

    walk = ext('walk')
    piv = oa.foot_pivot(walk)
    b = body_bounds(walk)
    fdir = facing_of(walk)
    for i in range(4):
        img, pv = warp(walk, piv, walk_disp(i / 4, b, hip=0.74, stride=0.06, bob=0.03, sway=0.015, lean=0.0, cape=0.035, facing=fdir))
        save('king', f'walk_{i}', img, pv, meta)
    front = ext('front')
    piv = oa.foot_pivot(front)
    b = body_bounds(front)
    for i, (amt, hb, ph) in enumerate([(0.0, 0.0, 0.0), (0.03, 0.012, 2.1), (0.05, 0.02, 4.2)]):
        img, pv = warp(front, piv, breathe_disp(b, amt, hb, cape=0.025, phase=ph))
        save('king', f'idle_{i}', img, pv, meta)
    roar = oa.scale(oa.clean(oa.load(f'{oa.A}/boss/roar.png')), 2.0 * down)
    piv = oa.foot_pivot(roar)
    b = body_bounds(roar)
    for i in range(2):
        img, pv = warp(roar, piv, pose_disp(b, hip=0.7, lean=0.04 * (1 if i else -1), squash=-0.03 * i, shiver=5.0, seed=i * 3.0))
        save('king', f'roar_{i}', img, pv, meta)
    meta['king_scale'] = 1.0 / down


def build_hero(meta):
    base = oa.clean(oa.load(f'{oa.A}/hero/idle_a.png'))
    piv = oa.foot_pivot(base)
    b = body_bounds(base)
    for i, (amt, hb) in enumerate([(0.025, 0.008), (0.045, 0.016)]):
        img, pv = warp(base, piv, breathe_disp(b, amt, hb, hip=0.6))
        save('hero', f'idle_breath{i}', img, pv, meta)
    crouch = oa.clean(oa.load(f'{oa.A}/hero/crouch.png'))
    piv = oa.foot_pivot(crouch)
    b = body_bounds(crouch)
    img, pv = warp(crouch, piv, pose_disp(b, hip=0.6, squash=0.10))
    save('hero', 'land_squash', img, pv, meta)
    img, pv = warp(base, oa.foot_pivot(base), pose_disp(body_bounds(base), hip=0.6, squash=-0.09, lean=0.06))
    save('hero', 'takeoff', img, pv, meta)


def main():
    meta = {}
    print('mice');  build_mice(meta)
    print('king');  build_king(meta)
    print('hero');  build_hero(meta)
    with open(os.path.join(OUT, 'pivots.json'), 'w') as f:
        json.dump(meta, f, indent=1)
    n = sum(len(v) for k, v in meta.items() if isinstance(v, dict) and k != 'facing')
    print(f'{n} frames -> {OUT}')


if __name__ == '__main__':
    main()
