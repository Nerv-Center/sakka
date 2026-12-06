//! The card store's handling of its own folder: permissions of copied cards,
//! links, damaged entries, failed steps and a store that cannot be opened.

use super::*;

/// The paths, relative to an output, of the cards of a one-post site.
const CARDS: [&str; 3] = [
    "blogs/journal/notes/only/og-image.png",
    "blogs/journal/og-image.png",
    "og-image.png",
];

fn store(site: &CardSite) -> std::path::PathBuf {
    site.project.join(".sakka-cards")
}

/// Makes `link` a link to the folder `target`: a symbolic link on Unix, a
/// junction on Windows, which needs no extra rights.
fn link_folder(target: &std::path::Path, link: &std::path::Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed: {status}");
    }
}

/// Makes `link` a symbolic link to the file `target`. On Windows that needs
/// developer mode or the symbolic link right, which a host may not grant.
fn link_file(target: &std::path::Path, link: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link)
    }
}

#[cfg(unix)]
#[test]
fn a_copied_card_has_the_permissions_of_a_drawn_card() {
    use std::os::unix::fs::PermissionsExt;
    let site = card_site(&[("only", None)], &[], None);
    let cards = CompilerService::standalone_cards();
    let drawn = site.project.join("out1");
    site.build_into(&cards, &drawn).unwrap();
    let launches = cards.launches();
    let copied = site.project.join("out2");
    site.build_into(&cards, &copied).unwrap();
    assert_eq!(cards.launches(), launches, "the second build drew cards");
    let mode =
        |path: std::path::PathBuf| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    for card in CARDS {
        assert_eq!(mode(copied.join(card)), mode(drawn.join(card)), "{card}");
    }
}

#[test]
fn a_hit_is_a_copy() {
    let site = card_site(&[("only", None)], &[], None);
    let cards = CompilerService::standalone_cards();
    site.build_into(&cards, &site.project.join("out1")).unwrap();
    let launches = cards.launches();
    let copied = site.project.join("out2");
    site.build_into(&cards, &copied).unwrap();
    assert_eq!(cards.launches(), launches, "the second build drew cards");
    let stored = stored_cards(&site);

    // What a post-build hook might do to the output.
    for card in CARDS {
        std::fs::write(copied.join(card), b"rewritten").unwrap();
    }
    assert_eq!(
        stored_cards(&site),
        stored,
        "rewriting the output changed the store"
    );
}

#[test]
fn a_failed_card_step_does_not_prune() {
    let mut site = card_site(
        &[("only", None), ("gone", None)],
        &[("wide.png", png_header(20_001, 1))],
        None,
    );
    let cards = CompilerService::standalone_cards();
    let first = site.project.join("out1");
    site.build_into(&cards, &first).unwrap();
    let before = stored_cards(&site);
    assert_eq!(before.len(), 4);

    let notes = site.project.join("content/journal/notes");
    std::fs::remove_file(notes.join("gone.typ")).unwrap();
    std::fs::write(
        notes.join("refused.typ"),
        "---\ntitle = \"Refused\"\ndate = \"2026-01-01\"\ncover = \"wide.png\"\n---\n= Post",
    )
    .unwrap();
    site.reload();
    assert!(site.build_into(&cards, &site.project.join("out2")).is_err());
    assert_eq!(
        stored_cards(&site),
        before,
        "the failed step changed the store"
    );
}

#[test]
fn a_store_that_cannot_be_opened_still_builds() {
    let site = card_site(&[("only", None)], &[], None);
    std::fs::write(store(&site), b"not a folder").unwrap();
    let cards = CompilerService::standalone_cards();
    for output in ["out1", "out2"] {
        let output = site.project.join(output);
        let launches = cards.launches();
        assert_eq!(site.build_into(&cards, &output).unwrap(), None);
        assert_eq!(cards.launches(), launches + 3, "{}", output.display());
        cards_in(&output, &["only"]);
    }
    assert_eq!(std::fs::read(store(&site)).unwrap(), b"not a folder");
}

#[test]
fn a_linked_store_folder_is_not_used() {
    let site = card_site(&[("only", None)], &[], None);
    let elsewhere = site.project.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    for name in ["victim.txt", "leftover.tmp"] {
        std::fs::write(elsewhere.join(name), name).unwrap();
    }
    link_folder(&elsewhere, &store(&site));

    let cards = CompilerService::standalone_cards();
    let output = site.project.join("out1");
    assert_eq!(site.build_into(&cards, &output).unwrap(), None);
    assert_eq!(cards.launches(), 3, "the cards were not all drawn");
    cards_in(&output, &["only"]);
    let mut left: Vec<_> = std::fs::read_dir(&elsewhere)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["leftover.tmp", "victim.txt"]);
}

