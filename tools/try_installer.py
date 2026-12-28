"""Install, update and uninstall for real, under a test name that shares nothing with a real installation.

    python tools/try_installer.py target/package/CurrenStudio-0.1.0-windows-x64

Builds a test installer from the stage folder. Uses its own program folder, data folder, shortcut and registry key, lists
them, and removes them at the end. The program itself is only asked for its start check: no window, no emulator.
"""

from __future__ import annotations

import argparse
import contextlib
import ctypes
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import winreg
from pathlib import Path

from build_installer import TRIAL, build_installer
from package_release import fetch_nsis

KEY = rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{TRIAL.id}"
LOCAL = Path(os.environ["LOCALAPPDATA"])
START_MENU = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs" / f"{TRIAL.product}.lnk"
DATA = LOCAL / TRIAL.data
CACHE = LOCAL / TRIAL.id
CREATE_SUSPENDED = 0x4
GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING = 0x80000000, 1, 2, 3


def registered(name: str) -> str | None:
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, KEY) as key:
            return winreg.QueryValueEx(key, name)[0]
    except FileNotFoundError:
        return None


def files(folder: Path) -> set[str]:
    return {f.relative_to(folder).as_posix() for f in folder.rglob("*") if f.is_file()}


def expect(what: str, ok: bool) -> None:
    print(("ok      " if ok else "FAILED  ") + what, flush=True)
    if not ok:
        raise SystemExit(1)


@contextlib.contextmanager
def held_by_reader(file: Path, share: int = FILE_SHARE_READ):
    """Another program reads the file and lets nobody write to it meanwhile, or nobody delete it."""
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateFileW.restype = ctypes.c_void_p
    handle = ctypes.c_void_p(kernel.CreateFileW(str(file), GENERIC_READ, share, None, OPEN_EXISTING, 0, None))
    try:
        yield
    finally:
        kernel.CloseHandle(handle)


@contextlib.contextmanager
def held_open(program: Path):
    """Windows treats a program that was started but has not run yet as open. So nothing of it is executed."""
    process = subprocess.Popen([program], creationflags=CREATE_SUSPENDED)
    try:
        yield
    finally:
        process.kill()
        process.wait()


def install(setup: Path, folder: Path) -> int:
    # /D= takes the rest of the line and must not be quoted.
    return subprocess.run(f'"{setup}" /S /D={folder}').returncode


def uninstall(folder: Path) -> int:
    # With _?= the uninstaller stays where it is, so that its result can be read. It then cannot delete itself.
    code = subprocess.run(f'"{folder / "uninstall.exe"}" /S _?={folder}').returncode
    if code == 0:
        (folder / "uninstall.exe").unlink()
        with contextlib.suppress(OSError):
            folder.rmdir()
    return code


def start_check(folder: Path) -> dict:
    env = {**os.environ, "LOCALAPPDATA": str(DATA / "local")}
    for name in ("CURREN_DATA_DIR", "CURREN_INSTALL_ROOT"):
        env.pop(name, None)
    out = subprocess.run([folder / "CurrenStudio.exe", "--preflight-json"], cwd=folder, env=env,
                         stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=120, check=True).stdout
    return json.loads(out)


def signal_program(nsis: Path, work: Path) -> Path:
    """Stands in for the program: it only notes that it was started, and closes."""
    program, script = work / "signal.exe", work / "signal.nsi"
    script.write_text(f'''Unicode true
OutFile "{program}"
RequestExecutionLevel user
SilentInstall silent
Section
  FileOpen $0 "$EXEDIR\\started.txt" a
  FileSeek $0 0 END
  FileWrite $0 "x"
  FileClose $0
SectionEnd
''', encoding="utf-8-sig")
    subprocess.run([nsis / "makensis.exe", "/NOCONFIG", "/WX", "/V2", script], check=True)
    return program


