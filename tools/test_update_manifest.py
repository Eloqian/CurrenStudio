import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from update_manifest import update_manifest


class ManifestUpdateTests(unittest.TestCase):
    def test_updates_hash_only_and_preserves_metadata(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "cards.json").write_bytes(b"[]\r\n")
            entry = {"id": "cards", "relative_path": "cards.json", "source": "国服", "license": "fixture", "sha256": "old"}
            path = root / "manifest.json"
            path.write_text(json.dumps({"schema_version": 1, "entries": [entry]}), encoding="utf-8")
            update_manifest(root)
            updated = path.read_bytes()
            self.assertEqual(json.loads(updated)["entries"], [dict(entry, sha256=hashlib.sha256(b"[]\n").hexdigest())])
            update_manifest(root)
            self.assertEqual(updated, path.read_bytes())

    def test_model_hash_uses_the_original_binary_bytes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            model = bytes([255, 13, 10, 0])
            (root / "model.onnx").write_bytes(model)
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({"schema_version": 1, "entries": [{"relative_path": "model.onnx"}]}))
            update_manifest(root)
            entry = json.loads(manifest.read_bytes())["entries"][0]
            self.assertEqual(entry["sha256"], hashlib.sha256(model).hexdigest())

    def test_failed_entry_leaves_manifest_intact(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            pack = root / "data"
            pack.mkdir()
            (root / "outside.json").write_bytes(b"[]")
            path = pack / "manifest.json"
            for name in ("../outside.json", "missing.json", "manifest.json"):
                original = json.dumps({"schema_version": 1, "entries": [{"relative_path": name}]}).encode()
                path.write_bytes(original)
                with self.subTest(name=name), self.assertRaises((ValueError, OSError)):
                    update_manifest(pack)
                self.assertEqual(path.read_bytes(), original)
