"""Make the installer from the checked stage folder. tools/package_release.py calls this.

makensis is used directly instead of Tauri's bundler. Tauri's installer looks for running programs by their name and
offers to end them, which would stop a career, and it brings its own downloads and a second list of the files.
"""

from __future__ import annotations

import subprocess
from dataclasses import dataclass
from pathlib import Path, PureWindowsPath

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "tools/installer/setup.nsi"
ICON = ROOT / "crates/uma-desktop/icons/icon.ico"


@dataclass(frozen=True)
class Identity:
    product: str
    """Shown everywhere, and the name of the program folder and the shortcuts."""
    id: str
    """The identifier in tauri.conf.json. Windows keeps the window's cache under this name."""
    data: str
    """The folder in %LOCALAPPDATA% that crates/uma-desktop/src/preflight.rs uses for settings."""
    patience: int
    """Seconds an update that the program started itself waits for it to close."""


RELEASE = Identity("Curren Studio", "io.github.eloqian.currenstudio", "CurrenStudio", 60)
# For tools/try_installer.py. Shares no folder, shortcut or registry key with a real installation.
TRIAL = Identity("Curren Studio 安装测试", "io.github.eloqian.currenstudio.installertest", "CurrenStudioInstallerTest", 4)


def quoted(path: str) -> str:
    return '"' + path.replace("$", "$$") + '"'


def file_macros(stage: Path) -> str:
    """The files of the stage folder, once to install and once to remove. Nothing else is ever removed."""
    files = sorted((f.relative_to(stage) for f in stage.rglob("*") if f.is_file()), key=Path.as_posix)
    folders = sorted({parent for f in files for parent in f.parents if parent != Path(".")})
    install, folder = ["!macro INSTALL_FILES"], None
    for file in files:
        if file.parent != folder:
            folder = file.parent
            install.append('  SetOutPath "$INSTDIR"' if folder == Path(".")
                           else f'  SetOutPath "$INSTDIR\\{quoted(str(PureWindowsPath(folder)))[1:]}')
        install.append(f"  File {quoted(str(stage / file))}")
    at = lambda path: '"$INSTDIR\\' + quoted(str(PureWindowsPath(path)))[1:]
    remove = ["!macro REMOVE_FILES", *(f"  Delete {at(f)}" for f in files),
              # Children before parents. A folder with a file of the player stays.
              *(f"  RMDir {at(f)}" for f in reversed(folders))]
    each = ["!macro EACH_FILE ACTION", *(f"  !insertmacro ${{ACTION}} {at(f)}" for f in files)]
    return "\n".join([*install, "!macroend", *remove, "!macroend", *each, "!macroend", ""])


def build_installer(
    nsis: Path, stage: Path, output: Path, version: str, repository: str, identity: Identity = RELEASE,
) -> None:
    macros = output.with_suffix(".nsh")
    macros.write_text(file_macros(stage), encoding="utf-8-sig")
    size = sum(f.stat().st_size for f in stage.rglob("*") if f.is_file())
    defines = {
        "FILES": macros, "OUTPUT": output, "ICON": ICON, "VERSION": version, "REPOSITORY": repository,
        "PRODUCT": identity.product, "ID": identity.id, "DATA_NAME": identity.data, "SIZE_KB": size // 1024,
        "PATIENCE": identity.patience,
    }
    subprocess.run(
        [nsis / "makensis.exe", "/NOCONFIG", "/WX", "/V2", "/INPUTCHARSET", "UTF8",
         *(f"/D{name}={value}" for name, value in defines.items()), SCRIPT],
        check=True,
    )
    macros.unlink()
