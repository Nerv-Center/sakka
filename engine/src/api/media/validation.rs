use super::super::ApiError;
use sakka_content::identifier::MAX_FILE_NAME_LEN;

/// Maximum upload size per file: 50 MB
pub const MAX_FILE_SIZE: usize = 50 * 1024 * 1024;
// Every upload that passes the size check fits one raster worker request.
const _: () = assert!(crate::compiler_process::MAX_RASTER_INPUT_BYTES == MAX_FILE_SIZE);

/// Allowed file extensions for media uploads.
const ALLOWED_EXTENSIONS: &[&str] = &[
    // Images
    "jpg", "jpeg", "png", "gif", "webp", "svg", "ico", "avif", "bmp", "tiff", "tif",
    // Documents
    "pdf", // Audio
    "mp3", "ogg", "wav", "flac", "aac", "m4a", // Video
    "mp4", "webm", "ogv", "mov", // Fonts
    "woff", "woff2", "ttf", "otf", "eot", // Archives (for downloads)
    "zip", "tar", "gz",
];

pub fn has_allowed_extension(filename: &str) -> bool {
    let lower = filename.to_lowercase();
    ALLOWED_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(&format!(".{}", ext)))
}

/// Refuses a media name without an allowed extension. Uploads and single
/// moves check it. Besides limiting file types, it keeps a root file from
/// being named like a fixed `/media/...` route such as `config`, which
/// `DELETE /media/{*filename}` could not reach.
pub fn require_allowed_extension(filename: &str) -> Result<(), ApiError> {
    if has_allowed_extension(filename) {
        return Ok(());
    }
    Err(ApiError::bad_request(format!(
        "File type not allowed: '{filename}'. Allowed: images, PDF, audio, video, fonts, archives."
    )))
}

/// The longest part of a new media name, in bytes. An upload whose name is taken
/// gets a number of up to 100 added, and the versions of a file have its name
/// with an extension added, the longest of which is the thumbnail's.
const MAX_NEW_NAME_LEN: usize = MAX_FILE_NAME_LEN - "-100.thumb.jpg".len();

/// Whether `filename` is plain, `space/file` or in the `_meta/` folder. An S3
/// storage puts a file with any other name under a key that reading the name
/// does not find.
fn is_media_name(filename: &str) -> bool {
    let plain = !filename.starts_with('.') && !filename.contains(['/', '\\', '\0']);
    plain || sakka_media::is_scoped_path(filename) || sakka_media::is_meta_path(filename)
}

/// Refuses a name that no storage has a file or a version of one under.
pub fn require_known_shape(filename: &str) -> Result<(), ApiError> {
    if is_media_name(filename) || sakka_media::is_variant_path(filename) {
        return Ok(());
    }
    Err(invalid_name(filename))
}

/// Refuses a new media name that [`is_media_name`] does not accept, or that is
/// too long to store the file and its versions under.
pub fn require_storable_name(filename: &str) -> Result<(), ApiError> {
    if !is_media_name(filename) {
        return Err(invalid_name(filename));
    }
    if filename
        .split('/')
        .any(|part| part.len() > MAX_NEW_NAME_LEN)
    {
        return Err(ApiError::bad_request(NAME_TOO_LONG));
    }
    Ok(())
}

const NAME_TOO_LONG: &str = "Filename is too long";

fn invalid_name(filename: &str) -> ApiError {
    ApiError::bad_request(format!("Invalid media filename: '{filename}'"))
}