#[test]
fn a_linked_card_entry_is_removed_and_its_target_kept() {
    let site = card_site(&[("only", None)], &[], None);
    let cards = CompilerService::standalone_cards();
    site.build_into(&cards, &site.project.join("out1")).unwrap();
    let entries: Vec<String> = stored_cards(&site).into_keys().collect();
    assert_eq!(entries.len(), 3);
    let secret = site.project.join("secret.txt");
    std::fs::write(&secret, b"\x89PNG\r\n\x1a\nsecret").unwrap();

    let mut linked = Vec::new();
    for name in &entries {
        let entry = store(&site).join(name);
        std::fs::remove_file(&entry).unwrap();
        match link_file(&secret, &entry) {
            Ok(()) => linked.push("file link"),
            Err(error) => {
                // A host without the symbolic link right still checks a
                // junction in the entry's place.
                eprintln!(
                    "file symbolic link refused ({error}); testing a folder link at {name} instead"
                );
                let target = site.project.join(format!("target-{name}"));
                std::fs::create_dir_all(&target).unwrap();
                std::fs::write(target.join("kept.txt"), b"kept").unwrap();
                link_folder(&target, &entry);
                linked.push("folder link");
            }
        }
    }
    eprintln!("entries replaced by: {linked:?}");

    let launches = cards.launches();
    let output = site.project.join("out2");
    site.build_into(&cards, &output).unwrap();
    assert_eq!(cards.launches(), launches + 3, "a linked entry was used");
    for (card, png) in cards_in(&output, &["only"]) {
        assert_eq!(
            crate::compiler_process::tests::support::png_size(&png),
            (1200, 630),
            "{card}"
        );
    }
    assert_eq!(
        std::fs::read(&secret).unwrap(),
        b"\x89PNG\r\n\x1a\nsecret",
        "the link target changed"
    );
    for name in &entries {
        let target = site.project.join(format!("target-{name}"));
        if target.exists() {
            assert!(target.join("kept.txt").is_file(), "{name}: target emptied");
        }
        let entry = store(&site).join(name);
        let metadata = std::fs::symlink_metadata(&entry).unwrap();
        assert!(
            metadata.is_file() && !metadata.file_type().is_symlink(),
            "{name} is still a link"
        );
    }
}

#[test]
fn a_stored_warning_is_cleaned_and_capped() {
    let site = card_site(
        &[("only", None)],
        &[("icon.png", png_header(20_001, 20_001))],
        Some("icon.png"),
    );
    let cards = CompilerService::standalone_cards();
    let warning = site
        .build_into(&cards, &site.project.join("out1"))
        .unwrap()
        .expect("an icon warning");
    let warnings = || {
        std::fs::read_dir(store(&site))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "warning"))
            .collect::<Vec<_>>()
    };
    assert_eq!(warnings().len(), 3);

    for path in warnings() {
        std::fs::write(path, "forged\nline\u{202e}\u{1b}[31m").unwrap();
    }
    let launches = cards.launches();
    assert_eq!(
        site.build_into(&cards, &site.project.join("out2")).unwrap(),
        Some("forgedline[31m".to_string())
    );
    assert_eq!(cards.launches(), launches, "a cleaned warning is a hit");

    for path in warnings() {
        std::fs::write(
            path,
            "x".repeat(crate::compiler_process::MAX_REFUSAL_BYTES + 1),
        )
        .unwrap();
    }
    assert_eq!(
        site.build_into(&cards, &site.project.join("out3")).unwrap(),
        Some(warning),
        "an oversized warning was read"
    );
    assert_eq!(
        cards.launches(),
        launches + 3,
        "an oversized warning is a miss"
    );
}

#[test]
fn a_refused_warning_entry_draws_its_card_again() {
    let site = card_site(
        &[("only", None)],
        &[("icon.png", png_header(20_001, 20_001))],
        Some("icon.png"),
    );
    let cards = CompilerService::standalone_cards();
    let warning = site
        .build_into(&cards, &site.project.join("out1"))
        .unwrap()
        .expect("an icon warning");
    let warnings: Vec<_> = std::fs::read_dir(store(&site))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "warning"))
        .collect();
    assert_eq!(warnings.len(), 3);
    // A folder link in each warning's place: removed, never followed.
    let target = site.project.join("elsewhere");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("kept.txt"), b"kept").unwrap();
    for path in &warnings {
        std::fs::remove_file(path).unwrap();
        link_folder(&target, path);
    }

    let launches = cards.launches();
    assert_eq!(
        site.build_into(&cards, &site.project.join("out2")).unwrap(),
        Some(warning),
        "a card lost its warning"
    );
    assert_eq!(
        cards.launches(),
        launches + 3,
        "a card was used without its warning"
    );
    assert!(target.join("kept.txt").is_file(), "the link target changed");
    for path in &warnings {
        let metadata = std::fs::symlink_metadata(path).unwrap();
        assert!(
            metadata.is_file() && !metadata.file_type().is_symlink(),
            "{} is not a stored warning again",
            path.display()
        );
    }
}

#[test]
fn a_stored_png_that_is_not_a_card_is_drawn_again() {
    let site = card_site(&[("only", None)], &[], None);
    let cards = CompilerService::standalone_cards();
    site.build_into(&cards, &site.project.join("out1")).unwrap();
    let entries: Vec<String> = stored_cards(&site).into_keys().collect();
    assert_eq!(entries.len(), 3);
    // A real PNG, of another size, under each card's key.
    let other = test_png(64, 48);
    for name in &entries {
        std::fs::write(store(&site).join(name), &other).unwrap();
    }

    let launches = cards.launches();
    let output = site.project.join("out2");
    site.build_into(&cards, &output).unwrap();
    assert_eq!(
        cards.launches(),
        launches + 3,
        "a PNG that is not a card was used"
    );
    for (card, png) in cards_in(&output, &["only"]) {
        assert_eq!(
            crate::compiler_process::tests::support::png_size(&png),
            (1200, 630),
            "{card}"
        );
    }
    for (name, png) in stored_cards(&site) {
        assert_eq!(
            crate::compiler_process::tests::support::png_size(&png),
            (1200, 630),
            "{name} was not replaced"
        );
    }
}