def updates_itself(nsis: Path, work: Path) -> None:
    """The program starts the installer with /RESTART, closes, and is opened again whatever came of it."""
    stage = work / "signal stage"
    (stage / "docs").mkdir(parents=True)
    shutil.copyfile(signal_program(nsis, work), stage / "CurrenStudio.exe")
    (stage / "docs/a.txt").write_text("a")
    setups = {version: work / f"signal-{version}.exe" for version in ("0.0.3", "0.0.4", "0.0.5")}
    for version, setup in setups.items():
        build_installer(nsis, stage, setup, version, "https://example.invalid", TRIAL)
    folder = work / "自己 更新"
    program, started = folder / "CurrenStudio.exe", folder / "started.txt"

    def update(version: str) -> int:
        return subprocess.run(f'"{setups[version]}" /S /RESTART /D={folder}').returncode

    def starts() -> int:
        """The installer does not wait for the program it opens."""
        for _ in range(50):
            time.sleep(0.1)
            if started.is_file() and started.read_text() != seen:
                break
        return len(started.read_text()) if started.is_file() else 0

    seen = ""
    expect("a plain silent installation opens nothing", install(setups["0.0.3"], folder) == 0 and not started.exists())
    running = subprocess.Popen([program], creationflags=CREATE_SUSPENDED)
    closing = threading.Timer(1.5, running.kill)
    closing.start()
    expect("an update waits until the program has closed", update("0.0.4") == 0 and registered("DisplayVersion") == "0.0.4"
           and running.wait() is not None)
    expect("and opens it again", starts() == 1)
    seen = started.read_text()
    with held_by_reader(folder / "docs/a.txt"):
        expect("an update that cannot replace a file is given up", update("0.0.5") == 2 and registered("DisplayVersion") == "0.0.4")
    expect("and opens the old version again", starts() == 2 and program.is_file())
    # Refused for its folder: the settings of an unpacked copy lie there.
    seen = started.read_text()
    (folder / "uninstall.exe").rename(folder / "kept.exe")
    (folder / "curren-studio.config.json").write_text("{}")
    running = subprocess.Popen([program], creationflags=CREATE_SUSPENDED)
    closed = []
    closing = threading.Timer(1.5, lambda: (closed.append(started.read_text()), running.kill()))
    closing.start()
    expect("a refused update also waits for the program first", update("0.0.5") == 4 and closed == [seen] and starts() == 3)
    (folder / "curren-studio.config.json").unlink()
    (folder / "kept.exe").rename(folder / "uninstall.exe")
    expect("the updated version uninstalls", uninstall(folder) == 0)


