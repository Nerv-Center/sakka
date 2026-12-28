use super::*;
use crate::content::table_sources::{BindingResolution, TableBindingV1, TableSnapshotV1};
use sha2::{Digest, Sha256};
fn raw() -> String {
    "---\r\n# keep\r\ntitle = 'Old' # title comment\r\ndate = \"2026-10-27\"\r\nrefs = ['a']\r\ncustom.z = 'z'\r\nsummary = 'Summary'\r\ncustom.a = 'a'\r\n[custom.deep]\r\nvalue = 'unknown' # exact\r\n---\r\n\nBody 😀\r\nnext\rlast\n".into()
}
fn binding(csv: &str) -> TableBindingV1 {
    TableBindingV1 {
        version: 1,
        id: "12345678-1234-4abc-8abc-123456789abc".into(),
        connection_id: "23456789-1234-4abc-8abc-123456789abc".into(),
        connection_revision: "1".into(),
        resolution: BindingResolution::Linked,
        snapshot: TableSnapshotV1 {
            id: "34567890-1234-4abc-8abc-123456789abc".into(),
            csv_utf8: csv.into(),
            sha256: Sha256::digest(csv.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            fetched_at: "2026-10-27T12:00:00Z".into(),
        },
    }
}
#[test]
fn source_envelope_noop_keeps_entire_envelope() {
    let original = raw();
    let e = SourceEnvelope::parse(original.clone()).unwrap();
    let d = e.draft();
    assert_eq!(
        d.frontmatter.raw.clone() + &d.frontmatter.body_separator + &d.body,
        original
    );
    assert_eq!(d.frontmatter.body_separator, "\r\n");
    assert_eq!(e.apply(&d).unwrap().raw().as_bytes(), original.as_bytes());
}
#[test]
fn source_envelope_body_edit_keeps_unknown_toml() {
    let e = SourceEnvelope::parse(raw()).unwrap();
    let mut d = e.draft();
    d.body.push_str("!\r\n");
    let applied = e.apply(&d).unwrap();
    assert_eq!(applied.raw(), raw() + "!\r\n");
    assert_eq!(applied.draft().frontmatter, d.frontmatter);
}
#[test]
fn source_envelope_metadata_changes_only_named_values() {
    let e = SourceEnvelope::parse(raw()).unwrap();
    let mut d = e.draft();
    d.metadata.title = "New\"title".into();
    d.metadata.summary = "Changed".into();
    let applied = e.apply(&d).unwrap();
    let expected = raw()
        .replace("'Old'", "'New\"title'")
        .replace("'Summary'", "\"Changed\"");
    let alt = raw()
        .replace("'Old'", "'New\"title'")
        .replace("'Summary'", "'Changed'");
    assert!(
        applied.raw() == expected || applied.raw() == alt,
        "{}",
        applied.raw()
    );
}
#[test]
fn source_envelope_add_remove_known_keys_keeps_custom_tables() {
    let e = SourceEnvelope::parse(raw()).unwrap();
    let mut d = e.draft();
    d.metadata.publish_at = Some("2026-10-28T12:00:00Z".into());
    let updated = e.apply(&d).unwrap();
    assert_eq!(updated.draft().metadata, d.metadata);
    assert!(
        updated
            .raw()
            .contains("custom.z = 'z'\r\nsummary = 'Summary'\r\ncustom.a = 'a'")
    );
    assert!(
        updated
            .raw()
            .contains("[custom.deep]\r\nvalue = 'unknown' # exact\r\n")
    );
    let mut d = updated.draft();
    d.metadata.publish_at = None;
    assert_eq!(updated.apply(&d).unwrap().draft().metadata.publish_at, None);
}

#[test]
fn clearing_an_optional_field_removes_its_line() {
    for ending in ["\n", "\r\n"] {
        let original = format!(
            "---{ending}title = 'Kept' # title{ending}date = '2026-11-13'{ending}---{ending}Body\n"
        );
        let envelope = SourceEnvelope::parse(original.clone()).unwrap();
        let mut document = envelope.draft();
        document.metadata.publish_at = Some("2099-01-01T00:00:00Z".into());
        let scheduled = envelope.apply(&document).unwrap();
        assert!(scheduled.raw().contains("publish_at"));
        let mut document = scheduled.draft();
        document.metadata.publish_at = None;
        assert_eq!(scheduled.apply(&document).unwrap().raw(), original);
    }
}

#[test]
fn without_root_keys_removes_whole_lines() {
    for ending in ["\n", "\r\n"] {
        let raw = format!(
            "---{ending}# keep{ending}title = 'Kept'{ending}date = '2026-11-13'{ending}  draft = true # note{ending}publish_at = '2099-01-01T00:00:00Z' # time{ending}[custom]{ending}draft = true{ending}---{ending}Body\n"
        );
        let expected = format!(
            "---{ending}# keep{ending}title = 'Kept'{ending}date = '2026-11-13'{ending}[custom]{ending}draft = true{ending}---{ending}Body\n"
        );
        let envelope = SourceEnvelope::parse(raw).unwrap();
        let removed = envelope
            .without_root_keys(&["draft", "publish_at", "draft"])
            .unwrap();
        assert_eq!(removed.raw(), expected);
        assert!(!removed.metadata().draft);
        assert!(removed.metadata().publish_at.is_none());
        assert_eq!(
            removed
                .without_root_keys(&["draft", "publish_at"])
                .unwrap()
                .raw(),
            expected
        );
    }
}

#[test]
fn root_key_line_includes_a_final_comment_without_a_line_ending() {
    let raw = "title = 'Kept'\n  draft = true # final comment";
    let parsed = toml_edit::Document::parse(raw).unwrap();
    let (key, item) = parsed.get_key_value("draft").unwrap();
    let range = root_key_line(raw, key, item.as_value().unwrap()).unwrap();
    assert_eq!(&raw[range], "  draft = true # final comment");
}
#[test]
fn source_envelope_expected_header_base_is_required() {
    let e = SourceEnvelope::parse(raw()).unwrap();
    for separator in [false, true] {
        let mut d = e.draft();
        if separator {
            d.frontmatter.body_separator.push('\n');
        } else {
            d.frontmatter.raw.push_str("# injected");
        }
        assert!(e.apply(&d).is_err());
        assert_eq!(e.raw(), raw());
    }
}
#[test]
fn source_envelope_invalid_legacy_and_limits_do_not_mutate() {
    for invalid in [
        "No header",
        "---\ntitle = [\n---\nBody",
        "---\ntitle = 'x'\n---\nBody",
    ] {
        assert!(SourceEnvelope::parse(invalid.into()).is_err());
    }
    let e = SourceEnvelope::parse(raw()).unwrap();
    let mut d = e.draft();
    d.body = "x".repeat(4 * 1024 * 1024 + 1);
    assert!(matches!(e.apply(&d), Err(SourceError::Limit)));
    assert_eq!(e.raw(), raw());
    assert!(matches!(
        SourceEnvelope::parse("x".repeat(8 * 1024 * 1024 + 1)),
        Err(SourceError::Limit)
    ));
}
#[test]
fn source_envelope_delimiter_in_multiline_string_and_no_trailing_newline() {
    for raw in [
        "---\ntitle = 'x'\ndate = '2026-10-27'\n---",
        "---\ntitle = 'x'\ndate = '2026-10-27'\ncustom = '''\n---\ninside\n'''\n---\nBody",
    ] {
        let e = SourceEnvelope::parse(raw.into()).unwrap();
        assert_eq!(e.apply(&e.draft()).unwrap().raw(), raw);
    }
}
#[test]
fn source_envelope_wire_contract() {
    let e = SourceEnvelope::parse(raw()).unwrap();
    let value = serde_json::to_value(e.draft()).unwrap();
    assert_eq!(value["metadata"]["publishAt"], serde_json::Value::Null);
    assert!(value["metadata"]["summary"].is_string());
    assert_eq!(value["frontmatter"]["bodySeparator"], "\r\n");
    assert_eq!(value["tableSources"], serde_json::json!([]));
}
#[test]
fn source_envelope_scaffold_noop_corpus() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/content");
    let mut stack = vec![root];
    let mut seen = 0;
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            stack.extend(
                std::fs::read_dir(path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
        } else if path.extension().is_some_and(|ext| ext == "typ") {
            let raw = std::fs::read_to_string(path).unwrap();
            if crate::content::frontmatter::parse_frontmatter(&raw).is_ok() {
                let e = SourceEnvelope::parse(raw.clone()).unwrap();
                assert_eq!(e.apply(&e.draft()).unwrap().raw(), raw);
                seen += 1;
            }
        }
    }
    assert!(seen > 0);
}

