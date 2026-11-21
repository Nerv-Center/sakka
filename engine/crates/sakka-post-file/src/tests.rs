use crate::document_file;

const FRONT_MATTER: &str = "---\ntitle = \"Harbour notes\"\ndate = \"2026-11-01\"\n# Keep this\ncustom = \"untouched\"\n---";

/// A post opened from a file whose front matter has a comment and a key the editor does not know.
fn draft(summary: &str, visibility: &str) -> String {
    serde_json::json!({
        "frontmatter": { "raw": FRONT_MATTER, "bodySeparator": "\n" },
        "metadata": {
            "title": "Harbour notes", "tags": [], "summary": summary, "byline": "", "draft": false,
            "date": "2026-11-01", "publishAt": null, "visibility": visibility, "sticky": false,
            "parentCategory": null, "parentSlug": null, "license": null, "cover": null
        },
        "body": "Opened from the file.",
        "tableSources": []
    })
    .to_string()
}

#[test]
fn a_changed_setting_is_patched_in_and_the_comment_and_unknown_key_are_kept() {
    assert_eq!(
        document_file(&draft("Cod first, then herring.", "public")),
        Ok("---\nsummary = \"Cod first, then herring.\"\ntitle = \"Harbour notes\"\ndate = \"2026-11-01\"\n# Keep this\ncustom = \"untouched\"\n---\nOpened from the file.".to_owned())
    );
}

#[test]
fn an_unchanged_draft_is_the_file_it_was_opened_from() {
    assert_eq!(
        document_file(&draft("", "public")),
        Ok(format!("{FRONT_MATTER}\nOpened from the file."))
    );
}

#[test]
fn json_that_is_not_a_draft_is_refused() {
    assert!(document_file("not json").is_err());
    assert!(document_file("{\"body\": \"Text\"}").is_err());
}

#[test]
fn a_draft_the_server_refuses_is_refused_with_its_reason() {
    assert_eq!(
        document_file(&draft("", "everyone")),
        Err("Invalid post visibility".to_owned())
    );
}
