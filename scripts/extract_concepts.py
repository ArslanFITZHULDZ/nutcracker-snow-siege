#!/usr/bin/env python3
"""Extract extra poses from parchment model sheets (reference/*_model.png).

The sheets are painted on beige parchment. For each crop we estimate the paper
colour from the crop border, flood-fill paper-like pixels connected to the border
and keep the remaining figure as RGBA. Output goes to assets_src/extracted/.
Originals are never modified.
"""
import sys, os
import cv2
import numpy as np

SRC = sys.argv[1] if len(sys.argv) > 1 else '../Snow_Siege_Animation_Pack/reference/reference'
OUT = sys.argv[2] if len(sys.argv) > 2 else 'assets_src/extracted'

CROPS = {
    'hero_model.png': {
        'hero_front': (60, 15, 275, 445),
        'hero_jump': (630, 440, 845, 705),
        'hero_slide': (850, 440, 1228, 705),
        'hero_dash': (300, 460, 615, 705),
        'hero_hurt': (25, 695, 335, 980),
        'hero_stun': (390, 715, 645, 980),
        'hero_death': (650, 780, 1005, 965),
        'hero_buried': (1035, 690, 1325, 965),
    },
    'boss_model.png': {
        'boss_front': (25, 5, 455, 425),
        'boss_walk': (775, 40, 1145, 425),
        'boss_sword': (25, 645, 455, 1000),
        'boss_lunge': (485, 655, 955, 1000),
        'boss_summon': (945, 655, 1515, 1000),
        'boss_head_1': (35, 445, 260, 665),
        'boss_head_2': (295, 445, 525, 665),
        'boss_head_3': (555, 445, 775, 665),
        'boss_head_4': (790, 445, 1005, 665),
        'boss_head_5': (1025, 445, 1265, 665),
        'boss_head_6': (1285, 445, 1515, 665),
    },
}


def extract(img, box, tol):
    x0, y0, x1, y1 = box
    crop = img[y0:y1, x0:x1].copy()
    lab = cv2.cvtColor(crop, cv2.COLOR_BGR2LAB).astype(np.float32)
    border = np.concatenate([lab[0], lab[-1], lab[:, 0], lab[:, -1]])
    paper = np.median(border, axis=0)
    # allow the paper tone to vary slowly across the crop (stains, vignetting)
    dist = np.linalg.norm(lab - paper, axis=2)
    paperlike = (dist < tol).astype(np.uint8)
    # light low-chroma speckle on the paper also counts as paper when connected
    h, w = paperlike.shape
    ff = np.zeros((h + 2, w + 2), np.uint8)
    bg = np.zeros((h, w), np.uint8)
    m = paperlike.copy()
    # flood from every border pixel that is paperlike
    num, labels = cv2.connectedComponents(m, connectivity=4)
    border_labels = set(np.unique(np.concatenate([labels[0], labels[-1], labels[:, 0], labels[:, -1]])))
    border_labels.discard(0)
    for lbl in border_labels:
        if m[labels == lbl].size and paperlike[labels == lbl][0]:
            bg[labels == lbl] = 1
    fg = (1 - bg).astype(np.uint8)
    # remove small floating specks and keep components near the largest
    num, labels, stats, _ = cv2.connectedComponentsWithStats(fg, connectivity=8)
    if num > 1:
        areas = stats[1:, cv2.CC_STAT_AREA]
        biggest = areas.max()
        keep = np.zeros_like(fg)
        for i in range(1, num):
            if stats[i, cv2.CC_STAT_AREA] >= max(60, biggest * 0.01):
                keep[labels == i] = 1
        fg = keep
    # fill holes that are not connected to the border (interior paper-coloured fur stays opaque)
    inv = (1 - fg).astype(np.uint8)
    num, labels = cv2.connectedComponents(inv, connectivity=4)
    outer = set(np.unique(np.concatenate([labels[0], labels[-1], labels[:, 0], labels[:, -1]])))
    holes = np.isin(labels, list(outer), invert=True) & (inv == 1)
    # large enclosed holes that are clearly paper (e.g. between legs) are kept transparent
    num2, l2, st2, _ = cv2.connectedComponentsWithStats(holes.astype(np.uint8), connectivity=4)
    for i in range(1, num2):
        region = l2 == i
        if st2[i, cv2.CC_STAT_AREA] < 120 or dist[region].mean() > tol * 0.75:
            fg[region] = 1
    alpha = (fg * 255).astype(np.uint8)
    alpha = cv2.erode(alpha, np.ones((2, 2), np.uint8))
    alpha = cv2.GaussianBlur(alpha, (3, 3), 0)
    rgba = cv2.cvtColor(crop, cv2.COLOR_BGR2BGRA)
    rgba[:, :, 3] = alpha
    ys, xs = np.where(alpha > 8)
    if len(xs) == 0:
        return rgba
    return rgba[ys.min():ys.max() + 1, xs.min():xs.max() + 1]


# paper pockets enclosed by limbs / ground shadow: (x, y) seeds in output pixels
POCKETS = {
    'boss_sword': [(250, 290), (215, 300)],

    'hero_hurt': [(130, 250), (140, 245)],
}


def clear_pockets(rgba, seeds, tol=30):
    lab = cv2.cvtColor(rgba[:, :, :3], cv2.COLOR_BGR2LAB).astype(np.float32)
    h, w = lab.shape[:2]
    for sx, sy in seeds:
        if not (0 <= sx < w and 0 <= sy < h) or rgba[sy, sx, 3] == 0:
            continue
        ref = lab[sy, sx]
        near = (np.linalg.norm(lab - ref, axis=2) < tol).astype(np.uint8)
        num, labels = cv2.connectedComponents(near, connectivity=4)
        region = labels == labels[sy, sx]
        if region.sum() > h * w * 0.25:
            continue  # would eat the character: skip this seed
        region = cv2.dilate(region.astype(np.uint8), np.ones((2, 2), np.uint8)).astype(bool)
        rgba[region, 3] = 0
    return rgba


def main():
    os.makedirs(OUT, exist_ok=True)
    for sheet, crops in CROPS.items():
        img = cv2.imread(os.path.join(SRC, sheet))
        for name, box in crops.items():
            out = extract(img, box, tol=22)
            if name in POCKETS:
                out = clear_pockets(out, POCKETS[name])
            cv2.imwrite(os.path.join(OUT, name + '.png'), out)
            print(name, out.shape)


if __name__ == '__main__':
    main()
