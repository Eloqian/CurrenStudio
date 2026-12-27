import json
import os
import struct
import tempfile
import unittest
import zipfile
from pathlib import Path

from build_art_pack import build


def chunk(kind: bytes, data: bytes = b"") -> bytes:
    return struct.pack(">I4s", len(data), kind) + data + b"\0\0\0\0"


def png(*extra: bytes) -> bytes:
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", b"x" * 13) + b"".join(extra) + chunk(b"IEND")


def webp(kind: bytes = b"VP8 ") -> bytes:
    body = b"WEBP" + kind + struct.pack("<I", 4) + b"data"
    return b"RIFF" + struct.pack("<I", len(body)) + body


class ArtPackTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for folder in ("art/trainees", "art/supports", "icons"):
            (self.root / folder).mkdir(parents=True)
        (self.root / "art/trainees/100101.webp").write_bytes(webp())
        for number in (30001, 10001):
            (self.root / f"art/supports/{number}.webp").write_bytes(webp(b"VP8L"))
        (self.root / "icons/20011.png").write_bytes(png())

    def pack(self, out="out"):
        return build(3, self.root / "art", self.root / "icons", self.root / out)

    def test_the_same_pictures_give_the_same_pack(self):
        first = self.pack()
        os.utime(self.root / "icons/20011.png", (1, 1))
        self.assertEqual(first, self.pack("again"))
        names = ("out/CurrenStudio-art-3.zip", "again/CurrenStudio-art-3.zip")
        packs = [(self.root / name).read_bytes() for name in names]
        self.assertEqual(packs[0], packs[1])
        self.assertEqual(first["size"], len(packs[0]))
        self.assertEqual(first["counts"], {"card_art/supports": 2, "card_art/trainees": 1, "skill_icons": 1})
        self.assertEqual(json.loads((self.root / "out/CurrenStudio-art-3.json").read_text()), first)

    def test_the_pack_says_nothing_about_this_computer(self):
        self.pack()
        with zipfile.ZipFile(self.root / "out/CurrenStudio-art-3.zip") as archive:
            entries = archive.infolist()
            self.assertEqual(archive.comment, b"")
        self.assertEqual([entry.filename for entry in entries], [
            "card_art/supports/10001.webp", "card_art/supports/30001.webp",
            "card_art/trainees/100101.webp", "skill_icons/20011.png",
        ])
        for entry in entries:
            self.assertEqual(
                (entry.date_time, entry.create_system, entry.external_attr, entry.extra, entry.comment, entry.compress_type),
                ((1980, 1, 1, 0, 0, 0), 0, 0, b"", b"", zipfile.ZIP_STORED))

    def test_anything_unexpected_stops_the_build(self):
        for name, data in [
            ("icons/Thumbs.db", b""), ("icons/020011.png", png()), ("icons/20012.PNG", png()), ("icons/4294967296.png", png()),
            ("icons/20012.png", webp()), ("icons/20012.png", png()[:-3]), ("icons/20012.png", png() + b"more"),
            ("icons/20012.png", png(chunk(b"tEXt", b"Author\0me"))), ("icons/20012.png", b""),
            ("art/supports/10002.webp", webp(b"EXIF")), ("art/supports/10002.webp", webp()[:-1]), ("art/supports/10002.png", png()),
            ("art/skills", b""),
        ]:
            path = self.root / name
            path.write_bytes(data)
            with self.subTest(name=name, data=data[:16]), self.assertRaises(ValueError):
                self.pack()
            path.unlink()
        (self.root / "icons/20011.png").unlink()
        with self.assertRaises(ValueError):
            self.pack()


if __name__ == "__main__":
    unittest.main()
