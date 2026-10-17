use super::super::ApiError;

/// Maximum upload size per file: 50 MB
pub const MAX_FILE_SIZE: usize = 50 * 1024 * 1024;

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

/// Reject SVG files that contain potentially dangerous content (XSS vectors).
/// Rather than trying to sanitize (which is error-prone with XML), we reject
/// uploads that contain any scripting constructs.
pub fn validate_svg_safe(data: &[u8], filename: &str) -> Result<(), ApiError> {
    let content = std::str::from_utf8(data).map_err(|_| {
        ApiError::bad_request(format!("SVG file '{}' contains invalid UTF-8", filename))
    })?;

    let lower = content.to_lowercase();

    // Reject <script> elements
    if lower.contains("<script") {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains <script> elements which are not allowed",
            filename
        )));
    }

    // Reject event handler attributes (on*)
    for attr in &[
        "onload",
        "onerror",
        "onclick",
        "onmouseover",
        "onmouseout",
        "onmouseenter",
        "onmouseleave",
        "onmousedown",
        "onmouseup",
        "onfocus",
        "onblur",
        "onresize",
        "onscroll",
        "onsubmit",
        "onkeydown",
        "onkeyup",
        "onkeypress",
        "onchange",
        "oninput",
        "onanimationend",
        "onanimationstart",
        "ontouchstart",
        "ontouchend",
    ] {
        if lower.contains(&format!("{}=", attr)) || lower.contains(&format!("{} =", attr)) {
            return Err(ApiError::bad_request(format!(
                "SVG file '{}' contains '{}' event handler which is not allowed",
                filename, attr
            )));
        }
    }

    // Reject <foreignObject> — can embed arbitrary HTML
    if lower.contains("<foreignobject") {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains <foreignObject> elements which are not allowed",
            filename
        )));
    }

    // Reject javascript: URLs in href/xlink:href attributes
    if lower.contains("javascript:") {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains javascript: URLs which are not allowed",
            filename
        )));
    }

    // Reject XML character references — prevents entity-encoded bypasses
    // of all the above checks (e.g. &#x69; to smuggle "script" past the
    // <script> check).
    if lower.contains("&#") {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains XML character references which are not allowed",
            filename
        )));
    }

    // Reject CDATA sections — can hide arbitrary content from text checks
    if lower.contains("<![cdata[") {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains CDATA sections which are not allowed",
            filename
        )));
    }

    // Reject dangerous SVG animation/embedding elements
    for tag in &["<animate", "<set ", "<set>", "<embed", "<object", "<iframe"] {
        if lower.contains(tag) {
            return Err(ApiError::bad_request(format!(
                "SVG file '{}' contains '{}' element which is not allowed",
                filename,
                tag.trim()
            )));
        }
    }

    // Reject data: URLs except safe raster image types. Note:
    // data:image/svg+xml is NOT safe (recursive SVG can carry scripts).
    if lower.contains("data:") {
        let safe_data = [
            "data:image/png",
            "data:image/jpeg",
            "data:image/gif",
            "data:image/webp",
        ];
        if !safe_data.iter().any(|s| lower.contains(s)) {
            return Err(ApiError::bad_request(format!(
                "SVG file '{}' contains data: URLs which are not allowed \
                 (only PNG/JPEG/GIF/WebP data URIs permitted)",
                filename
            )));
        }
    }

    // Reject <use> with external references (data exfiltration)
    if lower.contains("<use") && (lower.contains("href=\"http") || lower.contains("href='http")) {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains <use> with external references which are not allowed",
            filename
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

    // Enforce maximum length (255 bytes)
    if name.len() > 255 {
        return Err(ApiError::bad_request(
            "Filename exceeds 255 character limit",
        ));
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

    // --- SVG safety validation ---

    #[test]
    fn svg_clean_accepted() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><rect fill='red'/></svg>";
        assert!(validate_svg_safe(svg, "icon.svg").is_ok());
    }

    #[test]
    fn svg_script_rejected() {
        let svg = b"<svg><script>alert('xss')</script></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_onload_rejected() {
        let svg = b"<svg onload=\"alert('xss')\"></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_onerror_rejected() {
        let svg = b"<svg><image onerror=\"alert(1)\"/></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_foreignobject_rejected() {
        let svg = b"<svg><foreignObject><body>html here</body></foreignObject></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_javascript_url_rejected() {
        let svg = b"<svg><a href=\"javascript:alert(1)\"><rect/></a></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_external_use_rejected() {
        let svg = b"<svg><use href=\"https://evil.com/payload.svg#icon\"/></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_invalid_utf8_rejected() {
        let svg = b"\xff\xfe<svg></svg>";
        assert!(validate_svg_safe(svg, "bad.svg").is_err());
    }

    // --- M9 regression: SVG XSS bypass vectors ---

    #[test]
    fn svg_entity_encoded_script_rejected() {
        // &#x69; decodes to 'i', forming "script" — bypasses plain <script check
        let svg = b"<svg><scr&#x69;pt>alert(1)</scr&#x69;pt></svg>";
        assert!(validate_svg_safe(svg, "entity.svg").is_err());
    }

    #[test]
    fn svg_decimal_entity_rejected() {
        // &#105; is decimal for 'i'
        let svg = b"<svg><scr&#105;pt>alert(1)</scr&#105;pt></svg>";
        assert!(validate_svg_safe(svg, "entity.svg").is_err());
    }

    #[test]
    fn svg_cdata_section_rejected() {
        let svg = b"<svg><![CDATA[<script>alert(1)</script>]]></svg>";
        assert!(validate_svg_safe(svg, "cdata.svg").is_err());
    }

    #[test]
    fn svg_animate_element_rejected() {
        let svg = b"<svg><animate attributeName=\"onmouseover\" to=\"alert(1)\"/></svg>";
        assert!(validate_svg_safe(svg, "animate.svg").is_err());
    }

    #[test]
    fn svg_set_element_rejected() {
        let svg = b"<svg><set attributeName=\"onclick\" to=\"alert(1)\"/></svg>";
        assert!(validate_svg_safe(svg, "set.svg").is_err());
    }

    #[test]
    fn svg_embed_element_rejected() {
        let svg = b"<svg><embed src=\"evil.html\"/></svg>";
        assert!(validate_svg_safe(svg, "embed.svg").is_err());
    }

    #[test]
    fn svg_object_element_rejected() {
        let svg = b"<svg><object data=\"evil.html\"/></svg>";
        assert!(validate_svg_safe(svg, "object.svg").is_err());
    }

    #[test]
    fn svg_iframe_element_rejected() {
        let svg = b"<svg><iframe src=\"evil.html\"/></svg>";
        assert!(validate_svg_safe(svg, "iframe.svg").is_err());
    }

    #[test]
    fn svg_data_text_html_rejected() {
        let svg = b"<svg><a href=\"data:text/html,<script>alert(1)</script>\">click</a></svg>";
        assert!(validate_svg_safe(svg, "data.svg").is_err());
    }

    #[test]
    fn svg_data_application_rejected() {
        let svg = b"<svg><a href=\"data:application/javascript,alert(1)\">click</a></svg>";
        assert!(validate_svg_safe(svg, "data.svg").is_err());
    }

    #[test]
    fn svg_data_image_svg_rejected() {
        // Recursive SVG data URI can carry scripts
        let svg = b"<svg><image href=\"data:image/svg+xml,<svg onload='alert(1)'/>\"/></svg>";
        assert!(validate_svg_safe(svg, "recursive.svg").is_err());
    }

    #[test]
    fn svg_safe_data_image_png_accepted() {
        let svg = b"<svg><image href=\"data:image/png;base64,iVBOR\"/></svg>";
        assert!(validate_svg_safe(svg, "safe.svg").is_ok());
    }

    #[test]
    fn svg_safe_data_image_jpeg_accepted() {
        let svg = b"<svg><image href=\"data:image/jpeg;base64,/9j/4A\"/></svg>";
        assert!(validate_svg_safe(svg, "safe.svg").is_ok());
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

            #[test]
            fn validate_svg_safe_never_panics(s in "\\PC{0,500}") {
                let _ = validate_svg_safe(s.as_bytes(), "test.svg");
            }

            #[test]
            fn validate_svg_safe_rejects_script_tag(
                prefix in "[a-zA-Z <]{0,30}",
                suffix in "[a-zA-Z >]{0,30}",
            ) {
                let svg = format!("{}<script>{}", prefix, suffix);
                prop_assert!(validate_svg_safe(svg.as_bytes(), "test.svg").is_err(),
                    "SVG with <script> must be rejected");
            }

            #[test]
            fn validate_svg_safe_rejects_event_handlers(
                handler in "(onclick|onload|onerror|onmouseover|onfocus)",
                value in "[a-zA-Z()]{1,20}",
            ) {
                let svg = format!(r#"<svg {}="{}">{}</svg>"#, handler, value, "");
                prop_assert!(validate_svg_safe(svg.as_bytes(), "test.svg").is_err(),
                    "SVG with {} must be rejected", handler);
            }
        }
    }
}
