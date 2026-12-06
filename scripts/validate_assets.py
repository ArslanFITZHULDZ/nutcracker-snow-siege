#!/usr/bin/env python3
"""Check animation links, atlas geometry and localized menu labels before packaging."""
from pathlib import Path
import json
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "assets"
FOLDERS = {
    "hero": "characters", "hero_extra": "characters", "guests": "characters", "mice": "enemies", "king": "bosses",
    "ultimate": "ultimate", "fx": "effects", "snow": "snow", "ui": "ui",
}


def validate():
    errors = []
    atlases = {}
    for name, folder in FOLDERS.items():
        path = ASSETS / folder / f"{name}.json"
        atlas = json.loads(path.read_text())
        with Image.open(path.with_suffix(".png")) as im:
            if im.size != (atlas["w"], atlas["h"]):
                errors.append(f"{name}: PNG size disagrees with JSON")
        for key, f in atlas["frames"].items():
            x, y, w, h = f[:4]
            if w <= 0 or h <= 0 or x < 0 or y < 0 or x + w > atlas["w"] or y + h > atlas["h"]:
                errors.append(f"{name}/{key}: frame exceeds atlas")
        atlases[name] = atlas["frames"]

    for name, clip in json.loads((ROOT / "config/animations.json").read_text())["clips"].items():
        if not clip["frames"] or clip["fps"] <= 0:
            errors.append(f"{name}: empty or invalid clip")
        frames = atlases.get(clip["atlas"], {})
        for frame in clip["frames"]:
            if frame not in frames:
                errors.append(f"{name}: missing {clip['atlas']}/{frame}")
        for event in clip.get("events", []):
            if not 0 <= event["frame"] < len(clip["frames"]):
                errors.append(f"{name}: event frame out of range")

    strings = json.loads((ROOT / "config/strings.json").read_text())
    for lang in ("ru", "kk", "en"):
        for key in ("difficulty", "diff_cozy", "diff_classic", "diff_challenge"):
            if not strings[lang].get(key):
                errors.append(f"{lang}: missing {key}")
    for name in ("cozy", "classic", "challenge"):
        with Image.open(ASSETS / "ui" / f"difficulty_{name}.png") as im:
            if im.size != (256, 256) or im.mode != "RGBA":
                errors.append(f"difficulty_{name}: expected 256x256 RGBA")
    if errors:
        raise SystemExit("\n".join(errors))
    print(f"OK: {len(atlases)} atlases, {sum(map(len, atlases.values()))} frames, "
          f"{len(json.loads((ROOT / 'config/animations.json').read_text())['clips'])} clips, 3 difficulty icons")


if __name__ == "__main__":
    validate()
