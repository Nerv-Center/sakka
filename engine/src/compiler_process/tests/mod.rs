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
            || crate::source_scan::test_only(root, &relative)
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
    "prepare_icon(",
    "load_from_memory(",
    "ImageReader",
    "resvg::render(",
    "to_webp(",
    "to_jxl(",
    "to_avif(",
    "image::open(",
    "image::load(",
    "usvg::Tree::from_",
];

/// What starts a video tool outside the worker: the library's functions that
/// run one, and the names of the tools.
const VIDEO_CALLS: &[&str] = &[
    "extract_thumbnail(",
    "transcode(",
    "video::probe(",
    "video::is_available(",
    "video::is_probe_available(",
    "video::can_transcode(",
    "use baitai_media::video",
    "\"ffmpeg\"",
    "\"ffprobe\"",
];

#[test]
fn the_scan_finds_a_call_outside_the_worker() {
    for call in RASTER_CALLS.iter().chain(VIDEO_CALLS) {
        let dir = tempfile::tempdir().unwrap();
        let source = format!("fn f() {{ let _ = {call}d); }}\n");
        for relative in [
            "api/x.rs",
            "compiler_process/worker.rs",
            "api/x_tests.rs",
            "api/tests.rs",
            "api/tests/x.rs",
            "api/attacks/x.rs",
            "api/x.txt",
        ] {
            let path = dir.path().join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &source).unwrap();
        }
        // `attacks` is compiled only for tests.
        std::fs::write(dir.path().join("main.rs"), "mod api;\n").unwrap();
        std::fs::write(
            dir.path().join("api/mod.rs"),
            "#[cfg(test)]\nmod attacks;\n",
        )
        .unwrap();
        assert_eq!(
            unconfined_calls(dir.path(), &[call]),
            vec!["api/x.rs".to_string()],
            "{call}"
        );
    }
}

/// Public calls that decode an image or parse an SVG in the calling process.
#[test]
fn the_scan_knows_every_public_decode_entry_point() {
    for call in [
        "baitai_media::image::to_webp(&data, 80.0)",
        "baitai_media::image::to_jxl(&data)",
        "baitai_media::image::to_avif(&data, 80)",
        "baitai_media::image::load_image_limited(&data)",
        "image::open(path)",
        "image::load(reader, format)",
        "image::load_from_memory(&data)",
        "usvg::Tree::from_data(&data, &options)",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("api/x.rs");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("fn f() {{ let _ = {call}; }}\n")).unwrap();
        assert_eq!(
            unconfined_calls(dir.path(), RASTER_CALLS),
            vec!["api/x.rs".to_string()],
            "{call}"
        );
    }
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

/// `ffmpeg` and `ffprobe` parse a file that someone uploaded. An upload's
/// follow-up work starts them only after `local_video_tools_allowed`, and a
/// start anywhere else would bypass that check.
#[test]
fn video_tools_start_only_in_the_follow_up_of_an_upload() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(
        unconfined_calls(&root, VIDEO_CALLS),
        vec!["api/media/upload/followup.rs".to_string()],
        "files that start a video tool"
    );
}
