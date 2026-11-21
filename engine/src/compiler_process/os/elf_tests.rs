//! Malformed runtime images must fail before becoming filesystem grants.
#![allow(
    clippy::unwrap_in_result,
    reason = "a broken fixture should panic, not return an error the code under test handles"
)]
use super::*;

fn inspect_bytes(bytes: &[u8]) -> Result<Metadata, CompileError> {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), bytes).unwrap();
    inspect(file.path())
}

fn header(count: u16, offset: u64) -> Vec<u8> {
    let mut bytes = vec![0; 64];
    bytes[..6].copy_from_slice(b"\x7fELF\x02\x01");
    bytes[32..40].copy_from_slice(&offset.to_le_bytes());
    bytes[54..56].copy_from_slice(&56u16.to_le_bytes());
    bytes[56..58].copy_from_slice(&count.to_le_bytes());
    bytes
}

#[test]
fn invalid_or_unbounded_program_tables_are_rejected() {
    for bytes in [
        vec![],
        vec![0; 64],
        header(1, 64),
        header(1025, 64),
        header(1, u64::MAX),
    ] {
        assert!(inspect_bytes(&bytes).is_err());
    }
    assert!(inspect_bytes(&header(0, 64)).is_ok());
}

#[test]
fn dynamic_names_cannot_escape_the_runtime_search_directory() {
    for name in [
        b"../private.so\0".as_slice(),
        b"/tmp/private.so\0",
        b"\0",
        b"missing-nul",
    ] {
        let mut bytes = header(2, 64);
        let mut load = [0u8; 56];
        load[..4].copy_from_slice(&1u32.to_le_bytes());
        load[32..40].copy_from_slice(&4096u64.to_le_bytes());
        bytes.extend_from_slice(&load);
        let mut dynamic = [0u8; 56];
        dynamic[..4].copy_from_slice(&2u32.to_le_bytes());
        dynamic[8..16].copy_from_slice(&176u64.to_le_bytes());
        dynamic[32..40].copy_from_slice(&64u64.to_le_bytes());
        bytes.extend_from_slice(&dynamic);
        for (tag, value) in [(1u64, 0u64), (5, 240), (10, name.len() as u64), (0, 0)] {
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(name);
        assert!(inspect_bytes(&bytes).is_err());
    }
}

#[test]
fn canonical_loaders_in_every_standard_directory_are_supported() {
    for directory in [
        "/lib",
        "/usr/lib",
        "/lib64",
        "/usr/lib64",
        "/usr/lib/x86_64-linux-gnu",
    ] {
        let loader = Path::new(directory).join("ld-linux-x86-64.so.2");
        let directories = runtime_directories(Some(&loader)).unwrap();
        assert_eq!(directories[0], Path::new(directory));
    }
    for loader in [
        "/tmp/ld.so",
        "/usr/library/ld.so",
        "/usr/lib64-private/ld.so",
        "usr/lib/ld.so",
    ] {
        assert!(
            runtime_directories(Some(Path::new(loader))).is_err(),
            "{loader}"
        );
    }
}

#[test]
fn native_probe_has_a_bounded_exact_runtime_set() {
    let (images, interpreter) =
        runtime_images(&crate::compiler_process::tests::support::probe_path()).unwrap();
    assert!(!images.is_empty());
    assert!(images.len() <= 64);
    assert!(interpreter.is_some());
    assert!(
        images
            .iter()
            .all(|path| path.is_absolute() && path.is_file())
    );
}