#[test]
fn source_envelope_synthetic_noop_corpus() {
    let cases = [
        (
            "commented CRLF without final newline",
            concat!(
                "---\r\n",
                "title = 'Café'\r\n",
                "date = '2026-03-04'\r\n",
                "# Palette\r\n",
                "[custom]\r\n",
                "ink = '青' # swatch\r\n",
                "---",
            ),
            "\r\n",
            "一行目\r\n終わり",
        ),
        (
            "BOM and padded delimiters",
            "\u{feff}--- \t\ndate = '2026-03-05'\ntitle = 'Map'\n---\t",
            "\n",
            "A  \n---\nB\n",
        ),
        (
            "multiline tags and empty body",
            concat!(
                "---\n",
                "title = 'Sky'\n",
                "date = '2026-03-06'\n",
                "tags = [\n",
                "  'red', # first\n",
                "  'blue',\n",
                "]\n",
                "---",
            ),
            "\n",
            "",
        ),
    ];

    for (name, header, separator, body) in cases {
        let raw = format!("{header}{separator}{body}");
        let envelope =
            SourceEnvelope::parse(raw.clone()).unwrap_or_else(|err| panic!("{name}: {err:?}"));
        let draft = envelope.draft();

        assert_eq!(draft.frontmatter.raw, header, "{name}");
        assert_eq!(draft.frontmatter.body_separator, separator, "{name}");
        assert_eq!(draft.body, body, "{name}");

        let saved = envelope
            .apply(&draft)
            .unwrap_or_else(|err| panic!("{name}: {err:?}"));
        assert_eq!(saved.raw().as_bytes(), raw.as_bytes(), "{name}");
    }
}

