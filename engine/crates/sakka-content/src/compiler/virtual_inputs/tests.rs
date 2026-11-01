use super::*;
use crate::compiler::typst_compiler::{compile_document, compile_typst};

const ID: &str = "12345678-1234-4abc-8abc-123456789abc";
const PATH: &str = "/sakka-data/12345678-1234-4abc-8abc-123456789abc.csv";

fn file(bytes: &[u8]) -> VirtualDataFile {
    VirtualDataFile {
        path: PATH.into(),
        bytes: bytes.into(),
    }
}

fn input(body: impl Into<String>, bytes: &[u8]) -> DocumentCompileInput {
    DocumentCompileInput {
        body: body.into(),
        modules: vec![],
        data: vec![file(bytes)],
        spoiler_labels_json: "{}".into(),
        media_base: "/media".into(),
    }
}

fn simple() -> String {
    format!("#table(columns: 3, ..csv(\"{PATH}\").flatten())")
}
fn header() -> String {
    format!(
        "#table(columns: 3, table.header(..csv(\"{PATH}\").first()), ..csv(\"{PATH}\").slice(1).flatten())"
    )
}

#[test]
fn virtual_csv_simple_preserves_exact_strings_and_visible_values() {
    let body = format!(
        "#assert.eq(csv(\"{PATH}\"), ((\"0012\", \"=SUM(A1)\", \"😀\"), (\"a,b\", \"say \\\"hi\\\"\", \"a\\nb\\rc\\r\\nd\")))\n{}",
        simple()
    );
    let html = compile_document(&input(
        body,
        "0012,=SUM(A1),😀\n\"a,b\",\"say \"\"hi\"\"\",\"a\nb\rc\r\nd\"\n".as_bytes(),
    ))
    .unwrap();
    for value in ["0012", "=SUM(A1)", "😀", "a,b", "say \"hi\""] {
        assert!(html.contains(value), "missing {value:?} in {html}");
    }
    assert!(html.contains("<td>a<br>b<br>c<br>d</td>"), "{html}");
    assert_eq!(html.matches("<td").count(), 6);
}

#[test]
fn virtual_csv_header_form_and_header_only_have_exact_cells() {
    let html =
        compile_document(&input(header(), b"Name,Value,Date\n0012,=1,2026-10-27\n")).unwrap();
    for value in ["Name", "Value", "Date", "0012", "=1", "2026-10-27"] {
        assert!(html.contains(value), "{html}");
    }
    assert_eq!(html.matches("<th>").count(), 3);
    assert_eq!(html.matches("<td").count(), 3);
    let html = compile_document(&input(header(), b"Name,Value,Date\n")).unwrap();
    assert_eq!(
        html,
        "<table><thead><tr><th>Name</th><th>Value</th><th>Date</th></tr></thead><tbody></tbody></table>"
    );
    assert_eq!(html.matches("<th>").count(), 3);
    assert_eq!(html.matches("<td").count(), 0);
}

#[test]
fn virtual_csv_empty_simple_form_and_header_limitation_are_explicit() {
    let html = compile_document(&input(simple(), b"")).unwrap();
    assert_eq!(html, "<table></table>");
    assert_eq!(html.matches("<td").count(), 0);
    assert_eq!(html.matches("<th>").count(), 0);
    let error = compile_document(&input(header(), b""))
        .unwrap_err()
        .to_string();
    assert_eq!(error, "array is empty");
}

#[test]
fn virtual_csv_custom_function_reads_captured_bytes() {
    let body = format!("#let first-value(path) = csv(path).at(0).at(0)\n#first-value(\"{PATH}\")");
    let html = compile_document(&input(body, "0012,😀\n".as_bytes())).unwrap();
    assert!(html.contains("0012"), "{html}");
}

#[test]
fn virtual_csv_missing_unbound_host_and_network_paths_fail_closed() {
    let mut request = input(simple(), b"a,b,c\n");
    request.data.clear();
    assert!(compile_document(&request).is_err());
    for path in [
        "/etc/passwd",
        "C:/Windows/win.ini",
        "https://example.com/a.csv",
        "/sakka-data/00000000-0000-0000-0000-000000000000.csv",
    ] {
        request.body = format!("#csv(\"{path}\")");
        assert!(compile_document(&request).is_err(), "resolved {path}");
    }
}

#[test]
fn virtual_csv_empty_data_keeps_existing_compilation_behavior() {
    let mut request = input("Hello", b"");
    request.data.clear();
    assert_eq!(
        compile_document(&request).unwrap(),
        compile_typst("Hello", &[], "{}", "/media").unwrap()
    );
}

#[test]
fn virtual_csv_rejects_noncanonical_paths_before_resolution() {
    for path in [
        format!("sakka-data/{ID}.csv"),
        format!("/sakka-data/../sakka-data/{ID}.csv"),
        format!("/sakka-data//{ID}.csv"),
        format!("/sakka-data/./{ID}.csv"),
        PATH.to_uppercase(),
        format!("/sakka-data/{ID}.CSV"),
        format!("/sakka-data/{ID}.csv/"),
        "/sakka-data/not-a-uuid.csv".into(),
        "/sakka-data/1234567812344abc8abc123456789abc.csv".into(),
        format!("C:{PATH}"),
        format!("\\sakka-data\\{ID}.csv"),
        format!("{PATH}%00"),
        format!("{PATH}\0"),
        format!("{PATH}?x=1"),
    ] {
        assert!(!valid_virtual_data_path(&path));
        let data = vec![VirtualDataFile {
            path: path.clone(),
            bytes: b"a".to_vec(),
        }];
        assert!(
            matches!(validate_virtual_data(&data), Err(SourceError::Invalid(_))),
            "accepted {path:?}"
        );
        let mut request = input("Hello", b"a");
        request.data = data;
        assert!(
            compile_document(&request).is_err(),
            "compiler accepted {path:?}"
        );
    }
}

