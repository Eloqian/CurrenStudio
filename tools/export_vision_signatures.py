#!/usr/bin/env python3
"""Export compact, versioned numeric vision signatures from a private reference directory.

Delegates 24x24 luma+HSV extraction to the Rust `export_scene_signatures` example so
exported `scene_signatures.json` preserves exact 0-ULP shortest-roundtrip `f32` parity
with `uma-vision::SceneSignature::from_frame` and writes a SHA-256 `manifest.json`
(`schema_version = 1`). Supply descriptors, layouts and the UAF lexicon in the
output directory or use --copy-companions to copy them from --src.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import subprocess
from pathlib import Path

NUMERIC_COMPANIONS: tuple[tuple[str, str], ...] = (
    ("control_layouts", "control_layouts.json"),
    ("support_signatures", "support_signatures.json"),
    ("trainee_signatures", "trainee_signatures.json"),
    ("partner_portrait_signatures", "partner_portrait_signatures.json"),
    ("skill_title_signatures", "skill_title_signatures.json"),
    ("uaf_cn_lexicon", "uaf_cn_lexicon.json"),
    ("uaf_roi_layout", "uaf_roi_layout.json"),
)


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write_manifest(out_dir: Path) -> None:
    sources = {
        "scene_signatures": ("CN game screens, 24x24 descriptors via tools/export_vision_signatures.py", "see THIRD_PARTY_NOTICES.md"),
        "control_layouts": ("Curren Studio, normalized control coordinates and visual observations", "GPL-3.0-only"),
        "support_signatures": ("CN game support-card portraits, 16x16 RGB descriptors", "see THIRD_PARTY_NOTICES.md"),
        "trainee_signatures": ("CN game trainee portraits, 16x16 RGB descriptors", "see THIRD_PARTY_NOTICES.md"),
        "partner_portrait_signatures": ("CN game training partner portraits, 16x16 RGB descriptors", "see THIRD_PARTY_NOTICES.md"),
        "skill_title_signatures": ("CN skill names in resources/game_data/skills.json, rendered with Noto Sans SC Bold", "GPL-3.0-only"),
        "uaf_cn_lexicon": ("Curren Studio, wording read from the CN 2.6 client", "GPL-3.0-only"),
        "uaf_roi_layout": ("Curren Studio, regions computed from CN 2.6 client layouts", "GPL-3.0-only"),
    }
    entries = []
    for asset_id, filename in (("scene_signatures", "scene_signatures.json"), *NUMERIC_COMPANIONS):
        source, license_name = sources[asset_id]
        entries.append({
            "id": asset_id, "kind": "template", "scenario": "uaf" if asset_id.startswith("uaf_") else None,
            "relative_path": filename, "sha256": sha256_file(out_dir / filename),
            "source": source, "license": license_name,
        })
    path = out_dir / "manifest.json"
    path.write_text(json.dumps({"schema_version": 1, "entries": entries}, indent=2) + "\n",
                    encoding="utf-8", newline="\n")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--src",
        type=Path,
        required=True,
        help="Private directory containing vision_refs.json and raw PNG/RGBA captures",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=Path(__file__).resolve().parents[1] / "resources" / "vision_refs",
        help="Public output directory (default: resources/vision_refs)",
    )
    parser.add_argument(
        "--copy-companions",
        action="store_true",
        help="Copy signature descriptors, control and UAF layouts, and the UAF lexicon",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify 0-ULP recognition parity against every PNG in --src",
    )
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parents[1]
    out_file = args.out / "scene_signatures.json"
    cmd = [
        "cargo",
        "run",
        "--release",
        "-p",
        "uma-engine",
        "--example",
        "export_scene_signatures",
        "--",
        "--src",
        str(args.src),
        "--out",
        str(out_file),
    ]
    if args.verify:
        cmd.append("--verify")
    subprocess.run(cmd, cwd=repo_root, check=True)

    if args.copy_companions:
        for _id, filename in NUMERIC_COMPANIONS:
            src_f = args.src / filename
            if src_f.is_file():
                shutil.copy2(src_f, args.out / filename)

    write_manifest(args.out)
    print(f"Wrote SHA-256 manifest -> {args.out / 'manifest.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
