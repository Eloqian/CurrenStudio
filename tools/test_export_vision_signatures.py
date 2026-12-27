"""Check the exported template inventory against the engine's actual reads."""

import hashlib
import json
import re
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import export_vision_signatures as exporter  # noqa: E402
import export_skill_titles as titles  # noqa: E402


class VisionBundleTests(unittest.TestCase):
    def test_title_stems_keep_grades_out_of_name_descriptors(self) -> None:
        rows = [
            {"name": name}
            for name in ["阪神赛场○", "阪神赛场◎", "阪神赛场×", "毫不迷茫", " 加速装置X ", "速度★"]
        ]
        self.assertEqual(titles.stems(rows), ["毫不迷茫", "阪神赛场"])

    def test_cn_title_grid_contains_plain_numeric_stems_for_new_skills(self) -> None:
        path = ROOT / "resources/vision_refs/skill_title_signatures.json"
        pack = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(pack["version"], 1)
        descriptors = pack["stems"]
        for name in ["毫不迷茫", "坚定一心", "短距离弯道", "阪神赛场"]:
            self.assertIn(name, descriptors)
        for stem, grid in descriptors.items():
            self.assertRegex(stem, r"^[\u3400-\u9fff]{2,16}$")
            self.assertEqual(len(grid), len(stem) * 64)
            self.assertRegex(grid, r"^[0-9a-f]+$")
            self.assertGreater(len(set(grid)), 1)

    def test_export_matches_verified_bundle(self) -> None:
        reader = ROOT / "crates/uma-engine/src/runtime_observer/verified_bundle.rs"
        required = re.findall(
            r'self\.read(?:::\s*<[^(]+>)?\s*\(\s*"([^"]+\.json)"',
            reader.read_text(encoding="utf-8").partition("#[cfg(test)]")[0],
        )
        src = ROOT / "resources/vision_refs"
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            # Reuse the scene export so the test needs neither Cargo nor private captures.
            shutil.copy2(src / "scene_signatures.json", out)
            argv = ["export", "--src", str(src), "--out", tmp, "--copy-companions"]
            with patch.object(sys, "argv", argv), patch.object(exporter.subprocess, "run"):
                self.assertEqual(exporter.main(), 0)

            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            entries = manifest["entries"]
            self.assertCountEqual([e["relative_path"] for e in entries], required)
            for entry in entries:
                path = out / entry["relative_path"]
                self.assertEqual(entry["id"], path.stem)
                self.assertEqual(entry["kind"], "template")
                digest = hashlib.sha256(path.read_bytes()).hexdigest()
                self.assertEqual(entry["sha256"], digest)
                if path.name.startswith("uaf_"):
                    self.assertEqual(entry["scenario"], "uaf")
                    self.assertTrue(entry["source"].startswith("Curren Studio"))
                committed = json.loads((src / "manifest.json").read_text(encoding="utf-8"))
                self.assertIn(entry, committed["entries"])

    def test_missing_uaf_layout_cannot_publish_partial_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "scene_signatures.json").write_bytes(b"{}")
            for _, filename in exporter.NUMERIC_COMPANIONS:
                if filename != "uaf_roi_layout.json":
                    (out / filename).write_bytes(b"{}")
            with self.assertRaisesRegex(FileNotFoundError, "uaf_roi_layout"):
                exporter.write_manifest(out)
            self.assertFalse((out / "manifest.json").exists())


if __name__ == "__main__":
    unittest.main()
