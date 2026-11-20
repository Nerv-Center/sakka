//! Windows replacement permissions must come from the source or final parent.

use crate::mutation_store::journal::Journal;
use std::path::Path;
use std::process::Command;

fn permissions(project: &Path, script: &str) -> String {
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            "$ErrorActionPreference='Stop'; Set-Location -LiteralPath $env:SAKKA_SECURITY_FIXTURE; {script}"
        ))
        .env("SAKKA_SECURITY_FIXTURE", project)
        .env_remove("PSModulePath")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn fixture() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    permissions(
        project.path(),
        r#"
        New-Item -ItemType Directory -Path source | Out-Null;
        $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value;
        $acl=[Security.AccessControl.DirectorySecurity]::new();
        $acl.SetSecurityDescriptorSddlForm("D:P(A;OICI;FA;;;$sid)(A;OICI;GR;;;WD)",[Security.AccessControl.AccessControlSections]::Access);
        [IO.Directory]::SetAccessControl((Join-Path $pwd 'source'),$acl);
        [IO.File]::WriteAllText((Join-Path $pwd 'source/existing.typ'),'before');
        [IO.File]::WriteAllText((Join-Path $pwd 'source/direct.typ'),'new');
    "#,
    );
    project
}

fn acl(project: &Path, name: &str) -> String {
    permissions(
        project,
        &format!(
            "(Get-Acl -LiteralPath 'source/{name}.typ').Access | Select-Object IdentityReference,FileSystemRights,AccessControlType,IsInherited,InheritanceFlags,PropagationFlags | ConvertTo-Json -Compress"
        ),
    )
}

#[test]
fn windows_replacement_preserves_inherited_source_access() {
    let project = fixture();
    let before = acl(project.path(), "existing");
    let mut journal = Journal::create(project.path(), &uuid::Uuid::new_v4().to_string()).unwrap();
    journal
        .write(Path::new("source/existing.typ"), b"after")
        .unwrap();
    assert_eq!(acl(project.path(), "existing"), before);
    journal
        .resolve(sakka_db::filesystem_mutations::Outcome::Committed)
        .unwrap();
}

#[test]
fn windows_new_file_inherits_final_parent_access() {
    let project = fixture();
    let expected = acl(project.path(), "direct");
    let mut journal = Journal::create(project.path(), &uuid::Uuid::new_v4().to_string()).unwrap();
    journal
        .create_file(Path::new("source/new.typ"), b"new")
        .unwrap();
    assert_eq!(acl(project.path(), "new"), expected);
    journal
        .resolve(sakka_db::filesystem_mutations::Outcome::Committed)
        .unwrap();
}

#[test]
fn windows_readonly_source_cannot_be_replaced() {
    let project = fixture();
    permissions(
        project.path(),
        "(Get-Item -LiteralPath source/existing.typ).IsReadOnly=$true",
    );
    let mut journal = Journal::create(project.path(), &uuid::Uuid::new_v4().to_string()).unwrap();
    let result = journal.write(Path::new("source/existing.typ"), b"after");
    permissions(
        project.path(),
        "(Get-Item -LiteralPath source/existing.typ).IsReadOnly=$false",
    );
    assert!(result.is_err());
    journal
        .resolve(sakka_db::filesystem_mutations::Outcome::Aborted)
        .unwrap();
}

#[test]
fn windows_replacement_continues_inheriting_parent_changes() {
    let project = fixture();
    let mut journal = Journal::create(project.path(), &uuid::Uuid::new_v4().to_string()).unwrap();
    journal
        .write(Path::new("source/existing.typ"), b"after")
        .unwrap();
    journal
        .resolve(sakka_db::filesystem_mutations::Outcome::Committed)
        .unwrap();
    permissions(
        project.path(),
        r#"
        $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value;
        $acl=[Security.AccessControl.DirectorySecurity]::new();
        $acl.SetSecurityDescriptorSddlForm("D:P(A;OICI;FA;;;$sid)(A;OICI;GRGW;;;WD)",[Security.AccessControl.AccessControlSections]::Access);
        [IO.Directory]::SetAccessControl((Join-Path $pwd 'source'),$acl);
    "#,
    );
    assert_eq!(
        acl(project.path(), "existing"),
        acl(project.path(), "direct")
    );
}

