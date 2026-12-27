"""Build the picture pack that the program downloads at its first start.

    python tools/build_art_pack.py --version 1 --card-art FOLDER --skill-icons FOLDER --out FOLDER

FOLDER for --card-art holds trainees/<id>.webp and supports/<id>.webp, the one for --skill-icons holds <icon>.png.
The same pictures always give the same bytes. Anything unexpected in the folders stops the build.
The pictures belong to the game company: neither they nor the pack go into this repository or the release package.

Publish the zip, then copy version, size and sha256 from the manifest into crates/uma-engine/src/art_pack/source.rs.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import struct
import zipfile
from pathlib import Path

MAX_PICTURE = 1024 * 1024
MAX_ID = 2**32 - 1
PNG_CHUNKS = {b"IHDR", b"PLTE", b"tRNS", b"IDAT", b"IEND"}
WEBP_CHUNKS = {b"VP8 ", b"VP8L", b"VP8X", b"ALPH"}


def png_chunks(data: bytes) -> set[bytes]:
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError("not a PNG file")
    chunks, at = [], 8
    while at < len(data):
        size, kind = struct.unpack_from(">I4s", data, at)
        chunks.append(kind)
        at += 12 + size
    if at != len(data) or chunks[-1] != b"IEND":
        raise ValueError("PNG file is cut off or has something behind its end")
    return set(chunks)


def webp_chunks(data: bytes) -> set[bytes]:
    if data[:4] != b"RIFF" or data[8:12] != b"WEBP" or struct.unpack_from("<I", data, 4)[0] + 8 != len(data):
        raise ValueError("not a whole WebP file")
    chunks, at = set(), 12
    while at < len(data):
        kind, size = struct.unpack_from("<4sI", data, at)
        chunks.add(kind)
        at += 8 + size + size % 2
    if at != len(data):
        raise ValueError("WebP file is cut off")
    return chunks


def check_picture(data: bytes, extension: str) -> None:
    if len(data) > MAX_PICTURE:
        raise ValueError(f"larger than {MAX_PICTURE} bytes")
    read, known = (png_chunks, PNG_CHUNKS) if extension == "png" else (webp_chunks, WEBP_CHUNKS)
    try:
        extra = read(data) - known
    except struct.error as error:
        raise ValueError("file is cut off") from error
    if extra:
        raise ValueError(f"holds more than the picture: {sorted(extra)}")


def read_folder(folder: Path, extension: str) -> dict[int, bytes]:
    pictures = {}
    for path in folder.iterdir():
        number = re.fullmatch(rf"([1-9][0-9]*)\.{extension}", path.name)
        if number is None or int(number[1]) > MAX_ID or path.is_symlink() or not path.is_file():
            raise ValueError(f"{path.name}: expected only files named <number>.{extension}")
        data = path.read_bytes()
        try:
            check_picture(data, extension)
        except ValueError as error:
            raise ValueError(f"{path.name}: {error}") from error
        pictures[int(number[1])] = data
    if not pictures:
        raise ValueError(f"no pictures in the folder for .{extension} files")
    return pictures


def build(version: int, card_art: Path, skill_icons: Path, out: Path) -> dict:
    if version < 1:
        raise ValueError("the version counts from 1")
    unknown = {path.name for path in card_art.iterdir()} - {"trainees", "supports"}
    if unknown:
        raise ValueError(f"unexpected in the card art folder: {sorted(unknown)}")
    folders = {
        "card_art/supports": (read_folder(card_art / "supports", "webp"), "webp"),
        "card_art/trainees": (read_folder(card_art / "trainees", "webp"), "webp"),
        "skill_icons": (read_folder(skill_icons, "png"), "png"),
    }
    out.mkdir(parents=True, exist_ok=True)
    archive = out / f"CurrenStudio-art-{version}.zip"
    # The pictures are compressed already, so they are only stored.
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_STORED) as pack:
        for folder, (pictures, extension) in folders.items():
            for number, data in sorted(pictures.items()):
                entry = zipfile.ZipInfo(f"{folder}/{number}.{extension}", (1980, 1, 1, 0, 0, 0))
                # Otherwise the entry names the system it was packed on.
                entry.create_system = 0
                pack.writestr(entry, data)
                # writestr fills in file permissions. The list at the end of the pack is written on closing.
                entry.external_attr = 0
    data = archive.read_bytes()
    manifest = {
        "version": version,
        "file": archive.name,
        "size": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "counts": {folder: len(pictures) for folder, (pictures, _) in folders.items()},
    }
    archive.with_suffix(".json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8", newline="\n")
    return manifest


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", type=int, required=True)
    parser.add_argument("--card-art", type=Path, required=True)
    parser.add_argument("--skill-icons", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        manifest = build(args.version, args.card_art, args.skill_icons, args.out)
    except ValueError as error:
        raise SystemExit(str(error)) from error
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