#[test]
fn virtual_csv_rejects_duplicate_case_collision_and_non_utf8() {
    assert!(matches!(
        validate_virtual_data(&[file(b"a"), file(b"b")]),
        Err(SourceError::Invalid(_))
    ));
    let mut uppercase = file(b"b");
    uppercase.path = uppercase.path.to_uppercase();
    assert!(matches!(
        validate_virtual_data(&[file(b"a"), uppercase]),
        Err(SourceError::Invalid(_))
    ));
    assert!(matches!(
        validate_virtual_data(&[file(&[255])]),
        Err(SourceError::Invalid(_))
    ));
}

#[test]
fn virtual_csv_accepts_exact_data_byte_and_file_limits_and_rejects_overflow() {
    assert!(valid_virtual_data_path(PATH));
    assert!(validate_virtual_data(&[file(&vec![b'x'; 1024 * 1024])]).is_ok());
    assert_eq!(
        validate_virtual_data(&[file(&vec![b'x'; 1024 * 1024 + 1])]),
        Err(SourceError::Limit)
    );
    let mut files: Vec<_> = (0..32)
        .map(|index| VirtualDataFile {
            path: format!("/sakka-data/00000000-0000-0000-0000-{index:012x}.csv"),
            bytes: vec![],
        })
        .collect();
    assert!(validate_virtual_data(&files).is_ok());
    files.push(VirtualDataFile {
        path: "/sakka-data/00000000-0000-0000-0000-000000000020.csv".into(),
        bytes: vec![],
    });
    assert_eq!(validate_virtual_data(&files), Err(SourceError::Limit));
    assert_eq!(
        validate_virtual_data(&[
            file(&vec![b'x'; 600000]),
            VirtualDataFile {
                path: "/sakka-data/00000000-0000-0000-0000-000000000000.csv".into(),
                bytes: vec![b'x'; 600000]
            }
        ]),
        Err(SourceError::Limit)
    );
}

#[test]
fn virtual_csv_rejects_document_and_combined_budgets_before_compiling() {
    let mut request = input("x".repeat(4 * 1024 * 1024 + 1), b"");
    assert!(matches!(
        compile_document(&request)
            .err()
            .expect("input should be rejected")
            .downcast_ref::<SourceError>(),
        Some(SourceError::Limit)
    ));
    request.body.clear();
    request.modules = vec![("huge.typ".into(), "x".repeat(8 * 1024 * 1024))];
    request.data = vec![file(b"x")];
    assert!(matches!(
        compile_document(&request)
            .err()
            .expect("input should be rejected")
            .downcast_ref::<SourceError>(),
        Some(SourceError::Limit)
    ));
}

#[test]
fn virtual_csv_rejects_module_aliases_duplicates_and_reserved_paths() {
    for modules in [
        vec![("/sakka-data/x.csv".into(), "x".into())],
        vec![("sakka.typ".into(), "x".into())],
        vec![("../x.typ".into(), "x".into())],
        vec![("x.typ".into(), "x".into()), ("X.typ".into(), "y".into())],
    ] {
        let mut request = input("Hello", b"");
        request.modules = modules;
        assert!(matches!(
            compile_document(&request)
                .err()
                .expect("input should be rejected")
                .downcast_ref::<SourceError>(),
            Some(SourceError::Invalid(_))
        ));
    }
}

#[test]
fn virtual_csv_exact_combined_body_module_and_metadata_boundaries() {
    let body = "x".repeat(4 * 1024 * 1024);
    let mut modules = vec![("big.typ".into(), "x".repeat(3 * 1024 * 1024))];
    let data = vec![file(&vec![b'x'; 1024 * 1024])];
    let labels = "x".repeat(64 * 1024);
    assert!(validate_compile_parts(&body, &modules, &data, &labels, "").is_ok());
    modules[0].1.push('x');
    assert_eq!(
        validate_compile_parts(&body, &modules, &data, "", ""),
        Err(SourceError::Limit)
    );
    assert_eq!(
        validate_compile_parts("", &[], &[], &labels, "x"),
        Err(SourceError::Limit)
    );
    let mut modules: Vec<_> = (0..256)
        .map(|i| (format!("module{i}.typ"), String::new()))
        .collect();
    assert!(validate_compile_parts("", &modules, &[], "", "").is_ok());
    modules.push(("extra.typ".into(), String::new()));
    assert_eq!(
        validate_compile_parts("", &modules, &[], "", ""),
        Err(SourceError::Limit)
    );
}

#[test]
fn virtual_csv_guarded_header_candidate_preserves_empty_header_only_and_data() {
    let body = format!(
        "#table(columns: 3, ..if csv(\"{PATH}\").len() > 0 {{ (table.header(..csv(\"{PATH}\").first()), ..csv(\"{PATH}\").slice(1).flatten()) }} else {{ () }})"
    );
    assert_eq!(body.matches(PATH).count(), 3);
    assert_eq!(
        compile_document(&input(&body, b"")).unwrap(),
        "<table></table>"
    );
    assert_eq!(
        compile_document(&input(&body, b"Name,Value,Date\n")).unwrap(),
        "<table><thead><tr><th>Name</th><th>Value</th><th>Date</th></tr></thead><tbody></tbody></table>"
    );
    assert_eq!(
        compile_document(&input(
            &body,
            "Name,Value,Date\n0012,=SUM(A1),😀\n".as_bytes()
        ))
        .unwrap(),
        "<table><thead><tr><th>Name</th><th>Value</th><th>Date</th></tr></thead><tbody><tr><td>0012</td><td>=SUM(A1)</td><td>😀</td></tr></tbody></table>"
    );
}
