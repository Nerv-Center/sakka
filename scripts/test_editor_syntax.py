"""Pinned parser generation and frontend asset contract checks."""
import importlib.util
import json
import os
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("editor_syntax", Path(__file__).with_name("_editor_syntax.py"))
syntax = importlib.util.module_from_spec(spec)
spec.loader.exec_module(syntax)

# The crates under engine/crates in each test checkout, with the crates each depends on by path.
GRAPH = {"sakka-editor-syntax": [], "sakka-post-file": ["sakka-source"], "sakka-source": []}

class ParserAssets(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(syntax, "cargo_metadata", side_effect=lambda root: metadata(root, GRAPH)))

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
            crate = root / syntax.PARSER.crate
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

    def test_a_crate_the_post_file_builds_from_by_path_joins_its_sources(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            checkout(root, root / syntax.POST_FILE.output, syntax.POST_FILE)
            for name in ("sakka-extra", "sakka-test-helpers"):
                (root / f"engine/crates/{name}/src").mkdir(parents=True)
                (root / f"engine/crates/{name}/Cargo.toml").write_text("x")
                (root / f"engine/crates/{name}/src/lib.rs").write_text("fn e() {}")
            # sakka-source gains a path dependency, and a dev-dependency that never reaches the module.
            graph = {"sakka-post-file": ["sakka-source"], "sakka-source": ["sakka-extra"], "sakka-extra": []}
            with patch.object(syntax, "cargo_metadata",
                              side_effect=lambda r: metadata(r, graph, dev={"sakka-source": ["sakka-test-helpers"]})):
                paths = syntax.source_paths(root, syntax.POST_FILE)
            self.assertIn("engine/crates/sakka-extra/Cargo.toml", paths)
            self.assertIn("engine/crates/sakka-extra/src/lib.rs", paths)
            self.assertNotIn("engine/crates/sakka-test-helpers/src/lib.rs", paths)

    def test_a_path_dependency_outside_the_workspace_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            # sakka-source is depended on by path but is not a workspace package.
            with self.assertRaisesRegex(RuntimeError, "sakka-source is a path dependency outside the workspace"):
                syntax.path_crates(metadata(root, {"sakka-post-file": ["sakka-source"]}), root, syntax.POST_FILE.crate)

    def test_each_module_builds_on_its_own_and_both_build_without_an_argument(self):
        built = []
        def capture(command):
            return "wasm32-unknown-unknown" if command[0] == "rustup" else json.dumps({"target_directory": "target"})
        with patch.object(syntax, "capture", side_effect=capture), \
                patch.object(syntax, "build", side_effect=lambda module, bridge, target: built.append(module.name)), \
                patch.dict(os.environ, {"SAKKA_WASM_BINDGEN": "bridge"}):
            syntax.main(["post-file"])
            syntax.main(["parser"])
            syntax.main([])
        self.assertEqual(["post file", "parser", "parser", "post file"], built)

    def test_missing_post_file_wasm_is_reported_by_name(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d); (root / "sakka_post_file.js").write_text("bridge")
            with self.assertRaisesRegex(RuntimeError, "Incomplete post file assets"):
                syntax.write_manifest(root, "input", "0.2.126", syntax.POST_FILE)


class WorkspaceCrates(unittest.TestCase):
    @unittest.skipUnless(shutil.which("cargo"), "reads the workspace with cargo")
    def test_the_post_file_module_builds_from_its_crate_and_sakka_source(self):
        crates = syntax.path_crates(syntax.cargo_metadata(syntax.ROOT), syntax.ROOT, syntax.POST_FILE.crate)
        self.assertLessEqual({"engine/crates/sakka-post-file", "engine/crates/sakka-source"}, set(crates))
        self.assertTrue(all(crate.startswith("engine/crates/") for crate in crates), crates)


def module_crates(module) -> list[str]:
    """The module's crate and the crates GRAPH says it builds from by path."""
    names, pending = [], [Path(module.crate).name]
    while pending:
        name = pending.pop()
        if name not in names:
            names.append(name)
            pending.extend(GRAPH[name])
    return [f"engine/crates/{name}" for name in names]

def checkout(root: Path, output: Path, module) -> None:
    """A checkout with the workspace files and the module's crates, and the module's two generated files in output."""
    for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"):
        (root / name).write_text("x")
    for crate in module_crates(module):
        (root / crate / "src").mkdir(parents=True, exist_ok=True)
        (root / crate / "Cargo.toml").write_text('[dependencies]\nwasm-bindgen = { version = "=0.2.126" }\n')
        (root / crate / "src/lib.rs").write_text("fn a() {}")
    (root / module.crate / "build.rs").write_text("x")
    output.mkdir(parents=True, exist_ok=True)
    (output / f"{module.stem}.js").write_bytes(b"bridge")
    (output / f"{module.stem}_bg.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00")

def metadata(root: Path, graph: dict, dev: dict | None = None) -> dict:
    """`cargo metadata --no-deps` output for crates under engine/crates; graph maps each to its path dependencies."""
    def directory(name: str) -> str:
        return str(root / "engine/crates" / name)
    def dependency(name: str, kind) -> dict:
        return {"name": name, "kind": kind, "path": directory(name)}
    return {"packages": [{"name": name, "manifest_path": str(Path(directory(name)) / "Cargo.toml"),
                          "dependencies": [dependency(dep, None) for dep in deps]
                          + [dependency(dep, "dev") for dep in (dev or {}).get(name, [])]
                          + [{"name": "serde_json", "kind": None}]}
                         for name, deps in graph.items()]}

if __name__ == "__main__":
    unittest.main()
