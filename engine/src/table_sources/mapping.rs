//! Converts explicitly mapped CSV/JSON to bounded literal string snapshots.
//! This module does not evaluate expressions, infer types or access a connection.

use sakka_content::content::table_sources::{
    CanonicalTable, MAX_CELL_BYTES, MAX_CSV_BYTES, MAX_ROWS, MissingCell, TableMappingV1,
    canonicalize_rows, parse_delimited_input, validate_mapping,
};
use sakka_content::source_error::SourceError;

mod json;
use crate::table_sources::mapping::json::JsonValue;
fn invalid(message: &str) -> SourceError {
    SourceError::Invalid(message.into())
}
pub(super) fn normalize_table(
    bytes: &[u8],
    mapping: &TableMappingV1,
) -> Result<CanonicalTable, SourceError> {
    if bytes.len() > MAX_CSV_BYTES {
        return Err(SourceError::Limit);
    }
    validate_mapping(mapping)?;
    if let TableMappingV1::Csv { delimiter, .. } = mapping {
        return parse_delimited_input(bytes, delimiter.clone());
    }
    let TableMappingV1::Json {
        array_pointer,
        columns,
        missing,
        header,
    } = mapping
    else {
        unreachable!()
    };
    let value = JsonValue::parse(bytes)?;
    let array = value
        .pointer(array_pointer)
        .and_then(JsonValue::as_array)
        .ok_or_else(|| invalid("JSON array pointer does not select an array"))?;
    if array.len() > MAX_ROWS - usize::from(*header) {
        return Err(SourceError::Limit);
    }
    let mut rows = Vec::with_capacity(array.len() + usize::from(*header));
    if *header {
        rows.push(columns.iter().map(|column| column.title.clone()).collect());
    }
    for source in array {
        let mut row = Vec::with_capacity(columns.len());
        for column in columns {
            let cell = match source.pointer(&column.pointer) {
                None if matches!(missing, MissingCell::Empty) => String::new(),
                None => return Err(invalid("JSON column pointer is missing")),
                Some(value) => value
                    .as_scalar()
                    .ok_or_else(|| invalid("JSON column pointer must select a scalar value"))?
                    .to_owned(),
            };
            if cell.len() > MAX_CELL_BYTES {
                return Err(SourceError::Limit);
            }
            row.push(cell);
        }
        rows.push(row);
    }
    canonicalize_rows(&rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    use sakka_content::content::table_sources::{CsvDelimiter, JsonColumn, MissingCell};
    fn json_map(
        array: &str,
        columns: &[(&str, &str)],
        header: bool,
        missing: MissingCell,
    ) -> TableMappingV1 {
        TableMappingV1::Json {
            array_pointer: array.into(),
            columns: columns
                .iter()
                .map(|(pointer, title)| JsonColumn {
                    pointer: (*pointer).into(),
                    title: (*title).into(),
                })
                .collect(),
            missing,
            header,
        }
    }
    #[test]
    fn json_numbers_preserve_exponents_and_negative_zero() {
        let mapping = json_map("", &[("", "V")], false, MissingCell::Error);
        let table = normalize_table(b"[-0,-0.00,1e+003,1E-02,1e400]", &mapping).unwrap();
        assert_eq!(
            table.rows,
            vec![
                vec!["-0"],
                vec!["-0.00"],
                vec!["1e+003"],
                vec!["1E-02"],
                vec!["1e400"]
            ]
        );
    }

    #[test]
    fn json_validates_unselected_values_and_nested_depth() {
        let mapping = json_map("/rows", &[("", "V")], false, MissingCell::Error);
        for input in [
            br#"{"rows":[1],"unused":[1,]}"#.as_slice(),
            br#"{"rows":[1],"unused":"\uD800"}"#.as_slice(),
            br#"{"rows":[1]} false"#.as_slice(),
            br#"{"rows":[1],"unused":"\uD800","unused":0}"#.as_slice(),
        ] {
            assert!(normalize_table(input, &mapping).is_err());
        }
        let deep = format!(
            "{{\"rows\":[1],\"unused\":{}0{}}}",
            "[".repeat(128),
            "]".repeat(128)
        );
        assert!(normalize_table(deep.as_bytes(), &mapping).is_err());
    }

    #[test]
    fn json_scalars_preserve_large_integer_lexemes_strings_and_embedded_breaks() {
        let input=br#"{"data":[{"name":"0012","n":9007199254740993,"big":123456789012345678901234567890,"decimal":1.2300,"flag":false,"none":null,"line":"a\nb"}]}"#;
        let mapping = json_map(
            "/data",
            &[
                ("/name", "Name"),
                ("/n", "Number"),
                ("/big", "Large"),
                ("/decimal", "Decimal"),
                ("/flag", "Flag"),
                ("/none", "Null"),
                ("/line", "Line"),
            ],
            true,
            MissingCell::Error,
        );
        let table = normalize_table(input, &mapping).unwrap();
        assert_eq!(
            table.rows,
            vec![
                vec!["Name", "Number", "Large", "Decimal", "Flag", "Null", "Line"],
                vec![
                    "0012",
                    "9007199254740993",
                    "123456789012345678901234567890",
                    "1.2300",
                    "false",
                    "",
                    "a\nb"
                ]
            ]
        );
        assert!(table.csv_utf8.contains(
            "0012,9007199254740993,123456789012345678901234567890,1.2300,false,,\"a\nb\""
        ));
    }
    #[test]
    fn json_pointers_use_literal_rfc6901_keys_and_scalar_root_rows() {
        let mapping = json_map("/a~1b/~0key", &[("/", "Empty")], false, MissingCell::Error);
        assert_eq!(
            normalize_table(br#"{"a/b":{"~key":[{"":12}]}}"#, &mapping)
                .unwrap()
                .rows,
            vec![vec!["12"]]
        );
        let mapping = json_map("", &[("", "Value")], false, MissingCell::Error);
        assert_eq!(
            normalize_table("[\"😀\", true, null, -1]".as_bytes(), &mapping)
                .unwrap()
                .rows,
            vec![vec!["😀"], vec!["true"], vec![""], vec!["-1"]]
        );
    }
    #[test]
    fn missing_properties_follow_explicit_policy_and_containers_are_rejected() {
        let empty = json_map("", &[("/absent", "Value")], false, MissingCell::Empty);
        assert_eq!(
            normalize_table(b"[{}]", &empty).unwrap().rows,
            vec![vec![""]]
        );
        assert!(
            normalize_table(
                b"[{}]",
                &json_map("", &[("/absent", "Value")], false, MissingCell::Error)
            )
            .is_err()
        );
        for input in [b"[{\"v\":[]}]".as_slice(), b"[{\"v\":{}}]".as_slice()] {
            assert!(
                normalize_table(
                    input,
                    &json_map("", &[("/v", "Value")], false, MissingCell::Empty)
                )
                .is_err()
            );
        }
        assert!(normalize_table(b"{}", &empty).is_err());
    }
    #[test]
    fn csv_and_tsv_keep_all_cells_and_canonicalize_only_the_record_encoding() {
        let csv = TableMappingV1::Csv {
            delimiter: CsvDelimiter::Comma,
            header: true,
        };
        let table = normalize_table(
            "\u{feff}Name,Value\r\n0012,=SUM(A1)\r\n\"a\r\nb\",2026-10-27\r\n".as_bytes(),
            &csv,
        )
        .unwrap();
        assert_eq!(
            table.rows,
            vec![
                vec!["Name", "Value"],
                vec!["0012", "=SUM(A1)"],
                vec!["a\r\nb", "2026-10-27"]
            ]
        );
        assert_eq!(
            table.csv_utf8,
            "Name,Value\n0012,=SUM(A1)\n\"a\r\nb\",2026-10-27\n"
        );
        let tsv = TableMappingV1::Csv {
            delimiter: CsvDelimiter::Tab,
            header: false,
        };
        assert_eq!(
            normalize_table(b"a\tb\n0012\t=1\n", &tsv).unwrap().rows,
            vec![vec!["a", "b"], vec!["0012", "=1"]]
        );
        assert_eq!(normalize_table(b"", &csv).unwrap().rows.len(), 0);
    }
    #[test]
    fn invalid_input_and_mapping_never_truncate_or_infer_values() {
        let mapping = json_map("", &[("", "V")], false, MissingCell::Error);
        assert!(normalize_table(&[255], &mapping).is_err());
        assert_eq!(
            normalize_table(&vec![b' '; 1024 * 1024 + 1], &mapping),
            Err(SourceError::Limit)
        );
        let too_many = format!("[{}]", vec!["1"; 1001].join(","));
        assert_eq!(
            normalize_table(too_many.as_bytes(), &mapping),
            Err(SourceError::Limit)
        );
        let cell = serde_json::to_vec(&vec!["é".repeat(8193)]).unwrap();
        assert_eq!(normalize_table(&cell, &mapping), Err(SourceError::Limit));
        assert!(
            normalize_table(
                b"[]",
                &json_map("/bad~2key", &[("", "V")], false, MissingCell::Error)
            )
            .is_err()
        );
        assert!(
            normalize_table(
                b"[]",
                &json_map(&"/x".repeat(17), &[("", "V")], false, MissingCell::Error)
            )
            .is_err()
        );
        let csv = TableMappingV1::Csv {
            delimiter: CsvDelimiter::Comma,
            header: false,
        };
        assert!(normalize_table(b"a,b\nonlyone\n", &csv).is_err());
    }
}

#[cfg(test)]
mod null_contract_tests {
    use super::*;
    use sakka_content::content::table_sources::JsonColumn;
    #[test]
    fn explicit_null_is_empty_even_when_missing_properties_are_errors() {
        let mapping = TableMappingV1::Json {
            array_pointer: "".into(),
            columns: vec![JsonColumn {
                pointer: "/value".into(),
                title: "Value".into(),
            }],
            missing: MissingCell::Error,
            header: false,
        };
        assert_eq!(
            normalize_table(br#"[{"value":null},{"value":"null"}]"#, &mapping)
                .unwrap()
                .rows,
            vec![vec![""], vec!["null"]]
        );
        assert!(normalize_table(br#"[{}]"#, &mapping).is_err());
    }
}
