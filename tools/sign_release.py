"""Sign a release, so that installed programs update themselves to it. Needs the package `cryptography`.

    python tools/sign_release.py new-key                        make the key, once
    python tools/sign_release.py password                       lock the key with a new password
    python tools/sign_release.py draft v0.1.3                   sign the draft on GitHub, before publishing it
    python tools/sign_release.py file SETUP.exe --out FOLDER    sign an installer on this computer

The key lies in ~/.curren-studio, outside the repository. Whoever has it can put programs on the computers of all
players. When it is lost, installed programs accept no further update and have to be updated by hand.
`draft` needs the GitHub client `gh`. It signs only what this repository's release workflow has built from the commit
that the tag names on this computer: on GitHub a tag can be moved.
"""

from __future__ import annotations

import argparse
import getpass
import hashlib
import json
import re
import subprocess
import tempfile
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
KEY = Path.home() / ".curren-studio/update-key.pem"
PROGRAM_KEY = ROOT / "crates/uma-engine/src/self_update/source.rs"
REPOSITORY = ROOT / "Cargo.toml"
SETUP = re.compile(r"CurrenStudio-(\d+\.\d+\.\d+)-setup\.exe")


def describe(setup: Path, sign: Callable[[bytes], bytes]) -> str:
    """The contents of update.json. The version comes from the name the packaging gave the installer."""
    name = SETUP.fullmatch(setup.name)
    if not name:
        raise SystemExit(f"{setup.name} is not the name of an installer")
    data = setup.read_bytes()
    signed = json.dumps({"version": name[1], "size": len(data), "sha256": hashlib.sha256(data).hexdigest()})
    return json.dumps({"signed": signed, "signature": sign(signed.encode()).hex()}) + "\n"


def program_key(source: str) -> str:
    """The key the program trusts."""
    return re.search(r'^const KEY: &str = "([0-9a-f]{64})";', source, re.M)[1]


def public_hex(key) -> str:
    return key.public_key().public_bytes_raw().hex()


def locked(key) -> bytes:
    from cryptography.hazmat.primitives import serialization as form

    password = getpass.getpass("New password for the key: ")
    if not password or password != getpass.getpass("Once more: "):
        raise SystemExit("the two are empty or differ, nothing was changed")
    return key.private_bytes(form.Encoding.PEM, form.PrivateFormat.PKCS8, form.BestAvailableEncryption(password.encode()))


def new_key() -> None:
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

    if KEY.exists():
        raise SystemExit(f"there is a key already: {KEY}")
    key = Ed25519PrivateKey.generate()
    data = locked(key)
    KEY.parent.mkdir(exist_ok=True)
    with KEY.open("xb") as file:
        file.write(data)
    print(f"private key: {KEY}\npublic key for {PROGRAM_KEY.relative_to(ROOT).as_posix()}: {public_hex(key)}")


def load_key():
    from cryptography.hazmat.primitives.serialization import load_pem_private_key

    data = KEY.read_bytes()
    try:
        key = load_pem_private_key(data, None)
    except TypeError:
        key = load_pem_private_key(data, getpass.getpass("Password of the key: ").encode())
    if public_hex(key) != program_key(PROGRAM_KEY.read_text(encoding="utf-8")):
        raise SystemExit("the program trusts another key, it would refuse this signature")
    return key


def change_password() -> None:
    data = locked(load_key())
    written = KEY.with_suffix(".new")
    written.write_bytes(data)
    written.replace(KEY)
    print(f"{KEY} is locked. Copies made before are not.")


def gh(*command: str, cwd: Path) -> None:
    subprocess.run(["gh", *command], cwd=cwd, check=True)


def sign_draft(tag: str) -> None:
    commit = subprocess.run(["git", "rev-parse", "--verify", "--quiet", f"refs/tags/{tag}^{{commit}}"],
                            cwd=ROOT, stdout=subprocess.PIPE, text=True).stdout.strip()
    if not commit:
        raise SystemExit(f"there is no tag {tag} in this repository on this computer")
    print(f"{tag} is commit {commit}")
    key = load_key()
    repository = re.search(r'^repository = "https://github\.com/([^"]+)"', REPOSITORY.read_text(encoding="utf-8"), re.M)[1]
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        name = f"CurrenStudio-{tag.removeprefix('v')}-setup.exe"
        gh("release", "download", tag, "--repo", repository, "--pattern", name, cwd=folder)
        gh("attestation", "verify", name, "--repo", repository, "--source-ref", f"refs/tags/{tag}", "--source-digest", commit,
           "--signer-workflow", f"{repository}/.github/workflows/release.yml", cwd=folder)
        (folder / "update.json").write_text(describe(folder / name, key.sign), encoding="ascii", newline="\n")
        gh("release", "upload", tag, "update.json", "--repo", repository, "--clobber", cwd=folder)
    print(f"{tag} is signed. Publish the draft when you are done with it.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    what = parser.add_subparsers(dest="what", required=True)
    what.add_parser("new-key")
    what.add_parser("password")
    what.add_parser("draft").add_argument("tag")
    one = what.add_parser("file")
    one.add_argument("setup", type=Path)
    one.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.what == "new-key":
        new_key()
    elif args.what == "password":
        change_password()
    elif args.what == "draft":
        sign_draft(args.tag)
    else:
        (args.out / "update.json").write_text(describe(args.setup, load_key().sign), encoding="ascii", newline="\n")


if __name__ == "__main__":
    main()
