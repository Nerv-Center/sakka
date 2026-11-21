"""Pinned parser generation and frontend asset contract checks."""
import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("editor_syntax", Path(__file__).with_name("_editor_syntax.py"))
syntax = importlib.util.module_from_spec(spec)

class ParserAssets(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        spec.loader.exec_module(syntax)

    def test_wrong_bridge_version_refuses_build(self):
        with patch.object(syntax, "capture", return_value="wasm-bindgen 0.2.125"), patch.object(syntax, "run") as run:
            with self.assertRaisesRegex(RuntimeError, "0.2.126"):
                syntax.check_bridge("bridge", "0.2.126")
            run.assert_not_called()

    def test_fingerprint_tracks_parser_source_bytes(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d); (root / "src").mkdir(); (root / "src/a.rs").write_bytes(b"first\r\n")
            first = syntax.fingerprint(root, ["src/a.rs"])
            (root / "src/a.rs").write_bytes(b"first\n")
            self.assertNotEqual(first, syntax.fingerprint(root, ["src/a.rs"]))

    def test_missing_wasm_is_not_an_available_parser(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d); (root / "sakka_editor_syntax.js").write_text("bridge")
            with self.assertRaisesRegex(RuntimeError, "Incomplete parser assets"):
                syntax.write_manifest(root, "input", "0.2.126")

    def test_manifest_pins_actual_bridge_and_wasm(self):
        import hashlib, json
        with tempfile.TemporaryDirectory() as d:
            root = Path(d); (root / "sakka_editor_syntax.js").write_bytes(b"bridge")
            (root / "sakka_editor_syntax_bg.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00")
            syntax.write_manifest(root, "source", "0.2.126")
            manifest = json.loads((root / "build.json").read_text())
            self.assertEqual(manifest["sourceSha256"], "source")
            self.assertEqual(manifest["wasmSha256"], hashlib.sha256(b"\x00asm\x01\x00\x00\x00").hexdigest())

    def test_current_assets_match_the_sources_the_pin_and_both_files(self):
        with tempfile.TemporaryDirectory() as d:
            root, output = Path(d), Path(d) / "out"
            checkout(root, output, syntax.PARSER)
            crate = root / syntax.PARSER.crates[0]
            pin = (crate / "Cargo.toml").read_text()
            self.assertFalse(syntax.assets_current(output, root))
            syntax.write_manifest(output, syntax.fingerprint(root, syntax.source_paths(root)), "0.2.126")
            self.assertTrue(syntax.assets_current(output, root))
            (crate / "src/lib.rs").write_text("fn b() {}")
            self.assertFalse(syntax.assets_current(output, root))
            (crate / "src/lib.rs").write_text("fn a() {}")
            (output / "sakka_editor_syntax_bg.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00\x00")
            self.assertFalse(syntax.assets_current(output, root))
            (output / "sakka_editor_syntax_bg.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00")
            self.assertTrue(syntax.assets_current(output, root))
            (crate / "Cargo.toml").write_text(pin.replace("0.2.126", "0.2.127"))
            self.assertFalse(syntax.assets_current(output, root))

    def test_the_parser_is_built_from_its_own_crate_only(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for module in syntax.MODULES:
                checkout(root, root / module.output, module)
            def crates(module):
                return {path.split("/src/")[0] for path in syntax.source_paths(root, module) if "/src/" in path}
            self.assertEqual({"engine/crates/sakka-editor-syntax"}, crates(syntax.PARSER))
            self.assertEqual({"engine/crates/sakka-post-file", "engine/crates/sakka-source"}, crates(syntax.POST_FILE))

    def test_a_change_in_the_post_source_crate_makes_only_the_post_file_stale(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for module in syntax.MODULES:
                checkout(root, root / module.output, module)
            for module in syntax.MODULES:
                source_hash = syntax.fingerprint(root, syntax.source_paths(root, module))
                syntax.write_manifest(root / module.output, source_hash, "0.2.126", module, root)
                self.assertTrue(syntax.assets_current(root / module.output, root, module), module.name)
            (root / "engine/crates/sakka-source/src/lib.rs").write_text("fn changed() {}")
            self.assertTrue(syntax.assets_current(root / syntax.PARSER.output, root, syntax.PARSER))
            self.assertFalse(syntax.assets_current(root / syntax.POST_FILE.output, root, syntax.POST_FILE))

    def test_missing_post_file_wasm_is_reported_by_name(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d); (root / "sakka_post_file.js").write_text("bridge")
            with self.assertRaisesRegex(RuntimeError, "Incomplete post file assets"):
                syntax.write_manifest(root, "input", "0.2.126", syntax.POST_FILE)


def checkout(root: Path, output: Path, module) -> None:
    """A checkout with the workspace files and the module's crates, and the module's two generated files in output."""
    for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"):
        (root / name).write_text("x")
    for crate in module.crates:
        (root / crate / "src").mkdir(parents=True, exist_ok=True)
        (root / crate / "Cargo.toml").write_text('[dependencies]\nwasm-bindgen = { version = "=0.2.126" }\n')
        (root / crate / "src/lib.rs").write_text("fn a() {}")
    (root / module.crates[0] / "build.rs").write_text("x")
    output.mkdir(parents=True, exist_ok=True)
    (output / f"{module.stem}.js").write_bytes(b"bridge")
    (output / f"{module.stem}_bg.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00")

if __name__ == "__main__":
    unittest.main()
