//! Every request body or query field that names a space, or a media name
//! that carries one as its prefix, belongs to a route whose fixture declares
//! that space, or is listed with the reason it needs none. A new field fails
//! `every_space_field_in_a_request_body_is_declared` with its file and line.

use std::path::{Path, PathBuf};

use crate::source_scan::test_only;

/// Field names that hold a media file name, which may start with a space.
const MEDIA_NAME_FIELDS: &[&str] = &[
    "filename",
    "filenames",
    "media_filename",
    "from",
    "to",
    "cover",
    "cover_video",
    "icon",
];

/// Why a field is allowed.
enum Declared {
    /// The fixture of `method route` declares the space this field names:
    /// `Fixture::space`, a `{space}` parameter, or `Fixture::second_space`.
    /// A field whose name ends in `_space` names a second space, which the
    /// fixture must declare with `also_in_space`.
    Fixture(&'static str, &'static str),
    /// The field needs no declaration, for the reason given.
    Reason(&'static str),
}

/// `(file under engine/, struct, field, declaration)`.
const DECLARED_FIELDS: &[(&str, &str, &str, Declared)] = &[
    (
        "src/api/auth.rs",
        "LspTicketRequest",
        "space",
        Declared::Fixture("POST", "/auth/lsp-ticket"),
    ),
    (
        "src/api/baitai_admin_handler.rs",
        "RenderRequest",
        "media_filename",
        Declared::Reason(ONE_READ_CHECKED_FILE),
    ),
    (
        "src/api/categories.rs",
        "CreateCategory",
        "icon",
        Declared::Reason(LOADED_THROUGH_MEDIA),
    ),
    (
        "src/api/categories.rs",
        "UpdateCategory",
        "icon",
        Declared::Reason(LOADED_THROUGH_MEDIA),
    ),
    (
        "src/api/categories.rs",
        "DeleteCategoryPayload",
        "target_space",
        Declared::Fixture("DELETE", "/spaces/{space}/categories/{slug}"),
    ),
    (
        "src/api/encoding_handler.rs",
        "SubmitEncodingRequest",
        "filenames",
        Declared::Reason(ONE_READ_CHECKED_FILE),
    ),
    (
        "src/api/git_handler.rs",
        "RestoreRequest",
        "space",
        Declared::Fixture("POST", "/git/restore"),
    ),
    (
        "src/api/media/listing.rs",
        "AdminMediaQuery",
        "space",
        Declared::Reason(READ_ONLY),
    ),
    (
        "src/api/media/archive.rs",
        "BulkDownloadRequest",
        "filenames",
        Declared::Reason(READ_ONLY),
    ),
    (
        "src/api/media/mod.rs",
        "BulkDeleteRequest",
        "filenames",
        Declared::Reason(
            "each file is claimed on its own by `operations::claim_current`, which checks              the role in that file's space",
        ),
    ),
    (
        "src/api/media/move_ops.rs",
        "MoveMediaRequest",
        "from",
        Declared::Fixture("POST", "/admin/media/move"),
    ),
    (
        "src/api/media/move_ops.rs",
        "MoveMediaRequest",
        "to",
        Declared::Fixture("POST", "/admin/media/move"),
    ),
    (
        "src/api/media/move_ops.rs",
        "BulkMoveRequest",
        "filenames",
        Declared::Fixture("POST", "/admin/media/bulk-move"),
    ),
    (
        "src/api/media/move_ops.rs",
        "BulkMoveRequest",
        "target_space",
        Declared::Fixture("POST", "/admin/media/bulk-move"),
    ),
    (
        "src/api/media/move_ops.rs",
        "MigrateRequest",
        "filenames",
        Declared::Fixture("POST", "/admin/media/migrate"),
    ),
    (
        "src/api/media/tags.rs",
        "MediaTagOptionsRequest",
        "filenames",
        Declared::Reason(READ_ONLY),
    ),
    (
        "src/api/posts/lifecycle.rs",
        "MovePost",
        "target_space",
        Declared::Fixture("POST", "/spaces/{space}/{category}/posts/{slug}/move"),
    ),
    (
        "src/api/posts/metadata.rs",
        "CreatePost",
        "cover",
        Declared::Reason(COVER),
    ),
    (
        "src/api/posts/metadata.rs",
        "UpdatePost",
        "cover",
        Declared::Reason(COVER),
    ),
    (
        "src/api/remix_handler.rs",
        "CreateRemixRequest",
        "filename",
        Declared::Reason(
            "site admins only; it adds a remix row, and reading a remix checks access to its file",
        ),
    ),
    (
        "src/api/spaces.rs",
        "CreateSpace",
        "cover",
        Declared::Reason(COVER),
    ),
    (
        "src/api/spaces.rs",
        "CreateSpace",
        "cover_video",
        Declared::Reason(LOADED_THROUGH_MEDIA),
    ),
    (
        "src/api/spaces.rs",
        "UpdateSpace",
        "cover",
        Declared::Reason(COVER),
    ),
    (
        "src/api/spaces.rs",
        "UpdateSpace",
        "cover_video",
        Declared::Reason(LOADED_THROUGH_MEDIA),
    ),
    (
        "src/api/tag_lists/editor.rs",
        "ListPath",
        "space",
        Declared::Fixture("PATCH", "/settings/space/{space}/tag-lists/{list}"),
    ),
    (
        "src/api/tag_lists/editor.rs",
        "KindPath",
        "space",
        Declared::Fixture(
            "PATCH",
            "/settings/space/{space}/tag-lists/{list}/kinds/{kind}",
        ),
    ),
    (
        "src/api/tag_lists/editor.rs",
        "TagPath",
        "space",
        Declared::Fixture(
            "PATCH",
            "/settings/space/{space}/tag-lists/{list}/tags/{tag}",
        ),
    ),
    (
        "src/api/tag_lists/editor.rs",
        "OfferPath",
        "space",
        Declared::Fixture(
            "POST",
            "/settings/space/{space}/tag-lists/{list}/offers/{target}",
        ),
    ),
    (
        "src/api/tag_lists/editor.rs",
        "ListPatch",
        "icon",
        Declared::Reason(LIST_ICON),
    ),
    (
        "src/api/themes/catalog.rs",
        "CreateTheme",
        "from",
        Declared::Reason("the name of the theme to copy, not a media name"),
    ),
];

const ONE_READ_CHECKED_FILE: &str =
    "the handler checks that the caller may read each named file (`require_media_source_read`)";
const LOADED_THROUGH_MEDIA: &str = "the site build does not read the file; readers load it      through `/media`, which checks the role in its space";
const READ_ONLY: &str = "writes nothing; reads are the read-access walk's subject";
const LIST_ICON: &str =
    "a tag list icon name; the store refuses any name outside `tag_lists::LIST_ICONS`";
const COVER: &str =
    "a cover is a media name of any space; `cover_scope.rs` checks the public cards";

/// One field found by the scan: file (relative to `engine/`, `/`
/// separators), 1-based line, struct and field name.
#[derive(Debug, PartialEq, Eq)]
struct Hit {
    file: String,
    line: usize,
    structure: String,
    field: String,
}

/// The fields of structs deriving `Deserialize` in `source` whose name is
/// `space`, `spaces`, `space_slug`, ends in `_space`, or is in
/// `MEDIA_NAME_FIELDS`.
fn hits(file: &str, source: &str) -> Vec<Hit> {
    let mut found = Vec::new();
    let mut armed = false;
    let mut structure: Option<(String, String)> = None;

    for (index, line) in source.lines().enumerate() {
        let line_number = index + 1;
        if let Some((name, indent)) = &structure {
            if line.starts_with(indent) && line[indent.len()..].trim() == "}" {
                structure = None;
                continue;
            }
            let trimmed = line.trim_start();
            if trimmed.starts_with("#") || trimmed.starts_with("//") {
                continue;
            }
            if let Some(field) = field_name(line)
                && is_space_field(field)
            {
                found.push(Hit {
                    file: file.to_owned(),
                    line: line_number,
                    structure: name.clone(),
                    field: field.to_owned(),
                });
            }
            continue;
        }

        let trimmed = line.trim_start();
        if trimmed.starts_with("#[derive(") && line.contains("Deserialize") {
            armed = true;
            continue;
        }
        if armed {
            if trimmed.starts_with("#[") || trimmed.starts_with("//") {
                continue;
            }
            if let Some((name, indent)) = struct_start(line) {
                structure = Some((name, indent));
            }
            armed = false;
        }
    }
    found
}

fn is_space_field(field: &str) -> bool {
    matches!(field, "space" | "spaces" | "space_slug")
        || field.ends_with("_space")
        || MEDIA_NAME_FIELDS.contains(&field)
}

fn struct_start(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_start();
    let indent = line[..line.len() - trimmed.len()].to_owned();
    let mut rest = trimmed;
    for visibility in ["pub(crate)", "pub(super)", "pub"] {
        if let Some(after) = rest.strip_prefix(visibility)
            && after.chars().next().is_some_and(char::is_whitespace)
        {
            rest = after.trim_start();
            break;
        }
    }
    let rest = rest.strip_prefix("struct ")?;
    let name_end = rest.find(|character: char| character.is_whitespace() || character == '{')?;
    let name = &rest[..name_end];
    if name.is_empty() || !rest[name_end..].trim_start().starts_with('{') {
        return None;
    }
    Some((name.to_owned(), indent))
}

fn field_name(line: &str) -> Option<&str> {
    let mut rest = line.trim_start();
    for visibility in ["pub(crate)", "pub(super)", "pub"] {
        if let Some(after) = rest.strip_prefix(visibility)
            && after.chars().next().is_some_and(char::is_whitespace)
        {
            rest = after.trim_start();
            break;
        }
    }
    let colon = rest.find(':')?;
    let name = rest[..colon].trim();
    (!name.is_empty()
        && name
            .chars()
            .all(|character| character == '_' || character.is_ascii_alphanumeric()))
    .then_some(name)
}

/// Every `.rs` file under `dir`, a folder inside the crate source folder
/// `src`, that is not compiled only for tests.
fn sources(src: &Path, dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("source entry").path();
        let relative = path
            .strip_prefix(src)
            .expect("under the source folder")
            .to_string_lossy()
            .replace('\\', "/");
        if test_only(src, &relative) {
            continue;
        }
        if path.is_dir() {
            sources(src, &path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

fn display_hit(hit: &Hit) -> String {
    format!("{}:{} {}.{}", hit.file, hit.line, hit.structure, hit.field)
}

#[test]
fn every_space_field_in_a_request_body_is_declared() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &src.join("api"), &mut files);
    let mut found = Vec::new();
    for path in files {
        let file = path
            .strip_prefix(env!("CARGO_MANIFEST_DIR"))
            .expect("source under engine")
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(&path).expect("source file");
        found.extend(hits(&file, &source));
    }
    let missing: Vec<String> = found
        .iter()
        .filter(|hit| {
            !DECLARED_FIELDS.iter().any(|(file, structure, field, _)| {
                *file == hit.file && *structure == hit.structure && *field == hit.field
            })
        })
        .map(display_hit)
        .collect();
    let stale: Vec<String> = DECLARED_FIELDS
        .iter()
        .filter(|(file, structure, field, _)| {
            !found
                .iter()
                .any(|hit| hit.file == *file && hit.structure == *structure && hit.field == *field)
        })
        .map(|(file, structure, field, _)| format!("{file} {structure}.{field}"))
        .collect();
    let mut fixtures = super::fixtures::all();
    fixtures.extend(super::fixtures::no_write_all());
    let invalid: Vec<String> = DECLARED_FIELDS
        .iter()
        .filter_map(|(file, structure, field, declaration)| match declaration {
            Declared::Fixture(method, route)
                if !fixtures.iter().any(|fixture| {
                    fixture.method.as_str() == *method
                        && fixture.route == *route
                        && if field.ends_with("_space") {
                            fixture.second_space.is_some()
                        } else {
                            fixture.space.is_some()
                                || fixture.second_space.is_some()
                                || fixture.route.contains("{space}")
                        }
                }) =>
            {
                Some(format!(
                    "{file} {structure}.{field}: no fixture for {method} {route} declares {}",
                    if field.ends_with("_space") {
                        "a second space"
                    } else {
                        "a space"
                    }
                ))
            }
            Declared::Reason(reason) if reason.trim().is_empty() => {
                Some(format!("{file} {structure}.{field}: the reason is empty"))
            }
            _ => None,
        })
        .collect();
    let mut failures = missing;
    failures.extend(stale);
    failures.extend(invalid);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_scan_finds_space_and_media_fields_of_deserialized_structs() {
    let source = "#[derive(Deserialize)]\n\
pub struct A {\n\
    pub space: String,\n\
    target_space: Option<String>,\n\
    title: String,\n\
}\n\
#[derive(Debug, serde::Deserialize)]\n\
#[serde(default)]\n\
/// A filename field.\n\
struct B {\n\
    #[serde(default)]\n\
    /// Media names.\n\
    filenames: Vec<String>,\n\
}\n\
#[derive(Serialize)]\n\
struct C {\n\
    space: String,\n\
}\n\
#[derive(Deserialize)]\n\
enum D {\n\
    Space,\n\
}\n";
    assert_eq!(
        hits("inline.rs", source),
        vec![
            Hit {
                file: "inline.rs".to_owned(),
                line: 3,
                structure: "A".to_owned(),
                field: "space".to_owned(),
            },
            Hit {
                file: "inline.rs".to_owned(),
                line: 4,
                structure: "A".to_owned(),
                field: "target_space".to_owned(),
            },
            Hit {
                file: "inline.rs".to_owned(),
                line: 13,
                structure: "B".to_owned(),
                field: "filenames".to_owned(),
            },
        ]
    );
}

#[test]
fn the_scan_reads_no_file_compiled_only_for_tests() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path();
    for (relative, text) in [
        ("main.rs", "mod api;\n"),
        ("api/mod.rs", "mod posts;\n#[cfg(test)]\nmod attacks;\n"),
        ("api/posts.rs", ""),
        ("api/posts_tests.rs", ""),
        ("api/tests/x.rs", ""),
        ("api/attacks/mod.rs", ""),
        ("api/attacks/x.rs", ""),
    ] {
        let path = src.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut files = Vec::new();
    sources(src, &src.join("api"), &mut files);
    let mut read: Vec<String> = files
        .iter()
        .map(|path| {
            path.strip_prefix(src)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    read.sort();
    assert_eq!(read, ["api/mod.rs", "api/posts.rs"]);
}
