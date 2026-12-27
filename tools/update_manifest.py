"""Refresh SHA-256 digests for a Curren Studio data pack."""
import argparse
import hashlib
import json
import os
from pathlib import Path
from tempfile import NamedTemporaryFile


def update_manifest(directory: Path) -> None:
    directory = directory.resolve(strict=True)
    path = directory / "manifest.json"
    manifest = json.loads(path.read_text(encoding="utf-8"))
    if manifest.get("schema_version") != 1 or not isinstance(manifest.get("entries"), list):
        raise ValueError("expected a version 1 asset manifest")
    for entry in manifest["entries"]:
        filename = entry["relative_path"]
        asset = (directory / filename).resolve(strict=True)
        if not asset.is_relative_to(directory) or asset == path or Path(filename).is_absolute():
            raise ValueError(f"invalid asset path: {filename}")
        data = asset.read_bytes()
        if asset.suffix == ".json":
            data = data.replace(b"\r\n", b"\n")
        entry["sha256"] = hashlib.sha256(data).hexdigest()

    payload = (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
    if path.read_bytes() == payload:
        return
    temporary = NamedTemporaryFile(dir=directory, delete=False)
    pending = Path(temporary.name)
    try:
        with temporary:
            temporary.write(payload)
        os.replace(pending, path)
    finally:
        pending.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory containing manifest.json")
    update_manifest(parser.parse_args().directory)
