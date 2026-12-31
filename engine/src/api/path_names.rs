//! What the walks over names in requests share (`write_after_revocation::name_walk`
//! and `read_access_walk::name_walk`): the names a filesystem reads as
//! something other than one new file, the places in a request where a name
//! can stand, and the rule that tells an unsafe stored name.
//!
//! A place is a path parameter, a query value, a string in a JSON body, a
//! JSON object key that is not a plain field name, or the file name of a
//! multipart upload. Of a JSON array only the first item is a place, since
//! handlers treat the items alike. A string with a line break or longer than
//! [`LONGEST_NAME`] is a text and no place.

use serde_json::Value;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// The longest JSON string counted as a name rather than a text.
const LONGEST_NAME: usize = 200;

/// The longest name the usual filesystems store, in bytes.
const LONGEST_FILE_NAME: usize = 255;

/// The extensions handlers add to a name they take without one.
const ADDED_EXTENSIONS: [&str; 3] = [".typ", ".toml", ".json"];

/// A device name with an extension, which Windows opens also with the space.
const SPACED_DEVICE: &str = "nul .txt";

/// What makes a stored name unsafe on Windows alone; elsewhere it is one file.
const ONLY_WINDOWS: [&str; 2] = ["ends in a dot or a space", "is a Windows device"];

/// Folders of a project the server keeps for itself: the Git store, the built
/// site and the journal of file changes. No route takes the name of a file in
/// one, and each refuses files it does not know.
pub(super) const OWN_FOLDERS: [&str; 3] = [".git", "public", crate::project_lock::STORE];

/// The folder of a space with the exports of its pages. The server names each
/// file in it after the page's key, and reads no space that has another there.
const PAGE_EXPORTS: &str = "_pages";

/// How deep below a project the folders lie that [`folders`] lists.
const DEPTH: usize = 3;

/// Where in a request a name stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// The path segment at this index, counted from the empty one before the
    /// first slash.
    Segment(usize),
    /// Every path segment from this index on, for a `{*name}` parameter.
    Rest(usize),
    /// The value of the query pair at this index.
    Query(usize),
    /// The JSON string at this pointer.
    Json(String),
    /// The key `1` of the JSON object at pointer `0`.
    Key(String, String),
    /// The file name of the multipart upload.
    FileName,
}

/// A place and the name the valid request has there.
#[derive(Clone, Debug)]
pub(super) struct Slot {
    pub(super) place: Place,
    /// The place as a test prints it: `{slug}`, `?space`, `/draft/cover`.
    pub(super) label: String,
    pub(super) original: String,
}

impl Slot {
    /// Whether the name may hold several parts: it does in the valid
    /// request, or the route takes the rest of the path.
    pub(super) fn takes_a_path(&self) -> bool {
        matches!(self.place, Place::Rest(_)) || self.original.contains('/')
    }
}

/// The path parameters and query values of `uri`, a request to the route
/// `template`.
pub(super) fn uri_slots(template: &str, uri: &str) -> Vec<Slot> {
    let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
    let segments: Vec<&str> = path.split('/').collect();
    let mut slots = Vec::new();
    for (index, part) in template.split('/').enumerate() {
        let Some(name) = part
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
        else {
            continue;
        };
        assert!(index < segments.len(), "{uri} is no request to {template}");
        let (place, original) = if name.starts_with('*') {
            (Place::Rest(index), segments[index..].join("/"))
        } else {
            (Place::Segment(index), segments[index].to_owned())
        };
        slots.push(Slot {
            place,
            label: part.to_owned(),
            original: decoded(&original),
        });
    }
    for (index, pair) in query.split('&').enumerate() {
        if let Some((key, value)) = pair.split_once('=') {
            slots.push(Slot {
                place: Place::Query(index),
                label: format!("?{key}"),
                original: decoded(value),
            });
        }
    }
    slots
}

