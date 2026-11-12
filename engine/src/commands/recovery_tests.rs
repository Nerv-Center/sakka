//! CLI source writers refuse unresolved recovery without changing its evidence.

#[test]
fn new_space_refuses_a_project_with_pending_filesystem_recovery() {
    let project = tempfile::tempdir().unwrap();
    let evidence = project
        .path()
        .join(".sakka-mutations/operations/proof/manifest.jsonl");
    std::fs::create_dir_all(evidence.parent().unwrap()).unwrap();
    std::fs::write(&evidence, b"pending recovery evidence").unwrap();
    let result = super::new(
        project.path(),
        crate::cli::NewKind::Space {
            name: "Queued".into(),
        },
    );
    assert!(
        result.is_err(),
        "CLI created a source directory around an unresolved journal"
    );
    assert!(!project.path().join("content/queued").exists());
    assert_eq!(
        std::fs::read(evidence).unwrap(),
        b"pending recovery evidence"
    );
}
