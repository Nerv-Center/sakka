use super::*;
use sha2::{Digest, Sha256};
pub(crate) fn binding(csv: &str) -> TableBindingV1 {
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
fn table_sources_canonical_csv_exact_strings_and_empty_data() {
    for csv in [
        "",
        "\"\"\n",
        "0012,2026-10-27,=SUM(A1),😀\n",
        "\"a,b\",\"say \"\"hi\"\"\",\"a\r\nb\rc\nd\"\n",
    ] {
        assert!(validate_table_sources(&[binding(csv)]).is_ok(), "{csv:?}");
        let parsed = parse_canonical_csv(csv).unwrap();
        assert_eq!(canonicalize_rows(&parsed.rows).unwrap(), parsed);
    }
    assert_eq!(
        parse_canonical_csv("0012,=SUM(A1),😀\n").unwrap().rows,
        vec![vec!["0012", "=SUM(A1)", "😀"]]
    );
}
#[test]
fn table_sources_reject_bad_csv_shape_and_aliases() {
    for csv in [
        "a,b",
        "a,b\r\n",
        "\u{feff}a\n",
        "\"unclosed\n",
        "\"a\"tail\n",
        "\"a\"\n",
        "a,b\nc\n",
    ] {
        assert!(validate_table_sources(&[binding(csv)]).is_err(), "{csv:?}");
    }
}
#[test]
fn table_sources_reject_ids_hashes_timestamps_versions_revisions_and_duplicates() {
    let good = binding("a\n");
    for invalid in [
        TableBindingV1 {
            version: 2,
            ..good.clone()
        },
        TableBindingV1 {
            id: good.id.to_uppercase(),
            ..good.clone()
        },
        TableBindingV1 {
            connection_id: "../escape".into(),
            ..good.clone()
        },
        TableBindingV1 {
            connection_revision: "01".into(),
            ..good.clone()
        },
        TableBindingV1 {
            connection_revision: "9223372036854775808".into(),
            ..good.clone()
        },
        TableBindingV1 {
            snapshot: TableSnapshotV1 {
                id: "bad".into(),
                ..good.snapshot.clone()
            },
            ..good.clone()
        },
        TableBindingV1 {
            snapshot: TableSnapshotV1 {
                sha256: good.snapshot.sha256.to_uppercase(),
                ..good.snapshot.clone()
            },
            ..good.clone()
        },
        TableBindingV1 {
            snapshot: TableSnapshotV1 {
                csv_utf8: "b\n".into(),
                ..good.snapshot.clone()
            },
            ..good.clone()
        },
        TableBindingV1 {
            snapshot: TableSnapshotV1 {
                fetched_at: "2026-10-27T12:00:00+01:00".into(),
                ..good.snapshot.clone()
            },
            ..good.clone()
        },
    ] {
        assert!(validate_table_sources(&[invalid]).is_err());
    }
    assert!(validate_table_sources(&[good.clone(), good]).is_err());
}
#[test]
fn snapshot_time_accepts_minus_zero_offset() {
    let good = binding("a\n1\n");
    let fetched_at = |time: &str| TableBindingV1 {
        snapshot: TableSnapshotV1 {
            fetched_at: time.into(),
            ..good.snapshot.clone()
        },
        ..good.clone()
    };
    assert_eq!(
        validate_table_sources(&[fetched_at("2026-11-20T10:00:00-00:00")]),
        Ok(())
    );
    assert_eq!(
        validate_table_sources(&[fetched_at("2026-11-20T10:00:00+01:00")]),
        Err(SourceError::Invalid(
            "Snapshot timestamp must use UTC".into()
        ))
    );
    assert_eq!(
        validate_table_sources(&[fetched_at("2026-11-20T10:00:00")]),
        Err(SourceError::Invalid("Invalid snapshot timestamp".into()))
    );
}

#[test]
fn table_sources_exact_limits_and_aggregate() {
    for csv in [
        vec!["x"; 1001].join("\n") + "\n",
        vec!["x"; 65].join(",") + "\n",
        vec![vec!["x"; 64].join(","); 313].join("\n") + "\n",
        "😀".repeat(4097) + "\n",
    ] {
        assert_eq!(
            validate_table_sources(&[binding(&csv)]),
            Err(SourceError::Limit)
        );
    }
    for csv in [
        vec!["x"; 1000].join("\n") + "\n",
        vec!["x"; 64].join(",") + "\n",
        vec![vec!["x"; 20].join(","); 1000].join("\n") + "\n",
        "😀".repeat(4096) + "\n",
    ] {
        assert!(validate_table_sources(&[binding(&csv)]).is_ok());
    }
    let mut bindings: Vec<_> = (0..32)
        .map(|i| {
            let mut b = binding("");
            b.id = format!("00000000-0000-0000-0000-{i:012x}");
            b
        })
        .collect();
    assert!(validate_table_sources(&bindings).is_ok());
    bindings.push(binding(""));
    assert_eq!(validate_table_sources(&bindings), Err(SourceError::Limit));
    let large = vec!["x".repeat(16383); 64].join(",") + "\n";
    assert_eq!(large.len(), 1048576);
    let mut a = binding(&large);
    assert!(validate_table_sources(&[a.clone()]).is_ok());
    a.id = "00000000-0000-0000-0000-000000000000".into();
    assert_eq!(
        validate_table_sources(&[binding("x\n"), a]),
        Err(SourceError::Limit)
    );
}
#[test]
fn table_sources_wire_contract_and_mapping() {
    let mut value = serde_json::to_value(binding("a\n")).unwrap();
    assert_eq!(value["connectionRevision"], "1");
    assert_eq!(value["snapshot"]["csvUtf8"], "a\n");
    value["endpoint"] = "https://example.com".into();
    assert!(serde_json::from_value::<TableBindingV1>(value).is_err());
    let valid = TableMappingV1::Json {
        array_pointer: "/data".into(),
        columns: vec![JsonColumn {
            pointer: "/a~1b/~0x".into(),
            title: "0012".into(),
        }],
        missing: MissingCell::Error,
        header: true,
    };
    assert!(validate_mapping(&valid).is_ok());
    assert_eq!(
        serde_json::to_value(valid).unwrap()["arrayPointer"],
        "/data"
    );
    for pointer in [
        "not-a-pointer".into(),
        "/bad~2escape".into(),
        "/x".repeat(17),
    ] {
        assert!(
            validate_mapping(&TableMappingV1::Json {
                array_pointer: pointer,
                columns: vec![],
                missing: MissingCell::Empty,
                header: false
            })
            .is_err()
        );
    }
}

#[test]
fn table_sources_uploaded_csv_tsv_preserve_cells_and_canonicalize_records() {
    let input = "\u{feff}\"a,b\",\"say \"\"hi\"\"\",\"a\r\nb\rc\nd\"\r\n0012,=1,😀\r\n";
    let actual = parse_delimited_input(input.as_bytes(), CsvDelimiter::Comma).unwrap();
    assert_eq!(
        actual.rows,
        vec![
            vec!["a,b", "say \"hi\"", "a\r\nb\rc\nd"],
            vec!["0012", "=1", "😀"]
        ]
    );
    assert_eq!(
        actual.csv_utf8,
        "\"a,b\",\"say \"\"hi\"\"\",\"a\r\nb\rc\nd\"\n0012,=1,😀\n"
    );
    assert_eq!(
        parse_delimited_input(b"\"a\tb\"\tx\r\n", CsvDelimiter::Tab)
            .unwrap()
            .rows,
        vec![vec!["a\tb", "x"]]
    );
    assert!(
        parse_delimited_input(b"", CsvDelimiter::Comma)
            .unwrap()
            .rows
            .is_empty()
    );
    assert_eq!(
        parse_delimited_input(b"\n\n", CsvDelimiter::Comma)
            .unwrap()
            .rows,
        vec![vec![""], vec![""]]
    );
    assert_eq!(
        parse_delimited_input(b"a,\n,\n", CsvDelimiter::Comma)
            .unwrap()
            .rows,
        vec![vec!["a", ""], vec!["", ""]]
    );
}
#[test]
fn table_sources_uploaded_invalid_quotes_utf8_and_shape_fail_before_normalization() {
    for input in [
        b"\"unclosed".as_slice(),
        b"a\"b,c\n",
        b"\"a\"tail,b\n",
        b"a,b\nc\n",
        &[255],
    ] {
        assert!(
            parse_delimited_input(input, CsvDelimiter::Comma).is_err(),
            "{input:?}"
        );
    }
}
#[test]
fn table_sources_first_cell_bom_is_data_when_quoted_and_round_trips() {
    let rows = vec![vec!["\u{feff}literal".into(), "a".into()]];
    let table = canonicalize_rows(&rows).unwrap();
    assert!(!table.csv_utf8.starts_with('\u{feff}'));
    assert_eq!(parse_canonical_csv(&table.csv_utf8).unwrap().rows, rows);
}

#[test]
fn table_binding_wire_schema_exposes_only_supported_version() {
    let schema = serde_json::to_value(schemars::schema_for!(TableBindingV1)).unwrap();
    assert_eq!(schema["properties"]["version"]["const"], 1);
}
