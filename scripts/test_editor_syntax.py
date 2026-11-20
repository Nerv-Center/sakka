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
            crate = root / syntax.CRATE
            (crate / "src").mkdir(parents=True); output.mkdir()
            for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", f"{syntax.CRATE}/build.rs"):
                (root / name).write_text("x")
            pin = '[dependencies]\nwasm-bindgen = { version = "=0.2.126" }\n'
            (crate / "Cargo.toml").write_text(pin); (crate / "src/lib.rs").write_text("fn a() {}")
            (output / "sakka_editor_syntax.js").write_bytes(b"bridge")
            (output / "sakka_editor_syntax_bg.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00")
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

if __name__ == "__main__":
    unittest.main()
