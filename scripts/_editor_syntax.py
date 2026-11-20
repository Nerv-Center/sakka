#!/usr/bin/env python3
"""Build the bounded parser worker with the exact pinned wasm-bindgen bridge."""
from __future__ import annotations
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib
ROOT = Path(__file__).resolve().parent.parent
CRATE = "engine/crates/sakka-editor-syntax"
def capture(command: list[str]) -> str:
    return subprocess.check_output(command, cwd=ROOT, text=True).strip()
def run(command: list[str]) -> None:
    subprocess.run(command, cwd=ROOT, check=True)
def source_paths(root: Path = ROOT) -> list[str]:
    paths = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", f"{CRATE}/Cargo.toml", f"{CRATE}/build.rs"]
    paths.extend(p.relative_to(root).as_posix() for p in (root / CRATE / "src").rglob("*.rs"))
    return sorted(paths)
def fingerprint(root: Path, paths: list[str]) -> str:
    digest = hashlib.sha256()
    for name in sorted(paths):
        digest.update(name.encode() + b"\x00")
        digest.update((root / name).read_bytes())
        digest.update(b"\x00")
    return digest.hexdigest()
def check_bridge(bridge: str, version: str) -> None:
    if capture([bridge, "--version"]) != f"wasm-bindgen {version}":
        raise RuntimeError(f"Parser requires wasm-bindgen {version}; set SAKKA_WASM_BINDGEN to that executable")
def write_manifest(output: Path, source_hash: str, version: str) -> None:
    names = ["sakka_editor_syntax.js", "sakka_editor_syntax_bg.wasm"]
    if not all((output / name).is_file() for name in names):
        raise RuntimeError("Incomplete parser assets")
    wasm = (output / names[1]).read_bytes()
    if not wasm.startswith(b"\x00asm\x01\x00\x00\x00"):
        raise RuntimeError("Invalid parser WASM")
    manifest = {"sourceSha256": source_hash, "bindgenVersion": version,
        "bridgeSha256": hashlib.sha256((output / names[0]).read_bytes()).hexdigest(),
        "wasmSha256": hashlib.sha256(wasm).hexdigest(), "sources": source_paths()}
    (output / "build.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
def bindgen_version(root: Path = ROOT) -> str:
    """The wasm-bindgen version that the parser crate pins."""
    config = tomllib.loads((root / CRATE / "Cargo.toml").read_text(encoding="utf-8"))
    return config["dependencies"]["wasm-bindgen"]["version"].removeprefix("=")
def assets_current(output: Path, root: Path = ROOT) -> bool:
    """True when output holds both parser files, built from the current sources with the pinned bridge."""
    try:
        manifest = json.loads((output / "build.json").read_text(encoding="utf-8"))
        files = {"bridgeSha256": "sakka_editor_syntax.js", "wasmSha256": "sakka_editor_syntax_bg.wasm"}
        return (manifest["sourceSha256"] == fingerprint(root, source_paths(root))
            and manifest["bindgenVersion"] == bindgen_version(root)
            and all(manifest[key] == hashlib.sha256((output / name).read_bytes()).hexdigest() for key, name in files.items()))
    except (OSError, ValueError, KeyError, TypeError):
        return False
def main() -> None:
    version = bindgen_version()
    bridge = os.environ.get("SAKKA_WASM_BINDGEN") or shutil.which("wasm-bindgen")
    if not bridge:
        raise RuntimeError(f"Install wasm-bindgen-cli {version} or set SAKKA_WASM_BINDGEN; then run just editor-syntax")
    check_bridge(bridge, version)
    if "wasm32-unknown-unknown" not in capture(["rustup", "target", "list", "--installed"]).splitlines():
        raise RuntimeError("Install the parser target: rustup target add wasm32-unknown-unknown")
    target = Path(json.loads(capture(["cargo", "metadata", "--format-version", "1", "--no-deps"]))["target_directory"])
    output = Path(os.environ.get("SAKKA_EDITOR_SYNTAX_ASSETS", ROOT / "target/editor-syntax")).resolve()
    before = fingerprint(ROOT, source_paths())
    run(["cargo", "build", "-p", "sakka-editor-syntax", "--release", "--target", "wasm32-unknown-unknown", "--features", "wasm", "--locked"])
    output.mkdir(parents=True, exist_ok=True)
    run([bridge, "--target", "web", "--out-name", "sakka_editor_syntax", "--out-dir", str(output), str(target / "wasm32-unknown-unknown/release/sakka_editor_syntax.wasm")])
    if before != fingerprint(ROOT, source_paths()):
        raise RuntimeError("Parser sources changed during generation; run just editor-syntax again")
    write_manifest(output, before, version)
    print(f"Parser assets: {output}")
if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        print(str(error), file=sys.stderr)
        sys.exit(1)