def trial(stage: Path, work: Path) -> None:
    nsis = fetch_nsis()
    setups = {version: work / f"setup-{version}.exe" for version in ("0.0.1", "0.0.2")}
    build_installer(nsis, stage, setups["0.0.2"], "0.0.2", "https://example.invalid", TRIAL)
    # The older version brought a file that the newer one no longer has.
    older = work / "older"
    shutil.copytree(stage, older)
    (older / "docs/old.txt").write_text("old")
    build_installer(nsis, older, setups["0.0.1"], "0.0.1", "https://example.invalid", TRIAL)

    # Chinese, a space, and characters that a Chinese Windows cannot write in its old code page.
    folder = work / "安装 测试 한글 é"
    shipped = files(stage)
    has_ai = "resources/models/uaf_shared_r9.onnx" in shipped
    print(f"creates: {folder}\n         {START_MENU}\n         {DATA}\n         HKCU\\{KEY}")

    expect("installs", install(setups["0.0.1"], folder) == 0)
    expect("every file arrived", files(folder) == shipped | {"docs/old.txt", "uninstall.exe"})
    expect("start menu entry and registration", START_MENU.is_file() and registered("DisplayVersion") == "0.0.1"
           and registered("InstallLocation") == str(folder))

    before = files(folder)
    report = start_check(folder)
    folder_resolved = folder.resolve()
    start_ok = (
        all(
            report[name] for name in ("webview2_detected", "msvc_crt_loadable", "game_data_found", "ort_dll_found",
                                      "ocr_models_found", "scene_signatures_found", "support_signatures_found",
                                      "skill_models_found")
        )
        and all(
            Path(path.removeprefix("\\\\?\\")).resolve().is_relative_to(folder_resolved)
            for path in report["resolved_paths"].values()
        )
    )
    if not start_ok:
        print("preflight report:", json.dumps(report, ensure_ascii=False), flush=True)
    expect("start check finds every part in the installed folder", start_ok)
    expect("the training AI starts" if has_ai else "the training AI is missing, as built", report["uaf_model_found"] == has_ai)
    expect("the program wrote nothing into its folder", files(folder) == before)

    settings = DATA / "curren-studio.config.json"
    settings.parent.mkdir(exist_ok=True)
    settings.write_text("settings of the player")
    own = folder / "resources/models/my own.txt"
    own.write_text("file of the player")
    for program in sorted(folder.rglob("*.exe")):
        if program.name != "uninstall.exe":
            with held_open(program):
                expect(f"no update while {program.name} runs", install(setups["0.0.2"], folder) == 2)
                expect(f"no uninstall while {program.name} runs", uninstall(folder) == 2)
    with held_by_reader(folder / "resources/game_data/cards.json"):
        expect("no update while a data file is in use", install(setups["0.0.2"], folder) == 2)
        expect("no uninstall while a data file is in use", uninstall(folder) == 2)
    expect("the refused steps changed nothing", files(folder) == before | {"resources/models/my own.txt"})

    expect("updates", install(setups["0.0.2"], folder) == 0 and registered("DisplayVersion") == "0.0.2")
    expect("the update removed the old file and kept the player's",
           files(folder) == shipped | {"uninstall.exe", "resources/models/my own.txt"} and own.read_text() == "file of the player")
    expect("installs over itself", install(setups["0.0.2"], folder) == 0 and files(folder) == shipped | {"uninstall.exe", "resources/models/my own.txt"})

    # A virus scanner reads the new program for a moment. It can be written to then, but not deleted.
    complete = files(folder)
    with held_by_reader(folder / "CurrenStudio.exe", FILE_SHARE_READ | FILE_SHARE_WRITE):
        expect("no uninstall while the program cannot be deleted", uninstall(folder) == 2 and files(folder) == complete)
    scan = held_by_reader(folder / "CurrenStudio.exe", FILE_SHARE_READ | FILE_SHARE_WRITE)
    scan.__enter__()
    threading.Timer(1.5, lambda: scan.__exit__(None, None, None)).start()
    expect("an update waits for a virus scanner", install(setups["0.0.2"], folder) == 0 and files(folder) == complete)

    # A virus scanner took the program. Running the installer again brings it back.
    (folder / "CurrenStudio.exe").unlink()
    expect("repairs an installation without its program", install(setups["0.0.2"], folder) == 0
           and files(folder) == shipped | {"uninstall.exe", "resources/models/my own.txt"})

    moved = work / "moved"
    expect("moves to another folder", install(setups["0.0.2"], moved) == 0
           and files(moved) == shipped | {"uninstall.exe"} and files(folder) == {"resources/models/my own.txt"})
    foreign = work / "foreign"
    foreign.mkdir()
    (foreign / "uninstall.exe").write_bytes(b"other")
    expect("refuses the folder of another program", install(setups["0.0.2"], foreign) == 4 and files(foreign) == {"uninstall.exe"})
    portable = work / "portable"
    portable.mkdir()
    (portable / settings.name).write_text("{}")
    expect("refuses an unpacked copy with settings", install(setups["0.0.2"], portable) == 4 and files(portable) == {settings.name})
    expect("refuses the folder of the settings", install(setups["0.0.2"], DATA) == 4 and install(setups["0.0.2"], DATA / "x") == 4)

    expect("uninstalls", uninstall(moved) == 0 and not moved.exists())
    expect("shortcut and registration are gone", not START_MENU.exists() and registered("DisplayName") is None)
    expect("the settings stayed", settings.read_text() == "settings of the player")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("stage", type=Path)
    args = parser.parse_args()
    # The console may be unable to write the characters of the trial folder.
    sys.stdout.reconfigure(errors="backslashreplace")
    if registered("DisplayName") or DATA.exists() or CACHE.exists() or START_MENU.exists():
        raise SystemExit("an earlier trial left something behind")
    work = Path(tempfile.mkdtemp(prefix="installer trial ")).resolve()
    try:
        updates_itself(fetch_nsis(), work)
        trial(args.stage.resolve(), work)
    finally:
        for folder in (work, DATA, CACHE):
            shutil.rmtree(folder, ignore_errors=True)
        START_MENU.unlink(missing_ok=True)
        with contextlib.suppress(FileNotFoundError):
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, KEY)
    expect("nothing is left", not any(p.exists() for p in (work, DATA, CACHE, START_MENU)) and registered("DisplayName") is None)


if __name__ == "__main__":
    main()
