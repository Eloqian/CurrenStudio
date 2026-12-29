"""Build the release: the installer, the source and their checksums.

    python tools/package_release.py --ai FOLDER                build into target/package, with the training AI
    python tools/package_release.py --without-ai               the same without it
    python tools/package_release.py --ai FOLDER --tag v0.1.0   the same, after checking that this version is ready
    python tools/package_release.py --fetch data               only download the components for a source checkout

--zip also packs the program folder as a zip. --trial allows a build without the addresses of the repository and the pictures.

Every downloaded file is pinned by SHA-256. A mismatch stops the build.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import shutil
import subprocess
import time
import zipfile
from pathlib import Path

from build_installer import build_installer

ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"
CACHE = ROOT / "target/downloads"

ORT_VERSION = "1.23.2"
ORT_DIR = f"onnxruntime-win-x64-{ORT_VERSION}"
ORT_URL = f"https://github.com/microsoft/onnxruntime/releases/download/v{ORT_VERSION}/{ORT_DIR}.zip"
ORT_SHA256 = "0b38df9af21834e41e73d602d90db5cb06dbd1ca618948b8f1d66d607ac9f3cd"

OCR_URL = (
    "https://raw.githubusercontent.com/MaaXYZ/MaaCommonAssets/"
    "dabcd4681ac990dc4361de26416d986abd80e4aa/OCR/ppocr_v4/zh_cn/"
)
OCR_SHA256 = {
    "det.onnx": "767e663dded50813dca0abc9a49859e345e0f74a48b387661188f096a9211d74",
    "rec.onnx": "da4815ea386ee8083be319da8d20e70f4fdb0b6404ba0d2da7f675831e1b37fa",
    "keys.txt": "28b2362ad4ab2dc38769aa72feb535e3a9ddb3fd2a7585a05920e6393b1dc7f7",
}

NSIS_VERSION = "3.13"
NSIS_URL = f"https://downloads.sourceforge.net/project/nsis/NSIS%203/{NSIS_VERSION}/nsis-{NSIS_VERSION}.zip"
NSIS_SHA256 = "ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8"

# --ai names the folder with the prebuilt training AI. Its licences and notices are in licenses/training-ai/.
AI_NETWORK = "uaf_shared_r9.onnx"
AI_PROGRAM_FOLDER = "uaf-search-r9"
AI_SHA256 = {
    AI_NETWORK: "54a1dd8a7210d7c9c2ad8a13d64bc5e9de571a538fc9dbac6432338f537dc27d",
    "rollout.weights": "c504429d29c3d0dab6becf09b73fcb811e9a1d581c4a52a569aa37537f524dae",
    "uaf-search.exe": "03d56c1d1d071bb5a78fb52c9a9db9116c0df80f5c8391bca11ca7e24c62b927",
    "data-hashes.json": "adee6076867333ddc9facf09c8a4c57005b7b12c87128732d0d5ee885c8e12c7",
    "db/cardDB.json": "d1be7d36ba6a6cf8cc0177a74b531ef6b03d348da3d184c4a36e8296b58a48fc",
    "db/umaDB.json": "4f92ca14ca3398c6e91b9331acba69fd519c3eed40e768983a52a3bc36cefdb3",
}
AI_NOTICES = ROOT / "licenses/training-ai"

PLACEHOLDER = "OWNER/REPO"

# Crates published without a licence file, and the copy in licenses/ that covers them.
LICENCE_FALLBACK = {
    "webview2-com": "webview2-rs.txt",
    "webview2-com-macros": "webview2-rs.txt",
    "webview2-com-sys": "webview2-rs.txt",
    "alloc-stdlib": "alloc-stdlib.txt",
    "selectors": "MPL-2.0.txt",
}
FRONTEND_PACKAGES = ("react", "react-dom", "scheduler", "zustand", "lucide-react", "tailwindcss")
LICENCE_PREFIXES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")


def download(url: str, sha256: str) -> bytes:
    """Reuses a file fetched before. An interrupted download continues where it stopped."""
    cached = CACHE / sha256
    if not cached.is_file():
        CACHE.mkdir(parents=True, exist_ok=True)
        partial = cached.with_suffix(".part")
        # Windows ships curl, which uses the system certificate store. Python's own store is often stale.
        run("curl", "-sSfL", "--retry", "5", "--retry-all-errors", "--continue-at", "-",
            "--speed-limit", "1024", "--speed-time", "60", "--output", str(partial), url)
        partial.replace(cached)
    data = cached.read_bytes()
    try:
        return checked(data, sha256, url)
    except SystemExit:
        cached.unlink()
        raise


def checked(data: bytes, sha256: str, name: str) -> bytes:
    actual = hashlib.sha256(data).hexdigest()
    if actual != sha256:
        raise SystemExit(f"{name}: SHA-256 is {actual}, expected {sha256}")
    return data


def fetch_components(dest: Path) -> dict[str, bytes]:
    """Install the components under dest and return the ONNX Runtime licence files."""
    archive = zipfile.ZipFile(io.BytesIO(download(ORT_URL, ORT_SHA256)))
    (dest / "sidecars").mkdir(parents=True, exist_ok=True)
    (dest / "ocr").mkdir(parents=True, exist_ok=True)
    (dest / "sidecars/onnxruntime.dll").write_bytes(archive.read(f"{ORT_DIR}/lib/onnxruntime.dll"))
    for name, sha256 in OCR_SHA256.items():
        (dest / "ocr" / name).write_bytes(download(OCR_URL + name, sha256))
    return {
        "ONNX-Runtime-LICENSE.txt": archive.read(f"{ORT_DIR}/LICENSE"),
        "ONNX-Runtime-ThirdPartyNotices.txt": archive.read(f"{ORT_DIR}/ThirdPartyNotices.txt"),
    }


def fetch_nsis() -> Path:
    """Unpack the pinned installer tool anew, so that a changed copy is never used."""
    data = download(NSIS_URL, NSIS_SHA256)
    folder = ROOT / "target" / f"nsis-{NSIS_VERSION}"
    if folder.exists():
        shutil.rmtree(folder)
    zipfile.ZipFile(io.BytesIO(data)).extractall(folder.parent)
    return folder


def add_training_ai(source: Path, models: Path) -> None:
    """The one step that puts the training AI into the release. --without-ai leaves it out."""
    program = models / AI_PROGRAM_FOLDER
    shutil.copytree(AI_NOTICES, program)
    for name, sha256 in AI_SHA256.items():
        target = program / name
        target.parent.mkdir(exist_ok=True)
        target.write_bytes(checked((source / name).read_bytes(), sha256, name))
    # The program reads the network itself, and the search program wants its own copy beside it.
    shutil.copyfile(program / AI_NETWORK, models / AI_NETWORK)
    for file in (models / AI_NETWORK, program / "uaf-search.exe"):
        name = file.name
        file.with_name(name + ".sha256").write_text(AI_SHA256[name] + "\n", encoding="ascii", newline="\n")


def linked_crates(metadata: dict) -> list[dict]:
    """Third-party crates that end up in the program. Build and test crates do not."""
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    todo = [p["id"] for p in metadata["packages"] if p["name"] == "uma-desktop"]
    seen: set[str] = set()
    while todo:
        current = todo.pop()
        if current in seen:
            continue
        seen.add(current)
        for dep in nodes[current]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    linked = [packages[i] for i in seen if packages[i]["source"]]
    return sorted(linked, key=lambda p: (p["name"], p["version"]))


def licence_texts(folder: Path) -> list[Path]:
    return sorted(
        f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(LICENCE_PREFIXES)
    )


def collect_licences(out: Path, crates: list[dict], bundled: Path, node_modules: Path) -> None:
    lines = ["这个程序里包含的第三方代码。许可原文在同名文件夹里。", ""]
    for crate in crates:
        label = f"{crate['name']}-{crate['version']}"
        texts = licence_texts(Path(crate["manifest_path"]).parent)
        if not texts:
            if crate["name"] not in LICENCE_FALLBACK:
                raise SystemExit(f"{label}: no licence text, add one to licenses/ and LICENCE_FALLBACK")
            texts = [bundled / LICENCE_FALLBACK[crate["name"]]]
        copy_texts(out / "rust" / label, texts)
        lines.append(f"{label}  {crate['license'] or '见许可原文'}  {crate['repository'] or ''}".rstrip())
    for name in FRONTEND_PACKAGES:
        package = json.loads((node_modules / name / "package.json").read_text(encoding="utf-8"))
        label = f"{name}-{package['version']}"
        texts = licence_texts(node_modules / name)
        if not texts:
            raise SystemExit(f"{label}: no licence text")
        copy_texts(out / "frontend" / label, texts)
        lines.append(f"{label}  {package['license']}  https://www.npmjs.com/package/{name}")
    for text in sorted(bundled.glob("*.txt")):
        shutil.copyfile(text, out / text.name)
    (out / "LIST.txt").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def copy_texts(folder: Path, texts: list[Path]) -> None:
    folder.mkdir(parents=True)
    for text in texts:
        shutil.copyfile(text, folder / text.name)


def copy_resources(source: Path, dest: Path) -> None:
    """Copy what the manifests list. A network or anything else placed in resources by hand stays out."""
    for manifest in sorted(source.glob("*/manifest.json")):
        folder = dest / manifest.parent.name
        folder.mkdir(parents=True)
        shutil.copyfile(manifest, folder / manifest.name)
        for entry in json.loads(manifest.read_text(encoding="utf-8"))["entries"]:
            name = entry["relative_path"]
            (folder / name).write_bytes(checked((manifest.parent / name).read_bytes(), entry["sha256"], name))


def release_notes(changelog: str, version: str) -> tuple[str, str]:
    """The heading and the text of one version in CHANGELOG.md."""
    for section in changelog.replace("\r\n", "\n").split("\n## ")[1:]:
        heading, _, text = section.partition("\n")
        if heading.startswith(version) and not heading[len(version):][:1].isdigit():
            return heading, text.strip() + "\n"
    raise SystemExit(f"CHANGELOG.md has no section for {version}")


def check_tag(tag: str, version: str, heading: str, repository: str) -> None:
    if tag != f"v{version}":
        raise SystemExit(f"the tag is {tag}, the program is {version}")
    if "未发布" in heading:
        raise SystemExit(f"CHANGELOG.md still says {heading}")
    if PLACEHOLDER in repository:
        raise SystemExit("Cargo.toml still has the placeholder as repository address")


def file_with(stage: Path, texts: list[str]) -> Path | None:
    """The first file that holds one of the texts, in any case, as UTF-8 or as the UTF-16 of Windows programs."""
    wanted = [text.lower().encode(code) for text in texts for code in ("utf-8", "utf-16-le")]
    for file in sorted(f for f in stage.rglob("*") if f.is_file()):
        data = file.read_bytes().lower()
        if any(text in data for text in wanted):
            return file.relative_to(stage)
    return None


def refuse_private_paths(stage: Path, ai: Path | None = None) -> None:
    """No file of the release may name a folder of this computer, and with it the user."""
    folders = [str(folder) for folder in (Path.home(), ROOT, *([ai.resolve()] if ai else []))]
    # Written plainly, with slashes, and escaped as in JSON and in source code.
    if found := file_with(stage, [folder.replace("\\", slash) for folder in folders for slash in ("\\", "/", "\\\\")]):
        raise SystemExit(f"{found} contains a folder of this computer")


def refuse_placeholder(stage: Path) -> None:
    if found := file_with(stage, [PLACEHOLDER]):
        raise SystemExit(f"{found} still has {PLACEHOLDER} as the repository address. Set it in Cargo.toml, or build with --trial")


def refuse_missing_pictures(source: str) -> None:
    if "ADDRESSES: &[&str] = &[];" in source:
        raise SystemExit("crates/uma-engine/src/art_pack/source.rs has no address for the pictures. Set it, or build with --trial")


def write_zip(stage: Path, archive: Path, when: tuple[int, ...]) -> None:
    """Same files, same archive: fixed order and time."""
    files = {f"{stage.name}/{f.relative_to(stage).as_posix()}": f for f in stage.rglob("*") if f.is_file()}
    with zipfile.ZipFile(archive, "w") as out:
        for name in sorted(files):
            info = zipfile.ZipInfo(name, when)
            info.compress_type = zipfile.ZIP_DEFLATED
            out.writestr(info, files[name].read_bytes(), compresslevel=9)


def source_text(version: str, repository: str, commit: str) -> str:
    return f"""Curren Studio {version}

