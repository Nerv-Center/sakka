"""Pinned parser generation and frontend asset contract checks."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

import _editor_syntax as syntax

# The crates under engine/crates in each test checkout, with the crates each depends on by path.
GRAPH = {"sakka-editor-syntax": [], "sakka-post-file": ["sakka-source"], "sakka-source": []}

class ParserAssets(unittest.TestCase):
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

    def test_path_dependencies_are_read_from_the_manifests(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            checkout(root, root / syntax.POST_FILE.output, syntax.POST_FILE)
            (root / "Cargo.toml").write_text(ROOT_MANIFEST + 'sakka-extra = { path = "engine/crates/sakka-extra" }\n')
            # Each kind of entry that reaches the module, and the dev-dependencies, which never do.
            write_crate(root, "sakka-source", (
                "[dependencies]\n"
                "sakka-extra = { workspace = true }\n"
                "serde_json = { workspace = true }\n"
                'toml = "1"\n\n'
                "[build-dependencies]\n"
                'sakka-build = { path = "../sakka-build" }\n\n'
                "[target.'cfg(unix)'.dependencies]\n"
                'sakka-unix = { path = "../sakka-unix", optional = true }\n\n'
                "[dev-dependencies]\n"
                'sakka-test-helpers = { path = "../sakka-test-helpers" }\n\n'
                "[target.'cfg(unix)'.dev-dependencies]\n"
                'sakka-unix-tests = { path = "../sakka-unix-tests" }\n'))
            for name in ("sakka-extra", "sakka-build", "sakka-unix", "sakka-test-helpers", "sakka-unix-tests"):
                write_crate(root, name, "")
            crates = {path.split("/src/")[0] for path in syntax.source_paths(root, syntax.POST_FILE) if "/src/" in path}
            self.assertEqual({f"engine/crates/{name}" for name in
                              ("sakka-post-file", "sakka-source", "sakka-extra", "sakka-build", "sakka-unix")}, crates)

    def test_a_path_dependency_outside_the_repository_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d) / "checkout"
            checkout(root, root / syntax.POST_FILE.output, syntax.POST_FILE)
            write_crate(root, "sakka-source", '[dependencies]\nelsewhere = { path = "../../../../elsewhere" }\n')
            with self.assertRaisesRegex(RuntimeError, "elsewhere is a path dependency outside the repository"):
                syntax.source_paths(root, syntax.POST_FILE)

    def test_a_manifest_that_cannot_be_read_is_an_error_not_stale_assets(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            checkout(root, root / syntax.POST_FILE.output, syntax.POST_FILE)
            build(root, syntax.POST_FILE)
            (root / "engine/crates/sakka-source/Cargo.toml").write_text("[dependencies\n")
            with self.assertRaisesRegex(RuntimeError, r"engine[\\/]crates[\\/]sakka-source[\\/]Cargo\.toml"):
                syntax.assets_current(root / syntax.POST_FILE.output, root, syntax.POST_FILE)

    def test_a_source_file_that_cannot_be_read_is_an_error_not_stale_assets(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            checkout(root, root / syntax.PARSER.output, syntax.PARSER)
            build(root, syntax.PARSER)
            (root / "Cargo.lock").unlink()
            with self.assertRaisesRegex(RuntimeError, "Cargo.lock"):
                syntax.assets_current(root / syntax.PARSER.output, root, syntax.PARSER)

    def test_the_freshness_check_needs_no_cargo(self):
        # test-editor-browser runs it in the node:22 image, which has no Rust toolchain.
        with tempfile.TemporaryDirectory() as d:
            root = Path(d) / "checkout"
            for module in syntax.MODULES:
                checkout(root, root / module.output, module)
            # A toolchain file and lockfile cargo accepts, so the check below differs from the build only in PATH.
            shutil.copyfile(syntax.ROOT / "rust-toolchain.toml", root / "rust-toolchain.toml")
            (root / "Cargo.lock").write_text("version = 4\n")
            for module in syntax.MODULES:
                build(root, module)
            no_tools = Path(d) / "bin"
            no_tools.mkdir()
            probe = ("import json, shutil, sys\n"
                     "from pathlib import Path\n"
                     "sys.path.insert(0, sys.argv[1])\n"
                     "import _editor_syntax as syntax\n"
                     "root = Path(sys.argv[2])\n"
                     "print(json.dumps({'cargo': shutil.which('cargo'),\n"
                     "                  'current': [syntax.assets_current(root / m.output, root, m) for m in syntax.MODULES]}))\n")
            result = subprocess.run([sys.executable, "-c", probe, str(Path(syntax.__file__).parent), str(root)],
                                    env=dict(os.environ, PATH=str(no_tools)), capture_output=True, text=True)
            self.assertEqual(0, result.returncode, result.stderr)
            self.assertEqual({"cargo": None, "current": [True, True]}, json.loads(result.stdout))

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
    def test_the_modules_build_from_the_crates_their_build_manifests_list(self):
        # The crates in the sources lists of the build.json files written so far, so those builds stay current.
        self.assertEqual(["engine/crates/sakka-editor-syntax"], syntax.path_crates(syntax.ROOT, syntax.PARSER.crate))
        self.assertEqual(["engine/crates/sakka-post-file", "engine/crates/sakka-source"],
                         syntax.path_crates(syntax.ROOT, syntax.POST_FILE.crate))

    @unittest.skipUnless(shutil.which("cargo"), "compares with cargo's own reading of the workspace")
    def test_the_manifests_give_the_crates_cargo_gives(self):
        packages = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"], cwd=syntax.ROOT, text=True))["packages"]
        for module in syntax.MODULES:
            with self.subTest(module=module.name):
                self.assertEqual(cargo_path_crates(packages, module.crate), syntax.path_crates(syntax.ROOT, module.crate))


def cargo_path_crates(packages: list[dict[str, Any]], crate: str) -> list[str]:
    """The crate and the crates it reaches by path, without dev-dependencies, as `cargo metadata` lists them."""
    by_directory = {Path(package["manifest_path"]).parent.resolve(): package for package in packages}
    found: set[Path] = set()
    pending = [(syntax.ROOT / crate).resolve()]
    while pending:
        directory = pending.pop()
        if directory not in found:
            found.add(directory)
            pending.extend(Path(dependency["path"]).resolve() for dependency in by_directory[directory]["dependencies"]
                           if dependency.get("path") and dependency.get("kind") != "dev")
    return sorted(directory.relative_to(syntax.ROOT).as_posix() for directory in found)


def module_crates(module) -> list[str]:
    """The module's crate and the crates GRAPH says it builds from by path."""
    names, pending = [], [Path(module.crate).name]
    while pending:
        name = pending.pop()
        if name not in names:
            names.append(name)
            pending.extend(GRAPH[name])
    return [f"engine/crates/{name}" for name in names]