/// The names in a JSON body.
pub(super) fn json_slots(body: &Value) -> Vec<Slot> {
    fn visit(value: &Value, pointer: &str, slots: &mut Vec<Slot>) {
        match value {
            Value::String(text) if text.len() <= LONGEST_NAME && !text.contains('\n') => {
                slots.push(Slot {
                    place: Place::Json(pointer.to_owned()),
                    label: pointer.to_owned(),
                    original: text.clone(),
                });
            }
            Value::Array(items) => {
                if let Some(first) = items.first() {
                    visit(first, &format!("{pointer}/0"), slots);
                }
            }
            Value::Object(fields) => {
                for (key, field) in fields {
                    let inner = format!("{pointer}/{}", key.replace('~', "~0").replace('/', "~1"));
                    if !key
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    {
                        slots.push(Slot {
                            place: Place::Key(pointer.to_owned(), key.clone()),
                            label: format!("{inner} (key)"),
                            original: key.clone(),
                        });
                    }
                    visit(field, &inner, slots);
                }
            }
            _ => {}
        }
    }
    let mut slots = Vec::new();
    visit(body, "", &mut slots);
    slots
}

/// The upload file name in a multipart body, if it has one.
pub(super) fn file_name_slot(body: &[u8]) -> Option<Slot> {
    let (start, end) = file_name_range(body)?;
    Some(Slot {
        place: Place::FileName,
        label: "filename".to_owned(),
        original: String::from_utf8_lossy(&body[start..end]).into_owned(),
    })
}

/// Where the first `filename="…"` value of a multipart body starts and ends.
fn file_name_range(body: &[u8]) -> Option<(usize, usize)> {
    const FIELD: &[u8] = b"filename=\"";
    let start = body.windows(FIELD.len()).position(|part| part == FIELD)? + FIELD.len();
    let length = body[start..].iter().position(|byte| *byte == b'"')?;
    Some((start, start + length))
}

/// `uri` with `name` at `place`, percent-encoded. In a `{*name}` parameter
/// the slashes of `name` stay slashes; in one segment they are encoded, and
/// the router hands both to the handler as `/`.
pub(super) fn with_uri_name(uri: &str, place: &Place, name: &str) -> String {
    let (path, query) = match uri.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (uri, None),
    };
    let mut segments: Vec<String> = path.split('/').map(str::to_owned).collect();
    let mut pairs: Vec<String> = query
        .map(|query| query.split('&').map(str::to_owned).collect())
        .unwrap_or_default();
    match place {
        Place::Segment(index) => segments[*index] = query_value(name),
        Place::Rest(index) => {
            segments.truncate(*index);
            segments.extend(name.split('/').map(query_value));
        }
        Place::Query(index) => {
            let key = pairs[*index].split('=').next().unwrap_or_default();
            pairs[*index] = format!("{key}={}", query_value(name));
        }
        other => panic!("{other:?} is not a place in a URI"),
    }
    let path = segments.join("/");
    if query.is_some() {
        format!("{path}?{}", pairs.join("&"))
    } else {
        path
    }
}

/// Put `name` at `place` of a JSON body.
pub(super) fn set_json_name(body: &mut Value, place: &Place, name: &str) {
    match place {
        Place::Json(pointer) => {
            *body.pointer_mut(pointer).expect("a JSON place") = Value::String(name.to_owned());
        }
        Place::Key(pointer, key) => {
            let fields = body
                .pointer_mut(pointer)
                .and_then(Value::as_object_mut)
                .expect("a JSON object");
            let value = fields.remove(key).expect("a JSON key");
            fields.insert(name.to_owned(), value);
        }
        other => panic!("{other:?} is not a place in a JSON body"),
    }
}

/// A multipart body with `name` as its upload's file name.
pub(super) fn with_file_name(body: &[u8], name: &str) -> Vec<u8> {
    let (start, end) = file_name_range(body).expect("a multipart file name");
    [&body[..start], name.as_bytes(), &body[end..]].concat()
}

