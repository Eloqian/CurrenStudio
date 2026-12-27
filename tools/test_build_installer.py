import tempfile
import unittest
from pathlib import Path

from build_installer import RELEASE, TRIAL, file_macros


class BuildInstallerTests(unittest.TestCase):
    def test_every_file_is_installed_and_removed_and_nothing_more(self):
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp)
            (stage / "a/b").mkdir(parents=True)
            for name in ("CurrenStudio.exe", "a/b/search.EXE", "a/b/$x 中文.txt"):
                (stage / name).write_bytes(b"data")
            text = file_macros(stage)
            install, remove, each = text.split("!macroend")[:3]
            self.assertEqual(install.count("  File "), 3)
            self.assertEqual([line.strip() for line in remove.strip().splitlines()[1:]], [
                'Delete "$INSTDIR\\CurrenStudio.exe"',
                'Delete "$INSTDIR\\a\\b\\$$x 中文.txt"',
                'Delete "$INSTDIR\\a\\b\\search.EXE"',
                'RMDir "$INSTDIR\\a\\b"',
                'RMDir "$INSTDIR\\a"',
            ])
            self.assertEqual(each.count("!insertmacro"), 3)
            self.assertNotIn("/r", text)

    def test_the_trial_shares_nothing_with_a_real_installation(self):
        for field in ("product", "id", "data"):
            self.assertNotEqual(getattr(RELEASE, field), getattr(TRIAL, field))

    def test_the_identity_is_the_one_of_the_program(self):
        root = Path(__file__).resolve().parents[1]
        config = (root / "crates/uma-desktop/tauri.conf.json").read_text(encoding="utf-8")
        self.assertIn(f'"identifier": "{RELEASE.id}"', config)
        self.assertIn(f'"title": "{RELEASE.product}"', config)
        self.assertIn(f'.join("{RELEASE.data}")', (root / "crates/uma-desktop/src/preflight.rs").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