ROOT_MANIFEST = '[workspace]\nmembers = ["engine/crates/*"]\n\n[workspace.dependencies]\nserde_json = "1"\n'

def write_crate(root: Path, name: str, tables: str) -> None:
    """engine/crates/NAME with a manifest holding the given dependency tables, and one source file."""
    crate = root / "engine/crates" / name
    (crate / "src").mkdir(parents=True, exist_ok=True)
    (crate / "Cargo.toml").write_text(f'[package]\nname = "{name}"\nversion = "0.1.0"\n\n{tables}')
    (crate / "src/lib.rs").write_text("fn a() {}")

def checkout(root: Path, output: Path, module) -> None:
    """A checkout with the workspace files and the module's crates, and the module's two generated files in output."""
    root.mkdir(parents=True, exist_ok=True)
    (root / "Cargo.toml").write_text(ROOT_MANIFEST)
    for name in ("Cargo.lock", "rust-toolchain.toml"):
        (root / name).write_text("x")
    for crate in module_crates(module):
        name = Path(crate).name
        write_crate(root, name, '[dependencies]\nwasm-bindgen = { version = "=0.2.126", optional = true }\n'
                    'serde_json = { workspace = true }\n'
                    + "".join(f'{dependency} = {{ path = "../{dependency}" }}\n' for dependency in GRAPH[name]))
    (root / module.crate / "build.rs").write_text("x")
    output.mkdir(parents=True, exist_ok=True)
    (output / f"{module.stem}.js").write_bytes(b"bridge")
    (output / f"{module.stem}_bg.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00")

def build(root: Path, module: syntax.Module) -> None:
    """Writes the build.json a build of the module's current sources writes."""
    syntax.write_manifest(root / module.output, syntax.fingerprint(root, syntax.source_paths(root, module)), "0.2.126", module, root)

if __name__ == "__main__":
    unittest.main()