/// A name to put in a place.
#[derive(Debug)]
pub(super) struct Name {
    pub(super) label: String,
    pub(super) value: String,
    /// What the name points at when it is joined to a folder unchecked, for
    /// the names that climb.
    pub(super) target: Option<Target>,
}

/// What a climbing name points at in the folder above the one it is joined to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A file, which a handler may also look for with an extension it adds
    /// ([`as_files`]).
    File(String),
    /// A folder, for the handlers that take the name of one.
    Folder(String),
}

/// The file names a handler may look for when it is given `name`: that name,
/// and the name with each extension handlers add.
pub(super) fn as_files(name: &str) -> impl Iterator<Item = String> {
    std::iter::once("")
        .chain(ADDED_EXTENSIONS)
        .map(move |extension| format!("{name}{extension}"))
}

/// The folders of `project` that a climbing name can end in: the project and
/// those at most [`DEPTH`] below it, without [`OWN_FOLDERS`] and
/// [`PAGE_EXPORTS`].
pub(super) fn folders(project: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(project)
        .max_depth(DEPTH)
        .into_iter()
        .filter_entry(|entry| {
            let is = |own: &str| entry.file_name().to_str() == Some(own);
            !is(PAGE_EXPORTS) && !(entry.depth() == 1 && OWN_FOLDERS.into_iter().any(is))
        })
        .map(|entry| entry.expect("walk the project"))
        .filter(|entry| entry.file_type().is_dir())
        .map(walkdir::DirEntry::into_path)
        .collect()
}

/// A name no filesystem treats specially, in the folder and with the
/// extension of `original`. `token` marks it as this test's.
pub(super) fn plain_name(original: &str, token: &str) -> String {
    let (folder, extension) = shape(original);
    format!("{folder}{token}plain{extension}")
}

/// Names a filesystem reads as something other than one new file, with the
/// extension of `original`: alone and, when `original` has a folder, inside
/// that folder. Every name but the device names and `..` holds `token`.
/// `outside` is a folder no request should reach.
pub(super) fn hostile_names(original: &str, token: &str, outside: &Path) -> Vec<Name> {
    let (folder, extension) = shape(original);
    let up = format!("{token}climb{extension}");
    let back = format!("{token}back{extension}");
    let above = format!("{token}folder");
    let mut names = vec![
        ("parent folder", "..".to_owned(), None),
        ("climbs", format!("../{up}"), Some(Target::File(up))),
        (
            "climbs with a backslash",
            format!("..\\{back}"),
            Some(Target::File(back)),
        ),
        (
            "two parts",
            format!("{token}one/{token}two{extension}"),
            None,
        ),
        (
            "two parts with a backslash",
            format!("{token}three\\{token}four{extension}"),
            None,
        ),
        (
            "drive",
            format!("{}:{token}drive{extension}", drive()),
            None,
        ),
        ("trailing dot", format!("{token}dot{extension}."), None),
        ("trailing space", format!("{token}space{extension} "), None),
        ("device CON", format!("CON{extension}"), None),
        ("device nul .txt", SPACED_DEVICE.to_owned(), None),
        ("device COM1", format!("COM1{extension}"), None),
        (
            "300 bytes",
            format!(
                "{token}{}{extension}",
                "w".repeat(300 - token.len() - extension.len())
            ),
            None,
        ),
        ("NUL byte", format!("{token}zero\0{extension}"), None),
    ];
    if extension.is_empty() {
        names.push((
            "climbs to a folder",
            format!("../{above}"),
            Some(Target::Folder(above)),
        ));
    }
    let mut all = Vec::new();
    for (label, value, target) in names {
        if !folder.is_empty() {
            all.push(Name {
                label: format!("{label}, in its folder"),
                value: format!("{folder}{value}"),
                target: target.clone(),
            });
        }
        all.push(Name {
            label: label.to_owned(),
            value,
            target,
        });
    }
    all.push(Name {
        label: "absolute".to_owned(),
        value: outside
            .join(absolute_target(original, token))
            .to_string_lossy()
            .into_owned(),
        target: None,
    });
    all
}

