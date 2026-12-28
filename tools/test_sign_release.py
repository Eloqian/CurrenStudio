import hashlib
import json
import re
import tempfile
import unittest
from pathlib import Path

from sign_release import PROGRAM_KEY, REPOSITORY, describe, program_key


class SignReleaseTests(unittest.TestCase):
    def test_the_signed_text_names_the_version_and_the_file(self):
        asked = []
        with tempfile.TemporaryDirectory() as tmp:
            setup = Path(tmp) / "CurrenStudio-1.20.3-setup.exe"
            setup.write_bytes(b"installer")
            written = json.loads(describe(setup, lambda data: asked.append(data) or b"\x01\xff"))
        self.assertEqual(written["signature"], "01ff")
        self.assertEqual([written["signed"].encode()], asked)
        self.assertEqual(json.loads(written["signed"]),
                         {"version": "1.20.3", "size": 9, "sha256": hashlib.sha256(b"installer").hexdigest()})

    def test_only_an_installer_with_its_own_name_is_signed(self):
        for name in ("setup.exe", "CurrenStudio-1.2-setup.exe", "CurrenStudio-1.2.3-setup.exe.zip"):
            with self.assertRaises(SystemExit):
                describe(Path(name), lambda data: b"")

    def test_the_program_holds_a_key_and_the_repository_is_on_github(self):
        self.assertEqual(len(bytes.fromhex(program_key(PROGRAM_KEY.read_text(encoding="utf-8")))), 32)
        self.assertRegex(REPOSITORY.read_text(encoding="utf-8"), re.compile(r'^repository = "https://github\.com/', re.M))


if __name__ == "__main__":
    unittest.main()
