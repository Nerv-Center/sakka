//! Cap the browser parser's linear memory without changing native/server builds.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "wasm32") {
        // Leave room for the worker's JS/transport within the total memory budget.
        const WASM_MEMORY_LIMIT_BYTES: usize = 48 * 1024 * 1024;
        println!("cargo::rustc-link-arg-cdylib=--max-memory={WASM_MEMORY_LIMIT_BYTES}");
    }
}