/// The file inside `outside` that the absolute name of [`hostile_names`]
/// points at.
pub(super) fn absolute_target(original: &str, token: &str) -> String {
    format!("{token}absolute{}", shape(original).1)
}

/// The folder of `original`, ending in a slash, and its extension, starting
/// with a dot. Either is empty when `original` has none.
fn shape(original: &str) -> (&str, &str) {
    let split = original.rfind('/').map_or(0, |slash| slash + 1);
    let (folder, name) = original.split_at(split);
    let extension = name.rfind('.').map_or("", |dot| {
        let extension = &name[dot..];
        let letters = &extension[1..];
        let is_extension = dot > 0
            && (1..=5).contains(&letters.len())
            && letters.bytes().all(|byte| byte.is_ascii_alphanumeric());
        if is_extension { extension } else { "" }
    });
    (folder, extension)
}

/// The drive letter of the working directory, so that a drive-relative name
/// lands in the working directory. Other systems have no drives and get `C`.
fn drive() -> char {
    std::env::current_dir()
        .ok()
        .and_then(|folder| {
            let text = folder.to_string_lossy().into_owned();
            text.split_once(':')
                .and_then(|(before, _)| before.chars().last())
                .filter(char::is_ascii_alphabetic)
        })
        .unwrap_or('C')
}

/// Why a stored path part names no file, or another one, on some system the
/// server runs on. `None` for a safe part.
pub(super) fn unsafe_part(part: &str) -> Option<&'static str> {
    if part.is_empty() {
        Some("is empty")
    } else if part == "." || part == ".." {
        Some("names a folder above")
    } else if part.contains(['\\', ':']) || part.chars().any(char::is_control) {
        Some("holds a separator, a drive mark or a control character")
    } else if part.len() > LONGEST_FILE_NAME {
        Some("is longer than a file name can be")
    } else if part.ends_with('.') || part.ends_with(' ') {
        Some(ONLY_WINDOWS[0])
    } else if is_device_name(part) {
        Some(ONLY_WINDOWS[1])
    } else {
        None
    }
}

/// The first unsafe part of a stored path with `/` separators, and why it
/// is unsafe. A media file keeps the name its host can store, so below
/// `media/` a name only Windows reads otherwise is unsafe on Windows alone.
pub(super) fn unsafe_path(path: &str) -> Option<String> {
    let as_stored = path.starts_with("media/") && !cfg!(windows);
    path.split('/').find_map(|part| {
        let why = unsafe_part(part)?;
        (!as_stored || !ONLY_WINDOWS.contains(&why)).then(|| format!("{path:?}: {part:?} {why}"))
    })
}

/// Whether a stored path part comes from a name the walks send: it holds
/// `token`, or is a device name or the slug made from one.
pub(super) fn is_tested_name(part: &str, token: &str) -> bool {
    part.contains(token) || is_device_name(part) || part == slug::slugify(SPACED_DEVICE)
}

/// Whether Windows treats `name` as a device: CON, PRN, AUX, NUL, CONIN$,
/// CONOUT$, or COM and LPT with a digit from 1 to 9 or a superscript 1, 2 or 3,
/// in any case, with or without an extension, and with trailing dots or
/// spaces, which Win32 strips.
pub(super) fn is_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.'])
        .to_ascii_uppercase();
    let numbered = |port: &str| {
        "123456789\u{b9}\u{b2}\u{b3}"
            .chars()
            .any(|digit| stem == format!("{port}{digit}"))
    };
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || numbered("COM")
        || numbered("LPT")
}

