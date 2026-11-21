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
fn source_envelope_snapshot_same_revision_and_unresolved_cache() {
    let e = SourceEnvelope::parse(raw()).unwrap();
    let mut d = e.draft();
    d.table_sources = vec![binding("0012,=1,😀\n\"a,b\",\"a\nb\",x\n")];
    d.body="#table(columns: 3, ..csv(\"/sakka-data/12345678-1234-4abc-8abc-123456789abc.csv\").flatten())".into();
    let a = e.apply(&d).unwrap();
    let mut b = a.draft();
    b.table_sources[0] = binding("new,data,x\n");
    b.body.push_str("\nNew body");
    let b = a.apply(&b).unwrap();
    let historical = SourceEnvelope::parse(a.raw().into()).unwrap();
    assert_eq!(
        compile_inputs(&historical).unwrap().data[0].bytes,
        d.table_sources[0].snapshot.csv_utf8.as_bytes()
    );
    assert_eq!(compile_inputs(&b).unwrap().data[0].bytes, b"new,data,x\n");
    let mut restored = historical.draft();
    restored.table_sources[0].resolution = BindingResolution::Unresolved;
    let restored = historical.apply(&restored).unwrap();
    assert_eq!(
        restored.draft().table_sources[0].snapshot,
        d.table_sources[0].snapshot
    );
    assert_eq!(
        compile_inputs(&restored).unwrap().data[0].bytes,
        d.table_sources[0].snapshot.csv_utf8.as_bytes()
    );
    assert_eq!(
        SourceEnvelope::parse(restored.raw().into())
            .unwrap()
            .draft(),
        restored.draft()
    );
}
#[test]
fn source_envelope_missing_reference_is_diagnostic() {
    let e = SourceEnvelope::parse(raw()).unwrap();
    let mut d = e.draft();
    d.body = "#csv(\"/sakka-data/12345678-1234-4abc-8abc-123456789abc.csv\")".into();
    let input = compile_inputs(&e.apply(&d).unwrap()).unwrap();
    assert!(input.data.is_empty());
    let error = crate::compiler::typst_compiler::compile_document(&input)
        .unwrap_err()
        .to_string();
    assert!(error.contains("file not found"), "{error}");
    d.body = "// csv(\"/sakka-data/12345678-1234-4abc-8abc-123456789abc.csv\")\nText".into();
    assert!(compile_inputs(&e.apply(&d).unwrap()).is_ok());
}
#[test]
fn source_envelope_shadowed_csv_is_valid_opaque_source() {
    let envelope = SourceEnvelope::parse(raw()).unwrap();
    let mut draft = envelope.draft();
    draft.body = "#let csv(path) = path\n#csv(\"/sakka-data/not-a-snapshot.csv\")".into();
    let input = compile_inputs(&envelope.apply(&draft).unwrap()).unwrap();
    let html = crate::compiler::typst_compiler::compile_document(&input).unwrap();
    assert!(html.contains("/sakka-data/not-a-snapshot.csv"));
}