#[test]
fn windows_recovery_refuses_manual_permission_changes() {
    let project = fixture();
    let id = uuid::Uuid::new_v4().to_string();
    let mut journal = Journal::create(project.path(), &id).unwrap();
    journal
        .write(Path::new("source/existing.typ"), b"after")
        .unwrap();
    permissions(
        project.path(),
        r#"
        $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value;
        $acl=[Security.AccessControl.FileSecurity]::new();
        $acl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;$sid)",[Security.AccessControl.AccessControlSections]::Access);
        [IO.File]::SetAccessControl((Join-Path $pwd 'source/existing.typ'),$acl);
    "#,
    );
    let manual = acl(project.path(), "existing");
    drop(journal);
    assert!(
        Journal::open(project.path(), &id)
            .unwrap()
            .resolve(sakka_db::filesystem_mutations::Outcome::Aborted)
            .is_err()
    );
    assert_eq!(acl(project.path(), "existing"), manual);
}

#[test]
fn windows_installed_tree_inherits_its_final_parent() {
    let project = fixture();
    let mut journal = Journal::create(project.path(), &uuid::Uuid::new_v4().to_string()).unwrap();
    let staged = journal.stage_directory().unwrap();
    std::fs::create_dir(staged.join("nested")).unwrap();
    std::fs::write(staged.join("nested/file.typ"), b"new").unwrap();
    journal
        .install_tree(Path::new("source/imported"), &staged, false)
        .unwrap();
    let actual = permissions(
        project.path(),
        "(Get-Acl -LiteralPath source/imported/nested/file.typ).Sddl",
    );
    let expected = permissions(
        project.path(),
        "(Get-Acl -LiteralPath source/direct.typ).Sddl",
    );
    // The flag Windows uses to record completed auto-inheritance is bookkeeping.
    assert_eq!(actual.replace("D:AI", "D:"), expected.replace("D:AI", "D:"));
    journal
        .resolve(sakka_db::filesystem_mutations::Outcome::Committed)
        .unwrap();
}

#[test]
fn windows_replacement_preserves_streams_and_refuses_manual_stream_edits() {
    let project = fixture();
    let source = project.path().join("source/existing.typ");
    let stream = project.path().join("source/existing.typ:evidence");
    std::fs::write(&stream, b"original stream").unwrap();
    let mut journal = Journal::create(project.path(), &uuid::Uuid::new_v4().to_string()).unwrap();
    journal
        .write(Path::new("source/existing.typ"), b"after")
        .unwrap();
    assert_eq!(std::fs::read(&stream).unwrap(), b"original stream");
    std::fs::write(&stream, b"manual stream edit").unwrap();
    assert!(
        journal
            .resolve(sakka_db::filesystem_mutations::Outcome::Aborted)
            .is_err()
    );
    assert_eq!(std::fs::read(source).unwrap(), b"after");
    assert_eq!(std::fs::read(stream).unwrap(), b"manual stream edit");
}

#[test]
fn windows_fingerprint_separates_default_data_from_named_streams() {
    let project = fixture();
    let source = project.path().join("source/existing.typ");
    std::fs::write(&source, b"one").unwrap();
    std::fs::write(project.path().join("source/existing.typ:evidence"), [0; 8]).unwrap();
    let name = ":evidence:$DATA".encode_utf16().collect::<Vec<_>>();
    let mut lookalike = b"one".to_vec();
    lookalike.extend_from_slice(&1_u64.to_le_bytes());
    lookalike.extend_from_slice(&(name.len() as u64).to_le_bytes());
    for value in name {
        lookalike.extend_from_slice(&value.to_le_bytes());
    }
    lookalike.extend_from_slice(&8_u64.to_le_bytes());
    let other = project.path().join("source/lookalike.typ");
    std::fs::write(&other, lookalike).unwrap();
    assert_ne!(
        crate::mutation_store::paths::state(&source).unwrap(),
        crate::mutation_store::paths::state(&other).unwrap()
    );
}

#[test]
fn staging_for_a_destination_without_a_parent_is_an_error() {
    let scratch = tempfile::tempdir().unwrap();
    let error =
        crate::project_lock::windows::stage_file(&scratch.path().join("staged"), Path::new(""))
            .unwrap_err();
    assert!(error.to_string().contains("parent"), "{error}");
}
