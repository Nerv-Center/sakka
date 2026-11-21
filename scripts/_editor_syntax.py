#!/usr/bin/env python3
"""Build the editor's two WASM modules with the exact pinned wasm-bindgen bridge.

The parser goes to target/editor-syntax and the post file builder to
target/post-file. Each output holds a build.json that fingerprints the sources
it was built from, so the frontend build refuses stale files. Name `parser` or
`post-file` to build one module; with no argument both are built.
"""
from __future__ import annotations
import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib
from typing import Any
ROOT = Path(__file__).resolve().parent.parent


@dataclass(frozen=True)
class Module:
    """One wasm-bindgen module, built from its crate and every crate that crate depends on by path."""
    name: str
    crate: str
    stem: str
    output: str
    variable: str

    @property
    def package(self) -> str:
        return Path(self.crate).name


PARSER = Module("parser", "engine/crates/sakka-editor-syntax", "sakka_editor_syntax",
                "target/editor-syntax", "SAKKA_EDITOR_SYNTAX_ASSETS")
POST_FILE = Module("post file", "engine/crates/sakka-post-file", "sakka_post_file",
                   "target/post-file", "SAKKA_POST_FILE_ASSETS")
MODULES = (PARSER, POST_FILE)
def capture(command: list[str]) -> str:
    return subprocess.check_output(command, cwd=ROOT, text=True).strip()
def run(command: list[str]) -> None:
    subprocess.run(command, cwd=ROOT, check=True)
def read_manifest(path: Path) -> dict[str, Any]:
    try:
        return tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise RuntimeError(f"Cannot read {path}: {error}") from error
def path_crates(root: Path, crate: str) -> list[str]:
    """The crate and every crate it builds from by path, directly or through another, relative to root.

    Read from the Cargo.toml files rather than from cargo, so the freshness check runs where no Rust toolchain is
    installed. `{ workspace = true }` entries resolve through the root manifest's [workspace.dependencies].
    Dependencies and build-dependencies count, target-specific and optional ones included; dev-dependencies never
    reach the module and are left out. A path dependency outside the repository is refused, because the build
    manifest lists its sources relative to the repository. [patch] sections are not followed.
    """
    root = root.resolve()
    shared: dict[str, Any] = read_manifest(root / "Cargo.toml").get("workspace", {}).get("dependencies", {})
    found: set[Path] = set()
    pending = [(root / crate).resolve()]
    while pending:
        directory = pending.pop()
        if directory in found:
            continue
        found.add(directory)
        manifest = read_manifest(directory / "Cargo.toml")
        for table in [manifest, *manifest.get("target", {}).values()]:
            for kind in ("dependencies", "build-dependencies"):
                for name, entry in table.get(kind, {}).items():
                    base = directory
                    if isinstance(entry, dict) and entry.get("workspace") is True:
                        entry, base = shared.get(name), root
                    if not (isinstance(entry, dict) and "path" in entry):
                        continue
                    dependency = (base / entry["path"]).resolve()
                    if not dependency.is_relative_to(root):
                        raise RuntimeError(f"{name} is a path dependency outside the repository: {dependency}")
                    pending.append(dependency)
    return sorted(directory.relative_to(root).as_posix() for directory in found)
def source_paths(root: Path = ROOT, module: Module = PARSER) -> list[str]:
    paths = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"]
    for crate in path_crates(root, module.crate):
        paths.append(f"{crate}/Cargo.toml")
        if (root / crate / "build.rs").is_file():
            paths.append(f"{crate}/build.rs")
        paths.extend(p.relative_to(root).as_posix() for p in (root / crate / "src").rglob("*.rs"))
    return sorted(paths)
def fingerprint(root: Path, paths: list[str]) -> str:
    digest = hashlib.sha256()
    for name in sorted(paths):
        try:
            data = (root / name).read_bytes()
        except OSError as error:
            raise RuntimeError(f"Cannot read {name}: {error}") from error
        digest.update(name.encode() + b"\x00")
        digest.update(data)
        digest.update(b"\x00")
    return digest.hexdigest()
def check_bridge(bridge: str, version: str) -> None:
    if capture([bridge, "--version"]) != f"wasm-bindgen {version}":
        raise RuntimeError(f"Parser requires wasm-bindgen {version}; set SAKKA_WASM_BINDGEN to that executable")