#[test]
fn source_envelope_leading_body_separators_remain_body_bytes() {
    for separator in ["\n", "\r", "\r\n"] {
        let raw = format!("---\ntitle = 'x'\ndate = '2026-10-27'\n---{separator}Body");
        let envelope = SourceEnvelope::parse(raw).unwrap();
        for leading in ["\n", "\r", "\r\n"] {
            let mut draft = envelope.draft();
            draft.body = format!("{leading}Body");
            let saved = envelope.apply(&draft).unwrap();
            assert_eq!(saved.draft().body, draft.body);
            assert_eq!(
                SourceEnvelope::parse(saved.raw().into())
                    .unwrap()
                    .draft()
                    .body,
                draft.body
            );
        }
    }
}
#[test]
fn source_envelope_first_body_after_closing_at_eof_adds_one_separator() {
    for ending in ["\n", "\r\n"] {
        let raw = format!("---{ending}title = 'x'{ending}date = '2026-10-27'{ending}---");
        let envelope = SourceEnvelope::parse(raw.clone()).unwrap();
        assert_eq!(envelope.apply(&envelope.draft()).unwrap().raw(), raw);
        for body in ["Body", "\nBody", "\rBody", "\r\nBody"] {
            let mut draft = envelope.draft();
            draft.body = body.into();
            let saved = envelope.apply(&draft).unwrap();
            assert_eq!(saved.draft().body, body);
            assert_eq!(saved.draft().frontmatter.body_separator, ending);
            assert_eq!(saved.raw(), format!("{raw}{ending}{body}"));
        }
    }
}
#[test]
fn source_envelope_tables_array_and_legacy_parent_alias_keep_unrelated_bytes() {
    let mut original = raw().replace(
        "refs = ['a']",
        "refs = ['a']\r\nparent = 'old' # keep parent comment",
    );
    #[derive(Serialize)]
    struct Stored {
        table_sources: Vec<TableBindingV1>,
    }
    original = original.replace(
        "[custom.deep]",
        &(toml::to_string(&Stored {
            table_sources: vec![binding("a\n")],
        })
        .unwrap()
            + "[custom.deep]"),
    );
    let envelope = SourceEnvelope::parse(original.clone()).unwrap();
    assert_eq!(envelope.apply(&envelope.draft()).unwrap().raw(), original);
    let mut draft = envelope.draft();
    draft.metadata.parent_slug = None;
    draft.table_sources[0] = binding("new\n");
    let updated = envelope.apply(&draft).unwrap();
    assert!(!updated.raw().contains("# keep parent comment"));
    assert!(updated.raw().contains("refs = ['a']\r\ncustom.z = 'z'"));
    assert!(
        updated
            .raw()
            .contains("[custom.deep]\r\nvalue = 'unknown' # exact\r\n")
    );
    assert_eq!(updated.draft().metadata.parent_slug, None);
    assert_eq!(updated.draft().table_sources, draft.table_sources);
}

