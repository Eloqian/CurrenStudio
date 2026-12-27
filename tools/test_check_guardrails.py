"""Unit tests for Curren Studio CI guardrails (tools/check_guardrails.py)."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_guardrails as g  # noqa: E402


class LexicalStripTests(unittest.TestCase):
    def test_string_containing_double_slash_does_not_hide_trailing_unsafe(self) -> None:
        line = 'let u = "http://x"; unsafe { f() };'
        stripped = g.strip_comments_and_strings(line)
        self.assertRegex(stripped, g.UNSAFE_TOKEN_RE)

    def test_block_and_nested_comments_strip_unsafe_across_lines(self) -> None:
        src = "\n".join(
            [
                "/* note: unsafe banned */",
                "/* outer /* inner */",
                "   unsafe { inside_comment() }",
                "*/",
                "fn ok() {}",
            ]
        )
        stripped_lines = g.strip_rust_comments_and_strings(src)
        self.assertEqual(len(stripped_lines), 5)
        for idx in range(4):
            self.assertNotRegex(stripped_lines[idx], g.UNSAFE_TOKEN_RE)

    def test_raw_strings_char_literals_lifetimes_and_raw_idents(self) -> None:
        src = "\n".join(
            [
                r'let s = r#"http://x " unsafe { fake() }"#;',
                "let c = '\"'; unsafe { real_after_quote_char() }",
                "let esc = '\\''; unsafe { real_after_escaped_quote() }",
                "fn borrow<'a>(s: &'a str) -> usize { let r#type = s.len(); r#type }",
                'let masked = "/* not comment */ unsafe";',
            ]
        )
        stripped = g.strip_rust_comments_and_strings(src)
        self.assertNotRegex(stripped[0], g.UNSAFE_TOKEN_RE)
        self.assertRegex(stripped[1], g.UNSAFE_TOKEN_RE)
        self.assertRegex(stripped[2], g.UNSAFE_TOKEN_RE)
        self.assertIn("r#type", stripped[3])
        self.assertIn("'a", stripped[3])
        self.assertNotRegex(stripped[4], g.UNSAFE_TOKEN_RE)


class WorkspaceRulesTests(unittest.TestCase):
    def _write_file(self, root: Path, rel: str, content: str | bytes) -> None:
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(content, bytes):
            path.write_bytes(content)
        else:
            path.write_text(content, encoding="utf-8")

    def test_five_hundred_lines_allowed_but_five_hundred_and_one_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self._write_file(root, "uma-core/src/small.rs", "// line\n" * 500)
            self._write_file(root, "uma-core/src/large.rs", "// line\n" * 501)
            violations = g.check_rust_sources(root)
            self.assertEqual(violations, ["uma-core/src/large.rs: 501 lines (> 500 limit)"])

    def test_check_rust_sources_catches_unsafe_names_and_packet_symbols(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            crates = Path(tmp) / "crates"
            self._write_file(
                crates,
                "uma-engine/src/hidden.rs",
                'pub fn bad() { let u = "http://example"; unsafe { std::hint::unreachable_unchecked(); } }\n',
            )
            self._write_file(
                crates,
                "uma-engine/src/comment_only.rs",
                "/* unsafe comment should be ignored */\npub fn good() {}\n",
            )
            self._write_file(
                crates,
                "uma-vision/src/simd.rs",
                "// SAFETY: SIMD test\nunsafe fn fast() {}\npub unsafe fn bad_vision() {}\n",
            )
            self._write_file(
                crates,
                "uma-engine/src/leak.rs",
                "use crate::PacketHub;\nconst PORT: u16 = 14694;\nmod ura_compat;\n",
            )

            violations = g.check_rust_sources(crates)
            joined = "\n".join(violations)
            self.assertIn("uma-engine/src/hidden.rs:1: unauthorized `unsafe`", joined)
            self.assertNotIn("comment_only.rs", joined)
            self.assertNotIn("uma-vision/src/simd.rs:2:", joined)
            self.assertIn("uma-vision/src/simd.rs:3: unauthorized `unsafe`", joined)
            self.assertIn("uma-engine/src/leak.rs:1: forbidden packet-mode symbol 'PacketHub'", joined)
            self.assertIn("uma-engine/src/leak.rs:2: forbidden packet-mode symbol '14694'", joined)
            self.assertIn("uma-engine/src/leak.rs:3: forbidden packet-mode symbol 'ura_compat'", joined)

    def test_check_dag_rejects_forbidden_edge_cycle_and_missing_forbid_unsafe(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            crates = Path(tmp) / "crates"
            for name, deps in [
                ("uma-core", ["uma-brain"]),
                ("uma-assets", ["uma-core"]),
                ("uma-device", ["uma-core"]),
                ("uma-vision", ["uma-core", "uma-assets"]),
                ("uma-brain", ["uma-core"]),
                ("uma-engine", ["uma-core", "uma-device", "uma-vision", "uma-brain"]),
                ("uma-server", ["uma-core", "uma-engine"]),
                ("uma-desktop", ["uma-core", "uma-engine", "uma-server"]),
            ]:
                dep_lines = "\n".join(f'{d} = {{ path = "../{d}" }}' for d in deps)
                self._write_file(
                    crates,
                    f"{name}/Cargo.toml",
                    f'[package]\nname = "{name}"\n[dependencies]\n{dep_lines}\n',
                )

            violations = g.check_dag(crates)
            joined = "\n".join(violations)
            self.assertIn("Forbidden dependency edge(s) in uma-core", joined)
            self.assertIn("Dependency cycle detected", joined)
            self.assertIn("Crate 'uma-core' must declare [lints.rust] unsafe_code = \"forbid\"", joined)

    def test_check_repo_hygiene_rejects_images_private_paths_and_rmpv(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self._write_file(root, "README.md", "![Desktop](docs/images/app.png)")
            self._write_file(root, "docs/images/app.png", b"PNG fixture")
            self._write_file(root, "docs/images/game.png", b"PNG fixture")
            self._write_file(root, "crates/uma-desktop/icons/32x32.png", b"\x89PNG" + b"\x00" * 10)
            self._write_file(root, "resources/vision_refs/home.png", b"\x89PNG" + b"\x00" * 10)
            self._write_file(root, "resources/vision_refs/bad.json", '{"png_file": "home.png"}')
            self._write_file(root, "Cargo.toml", '[workspace.dependencies]\nrmpv = "1"\n')
            pattern = dict(g.PRIVATE_PATH_PATTERNS)["private_sibling_repo"].pattern
            sibling = pattern.removeprefix(r"\b").removesuffix(r"\b")
            self._write_file(
                root,
                "crates/uma-core/src/p.rs",
                'const P1: &str = "C:\\\\Users\\\\fixture\\\\repo";\n'
                'const P2: &str = "/Users/fixture/workspace";\n'
                f'const P3: &str = "{sibling}";\n',
            )

            violations = g.check_repo_hygiene(root)
            joined = "\n".join(violations)
            self.assertNotIn("docs/images/app.png", joined)
            self.assertIn("docs/images/game.png", joined)
            self.assertNotIn("32x32.png", joined)
            self.assertIn("resources/vision_refs/home.png: raw image/artwork asset is forbidden", joined)
            self.assertIn("resources/vision_refs/bad.json: vision reference JSON must not reference raw image files", joined)
            self.assertIn("Cargo.toml:2: forbidden workspace dependency 'rmpv'", joined)
            self.assertIn("absolute_windows_user_path", joined)
            self.assertIn("absolute_macos_user_path", joined)
            self.assertIn("private_sibling_repo", joined)


if __name__ == "__main__":
    unittest.main()
