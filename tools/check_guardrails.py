"""CI guardrails for Curren Studio pure-vision Cargo workspace.

Enforces:
1. Strict acyclic 8-crate dependency DAG (no forbidden or cyclic edges).
2. Explicit `unsafe` boundary rules (only uma-device FFI, uma-desktop Win32,
   or `// SAFETY: SIMD` inside uma-vision) plus `unsafe_code = "forbid"` in the
   5 zero-unsafe crate manifests.
3. Source modules stay within the 500-line limit.
4. Pure-vision isolation (zero packet interception, MessagePack/rmpv, tunnels,
   URA archive compat, or packet trace re-introduction).
5. Zero raw full-frame `.png`/`.jpg`/`.jpeg`/`.webp` game artwork in repo
   except application icons and software screenshots linked by the README.
6. Zero hardcoded personal/absolute user paths or sibling private repo probes.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

try:
    import tomllib  # type: ignore[import-not-found]
except ModuleNotFoundError:
    tomllib = None  # type: ignore[assignment]

ALLOWED_DEPS: dict[str, set[str]] = {
    "uma-core": set(),
    "uma-assets": {"uma-core"},
    "uma-device": {"uma-core"},
    "uma-vision": {"uma-core", "uma-assets"},
    "uma-brain": {"uma-core"},
    "uma-engine": {"uma-core", "uma-device", "uma-vision", "uma-brain"},
    "uma-server": {"uma-core", "uma-engine"},
    "uma-desktop": {"uma-core", "uma-engine", "uma-server"},
}

FORBID_UNSAFE_CRATES: frozenset[str] = frozenset(
    {"uma-core", "uma-assets", "uma-brain", "uma-engine", "uma-server"}
)

UNSAFE_TOKEN_RE = re.compile(r"\bunsafe\b")
MAX_FILE_LINES = 500

FORBIDDEN_PACKET_TOKENS: tuple[str, ...] = (
    "PacketHub",
    "PacketSettings",
    "PacketInput",
    "PacketSink",
    "PacketPipeline",
    "PacketAuxState",
    "PacketSkillState",
    "PacketSummary",
    "ClassicPacketOutput",
    "ClassicPacketExtractor",
    "runtime_packet",
    "packet_hub",
    "packet_decode",
    "packet_plan",
    "packet_skills",
    "adb_reverse",
    "adb_tunnel",
    "device_tunnel",
    "ura_compat",
    "UraFileCompat",
    "UraFileAdapter",
    "forward_ura_url",
    "save_sanitized_packets",
    "trace_archive",
    "LiveTraceArchiver",
    "OperatingMode::Hybrid",
    "OperatingMode::PacketAi",
    "StateSource::Packet",
    "14694",
    "14693",
)
FORBIDDEN_PACKET_RE = re.compile(
    "|".join(r"\b" + re.escape(tok) + r"\b" for tok in FORBIDDEN_PACKET_TOKENS)
)
FORBIDDEN_RMPV_RE = re.compile(r"\brmpv\b")

PRIVATE_PATH_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("absolute_windows_user_path", re.compile(r"(?i)[A-Z]:[\\/]+Users[\\/]+(?!Public\b)[^\s\"'`]+")),
    ("absolute_macos_user_path", re.compile(r"/Users/[^\s\"'`]+")),
    ("private_sibling_repo", re.compile(r"\bUmaAutoTrainer\b")),
    ("private_cn_maint", re.compile(r"\bcn_maint[\\/]+out\b")),
    ("private_ura_data_dir", re.compile(r"数据文件[\\/]")),
)

IMAGE_EXTENSIONS: frozenset[str] = frozenset({".png", ".jpg", ".jpeg", ".webp"})
ALLOWED_IMAGE_PATHS: frozenset[str] = frozenset(
    {
        "crates/uma-desktop/icons/32x32.png",
        "crates/uma-desktop/icons/128x128.png",
        "frontend/public/curren-icon.png",
    }
)
MAX_ALLOWED_ICON_BYTES = 64 * 1024

SKIP_DIRS: frozenset[str] = frozenset(
    {
        ".git",
        "target",
        "node_modules",
        "dist",
        "__pycache__",
        "captures",
        "runs",
        "traces",
        "data",
        "sidecars",
    }
)

TEXT_SCAN_EXTENSIONS: frozenset[str] = frozenset(
    {".rs", ".toml", ".py", ".md", ".json", ".yml", ".yaml", ".cjs", ".mjs"}
)
SELF_EXEMPT_FILES: frozenset[str] = frozenset(
    {
        "tools/check_guardrails.py",
        "tools/test_check_guardrails.py",
    }
)
DOC_FILES_PACKET_EXEMPT: frozenset[str] = frozenset(
    {
        "AGENTS.md",
        "README.md",
        "THIRD_PARTY_NOTICES.md",
    }
)


def parse_workspace_deps(cargo_toml: Path) -> tuple[str, set[str], bool]:
    text = cargo_toml.read_text(encoding="utf-8")
    if tomllib is not None:
        data = tomllib.loads(text)
        pkg_name = str(data["package"]["name"])
        internal: set[str] = set()
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            deps = data.get(section) or {}
            for dep_name in deps:
                if dep_name.startswith("uma-"):
                    internal.add(dep_name)
        rust_lints = (data.get("lints") or {}).get("rust") or {}
        unsafe_cfg = rust_lints.get("unsafe_code")
        forbids_unsafe = unsafe_cfg == "forbid" or (
            isinstance(unsafe_cfg, dict) and unsafe_cfg.get("level") == "forbid"
        )
        return pkg_name, internal, forbids_unsafe

    pkg_name = ""
    internal = set()
    forbids_unsafe = False
    section = ""
    for raw in text.splitlines():
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1].strip()
            continue
        if section == "package" and line.startswith("name"):
            m = re.match(r'^name\s*=\s*"([^"]+)"', line)
            if m:
                pkg_name = m.group(1)
        elif section in {"dependencies", "dev-dependencies", "build-dependencies"}:
            m = re.match(r'^([A-Za-z0-9_-]+)\s*(?:\.workspace)?\s*=', line)
            if m and m.group(1).startswith("uma-"):
                internal.add(m.group(1))
        elif section == "lints.rust" and re.match(r'^unsafe_code\s*=\s*"forbid"', line):
            forbids_unsafe = True
    return pkg_name, internal, forbids_unsafe


def check_dag(crates_dir: Path) -> list[str]:
    violations: list[str] = []
    graph: dict[str, set[str]] = {}
    for crate_dir in sorted(crates_dir.iterdir()):
        toml_path = crate_dir / "Cargo.toml"
        if not toml_path.is_file():
            continue
        name, deps, forbids_unsafe = parse_workspace_deps(toml_path)
        graph[name] = deps
        if name not in ALLOWED_DEPS:
            violations.append(f"Unexpected crate '{name}' in {toml_path}")
            continue
        forbidden = deps - ALLOWED_DEPS[name]
        if forbidden:
            violations.append(
                f"Forbidden dependency edge(s) in {name}: {sorted(forbidden)} "
                f"(allowed: {sorted(ALLOWED_DEPS[name])})"
            )
        if name in FORBID_UNSAFE_CRATES and not forbids_unsafe:
            violations.append(
                f"Crate '{name}' must declare [lints.rust] unsafe_code = \"forbid\""
            )

    missing = set(ALLOWED_DEPS) - set(graph)
    if missing:
        violations.append(f"Missing expected crate(s): {sorted(missing)}")

    state: dict[str, int] = {}

    def dfs(node: str, trail: list[str]) -> None:
        st = state.get(node, 0)
        if st == 1:
            violations.append(f"Dependency cycle detected: {' -> '.join([*trail, node])}")
            return
        if st == 2:
            return
        state[node] = 1
        for nxt in sorted(graph.get(node, set())):
            dfs(nxt, [*trail, node])
        state[node] = 2

    for node in sorted(graph):
        if state.get(node, 0) == 0:
            dfs(node, [])

    return violations


def _is_ident_char(ch: str) -> bool:
    return ch == "_" or ch.isalnum()


def _raw_string_delim(text: str, start: int) -> tuple[int, int] | None:
    """Return (content_start, hash_count) if text[start:] begins a Rust raw string."""
    n = len(text)
    if start > 0 and _is_ident_char(text[start - 1]):
        return None
    if text[start] == "r":
        prefix_len = 1
    elif text[start : start + 2] in ("br", "cr"):
        prefix_len = 2
    else:
        return None
    j = start + prefix_len
    hashes = 0
    while j + hashes < n and text[j + hashes] == "#":
        hashes += 1
    quote_idx = j + hashes
    if quote_idx < n and text[quote_idx] == '"':
        return quote_idx + 1, hashes
    return None


def _char_literal_end(text: str, start: int) -> int | None:
    """Return index after closing quote if text[start:] is a char/byte literal, not a lifetime."""
    n = len(text)
    q = (
        start + 1
        if text[start : start + 2] == "b'" and (start == 0 or not _is_ident_char(text[start - 1]))
        else start
    )
    if q >= n or text[q] != "'" or q + 1 >= n or text[q + 1] == "\n":
        return None
    if text[q + 1] == "\\":
        k = q + 2
        if k >= n or text[k] == "\n":
            return None
        k += 1
        limit = min(n, q + 14)
        while k < limit and text[k] != "\n":
            if text[k] == "'":
                return k + 1
            k += 1
        return None
    if q + 2 < n and text[q + 1] != "'" and text[q + 2] == "'":
        return q + 3
    return None


def strip_rust_comments_and_strings(text: str) -> list[str]:
    """Strip Rust line/nested-block comments, normal/raw/byte strings, and char literals while preserving lines."""
    norm = text.replace("\r\n", "\n").replace("\r", "\n")
    n = len(norm)
    i = 0
    out: list[str] = []

    while i < n:
        ch = norm[i]

        if norm[i : i + 2] == "//":
            while i < n and norm[i] != "\n":
                out.append(" ")
                i += 1
            continue

        if norm[i : i + 2] == "/*":
            depth = 1
            out.append("  ")
            i += 2
            while i < n and depth > 0:
                if norm[i : i + 2] == "/*":
                    depth += 1
                    out.append("  ")
                    i += 2
                elif norm[i : i + 2] == "*/":
                    depth -= 1
                    out.append("  ")
                    i += 2
                elif norm[i] == "\n":
                    out.append("\n")
                    i += 1
                else:
                    out.append(" ")
                    i += 1
            continue

        raw = _raw_string_delim(norm, i)
        if raw is not None:
            content_start, hashes = raw
            out.append(" " * (content_start - i))
            i = content_start
            close_hashes = "#" * hashes
            while i < n:
                if norm[i] == '"' and norm[i + 1 : i + 1 + hashes] == close_hashes:
                    out.append(" " * (1 + hashes))
                    i += 1 + hashes
                    break
                if norm[i] == "\n":
                    out.append("\n")
                else:
                    out.append(" ")
                i += 1
            continue

        char_end = _char_literal_end(norm, i)
        if char_end is not None:
            out.append(" " * (char_end - i))
            i = char_end
            continue

        if (
            ch in ("b", "c")
            and i + 1 < n
            and norm[i + 1] == '"'
            and (i == 0 or not _is_ident_char(norm[i - 1]))
        ) or ch == '"':
            if ch != '"':
                out.append(" ")
                i += 1
            out.append(" ")
            i += 1
            while i < n:
                cur = norm[i]
                if cur == "\\":
                    out.append(" ")
                    i += 1
                    if i < n:
                        out.append("\n" if norm[i] == "\n" else " ")
                        i += 1
                elif cur == '"':
                    out.append(" ")
                    i += 1
                    break
                elif cur == "\n":
                    out.append("\n")
                    i += 1
                else:
                    out.append(" ")
                    i += 1
            continue

        out.append(ch)
        i += 1

    return "".join(out).splitlines()


def strip_comments_and_strings(line: str) -> str:
    """Single-line helper delegating to the full Rust lexical stripper."""
    lines = strip_rust_comments_and_strings(line)
    return lines[0] if lines else ""


def _walk_repo_files(root: Path) -> list[Path]:
    found: list[Path] = []
    stack = [root]
    while stack:
        cur = stack.pop()
        for entry in sorted(cur.iterdir()):
            if entry.is_dir():
                if entry.name in SKIP_DIRS:
                    continue
                stack.append(entry)
            elif entry.is_file():
                found.append(entry)
    return sorted(found)


def check_rust_sources(crates_dir: Path) -> list[str]:
    violations: list[str] = []

    for rs_path in sorted(crates_dir.rglob("*.rs")):
        rel = rs_path.relative_to(crates_dir)
        rel_posix = rel.as_posix()
        crate_name = rel.parts[0]
        text = rs_path.read_text(encoding="utf-8")
        lines = text.splitlines()
        code_lines = strip_rust_comments_and_strings(text)

        if len(lines) > MAX_FILE_LINES:
            violations.append(f"{rel_posix}: {len(lines)} lines (> {MAX_FILE_LINES} limit)")

        for idx, line in enumerate(lines, start=1):
            pkt = FORBIDDEN_PACKET_RE.search(line)
            if pkt:
                violations.append(
                    f"{rel_posix}:{idx}: forbidden packet-mode symbol '{pkt.group(0)}'"
                )
            if FORBIDDEN_RMPV_RE.search(line):
                violations.append(f"{rel_posix}:{idx}: forbidden MessagePack dependency 'rmpv'")

            code_part = code_lines[idx - 1] if idx - 1 < len(code_lines) else ""
            if UNSAFE_TOKEN_RE.search(code_part):
                if crate_name in {"uma-device", "uma-desktop"}:
                    continue
                if crate_name == "uma-vision" and (
                    "// SAFETY: SIMD" in line
                    or (idx > 1 and "// SAFETY: SIMD" in lines[idx - 2])
                ):
                    continue
                violations.append(
                    f"{rel_posix}:{idx}: unauthorized `unsafe` outside device/desktop/SIMD boundary"
                )

    return violations


def check_repo_hygiene(root: Path) -> list[str]:
    violations: list[str] = []
    readme = root / "README.md"
    screenshots = set()
    if readme.is_file():
        for match in re.finditer(r"!\[[^\]]*\]\(<?((?:\./)?docs/[^)>]+)>?\)", readme.read_text(encoding="utf-8")):
            screenshots.add(match.group(1).removeprefix("./"))

    for path in _walk_repo_files(root):
        rel = path.relative_to(root).as_posix()
        if rel in SELF_EXEMPT_FILES:
            continue

        ext = path.suffix.lower()
        if ext in IMAGE_EXTENSIONS:
            if rel not in ALLOWED_IMAGE_PATHS and rel not in screenshots:
                violations.append(f"{rel}: raw image/artwork asset is forbidden in public repo")
            elif rel in ALLOWED_IMAGE_PATHS and path.stat().st_size > MAX_ALLOWED_ICON_BYTES:
                violations.append(
                    f"{rel}: allowed icon exceeds {MAX_ALLOWED_ICON_BYTES} bytes"
                )
            continue

        if ext not in TEXT_SCAN_EXTENSIONS:
            continue

        # Skip huge numeric signature vectors when scanning line-by-line (still checked for PNG/paths).
        if rel.startswith("resources/vision_refs/") and ext == ".json":
            text = path.read_text(encoding="utf-8", errors="ignore")
            if re.search(r"\.(?:png|jpe?g|webp|rgba)\b", text, re.IGNORECASE):
                violations.append(f"{rel}: vision reference JSON must not reference raw image files")
            for label, pat in PRIVATE_PATH_PATTERNS:
                if pat.search(text):
                    violations.append(f"{rel}: forbidden private path ({label})")
            continue


        text = path.read_text(encoding="utf-8", errors="ignore")
        for idx, line in enumerate(text.splitlines(), start=1):
            for label, pat in PRIVATE_PATH_PATTERNS:
                if pat.search(line):
                    violations.append(f"{rel}:{idx}: forbidden private path ({label})")
            if rel.startswith("crates/") and ext == ".toml" and FORBIDDEN_RMPV_RE.search(line):
                violations.append(f"{rel}:{idx}: forbidden dependency 'rmpv'")
            if rel == "Cargo.toml" and FORBIDDEN_RMPV_RE.search(line):
                violations.append(f"{rel}:{idx}: forbidden workspace dependency 'rmpv'")
            if not rel.startswith("crates/") and rel not in DOC_FILES_PACKET_EXEMPT:
                if rel.startswith("tools/") or rel.startswith("frontend/"):
                    pkt = FORBIDDEN_PACKET_RE.search(line)
                    if pkt:
                        violations.append(
                            f"{rel}:{idx}: forbidden packet-mode symbol '{pkt.group(0)}'"
                        )

    return violations


def main() -> int:
    root = Path(__file__).resolve().parents[1]
    crates_dir = root / "crates"
    if not crates_dir.is_dir():
        print(f"Missing crates directory: {crates_dir}", file=sys.stderr)
        return 1

    violations = check_dag(crates_dir)
    violations.extend(check_rust_sources(crates_dir))
    violations.extend(check_repo_hygiene(root))

    if violations:
        print(f"GUARDRAIL VIOLATIONS ({len(violations)}):", file=sys.stderr)
        for v in violations:
            print(f"  - {v}", file=sys.stderr)
        return 1

    rs_count = len(list(crates_dir.rglob("*.rs")))
    print(f"Guardrails OK: 8 crates DAG verified, {rs_count} Rust files checked, 0 violations.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
