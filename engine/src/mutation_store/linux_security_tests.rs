//! Linux replacement authority, ownership, ACLs, and extended-attribute recovery.

use crate::mutation_store::{journal::Journal, paths::state};
use crate::project_lock::Access;
use sakka_db::filesystem_mutations::Outcome;
use std::{fs, path::Path, process::Command};

fn python(project: &Path, script: &str) {
    let output = Command::new("python3")
        .args(["-c", script])
        .arg(project)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn fixture() -> (tempfile::TempDir, Journal) {
    let project = tempfile::tempdir().unwrap();
    let journal = Journal::create(project.path(), &uuid::Uuid::new_v4().to_string()).unwrap();
    (project, journal)
}

const ACL: &str = r#"
import os, pathlib, struct, sys
p = pathlib.Path(sys.argv[1])
def acl(owner=6, group=0, named=4, mask=0, other=0):
    entries = [(1,owner,0xffffffff),(2,named,65534),(4,group,0xffffffff),(16,mask,0xffffffff),(32,other,0xffffffff)]
    return struct.pack('<I',2) + b''.join(struct.pack('<HHI',*e) for e in entries)
"#;

#[test]
fn linux_replacement_refuses_a_read_only_source() {
    use std::os::unix::fs::PermissionsExt;
    let (project, mut journal) = fixture();
    let path = project.path().join("existing.typ");
    fs::write(&path, b"before").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    let result = journal.write(Path::new("existing.typ"), b"after");
    assert!(
        result.is_err(),
        "replacement bypassed source write protection"
    );
    assert_eq!(fs::read(path).unwrap(), b"before");
    journal.resolve(Outcome::Aborted).unwrap();
}

#[test]
fn linux_replacement_preserves_source_group_acl_and_xattr() {
    let (project, mut journal) = fixture();
    fs::write(project.path().join("existing.typ"), b"before").unwrap();
    python(
        project.path(),
        &format!(
            "{ACL}\nf=p/'existing.typ'\ng=next((g for g in os.getgroups() if g != os.getegid()),os.getegid())\nos.chown(f,-1,g)\nos.setxattr(f,'system.posix_acl_access',acl())\nos.setxattr(f,'user.sakka-evidence',b'preserved')\n(p/'expected').write_text(str(f.stat().st_gid))"
        ),
    );
    journal.write(Path::new("existing.typ"), b"after").unwrap();
    python(
        project.path(),
        &format!(
            "{ACL}\nf=p/'existing.typ'\nassert f.stat().st_gid == int((p/'expected').read_text()),'group changed'\nassert os.getxattr(f,'system.posix_acl_access') == acl(),'ACL changed'\nassert os.getxattr(f,'user.sakka-evidence') == b'preserved','xattr changed'"
        ),
    );
    journal.resolve(Outcome::Committed).unwrap();
}

/// An ACL can open a file to an account whatever its group and other bits say.
#[test]
fn a_private_file_keeps_its_group_and_attributes_but_no_acl() {
    let (project, mut journal) = fixture();
    fs::write(project.path().join(".secrets.toml"), b"before").unwrap();
    python(
        project.path(),
        &format!(
            "{ACL}\nf=p/'.secrets.toml'\ng=next((g for g in os.getgroups() if g != os.getegid()),os.getegid())\nos.chown(f,-1,g)\nos.setxattr(f,'system.posix_acl_access',acl(mask=4))\nos.setxattr(f,'user.sakka-evidence',b'preserved')\n(p/'expected').write_text(str(f.stat().st_gid))\nos.setxattr(p,'system.posix_acl_default',acl(7,5,4,5,0))"
        ),
    );
    for name in [".secrets.toml", "new-secrets.toml"] {
        journal.write_private(Path::new(name), b"after").unwrap();
    }
    python(
        project.path(),
        "import os, pathlib, stat, sys\np=pathlib.Path(sys.argv[1])\nfor name in ('.secrets.toml','new-secrets.toml'):\n    f=p/name\n    assert stat.S_IMODE(f.stat().st_mode) == 0o600,(name,oct(f.stat().st_mode))\n    assert 'system.posix_acl_access' not in os.listxattr(f),(name,'ACL')\nf=p/'.secrets.toml'\nassert f.stat().st_gid == int((p/'expected').read_text()),'group changed'\nassert os.getxattr(f,'user.sakka-evidence') == b'preserved','xattr changed'",
    );
    journal.resolve(Outcome::Committed).unwrap();
}

#[test]
fn linux_new_file_and_tree_inherit_final_parent_security() {
    let (project, mut journal) = fixture();
    fs::create_dir(project.path().join("source")).unwrap();
    python(
        project.path(),
        &format!(
            "{ACL}\nf=p/'source'\ng=next((g for g in os.getgroups() if g != os.getegid()),os.getegid())\nos.chown(f,-1,g)\nos.chmod(f,0o2770)\nos.setxattr(f,'system.posix_acl_default',acl(7,5,4,5,0))\n(f/'direct.typ').write_text('direct')\n(f/'direct-dir').mkdir()\n(f/'direct-dir'/'nested.typ').write_text('direct')"
        ),
    );
    journal.write(Path::new("source/new.typ"), b"new").unwrap();
    let stage = journal.stage_directory().unwrap();
    fs::write(stage.join("nested.typ"), b"nested").unwrap();
    journal
        .install_tree(Path::new("source/new-dir"), &stage, false)
        .unwrap();
    python(
        project.path(),
        r#"
import os, pathlib, sys
p=pathlib.Path(sys.argv[1])/'source'
for expected,actual in [('direct.typ','new.typ'),('direct-dir','new-dir'),('direct-dir/nested.typ','new-dir/nested.typ')]:
    e,a=p/expected,p/actual
    assert (e.stat().st_uid,e.stat().st_gid,e.stat().st_mode)==(a.stat().st_uid,a.stat().st_gid,a.stat().st_mode),(expected,actual,'ownership/mode')
    # Name order is the filesystem's: ext4 keeps inherited ACLs default first.
    assert sorted(os.listxattr(e))==sorted(os.listxattr(a)),(expected,actual,'attribute names')
    for name in os.listxattr(e): assert os.getxattr(e,name)==os.getxattr(a,name),(expected,actual,name)
"#,
    );
    journal.resolve(Outcome::Committed).unwrap();
}

#[test]
fn linux_acl_changes_without_mode_changes_affect_fingerprints() {
    let (project, _journal) = fixture();
    let path = project.path().join("existing.typ");
    fs::write(&path, b"before").unwrap();
    python(
        project.path(),
        &format!("{ACL}\nos.setxattr(p/'existing.typ','system.posix_acl_access',acl(named=0))"),
    );
    let before = state(&path).unwrap();
    python(
        project.path(),
        &format!("{ACL}\nos.setxattr(p/'existing.typ','system.posix_acl_access',acl(named=4))"),
    );
    assert_ne!(state(&path).unwrap(), before, "ACL-only edit was invisible");
}

#[test]
fn finishing_a_file_for_a_destination_without_a_parent_is_an_error() {
    let scratch = tempfile::tempdir().unwrap();
    let file = fs::File::create(scratch.path().join("staged")).unwrap();
    let error =
        crate::project_lock::linux::finish_file(&file, Path::new(""), Access::Kept).unwrap_err();
    assert!(error.to_string().contains("parent"), "{error}");
}

#[test]
fn attribute_names_may_be_shorter_than_the_size_reported_for_them() {
    // overlayfs counts its own attributes in the size and leaves them out of
    // the list, for a file with other attributes and for one without.
    for listed in [&b"system.posix_acl_access\0user.note\0"[..], b""] {
        let names = crate::project_lock::linux::attribute_names(|buffer| {
            if buffer.is_empty() {
                return Ok(listed.len() + 20);
            }
            buffer[..listed.len()].copy_from_slice(listed);
            Ok(listed.len())
        })
        .unwrap();
        let names: Vec<_> = names
            .iter()
            .flat_map(|name| name.to_bytes_with_nul())
            .copied()
            .collect();
        assert_eq!(names, listed);
    }
}

#[test]
fn only_a_filesystem_without_extended_attributes_may_refuse_the_names() {
    let refused = |code: i32| {
        crate::project_lock::linux::attribute_names(move |_| {
            Err(std::io::Error::from_raw_os_error(code).into())
        })
    };
    assert!(refused(libc::EOPNOTSUPP).unwrap().is_empty());
    assert!(refused(libc::EACCES).is_err());
}

#[test]
fn names_that_cannot_be_read_after_their_size_are_an_error() {
    // Taking them for no names would drop an ACL from the replacement. The
    // kernel answers ERANGE when the list grew between the two calls.
    for code in [libc::ERANGE, libc::EOPNOTSUPP] {
        let error = crate::project_lock::linux::attribute_names(|buffer| {
            if buffer.is_empty() {
                return Ok(20);
            }
            Err(std::io::Error::from_raw_os_error(code).into())
        })
        .unwrap_err();
        let error = error.downcast_ref::<std::io::Error>().unwrap();
        assert_eq!(error.raw_os_error(), Some(code));
    }
}

#[test]
fn a_list_of_names_without_its_last_nul_is_an_error() {
    let listed = b"user.note";
    let error = crate::project_lock::linux::attribute_names(|buffer| {
        if buffer.is_empty() {
            return Ok(listed.len());
        }
        buffer.copy_from_slice(listed);
        Ok(listed.len())
    })
    .unwrap_err();
    assert!(error.to_string().contains("inventory"), "{error}");
}