这个程序按 GPL-3.0 发布，你可以免费取得全部源码。

源码地址：{repository}
对应提交：{commit}
源码压缩包：{repository}/releases/tag/v{version}

打包脚本是源码里的 tools/package_release.py。
第三方代码的版本、许可和地址见 licenses/LIST.txt 和 THIRD_PARTY_NOTICES.md。
ONNX Runtime {ORT_VERSION} 的源码：https://github.com/microsoft/onnxruntime/tree/v{ORT_VERSION}
"""


def git(*command: str) -> str:
    return subprocess.run(["git", *command], cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout.strip()


def path_flags() -> str:
    """Compiler flags that keep the folders of this computer, and with them the user name, out of the program."""
    cargo = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    rustup = Path(os.environ.get("RUSTUP_HOME") or Path.home() / ".rustup")
    given = os.environ.get("RUSTFLAGS", "").split()
    # /Brepro replaces the build time in the program with a value computed from its contents.
    return "\x1f".join([*given, "-Clink-arg=/Brepro", *(f"--remap-path-prefix={folder}={name}" for folder, name in
                                  ((Path.home(), "home"), (cargo, "cargo"), (rustup, "rustup"), (ROOT, "curren-studio")))])


def run(*command: str, cwd: Path = ROOT, **env: str) -> None:
    executable = shutil.which(command[0])
    if executable is None:
        raise SystemExit(f"{command[0]} is not installed")
    subprocess.run([executable, *command[1:]], cwd=cwd, check=True, env={**os.environ, **env})


def build_release(tag: str | None, ai: Path | None, with_zip: bool, trial: bool) -> list[Path]:
    changed = git("status", "--porcelain")
    if tag and changed:
        raise SystemExit("the source has uncommitted or unknown files:\n" + changed)
    commit = git("rev-parse", "HEAD") + (" 加上未提交的改动" if changed else "")
    metadata = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET],
            cwd=ROOT, check=True, stdout=subprocess.PIPE,
        ).stdout
    )
    desktop = next(p for p in metadata["packages"] if p["name"] == "uma-desktop")
    version = desktop["version"]
    if not desktop["repository"]:
        raise SystemExit("Cargo.toml has no repository address, and the package must say where its source is")
    heading, notes = release_notes((ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), version)
    if tag:
        check_tag(tag, version, heading, desktop["repository"])
    if not trial:
        refuse_missing_pictures((ROOT / "crates/uma-engine/src/art_pack/source.rs").read_text(encoding="utf-8"))

    run("npm", "ci", cwd=ROOT / "frontend")
    run("npm", "run", "build", cwd=ROOT / "frontend")
    run("cargo", "build", "--release", "--locked", "--target", TARGET, "-p", "uma-desktop",
        CARGO_ENCODED_RUSTFLAGS=path_flags())

    name = f"CurrenStudio-{version}-windows-x64"
    out = ROOT / "target/package"
    stage = out / name
    # Nothing of an earlier build may be taken for this one.
    if out.exists():
        shutil.rmtree(out)
    stage.mkdir(parents=True)
    shutil.copyfile(Path(metadata["target_directory"]) / TARGET / "release/uma-desktop.exe", stage / "CurrenStudio.exe")
    copy_resources(ROOT / "resources", stage / "resources")
    if ai:
        add_training_ai(ai, stage / "resources/models")
    (stage / "SOURCE.txt").write_text(source_text(version, desktop["repository"], commit), encoding="utf-8")
    for doc in ("README.md", "LICENSE", "THIRD_PARTY_NOTICES.md", "CHANGELOG.md", "CONTRIBUTING.md", "SECURITY.md"):
        shutil.copyfile(ROOT / doc, stage / doc)
    shutil.copytree(ROOT / "docs", stage / "docs")
    licences = stage / "licenses"
    licences.mkdir()
    for file, text in fetch_components(stage).items():
        (licences / file).write_bytes(text)
    nsis = fetch_nsis()
    shutil.copyfile(nsis / "COPYING", licences / "NSIS.txt")
    collect_licences(licences, linked_crates(metadata), ROOT / "licenses", ROOT / "frontend/node_modules")
    refuse_private_paths(stage, ai)
    if not trial:
        refuse_placeholder(stage)

    installer = out / f"CurrenStudio-{version}-setup.exe"
    build_installer(nsis, stage, installer, version, desktop["repository"])
    # Goes beside the program on every download page. Line ends stay as committed on every computer.
    source = out / f"CurrenStudio-{version}-source.zip"
    run("git", "-c", "core.autocrlf=false", "archive", "--format=zip", f"--prefix=CurrenStudio-{version}/", f"--output={source}", "HEAD")
    files = [installer, source]
    if with_zip:
        files.append(out / f"{name}.zip")
        write_zip(stage, files[-1], time.gmtime(int(git("log", "-1", "--format=%ct")))[:6])
    for file in files:
        digest = hashlib.sha256(file.read_bytes()).hexdigest()
        file.with_name(file.name + ".sha256").write_text(f"{digest}  {file.name}\n", encoding="ascii", newline="\n")
    (out / "notes.md").write_text(notes, encoding="utf-8", newline="\n")
    return files


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    what = parser.add_mutually_exclusive_group(required=True)
    what.add_argument("--ai", type=Path, metavar="FOLDER", help="put the training AI from FOLDER into the release")
    what.add_argument("--without-ai", action="store_true", help="build a release without the training AI")
    what.add_argument("--fetch", type=Path, metavar="FOLDER", help="only download the components into FOLDER")
    parser.add_argument("--tag", help="stop unless this tag, the version and CHANGELOG.md agree")
    parser.add_argument("--zip", action="store_true", help="also pack the program folder as a zip")
    parser.add_argument("--trial", action="store_true", help="allow missing addresses of the repository and the pictures")
    args = parser.parse_args()
    if args.fetch:
        fetch_components(args.fetch)
        print(f"components ready in {args.fetch}")
    else:
        print(*build_release(args.tag, args.ai, args.zip, args.trial), sep="\n")


if __name__ == "__main__":
    main()