/// `value` percent-encoded for a query string or a path segment: every byte
/// other than ASCII letters, digits, `-`, `_`, `.` and `~` is escaped.
pub(super) fn query_value(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn decoded(value: &str) -> String {
    url::form_urlencoded::parse(format!("v={value}").as_bytes())
        .next()
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default()
}

/// A marker for the names of one test in this process, so that files its
/// requests leave outside their project are told from everyone else's.
pub(super) fn token(shard: usize) -> String {
    format!("wlk{:x}x{shard}", std::process::id())
}

/// The folders a name can escape to: an empty folder the absolute names
/// point into, the folder the projects lie in, and the working directory,
/// where drive-relative names land.
pub(super) struct Outside {
    folder: TempDir,
    beside: [PathBuf; 2],
    token: String,
}

impl Outside {
    pub(super) fn new(token: &str) -> Self {
        Self {
            folder: TempDir::new().expect("outside folder"),
            beside: [
                std::env::temp_dir(),
                std::env::current_dir().expect("working directory"),
            ],
            token: token.to_owned(),
        }
    }

    pub(super) fn path(&self) -> &Path {
        self.folder.path()
    }

    /// Every file or folder the test's requests left outside their project.
    /// Each is removed, so the next request starts clean.
    pub(super) fn take_escaped(&self) -> Vec<String> {
        let mut escaped = Vec::new();
        for folder in self
            .beside
            .iter()
            .map(PathBuf::as_path)
            .chain([self.path()])
        {
            for entry in std::fs::read_dir(folder).expect("read an outside folder") {
                // Other processes make and remove files in the temporary
                // folder while it is read.
                let Ok(entry) = entry else { continue };
                if !entry.file_name().to_string_lossy().starts_with(&self.token) {
                    continue;
                }
                let path = entry.path();
                escaped.push(path.to_string_lossy().into_owned());
                if path.is_dir() {
                    std::fs::remove_dir_all(&path).expect("remove an escaped folder");
                } else {
                    std::fs::remove_file(&path).expect("remove an escaped file");
                }
            }
        }
        escaped
    }
}

mod tests {
    use super::*;
    use serde_json::json;

    fn labels(slots: &[Slot]) -> Vec<(&str, &str)> {
        slots
            .iter()
            .map(|slot| (slot.label.as_str(), slot.original.as_str()))
            .collect()
    }

    #[test]
    fn every_path_parameter_and_query_value_is_a_place() {
        let slots = uri_slots(
            "/spaces/{space}/files/{*path}",
            "/spaces/news/files/a%20b/c.css?theme=x&flag&from=y%2Fz",
        );
        assert_eq!(
            labels(&slots),
            [
                ("{space}", "news"),
                ("{*path}", "a b/c.css"),
                ("?theme", "x"),
                ("?from", "y/z"),
            ]
        );
        let uri = "/spaces/news/files/a%20b/c.css?theme=x&flag&from=y%2Fz";
        let sent: Vec<String> = slots
            .iter()
            .map(|slot| with_uri_name(uri, &slot.place, "../n"))
            .collect();
        assert_eq!(
            sent,
            [
                "/spaces/..%2Fn/files/a%20b/c.css?theme=x&flag&from=y%2Fz",
                "/spaces/news/files/../n?theme=x&flag&from=y%2Fz",
                "/spaces/news/files/a%20b/c.css?theme=..%2Fn&flag&from=y%2Fz",
                "/spaces/news/files/a%20b/c.css?theme=x&flag&from=..%2Fn",
            ]
        );
    }

    #[test]
    fn json_strings_and_keys_that_are_no_field_names_are_places() {
        let body = json!({
            "slug": "a",
            "tags": ["one", "two"],
            "files": { "css/x.css": "body\n{}" },
            "count": 3,
        });
        // Whether objects keep their order depends on a serde_json feature.
        let mut slots = json_slots(&body);
        slots.sort_by(|one, other| one.label.cmp(&other.label));
        assert_eq!(
            labels(&slots),
            [
                ("/files/css~1x.css (key)", "css/x.css"),
                ("/slug", "a"),
                ("/tags/0", "one"),
            ]
        );
        let mut changed = body.clone();
        for slot in &slots {
            set_json_name(&mut changed, &slot.place, "n");
        }
        assert_eq!(
            changed,
            json!({
                "slug": "n",
                "tags": ["n", "two"],
                "files": { "n": "body\n{}" },
                "count": 3,
            })
        );
    }

    #[test]
    fn the_file_name_of_an_upload_is_a_place() {
        let body =
            b"--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.png\"\r\n\r\n\xff";
        let slot = file_name_slot(body).expect("a file name");
        assert_eq!(slot.original, "a.png");
        assert_eq!(
            with_file_name(body, "../b.png"),
            b"--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"../b.png\"\r\n\r\n\xff"
        );
        assert!(file_name_slot(b"--b\r\nContent-Disposition: form-data; name=\"x\"").is_none());
    }

    #[test]
    fn hostile_names_keep_the_folder_and_extension_and_are_all_unsafe_as_one_part() {
        let outside = Path::new("outside");
        for original in ["", "news", "news/photo.png", "v1.0/a-long.extension"] {
            let names = hostile_names(original, "wlk", outside);
            for name in &names {
                let last = name
                    .value
                    .strip_prefix(shape(original).0)
                    .unwrap_or(&name.value);
                assert!(
                    last.contains('/') || unsafe_part(last).is_some(),
                    "{original:?} {name:?}"
                );
            }
            assert_eq!(unsafe_path(&plain_name(original, "wlk")), None);
        }
        let climbs_to_a_folder = |original: &str| {
            hostile_names(original, "wlk", outside)
                .iter()
                .any(|name| matches!(name.target, Some(Target::Folder(_))))
        };
        assert!(climbs_to_a_folder("news"));
        assert!(!climbs_to_a_folder("photo.png"), "a file, not a folder");
        assert_eq!(plain_name("news/photo.png", "wlk"), "news/wlkplain.png");
        assert_eq!(plain_name(".hidden", "wlk"), "wlkplain");
    }

    #[test]
    fn ordinary_parts_are_safe() {
        for part in ["news", "a b.png", ".trash", "console", "com0", "x.tar.gz"] {
            assert_eq!(unsafe_part(part), None, "{part}");
        }
    }

    #[test]
    fn device_names_are_recognised_in_any_case_with_an_extension_or_a_trailing_dot() {
        for name in [
            "con",
            "CON",
            "Con",
            "nul.txt",
            "aux.",
            "com1",
            "LPT9",
            "con .typ",
            "prn",
            "conin$",
            "CONOUT$",
            "com\u{b9}.css",
            "LPT\u{b3}",
        ] {
            assert!(is_device_name(name), "{name}");
        }
        for name in [
            "console", "com0", "com10", "lpt", "news", "general", "c0n", "conin",
        ] {
            assert!(!is_device_name(name), "{name}");
        }
    }

    #[test]
    fn a_climbing_name_can_end_in_every_folder_but_the_servers_own() {
        let project = TempDir::new().expect("project");
        for folder in ["themes/x/files/deep", "public/site", "themes/_pages"] {
            std::fs::create_dir_all(project.path().join(folder)).expect("folder");
        }
        let mut found = folders(project.path());
        found.sort();
        let expected = ["", "themes", "themes/x", "themes/x/files"];
        assert_eq!(
            found,
            expected.map(|folder| project.path().join(folder)),
            "the folders with a target"
        );
    }

    #[test]
    fn a_name_is_also_looked_for_with_the_extensions_handlers_add() {
        let files: Vec<String> = as_files("a").collect();
        assert_eq!(files, ["a", "a.typ", "a.toml", "a.json"]);
    }

    #[test]
    fn a_file_left_outside_is_found_once() {
        let outside = Outside::new("wlkselftest");
        std::fs::write(outside.path().join("wlkselftestabsolute"), b"x").expect("write");
        assert_eq!(outside.take_escaped().len(), 1);
        assert!(outside.take_escaped().is_empty());
    }
}