/// Validates that file content matches expected magic bytes for its extension.
/// Prevents disguised files (e.g., an .exe renamed to .png).
pub fn validate_magic_bytes(data: &[u8], filename: &str) -> Result<(), ApiError> {
    let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();

    if data.is_empty() {
        return Err(ApiError::bad_request(format!(
            "File '{}' is empty",
            filename
        )));
    }

    let valid = match ext.as_str() {
        "png" => data.starts_with(b"\x89PNG"),
        "jpg" | "jpeg" => data.starts_with(b"\xff\xd8\xff"),
        "gif" => data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a"),
        "bmp" => data.starts_with(b"BM"),
        "webp" => data.starts_with(b"RIFF"),
        "tiff" | "tif" => data.starts_with(b"II\x2a\x00") || data.starts_with(b"MM\x00\x2a"),
        "ico" => data.starts_with(b"\x00\x00\x01\x00"),
        "pdf" => data.starts_with(b"%PDF"),
        "zip" => data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06"),
        "gz" => data.starts_with(b"\x1f\x8b"),
        "mp3" => {
            data.starts_with(b"\xff\xfb")
                || data.starts_with(b"\xff\xf3")
                || data.starts_with(b"\xff\xf2")
                || data.starts_with(b"ID3")
        }
        "ogg" | "ogv" => data.starts_with(b"OggS"),
        "flac" => data.starts_with(b"fLaC"),
        "wav" => data.starts_with(b"RIFF"),
        "webm" => data.starts_with(b"\x1a\x45\xdf\xa3"),
        "woff" => data.starts_with(b"wOFF"),
        "woff2" => data.starts_with(b"wOF2"),
        "ttf" => data.starts_with(b"\x00\x01\x00\x00"),
        "otf" => data.starts_with(b"OTTO"),
        "mp4" | "mov" | "m4a" | "avif" => data.len() >= 8 && &data[4..8] == b"ftyp",
        // SVG (text/XML), AAC (variable sync word), TAR (no standard magic),
        // EOT (complex header) — skip validation for these
        _ => return Ok(()),
    };

    if !valid {
        return Err(ApiError::bad_request(format!(
            "File '{}' content does not match its .{} extension",
            filename, ext
        )));
    }

    Ok(())
}

