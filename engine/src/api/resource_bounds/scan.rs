//! Parsers, decoders and archive writers that take unbounded work from their
//! input may be called only from the files that bound it. A new caller
//! anywhere else in `engine/src` or `engine/crates/*/src` fails here until its
//! bound is added and the file is listed.
//!
//! The server files that hand CSS to a checker are recorded with where the
//! check runs, as the limits bound one check but not how often a request
//! repeats it or which thread pays for it. A new such file fails here until it
//! is recorded.

use std::path::Path;

use crate::source_scan::test_only;

/// A call and the files, relative to `engine/`, allowed to make it.
struct Bounded {
    call: &'static str,
    allowed_in: &'static [&'static str],
    bound: &'static str,
}

const BOUNDED: &[Bounded] = &[
    Bounded {
        call: "StyleSheet::parse",
        allowed_in: &["crates/sakka-css/src/lib.rs"],
        bound: "parse_stylesheet checks nesting::past_parser_limits first",
    },
    Bounded {
        call: "CssColor::parse_string",
        allowed_in: &["crates/sakka-css/src/color.rs"],
        bound: "parse_srgba refuses values over 256 bytes or past the parser limits",
    },
    Bounded {
        call: "ParserInput::new",
        allowed_in: &[
            "crates/sakka-content/src/compiler/sanitize/inline_style.rs",
            "crates/sakka-css/src/nesting.rs",
        ],
        bound: "the inline style filter reads each value once and refuses one nested past \
                MAX_VALUE_NESTING; the limit walk stops at each limit",
    },
    Bounded {
        call: "roxmltree::",
        allowed_in: &["crates/sakka-content/src/svg.rs"],
        bound: "nodes_limit, MAX_ELEMENT_DEPTH, no DTD, run in the confined worker",
    },
    Bounded {
        call: "ZipArchive::new",
        allowed_in: &["src/api/themes/transfer.rs"],
        bound: "extract_and_validate counts entries and bytes read",
    },
    Bounded {
        call: "ZipWriter::new(",
        allowed_in: &["src/api/themes/transfer.rs"],
        bound: "theme export, operator only, on the blocking pool",
    },
    Bounded {
        call: "ZipWriter::new_stream(",
        allowed_in: &["src/api/media/archive.rs"],
        bound: "the archive is sent in chunks, one file held at a time",
    },
    Bounded {
        call: "load_from_memory(",
        allowed_in: &[],
        bound: "no file: it decodes with no limits",
    },
    Bounded {
        call: "ImageReader",
        allowed_in: &["crates/sakka-content/src/render/og.rs"],
        bound: "decode_limited sets image::Limits before decoding",
    },
];

/// Calls that check CSS against the parser limits, or build something that
/// does.
const CSS_CHECKS: &[&str] = &[
    "sakka_css::scan(",
    "sakka_css::minify(",
    "validate_svg_styles(",
    "parse_srgba(",
    "scoped_css(",
    "SharedSidebars::new(",
    "shared_sidebars(",
];

/// The non-test server files that make a [`CSS_CHECKS`] call, and where the
/// check runs.
const CSS_CHECKED_IN: &[(&str, &str)] = &[
    (
        "src/api/pages_handler/editor/preview.rs",
        "every published sidebar, on the blocking pool",
    ),
    (
        "src/api/pages_handler/sidebars/preview.rs",
        "every published sidebar and the draft, on the blocking pool",
    ),
    (
        "src/api/post_documents/preview_page.rs",
        "every published sidebar, on the blocking pool",
    ),
    (
        "src/api/themes/palette.rs",
        "one colour value of at most 256 bytes, in the request",
    ),
    (
        "src/builder.rs",
        "the sidebars it is given, on the blocking pool",
    ),
    (
        "src/builder/assets.rs",
        "each theme stylesheet of at most 1 MiB, in the site build",
    ),
    (
        "src/builder/enrichment.rs",
        "every published sidebar, on the blocking pool, in the site build",
    ),
];

/// Every non-test Rust file under `root` that names `bounded.call` and is not
/// in its allowed list, as a sorted path relative to `root`.
fn unbounded_calls(root: &Path, bounded: &Bounded) -> Vec<String> {
    sources_naming(root, &["src", "crates"], &[bounded.call])
        .into_iter()
        .filter(|relative| !bounded.allowed_in.contains(&relative.as_str()))
        .collect()
}

/// Every non-test Rust file under the `directories` of `root` that names one
/// of `calls`, as a sorted path relative to `root`.
fn sources_naming(root: &Path, directories: &[&str], calls: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for directory in directories {
        let start = root.join(directory);
        if !start.exists() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&start) {
            let entry = entry.expect("walk engine sources");
            if !entry.file_type().is_file()
                || entry.path().extension().is_none_or(|ext| ext != "rs")
            {
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(root)
                .expect("under the engine folder")
                .to_string_lossy()
                .replace('\\', "/");
            // Files outside a `src` folder, such as a crate's `tests` and
            // `benches`, are not built into the server.
            let parts: Vec<&str> = relative.split('/').collect();
            let Some(src) = parts.iter().position(|part| *part == "src") else {
                continue;
            };
            if test_only(
                &root.join(parts[..=src].join("/")),
                &parts[src + 1..].join("/"),
            ) {
                continue;
            }
            let source = std::fs::read_to_string(entry.path()).expect("read engine source");
            if calls.iter().any(|call| source.contains(call)) {
                found.push(relative);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn unbounded_parsers_and_archive_writers_have_only_their_bounded_callers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut failures = Vec::new();
    for bounded in BOUNDED {
        for file in unbounded_calls(root, bounded) {
            failures.push(format!(
                "{file} calls {}; allowed only where {}",
                bounded.call, bounded.bound
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn every_server_file_that_checks_css_is_recorded() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let recorded: Vec<String> = CSS_CHECKED_IN
        .iter()
        .map(|(file, _)| (*file).to_string())
        .collect();
    assert_eq!(
        sources_naming(root, &["src"], CSS_CHECKS),
        recorded,
        "record each file in CSS_CHECKED_IN with where its check runs"
    );
}

#[test]
fn the_scan_finds_a_call_outside_its_allowed_files() {
    for bounded in BOUNDED {
        let dir = tempfile::tempdir().unwrap();
        let source = format!("fn f() {{ let _ = {}(x); }}\n", bounded.call);
        let mut written = vec![
            "src/api/x.rs",
            "crates/sakka-db/src/x.rs",
            "src/api/x_tests.rs",
            "src/api/tests/x.rs",
            "src/api/attacks/x.rs",
            "src/api/fixtures/x.rs",
            "crates/sakka-css/benches/x.rs",
            "crates/sakka-db/tests/x.rs",
            "src/api/x.txt",
        ];
        written.extend(bounded.allowed_in);
        for relative in written {
            let path = dir.path().join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &source).unwrap();
        }
        // `attacks` is compiled only for tests, `fixtures` with them too.
        for (relative, declarations) in [
            ("src/main.rs", "pub mod api;\n"),
            (
                "src/api/mod.rs",
                "#[cfg(test)]\n// Attacks.\nmod attacks;\n#[cfg(any(test, feature = \"x\"))]\npub(crate) mod fixtures;\n",
            ),
        ] {
            std::fs::write(dir.path().join(relative), declarations).unwrap();
        }
        assert_eq!(
            unbounded_calls(dir.path(), bounded),
            vec![
                "crates/sakka-db/src/x.rs".to_string(),
                "src/api/fixtures/x.rs".to_string(),
                "src/api/x.rs".to_string(),
            ],
            "{}",
            bounded.call
        );
    }
}
