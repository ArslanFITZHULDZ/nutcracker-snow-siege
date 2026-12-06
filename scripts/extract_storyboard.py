#!/usr/bin/env python3
"""Re-extract the 27 storyboard frames of SNOW BARRAGE from storyboard.png.

The art pack's 256px cells crop snowballs at the cell borders, so frames are
cut again here with boundaries half-way between neighbouring frames. The dark
storyboard backdrop is flood-filled from the row border, and a 2px ink line is
re-drawn around the figure (the original ink is almost the backdrop colour).
"""
import os
import sys
import cv2
import numpy as np
import json

FEET = {}

SRC = sys.argv[1]
OUT = sys.argv[2]
ROWS = [  # (y0, y1, [(frame_no, x_center)]) in full-image coordinates; labels are below y1
    (250, 393, [(1, 235), (2, 430), (3, 595), (4, 755), (5, 920), (6, 1085), (7, 1250), (8, 1420)]),
    (420, 562, [(9, 215), (10, 330), (11, 445), (12, 565), (13, 685), (14, 805), (15, 930), (16, 1055),
                (17, 1185), (18, 1320), (19, 1455)]),
    (590, 731, [(21, 245), (22, 405), (23, 550), (24, 710), (25, 920), (26, 1090), (27, 1275), (28, 1450)]),
]
SCALE = 1.7  # storyboard figures are ~110 px tall; upscale to roughly match the hero atlas


def main():
    img = cv2.imread(SRC)
    os.makedirs(OUT, exist_ok=True)
    for y0, y1, frames in ROWS:
        band = img[y0:y1, 150:1536]
        lab = band.astype(np.float32)
        bgc = np.median(np.concatenate([lab[0], lab[-1]]), axis=0)
        dist = np.linalg.norm(lab - bgc, axis=2)
        bgl = (dist < 26).astype(np.uint8)
        num, labels = cv2.connectedComponents(bgl, connectivity=4)
        border = set(np.unique(np.concatenate([labels[0], labels[-1], labels[:, 0], labels[:, -1]]))) - {0}
        bg = np.isin(labels, list(border)) & (bgl == 1)
        fg = (~bg).astype(np.uint8)
        fg = cv2.morphologyEx(fg, cv2.MORPH_OPEN, np.ones((2, 2), np.uint8))
        xs = np.array([c - 150 for _, c in frames])
        # assign every connected component to the frame whose centre is nearest
        n2, l2, st, cents = cv2.connectedComponentsWithStats(fg, connectivity=8)
        owner = np.full(n2, -1)
        for k in range(1, n2):
            if st[k, cv2.CC_STAT_AREA] < 14 or st[k, cv2.CC_STAT_LEFT] < 12:
                continue
            owner[k] = int(np.argmin(np.abs(xs - cents[k][0])))
        for i, (no, c) in enumerate(frames):
            m = np.isin(l2, np.where(owner == i)[0]).astype(np.uint8)
            ys_, xs_ = np.where(m)
            x0, x1 = max(0, xs_.min() - 4), min(m.shape[1], xs_.max() + 5)
            yy0, yy1 = max(0, ys_.min() - 4), min(m.shape[0], ys_.max() + 5)
            m = m[yy0:yy1, x0:x1]
            rgb = band[yy0:yy1, x0:x1].copy()
            outline = cv2.dilate(m, np.ones((3, 3), np.uint8), iterations=1)
            ring = (outline > 0) & (m == 0)
            rgb[ring] = (34, 35, 36)
            alpha = (outline * 255).astype(np.uint8)
            rgba = np.dstack([rgb, alpha])
            rgba = cv2.resize(rgba, None, fx=SCALE, fy=SCALE, interpolation=cv2.INTER_CUBIC)
            rgba[:, :, 3] = cv2.GaussianBlur(rgba[:, :, 3], (3, 3), 0)
            # foot line in output pixels: bottom of the row band minus the crop offset
            cv2.imwrite(os.path.join(OUT, f'sb{no:02d}.png'), rgba)
            FEET[no] = [round((c - 150 - x0) * SCALE, 1), round((y1 - y0 - 8 - yy0) * SCALE, 1)]
    with open(os.path.join(OUT, 'pivots.json'), 'w') as f:
        json.dump(FEET, f)
    print('ok')


if __name__ == '__main__':
    main()