def write_manifest(output: Path, source_hash: str, version: str, module: Module = PARSER, root: Path = ROOT) -> None:
    names = [f"{module.stem}.js", f"{module.stem}_bg.wasm"]
    if not all((output / name).is_file() for name in names):
        raise RuntimeError(f"Incomplete {module.name} assets")
    wasm = (output / names[1]).read_bytes()
    if not wasm.startswith(b"\x00asm\x01\x00\x00\x00"):
        raise RuntimeError(f"Invalid {module.name} WASM")
    manifest = {"sourceSha256": source_hash, "bindgenVersion": version,
        "bridgeSha256": hashlib.sha256((output / names[0]).read_bytes()).hexdigest(),
        "wasmSha256": hashlib.sha256(wasm).hexdigest(), "sources": source_paths(root, module)}
    (output / "build.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
def bindgen_version(root: Path = ROOT, module: Module = PARSER) -> str:
    """The wasm-bindgen version that the module's crate pins."""
    path = root / module.crate / "Cargo.toml"
    try:
        return read_manifest(path)["dependencies"]["wasm-bindgen"]["version"].removeprefix("=")
    except (KeyError, TypeError, AttributeError) as error:
        raise RuntimeError(f"{path} does not pin wasm-bindgen with a version in [dependencies]") from error
def assets_current(output: Path, root: Path = ROOT, module: Module = PARSER) -> bool:
    """True when output holds both module files, built from the current sources with the pinned bridge.

    Runs no tools. A missing, unreadable or mismatched file in output counts as stale. A source or manifest that
    cannot be read raises RuntimeError naming it, since rebuilding would not fix that.
    """
    source_hash = fingerprint(root, source_paths(root, module))
    version = bindgen_version(root, module)
    try:
        manifest = json.loads((output / "build.json").read_text(encoding="utf-8"))
        files = {"bridgeSha256": f"{module.stem}.js", "wasmSha256": f"{module.stem}_bg.wasm"}
        return (manifest["sourceSha256"] == source_hash and manifest["bindgenVersion"] == version
            and all(manifest[key] == hashlib.sha256((output / name).read_bytes()).hexdigest() for key, name in files.items()))
    except (OSError, ValueError, KeyError, TypeError):
        return False
def output_path(module: Module) -> Path:
    return Path(os.environ.get(module.variable, ROOT / module.output)).resolve()
def build(module: Module, bridge: str, target: Path) -> None:
    version = bindgen_version(ROOT, module)
    check_bridge(bridge, version)
    output = output_path(module)
    before = fingerprint(ROOT, source_paths(ROOT, module))
    run(["cargo", "build", "-p", module.package, "--release", "--target", "wasm32-unknown-unknown", "--features", "wasm", "--locked"])
    output.mkdir(parents=True, exist_ok=True)
    run([bridge, "--target", "web", "--out-name", module.stem, "--out-dir", str(output), str(target / f"wasm32-unknown-unknown/release/{module.stem}.wasm")])
    if before != fingerprint(ROOT, source_paths(ROOT, module)):
        raise RuntimeError(f"The {module.name} sources changed during generation; run just editor-syntax again")
    write_manifest(output, before, version, module)
    print(f"{module.name.capitalize()} assets: {output}")
def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description="Build the editor's WASM modules; both when no module is named.")
    parser.add_argument("module", nargs="?", choices=["parser", "post-file"])
    selected = parser.parse_args(argv).module
    modules = [module for module in MODULES if selected in (None, module.name.replace(" ", "-"))]
    version = bindgen_version()
    bridge = os.environ.get("SAKKA_WASM_BINDGEN") or shutil.which("wasm-bindgen")
    if not bridge:
        raise RuntimeError(f"Install wasm-bindgen-cli {version} or set SAKKA_WASM_BINDGEN; then run just editor-syntax")
    if "wasm32-unknown-unknown" not in capture(["rustup", "target", "list", "--installed"]).splitlines():
        raise RuntimeError("Install the parser target: rustup target add wasm32-unknown-unknown")
    # CARGO_TARGET_DIR moves it, so two modules can build at once without waiting for each other's build lock.
    target = Path(json.loads(capture(["cargo", "metadata", "--format-version", "1", "--no-deps"]))["target_directory"])
    # One cargo run per module, so neither module's dependencies get features only the other one enables.
    for module in modules:
        build(module, bridge, target)
if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        print(str(error), file=sys.stderr)
        sys.exit(1)
