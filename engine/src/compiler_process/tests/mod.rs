//! Regression tests use real child processes, not simulated isolation status.

mod raster;
mod raster_worker;
pub(crate) mod support;
mod svg;

fn unconfined_calls(root: &std::path::Path, calls: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for entry in walkdir::WalkDir::new(root) {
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
            .strip_prefix(root)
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
        if calls.iter().any(|call| source.contains(call)) {
            found.push(relative);
        }
    }
    found
}

#[test]
fn production_typst_calls_exist_only_in_the_confined_worker() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(
        unconfined_calls(&root, &["compile_typst(", "compile_document("]),
        Vec::<String>::new(),
        "unconfined Typst call"
    );
}

const RASTER_CALLS: &[&str] = &[
    "sanitize_image(",
    "generate_image_variants(",
    "load_image_limited(",
    "generate_og_image(",
    "generate_site_card(",
    "decode_cover_limited(",
    "prepare_icon(",
    "load_from_memory(",
    "ImageReader",
    "resvg::render(",
];

#[test]
fn the_scan_finds_a_call_outside_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let call = "fn f() { baitai_media::sanitize_image(&d, n); }\n";
    for relative in ["api/x.rs", "compiler_process/worker.rs", "api/x_tests.rs"] {
        let path = dir.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, call).unwrap();
    }
    assert_eq!(
        unconfined_calls(dir.path(), RASTER_CALLS),
        vec!["api/x.rs".to_string()]
    );
}

#[test]
fn raster_decodes_exist_only_in_the_confined_worker() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(
        unconfined_calls(&root, RASTER_CALLS),
        Vec::<String>::new(),
        "raster decode outside the confined worker"
    );
}