#[test]
fn source_envelope_disjoint_table_source_sections_preserve_interleaved_tables() {
    #[derive(Serialize)]
    struct Stored {
        table_sources: Vec<TableBindingV1>,
    }
    let first = binding("a\n");
    let mut second = binding("b\n");
    second.id = "00000000-0000-0000-0000-000000000000".into();
    let first = toml::to_string(&Stored {
        table_sources: vec![first],
    })
    .unwrap();
    let second = toml::to_string(&Stored {
        table_sources: vec![second],
    })
    .unwrap();
    let unrelated = "# unrelated table\n[interleaved]\nexact = 'keep' # keep comment\n";
    let raw = format!("---\ntitle = 'x'\ndate = '2026-10-27'\n{first}{unrelated}{second}---\nBody");
    let envelope = SourceEnvelope::parse(raw).unwrap();
    let mut draft = envelope.draft();
    draft.table_sources[0] = binding("new\n");
    let saved = envelope.apply(&draft).unwrap();
    assert!(saved.raw().contains(unrelated));
    assert_eq!(saved.draft().table_sources, draft.table_sources);
}
#[test]
fn source_envelope_exact_body_and_envelope_limits_are_accepted() {
    let body = "x".repeat(4 * 1024 * 1024);
    let prefix = "---\ntitle = 'x'\ndate = '2026-10-27'\n#";
    let suffix = "\n---\n";
    let fill = 8 * 1024 * 1024 - prefix.len() - suffix.len() - body.len();
    let raw = format!("{prefix}{}{suffix}{body}", "x".repeat(fill));
    assert_eq!(raw.len(), 8 * 1024 * 1024);
    assert!(SourceEnvelope::parse(raw).is_ok());
}

#[test]
fn source_envelope_body_undo_uses_acknowledged_separator_base() {
    for separator in ["\n", "\r", "\r\n"] {
        let raw = format!("---\ntitle = 'x'\ndate = '2026-10-27'\n---{separator}Before");
        let original = SourceEnvelope::parse(raw).unwrap();
        let mut changed = original.draft();
        changed.body = "\nBefore".into();
        let saved = original.apply(&changed).unwrap();
        assert_eq!(saved.apply(&saved.draft()).unwrap().raw(), saved.raw());
        let mut undone = saved.draft();
        undone.body = original.draft().body;
        let undone = saved.apply(&undone).unwrap();
        assert_eq!(undone.draft().body, "Before");
        assert_eq!(
            undone.draft().frontmatter.raw,
            original.draft().frontmatter.raw
        );
        assert_eq!(
            SourceEnvelope::parse(undone.raw().into())
                .unwrap()
                .draft()
                .body,
            "Before"
        );
    }
}

#[test]
fn source_envelope_transient_draft_preserves_header_and_initializes_only_blank_base() {
    let raw = "---\r\ntitle = \"Original\" # keep\r\ndate = \"2026-10-27\"\r\ncustom = 17\n---\r\n\nBody\r\n";
    let envelope = SourceEnvelope::parse(raw.into()).unwrap();
    assert_eq!(
        SourceEnvelope::from_draft(&envelope.draft()).unwrap().raw(),
        raw
    );
    let mut new = envelope.draft();
    new.frontmatter.raw.clear();
    new.frontmatter.body_separator.clear();
    new.metadata.title = "New".into();
    new.body = "New body\r\n".into();
    let initialized = SourceEnvelope::from_draft(&new).unwrap();
    assert_eq!(initialized.draft().metadata, new.metadata);
    assert_eq!(initialized.draft().body, new.body);
    assert!(!initialized.draft().frontmatter.raw.contains("custom"));
}

#[test]
fn source_envelope_refuses_a_new_publication_time_that_is_not_a_time() {
    let e = SourceEnvelope::parse(raw()).unwrap();
    for refused in ["2000-01-01", "2000-01-01T00:00:00", "soon", " "] {
        let mut d = e.draft();
        d.metadata.publish_at = Some(refused.into());
        assert!(
            matches!(SourceEnvelope::from_draft(&d), Err(SourceError::Invalid(_))),
            "{refused:?}"
        );
    }
    for accepted in ["2030-01-01T09:00:00Z", "2030-01-01 09:00:00.5+09:00", ""] {
        let mut d = e.draft();
        d.metadata.publish_at = Some(accepted.into());
        assert!(SourceEnvelope::from_draft(&d).is_ok(), "{accepted:?}");
    }
    // A stored value that is not a time stays editable around it.
    let stored = SourceEnvelope::parse(raw().replacen(
        "title = 'Old'",
        "publish_at = 'soon'\r\ntitle = 'Old'",
        1,
    ))
    .unwrap();
    let mut d = stored.draft();
    assert_eq!(d.metadata.publish_at.as_deref(), Some("soon"));
    d.metadata.title = "New".into();
    assert!(SourceEnvelope::from_draft(&d).is_ok());
}
