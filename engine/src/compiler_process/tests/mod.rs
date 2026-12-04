//! Regression tests use real child processes, not simulated isolation status.

mod raster;
mod raster_worker;
pub(crate) mod support;
mod svg;

#[test]
fn production_typst_calls_exist_only_in_the_confined_worker() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in walkdir::WalkDir::new(&root) {
        let entry = entry.unwrap();
        if !entry.file_type().is_file()
            || entry
                .path()
                .extension()
                .is_none_or(|extension| extension != "rs")
        {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if relative == "compiler_process/worker.rs"
            || relative
                .split('/')
                .any(|part| part == "tests" || part == "tests.rs" || part.ends_with("_tests.rs"))
        {
            continue;
        }
        let source = std::fs::read_to_string(entry.path()).unwrap();
        assert!(
            !["compile_typst(", "compile_document("]
                .iter()
                .any(|call| source.contains(call)),
            "unconfined Typst call in {relative}"
        );
    }
}
