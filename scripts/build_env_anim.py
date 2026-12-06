#!/usr/bin/env python3
"""Pack the environment animation frames (Snow_Siege_Environment_Frames.zip)
into one compact game atlas: assets/environment/env_anim.png + env_anim.json.

    python scripts/build_env_anim.py <unzipped Snow_Siege_Environment_Frames dir>

* every cycle keeps one shared crop box, so all 4 frames stay registered
  (same centre, no jitter);
* cells are trimmed to the union of their opaque pixels and downscaled
  (the game draws them at 0.15-0.7 of the 320/384 px source cells);
* the per-frame `scale` field (7th value) restores source-pixel units, so the
  game code can use the scale values recommended in the pack's README;
* pivots: flag = foot of the pole, lantern = foot of the post, the rest = the
  original cell centre ("anchor": "center" in animations.json).

Only the packed atlas ships in the web build; source frames and previews do not.
"""
import json
import os
import sys

from PIL import Image

DOWNSCALE = {  # source px -> atlas px
    "castle_flag": 0.34,
    "castle_window": 0.30,
    "lantern_top": 0.36,
    "wind_gust": 0.55,
    "powder_drift": 0.40,
    "ground_sparkle": 0.50,
    "magic_burst": 0.50,
}
PAD = 2
ATLAS_W = 1024


def main(src):
    meta = json.load(open(os.path.join(src, "animations.json")))
    sheets = {}
    packed = []  # (name, image, pivot, scale)
    info = {}
    for name, anim in meta["animations"].items():
        cells = []
        for fr in anim["frames"]:
            atlas = fr["atlas"]
            if atlas not in sheets:
                sheets[atlas] = Image.open(os.path.join(src, atlas)).convert("RGBA")
            x, y, w, h = fr["source"]
            cells.append(sheets[atlas].crop((x, y, x + w, y + h)))
        cw, ch = cells[0].size
        # union of opaque pixels across the cycle
        box = None
        for c in cells:
            b = c.getchannel("A").point(lambda a: 255 if a > 8 else 0).getbbox()
            if b is None:
                continue
            box = b if box is None else (min(box[0], b[0]), min(box[1], b[1]), max(box[2], b[2]), max(box[3], b[3]))
        x0, y0, x1, y1 = box
        if name in ("castle_flag", "lantern_top"):
            # pivot on the foot of the pole/post: mean x of opaque pixels in the bottom rows
            xs = []
            for c in cells:
                a = c.getchannel("A")
                for yy in range(y1 - 6, y1):
                    for xx in range(x0, x1):
                        if a.getpixel((xx, yy)) > 128:
                            xs.append(xx)
            pivot = (sum(xs) / len(xs), y1)
        else:
            pivot = (cw / 2, ch / 2)
        k = DOWNSCALE[name]
        tw = max(1, round((x1 - x0) * k))
        th = max(1, round((y1 - y0) * k))
        for i, c in enumerate(cells):
            img = c.crop(box).resize((tw, th), Image.LANCZOS)
            piv = ((pivot[0] - x0) * k, (pivot[1] - y0) * k)
            packed.append((f"{name}_{i}", img, piv, 1.0 / k))
        info[name] = {"frames": len(cells), "fps": anim["fps"], "loop": anim["loop"]}

    # simple shelf packing
    x = y = shelf = 0
    places = []
    for name, img, piv, sc in packed:
        w, h = img.size
        if x + w + PAD > ATLAS_W:
            x = 0
            y += shelf + PAD
            shelf = 0
        places.append((x, y))
        x += w + PAD
        shelf = max(shelf, h)
    H = y + shelf
    H = 1 << (H - 1).bit_length()
    out = Image.new("RGBA", (ATLAS_W, H), (0, 0, 0, 0))
    frames = {}
    for (name, img, piv, sc), (px, py) in zip(packed, places):
        out.paste(img, (px, py))
        w, h = img.size
        frames[name] = [px, py, w, h, round(piv[0], 1), round(piv[1], 1), round(sc, 4)]
    dst = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "environment")
    out.save(os.path.join(dst, "env_anim.png"), optimize=True)
    with open(os.path.join(dst, "env_anim.json"), "w") as f:
        json.dump({"image": "env_anim.png", "w": ATLAS_W, "h": H, "format": "x,y,w,h,pivot_x,pivot_y,scale",
                   "frames": frames}, f, indent=1)
    for name, c in info.items():
        print(f"  {name}: {c['frames']} frames @ {c['fps']} fps, loop={c['loop']}")
    print(f"env_anim.png {ATLAS_W}x{H}, {len(frames)} frames, {os.path.getsize(os.path.join(dst, 'env_anim.png'))} bytes")


if __name__ == "__main__":
    main(sys.argv[1])
