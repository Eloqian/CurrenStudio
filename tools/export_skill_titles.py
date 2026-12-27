"""Build title descriptors from the packaged CN skill table and an open CJK font.

The runtime receives a compact stroke density grid for each distinct Han stem.
Grade marks and prices are measured separately on the actual screen. No game
frames, font files, rendered bitmaps or OCR transcripts go into the bundle.
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path


def stems(rows: list[dict]) -> list[str]:
    names = {row["name"].strip().removesuffix("○").removesuffix("◎").removesuffix("×")
             for row in rows}
    return sorted(name for name in names if re.fullmatch(r"[\u3400-\u9fff]{2,16}", name))


def describe(font, name: str) -> str:
    import cv2
    import numpy as np
    from PIL import Image, ImageDraw

    box = font.getbbox(name)
    image = Image.new("L", (box[2] - box[0], box[3] - box[1]))
    ImageDraw.Draw(image).text((-box[0], -box[1]), name, font=font, fill=255)
    alpha = np.asarray(image)
    y, x = np.where(alpha >= 115)
    if not len(y):
        raise ValueError(f"no glyphs rendered for {name}")
    ink = alpha[y.min():y.max() + 1, x.min():x.max() + 1]
    grid = cv2.resize(ink, (8 * len(name), 8), interpolation=cv2.INTER_AREA)
    return "".join(format(int(v), "x") for v in np.rint(grid / 17).flat)


def main() -> None:
    from PIL import ImageFont
    from export_vision_signatures import write_manifest

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skills", type=Path, default=Path(__file__).resolve().parents[1] / "resources/game_data/skills.json",
                        help="versioned game_data/skills.json")
    parser.add_argument("--font", default="NotoSansSC-Bold.ttf")
    parser.add_argument("--out", type=Path, default=Path(__file__).resolve().parents[1] / "resources/vision_refs")
    args = parser.parse_args()
    font = ImageFont.truetype(args.font, 36)
    table = json.loads(args.skills.read_text(encoding="utf-8"))
    if table["version"] != 1 or not isinstance(table["entries"], list):
        parser.error("invalid skill table header")
    names = stems(table["entries"])
    if not names:
        parser.error("empty CN name set")
    data = {"version": 1, "stems": {name: describe(font, name) for name in names}}
    path = args.out / "skill_title_signatures.json"
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    write_manifest(args.out)
    print(f"{len(names)} title stems from {font.getname()} -> {path.name}")


if __name__ == "__main__":
    main()