/// Sanitize a media filename: strip path components, reject dangerous patterns,
/// enforce length limit.
pub fn sanitize_filename(filename: &str) -> Result<String, ApiError> {
    // Take only the basename (strip any directory components)
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);

    if name.is_empty() {
        return Err(ApiError::bad_request("Filename must not be empty"));
    }

    // Reject path traversal and null bytes
    if name.contains("..") || name.contains('\0') {
        return Err(ApiError::bad_request(format!(
            "Filename '{}' contains invalid characters",
            name
        )));
    }

    // Reject dot-prefixed files (hidden files)
    if name.starts_with('.') {
        return Err(ApiError::bad_request(format!(
            "Filename '{}' must not start with a dot",
            name
        )));
    }

    // Reject control characters
    if name.chars().any(|c| c.is_control()) {
        return Err(ApiError::bad_request(format!(
            "Filename '{}' contains control characters",
            name
        )));
    }

    if name.len() > MAX_FILE_NAME_LEN {
        return Err(ApiError::bad_request(NAME_TOO_LONG));
    }

    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Extension validation ---

    #[test]
    fn allowed_extensions_accepted() {
        let allowed = &[
            "photo.jpg",
            "photo.jpeg",
            "photo.png",
            "photo.gif",
            "photo.webp",
            "icon.svg",
            "icon.ico",
            "photo.avif",
            "doc.pdf",
            "song.mp3",
            "song.ogg",
            "song.wav",
            "video.mp4",
            "video.webm",
            "font.woff2",
            "font.ttf",
            "archive.zip",
            "archive.tar",
            "archive.gz",
        ];
        for name in allowed {
            assert!(has_allowed_extension(name), "'{}' should be allowed", name);
        }
    }

    #[test]
    fn disallowed_extensions_rejected() {
        let disallowed = &[
            "script.exe",
            "script.sh",
            "script.bat",
            "script.cmd",
            "script.js",
            "script.py",
            "page.html",
            "style.css",
            "config.toml",
            "data.json",
            "readme.md",
            "file.dll",
            "program.msi",
            "script.ps1",
            "binary.so",
        ];
        for name in disallowed {
            assert!(
                !has_allowed_extension(name),
                "'{}' should be rejected",
                name
            );
        }
    }

    #[test]
    fn case_insensitive_extension() {
        assert!(has_allowed_extension("PHOTO.JPG"));
        assert!(has_allowed_extension("Photo.Png"));
        assert!(has_allowed_extension("VIDEO.MP4"));
        assert!(!has_allowed_extension("SCRIPT.EXE"));
    }

    #[test]
    fn no_extension_rejected() {
        assert!(!has_allowed_extension("noextension"));
        assert!(!has_allowed_extension(""));
        assert!(!has_allowed_extension("."));
    }

    // --- Magic byte validation ---

    #[test]
    fn valid_png_magic_bytes() {
        let data = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
        assert!(validate_magic_bytes(data, "test.png").is_ok());
    }

    #[test]
    fn invalid_png_magic_bytes() {
        let data = b"MZ\x90\x00"; // PE executable header
        assert!(validate_magic_bytes(data, "fake.png").is_err());
    }

    #[test]
    fn valid_jpeg_magic_bytes() {
        let data = b"\xff\xd8\xff\xe0\x00\x10JFIF";
        assert!(validate_magic_bytes(data, "photo.jpg").is_ok());
    }

    #[test]
    fn exe_disguised_as_jpeg() {
        let data = b"MZ\x90\x00\x03\x00\x00\x00"; // PE header
        assert!(validate_magic_bytes(data, "totally-not-malware.jpg").is_err());
    }

    #[test]
    fn valid_gif_magic_bytes() {
        let data = b"GIF89a\x01\x00\x01\x00";
        assert!(validate_magic_bytes(data, "anim.gif").is_ok());
    }

    #[test]
    fn valid_pdf_magic_bytes() {
        let data = b"%PDF-1.4\n";
        assert!(validate_magic_bytes(data, "doc.pdf").is_ok());
    }

    #[test]
    fn empty_file_rejected() {
        let data: &[u8] = b"";
        let result = validate_magic_bytes(data, "empty.png");
        assert!(result.is_err());
    }

    #[test]
    fn svg_skips_magic_validation() {
        let data = b"<svg xmlns='http://www.w3.org/2000/svg'></svg>";
        assert!(validate_magic_bytes(data, "icon.svg").is_ok());

        let data = b"definitely not svg";
        assert!(validate_magic_bytes(data, "icon.svg").is_ok());
    }

    #[test]
    fn valid_mp4_ftyp() {
        let data = b"\x00\x00\x00\x1cftypisom\x00\x00\x02\x00";
        assert!(validate_magic_bytes(data, "video.mp4").is_ok());
    }

    #[test]
    fn mp4_wrong_magic() {
        let data = b"\x00\x00\x00\x1cXXXXisom";
        assert!(validate_magic_bytes(data, "video.mp4").is_err());
    }

    // --- Filename sanitization ---

    #[test]
    fn sanitize_strips_path_components() {
        assert_eq!(sanitize_filename("../../etc/passwd").unwrap(), "passwd");
        assert_eq!(sanitize_filename("photo.jpg").unwrap(), "photo.jpg");
    }

    #[test]
    fn sanitize_strips_directory_prefix() {
        assert_eq!(
            sanitize_filename("C:\\Users\\admin\\photo.jpg").unwrap(),
            "photo.jpg"
        );
        assert_eq!(
            sanitize_filename("/tmp/uploads/photo.jpg").unwrap(),
            "photo.jpg"
        );
    }

    #[test]
    fn sanitize_rejects_empty() {
        assert!(sanitize_filename("").is_err());
    }

    #[test]
    fn sanitize_rejects_dot_prefix() {
        assert!(sanitize_filename(".htaccess").is_err());
        assert!(sanitize_filename(".env").is_err());
    }

    #[test]
    fn sanitize_rejects_null_bytes() {
        assert!(sanitize_filename("file\0.jpg").is_err());
    }

    #[test]
    fn sanitize_rejects_control_chars() {
        assert!(sanitize_filename("file\x01.jpg").is_err());
    }

    #[test]
    fn sanitize_rejects_long_names() {
        let long = "a".repeat(256) + ".jpg";
        assert!(sanitize_filename(&long).is_err());
    }

    #[test]
    fn a_new_name_leaves_room_for_the_names_of_its_versions() {
        let named = |bytes: usize| format!("news/{}.mp4", "w".repeat(bytes - ".mp4".len()));
        let longest = named(MAX_NEW_NAME_LEN);
        assert!(require_storable_name(&longest).is_ok());
        let numbered = longest.replace(".mp4", "-100.mp4");
        let video = sakka_content::video_paths::video_variant_path(&numbered, "av1");
        let images = sakka_media::variants::image_variant_paths(&numbered);
        let thumbnail = sakka_media::variants::thumbnail_path(&numbered);
        for version in images.all().into_iter().chain([&*video, &*thumbnail]) {
            let name = version.rsplit('/').next().unwrap();
            assert!(name.len() <= MAX_FILE_NAME_LEN, "{name}");
        }
        let ApiError(status, text) =
            require_storable_name(&named(MAX_NEW_NAME_LEN + 1)).unwrap_err();
        assert_eq!((status.as_u16(), text.as_str()), (400, NAME_TOO_LONG));
    }

    #[test]
    fn versions_have_a_known_shape_and_nested_names_do_not() {
        for name in ["a.png", "news/a.png", ".variants/a.png.webp"] {
            assert!(require_known_shape(name).is_ok(), "{name}");
        }
        assert!(require_known_shape("news/.variants/a.png.webp").is_ok());
        for name in ["news/one/a.png", ".hidden.png", "a\\b.png", "../a.png"] {
            assert!(require_known_shape(name).is_err(), "{name}");
        }
    }

    #[test]
    fn sanitize_accepts_normal_names() {
        assert_eq!(
            sanitize_filename("my-photo_2024.jpg").unwrap(),
            "my-photo_2024.jpg"
        );
        assert_eq!(sanitize_filename("日本語.png").unwrap(), "日本語.png");
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn sanitize_filename_never_panics(s in "\\PC*") {
                let _ = sanitize_filename(&s);
            }

            #[test]
            fn sanitize_strips_directories(dir in "[a-z]{1,10}", file in "[a-z]{1,10}\\.[a-z]{2,4}") {
                let input = format!("{}/{}", dir, file);
                let result = sanitize_filename(&input).unwrap();
                prop_assert!(!result.contains('/'), "slash in output: {}", result);
                prop_assert_eq!(result, file);
            }

            #[test]
            fn sanitize_output_no_longer_than_input(s in "\\PC{1,300}") {
                if let Ok(result) = sanitize_filename(&s) {
                    prop_assert!(result.len() <= s.len());
                }
            }

            #[test]
            fn sanitize_rejects_control_chars(prefix in "[a-z]{1,5}", ctrl in "[\\x00-\\x1f]", suffix in "[a-z]{1,5}") {
                let input = format!("{}{}{}.txt", prefix, ctrl, suffix);
                prop_assert!(sanitize_filename(&input).is_err());
            }

            #[test]
            fn sanitize_rejects_dot_prefix(name in "\\.[a-z]{1,10}") {
                prop_assert!(sanitize_filename(&name).is_err());
            }

            #[test]
            fn sanitize_valid_names_accepted(name in "[a-zA-Z0-9_-]{1,50}\\.[a-z]{2,4}") {
                prop_assert!(sanitize_filename(&name).is_ok());
            }

            // ── File validation proptests ────────────────────────

            #[test]
            fn has_allowed_extension_never_panics(s in "\\PC*") {
                let _ = has_allowed_extension(&s);
            }

            #[test]
            fn has_allowed_extension_case_insensitive(
                name in "[a-zA-Z]{1,10}",
                ext in "(jpg|png|gif|pdf|mp4|woff2)",
            ) {
                let lower = format!("{}.{}", name, ext);
                let upper = format!("{}.{}", name, ext.to_uppercase());
                prop_assert_eq!(
                    has_allowed_extension(&lower),
                    has_allowed_extension(&upper),
                    "extension check must be case-insensitive"
                );
            }

            #[test]
            fn validate_magic_bytes_never_panics(data in proptest::collection::vec(proptest::num::u8::ANY, 0..100)) {
                let _ = validate_magic_bytes(&data, "test.bin");
            }

            #[test]
            fn validate_magic_bytes_rejects_short(data in proptest::collection::vec(proptest::num::u8::ANY, 0..4)) {
                prop_assert!(validate_magic_bytes(&data, "test.png").is_err());
            }
        }
    }
}
