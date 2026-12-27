import hashlib
import json
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

import package_release
from package_release import (
    AI_NETWORK, FRONTEND_PACKAGES, add_training_ai, check_tag, checked, collect_licences, copy_resources, linked_crates,
    refuse_missing_pictures, refuse_placeholder, refuse_private_paths, release_notes, write_zip,
)


def package(name, source="registry", manifest="x/Cargo.toml"):
    return {"id": name, "name": name, "version": "1.0.0", "source": source,
            "license": "MIT", "repository": None, "manifest_path": manifest}


class PackageReleaseTests(unittest.TestCase):
    def test_a_download_is_fetched_once_and_a_wrong_one_is_not_kept(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(package_release, "CACHE", Path(folder)), \
                mock.patch.object(package_release, "run") as run:
            run.side_effect = lambda *args: Path(args[args.index("--output") + 1]).write_bytes(b"data")
            digest = hashlib.sha256(b"data").hexdigest()
            for _ in range(2):
                self.assertEqual(package_release.download("https://example.invalid/a", digest), b"data")
            self.assertEqual(run.call_count, 1)
            with self.assertRaises(SystemExit):
                package_release.download("https://example.invalid/b", "0" * 64)
            self.assertEqual([p.name for p in Path(folder).iterdir()], [digest])

    def test_changed_download_is_rejected(self):
        with self.assertRaises(SystemExit):
            checked(b"changed", "0" * 64, "file")

    def test_only_runtime_crates_are_listed(self):
        dep = lambda name, kind: {"pkg": name, "dep_kinds": [{"kind": kind}]}
        metadata = {
            "packages": [package("uma-desktop", None), package("uma-core", None),
                         package("a"), package("b"), package("tool"), package("tester")],
            "resolve": {"nodes": [
                {"id": "uma-desktop", "deps": [dep("uma-core", None), dep("tool", "build"), dep("tester", "dev")]},
                {"id": "uma-core", "deps": [dep("a", None)]},
                {"id": "a", "deps": [dep("b", None)]},
                *({"id": i, "deps": []} for i in ("b", "tool", "tester")),
            ]},
        }
        self.assertEqual([p["name"] for p in linked_crates(metadata)], ["a", "b"])

    def test_missing_licence_text_stops_the_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in FRONTEND_PACKAGES:
                folder = root / "node_modules" / name
                folder.mkdir(parents=True)
                (folder / "package.json").write_text(json.dumps({"version": "1.0.0", "license": "MIT"}))
                (folder / "LICENSE").write_text("text")
            (root / "bundled").mkdir()
            (root / "bundled/MPL-2.0.txt").write_text("mpl")
            for name in ("selectors", "unknown"):
                (root / name).mkdir()
            collect = lambda out, name: collect_licences(
                root / out, [package(name, manifest=str(root / name / "Cargo.toml"))],
                root / "bundled", root / "node_modules")
            (root / "ok").mkdir()
            collect("ok", "selectors")
            self.assertEqual((root / "ok/rust/selectors-1.0.0/MPL-2.0.txt").read_text(), "mpl")
            self.assertIn("react-1.0.0", (root / "ok/LIST.txt").read_text(encoding="utf-8"))
            with self.assertRaises(SystemExit):
                collect("bad", "unknown")

    def test_only_files_listed_in_a_manifest_are_shipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            models = Path(tmp) / "resources/models"
            (models / "uaf-search-r83").mkdir(parents=True)
            for name in ("table.json", "uaf_shared_r83.onnx", "uaf-search-r83/uaf-search.exe"):
                (models / name).write_bytes(b"data")
            entry = {"relative_path": "table.json", "sha256": hashlib.sha256(b"data").hexdigest()}
            (models / "manifest.json").write_text(json.dumps({"entries": [entry]}))
            copy_resources(Path(tmp) / "resources", Path(tmp) / "out")
            shipped = [f.relative_to(Path(tmp) / "out").as_posix() for f in (Path(tmp) / "out").rglob("*") if f.is_file()]
            self.assertEqual(sorted(shipped), ["models/manifest.json", "models/table.json"])
            (models / "table.json").write_bytes(b"changed")
            with self.assertRaises(SystemExit):
                copy_resources(Path(tmp) / "resources", Path(tmp) / "again")

    def test_the_ai_is_laid_out_as_the_program_wants_it_and_a_changed_file_stops_the_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            source, models = Path(tmp) / "source", Path(tmp) / "models"
            (source / "db").mkdir(parents=True)
            names = (AI_NETWORK, "uaf-search.exe", "db/umaDB.json")
            for name in (*names, "notes.txt"):
                (source / name).write_bytes(name.encode())
            sums = {name: hashlib.sha256(name.encode()).hexdigest() for name in names}
            with mock.patch.object(package_release, "AI_SHA256", sums):
                add_training_ai(source, models)
                shipped = sorted(f.relative_to(models).as_posix() for f in models.rglob("*")
                                 if f.is_file() and f.parent.name != "licenses")
                self.assertEqual(shipped, [
                    "uaf-search-r9/AI-NOTICE.txt", "uaf-search-r9/README.txt", "uaf-search-r9/db/umaDB.json", "uaf-search-r9/uaf-search.exe", "uaf-search-r9/uaf-search.exe.sha256",
                    "uaf-search-r9/uaf_shared_r9.onnx", "uaf_shared_r9.onnx", "uaf_shared_r9.onnx.sha256"])
                self.assertEqual((models / f"{AI_NETWORK}.sha256").read_text().strip(), sums[AI_NETWORK])
                self.assertTrue((models / "uaf-search-r9/licenses/UmaAi.txt").is_file())
                (source / "db/umaDB.json").write_bytes(b"changed")
                with self.assertRaises(SystemExit):
                    add_training_ai(source, Path(tmp) / "again")

    def test_a_folder_of_this_computer_stops_the_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.txt").write_text("nothing private")
            refuse_private_paths(Path(tmp))
            home, ai = str(Path.home()), Path(tmp).resolve() / "the AI"
            for text in (home, Path.home().as_posix().upper(), home.replace("\\", "\\\\"), str(ai)):
                for code in ("utf-8", "utf-16-le"):
                    (Path(tmp) / "a.txt").write_bytes(f"xbuilt in {text}/work".encode(code))
                    with self.assertRaises(SystemExit):
                        refuse_private_paths(Path(tmp), ai)

    def test_the_placeholder_of_the_repository_stops_the_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.txt").write_text("https://github.com/someone/project")
            refuse_placeholder(Path(tmp))
            for code in ("utf-8", "utf-16-le"):
                (Path(tmp) / "a.txt").write_bytes("https://github.com/OWNER/REPO".encode(code))
                with self.assertRaises(SystemExit):
                    refuse_placeholder(Path(tmp))

    def test_a_missing_picture_address_stops_the_build(self):
        source = 'const ADDRESSES: &[&str] = &["https://example.invalid/pack.zip"];'
        refuse_missing_pictures(source)
        with self.assertRaises(SystemExit):
            refuse_missing_pictures(source.replace('"https://example.invalid/pack.zip"', ""))

    def test_notes_hold_one_version_and_the_tag_must_fit(self):
        log = "# 更新记录\n\n## 0.1.10（未发布）\n\n- c\n\n## 0.1.1（2027-01-02）\n\n- b\n\n## 0.1.0（2027-01-01）\n\n- a\n"
        self.assertEqual(release_notes(log, "0.1.1"), ("0.1.1（2027-01-02）", "- b\n"))
        self.assertEqual(release_notes(log, "0.1.0")[1], "- a\n")
        with self.assertRaises(SystemExit):
            release_notes(log, "0.2.0")
        address = "https://example.invalid/a/b"
        check_tag("v0.1.1", "0.1.1", "0.1.1（2027-01-02）", address)
        for tag, version, heading, repository in (
            ("v0.1.0", "0.1.1", "0.1.1", address), ("v0.1.10", "0.1.10", "0.1.10（未发布）", address),
            ("v0.1.1", "0.1.1", "0.1.1", "https://github.com/OWNER/REPO"),
        ):
            with self.assertRaises(SystemExit):
                check_tag(tag, version, heading, repository)

    def test_the_same_files_give_the_same_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            archives = []
            for run, names in (("one", ("b.txt", "a.txt")), ("two", ("a.txt", "b.txt"))):
                stage = Path(tmp) / run / "Program"
                stage.mkdir(parents=True)
                for name in names:
                    (stage / name).write_text(name)
                archives.append(Path(tmp) / f"{run}.zip")
                write_zip(stage, archives[-1], (2027, 1, 1, 0, 0, 0))
            self.assertEqual(archives[0].read_bytes(), archives[1].read_bytes())
            self.assertEqual(zipfile.ZipFile(archives[0]).namelist(), ["Program/a.txt", "Program/b.txt"])


if __name__ == "__main__":
    unittest.main()
