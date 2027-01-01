//! `sakka init` in an empty folder, in a folder with files and in a site.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::{sakka, stderr};

const POST: &str = "content/example/general/hello-world.typ";

fn init(directory: &Path, args: &[&str]) {
    let output = sakka(directory, &[&["init"], args].concat());
    assert!(output.status.success(), "{}", stderr(&output));
}

fn read(directory: &Path, file: &str) -> String {
    fs::read_to_string(directory.join(file)).unwrap()
}

fn title(directory: &Path) -> String {
    let settings: toml::Table = read(directory, "sakka.toml").parse().unwrap();
    settings["title"].as_str().unwrap().to_owned()
}

/// The files in `directory` with their contents, except those that hold no part
/// of the site.
fn files(directory: &Path) -> BTreeMap<String, Vec<u8>> {
    walkdir::WalkDir::new(directory)
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| {
            let name = entry.path().strip_prefix(directory).unwrap();
            let name = name.to_str().unwrap().replace('\\', "/");
            (name, fs::read(entry.path()).unwrap())
        })
        .filter(|(name, _)| !name.starts_with(".sakka"))
        .collect()
}

fn assert_same_files(directory: &Path, expected: &BTreeMap<String, Vec<u8>>) {
    let files = files(directory);
    let different: Vec<_> = files
        .keys()
        .chain(expected.keys())
        .filter(|name| files.get(*name) != expected.get(*name))
        .collect();
    assert!(different.is_empty(), "different: {different:?}");
}

#[test]
fn a_second_init_keeps_the_files_of_the_site() {
    let site = tempfile::tempdir().unwrap();
    init(site.path(), &["--name", "First"]);
    let edited = [
        "sakka.toml",
        POST,
        "content/example/_space.toml",
        "content/example/general/_category.toml",
        "lib/helpers.typ",
        "themes/terminal/theme.toml",
    ];
    for file in edited {
        fs::write(site.path().join(file), format!("# edited {file}\n")).unwrap();
    }

    init(site.path(), &[]);

    let replaced: Vec<_> = edited
        .into_iter()
        .filter(|file| read(site.path(), file) != format!("# edited {file}\n"))
        .collect();
    assert!(replaced.is_empty(), "replaced: {replaced:?}");
}

#[test]
fn a_second_init_does_not_bring_back_deleted_files() {
    let site = tempfile::tempdir().unwrap();
    init(site.path(), &["--name", "First"]);
    fs::remove_file(site.path().join(POST)).unwrap();
    fs::remove_file(site.path().join("lib/helpers.typ")).unwrap();
    fs::remove_dir_all(site.path().join("themes/codex")).unwrap();

    init(site.path(), &[]);

    let back: Vec<_> = [POST, "lib/helpers.typ", "themes/codex"]
        .into_iter()
        .filter(|path| site.path().join(path).exists())
        .collect();
    assert!(back.is_empty(), "came back: {back:?}");
}

#[test]
fn a_second_init_replaces_the_files_that_belong_to_sakka() {
    let site = tempfile::tempdir().unwrap();
    init(site.path(), &["--name", "First"]);
    let owned = [
        "themes/vanilla-base/base.html",
        "addons/crt-screen/style.css",
        "sakka.typ",
    ];
    let shipped = owned.map(|file| read(site.path(), file));
    for file in owned {
        fs::write(site.path().join(file), "from an older version").unwrap();
    }
    let retired = site.path().join("themes/vanilla-base/retired.html");
    fs::write(&retired, "no longer shipped").unwrap();

    init(site.path(), &[]);

    assert_eq!(owned.map(|file| read(site.path(), file)), shipped);
    assert!(!retired.exists());
}

#[test]
fn init_in_a_folder_without_settings_keeps_its_files() {
    let folder = tempfile::tempdir().unwrap();
    let own = ["notes.txt", "themes/terminal/theme.toml"];
    fs::create_dir_all(folder.path().join("themes/terminal")).unwrap();
    fs::create_dir(folder.path().join("content")).unwrap();
    for file in own {
        fs::write(folder.path().join(file), "mine").unwrap();
    }

    init(folder.path(), &["--name", "New"]);

    for file in own {
        assert_eq!(read(folder.path(), file), "mine", "{file}");
    }
    // The shipped files of that theme would change how the user's theme looks.
    assert!(!folder.path().join("themes/terminal/tokens.json").exists());
    assert_eq!(title(folder.path()), "New");
    for file in [POST, "lib/helpers.typ", "themes/codex/theme.toml"] {
        assert!(folder.path().join(file).is_file(), "{file} is missing");
    }
}

#[test]
fn init_adds_no_example_next_to_content_or_a_library() {
    for own in ["content/notes/_space.toml", "lib/helpers.typ"] {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(own);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "mine").unwrap();

        init(folder.path(), &["--name", "New"]);

        let found: Vec<_> = files(folder.path())
            .into_keys()
            .filter(|name| name.starts_with("content/") || name.starts_with("lib/"))
            .collect();
        assert_eq!(found, [own]);
    }
}

/// The example post imports the example library. Next to a library of the user
/// with the same name it does not compile, and then the site does not build.
#[test]
fn init_in_a_folder_with_content_adds_no_example() {
    let folder = tempfile::tempdir().unwrap();
    let files = [
        ("lib/helpers.typ", "#let mine = [My text]\n"),
        ("content/notes/_space.toml", "name = \"Notes\"\n"),
        ("content/notes/log/_category.toml", "name = \"Log\"\n"),
        (
            "content/notes/log/first.typ",
            "---\ntitle = \"First\"\ndate = \"2026-02-19\"\n---\n\n#import \"helpers.typ\": mine\n#mine\n",
        ),
    ];
    for (file, text) in files {
        let path = folder.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    init(folder.path(), &["--name", "New"]);
    let build = sakka(folder.path(), &["build"]);

    for (file, text) in files {
        assert_eq!(read(folder.path(), file), text, "{file}");
    }
    assert!(!folder.path().join("content/example").exists());
    assert!(build.status.success(), "{}", stderr(&build));
}

#[test]
fn init_writes_a_name_with_quotes_as_valid_toml() {
    let folder = tempfile::tempdir().unwrap();
    let name = r#"The "Best" \ Site"#;

    init(folder.path(), &["--name", name]);

    assert_eq!(title(folder.path()), name);
}

#[test]
fn init_names_a_site_after_its_folder() {
    // Windows does not allow quotes in the name of a folder.
    let name = if cfg!(windows) {
        "My Site"
    } else {
        r#"My "Best" Site"#
    };
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join(name);
    fs::create_dir(&folder).unwrap();

    init(&folder, &[]);

    assert_eq!(title(&folder), name);
}

#[test]
fn init_refuses_another_name_for_an_existing_site() {
    let site = tempfile::tempdir().unwrap();
    init(site.path(), &["--name", "First"]);
    init(site.path(), &["--name", "First"]);
    fs::write(site.path().join("sakka.typ"), "unchanged").unwrap();

    let second = sakka(site.path(), &["init", "--name", "Second"]);

    let printed = stderr(&second);
    assert_eq!(second.status.code(), Some(1), "{printed}");
    assert!(printed.contains("There is already a site in"), "{printed}");
    assert_eq!(title(site.path()), "First");
    assert_eq!(read(site.path(), "sakka.typ"), "unchanged");
}

#[test]
fn init_with_a_name_reports_settings_it_cannot_parse() {
    let site = tempfile::tempdir().unwrap();
    let broken = "title = \"The \"Best\" Site\"\n";
    fs::write(site.path().join("sakka.toml"), broken).unwrap();

    let output = sakka(site.path(), &["init", "--name", "New"]);

    let printed = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{printed}");
    assert!(printed.contains("Failed to read"), "{printed}");
    assert!(printed.contains("line 1"), "{printed}");
    assert_eq!(read(site.path(), "sakka.toml"), broken);
}

/// A container can have the file as a mount, which has to exist before.
#[test]
fn init_fills_an_empty_settings_file() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("sakka.toml"), "").unwrap();

    init(folder.path(), &["--name", "New"]);

    assert_eq!(title(folder.path()), "New");
    assert!(folder.path().join(POST).is_file());
}

/// `sakka.toml` marks a folder as a site, so a run that fails must not leave it
/// behind: the next run would then add none of the missing files.
#[test]
fn an_init_that_fails_leaves_no_settings() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("lib"), "a file in the way").unwrap();

    let output = sakka(folder.path(), &["init", "--name", "New"]);

    assert!(!output.status.success());
    assert!(!folder.path().join("sakka.toml").exists());
}

#[test]
fn init_completes_what_a_stopped_run_left() {
    let complete = tempfile::tempdir().unwrap();
    init(complete.path(), &["--name", "New"]);
    let expected = files(complete.path());

    let missing = ["lib/helpers.typ", POST, "themes/terminal/tokens.json"];
    for cut in missing {
        for short in [false, true] {
            let folder = tempfile::tempdir().unwrap();
            init(folder.path(), &["--name", "New"]);
            fs::remove_file(folder.path().join("sakka.toml")).unwrap();
            let path = folder.path().join(cut);
            if short {
                fs::write(path, &expected[cut][..20]).unwrap();
            } else {
                fs::remove_file(path).unwrap();
            }

            init(folder.path(), &["--name", "New"]);

            assert_same_files(folder.path(), &expected);
        }
    }
}

/// The limit on the size of a file stops the run in the middle of a write, as a
/// full disk does. It is so low that the run ends in the default theme.
#[cfg(unix)]
#[test]
fn init_completes_what_a_run_on_a_full_disk_left() {
    let complete = tempfile::tempdir().unwrap();
    init(complete.path(), &["--name", "New"]);
    let folder = tempfile::tempdir().unwrap();

    let limited = std::process::Command::new("sh")
        .args([
            "-c",
            "trap '' XFSZ; ulimit -f 1; exec \"$0\" init --name New",
        ])
        .arg(env!("CARGO_BIN_EXE_sakka"))
        .current_dir(folder.path())
        .output()
        .unwrap();

    assert!(!limited.status.success());
    assert!(!folder.path().join("sakka.toml").exists());
    init(folder.path(), &["--name", "New"]);
    assert_same_files(folder.path(), &files(complete.path()));
}

/// Makes `link` lead to the folder `target`.
fn link_folder(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        // A junction, because a symbolic link needs extra rights. mklink reads
        // a path with slashes as options.
        let link: std::path::PathBuf = link.components().collect();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, target])
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", stderr(&made));
    }
}

/// init deletes what Sakka does not ship from the default theme, and that can be
/// a folder elsewhere if it follows a link.
#[test]
fn init_does_not_write_through_links_in_the_folders_it_replaces() {
    for folder in [
        "themes/vanilla-base",
        "themes/vanilla-base/static",
        "themes",
        "addons",
        "addons/crt-screen",
    ] {
        let site = tempfile::tempdir().unwrap();
        init(site.path(), &["--name", "First"]);
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("keep.txt"), "mine").unwrap();
        let link = site.path().join(folder);
        fs::remove_dir_all(&link).unwrap();
        link_folder(elsewhere.path(), &link);

        let output = sakka(site.path(), &["init"]);

        let printed = stderr(&output);
        assert_eq!(
            files(elsewhere.path()).into_keys().collect::<Vec<_>>(),
            ["keep.txt"],
            "{folder}"
        );
        assert_eq!(output.status.code(), Some(1), "{folder}: {printed}");
        let name = link.file_name().unwrap().to_str().unwrap();
        assert!(printed.contains(name), "{folder}: {printed}");
    }
}

#[cfg(unix)]
#[test]
fn init_does_not_write_through_links_in_the_place_of_its_files() {
    // Without settings in `sakka.toml`, init writes them.
    for (file, text) in [
        ("sakka.typ", "mine"),
        ("themes/vanilla-base/base.html", "mine"),
        ("sakka.toml", ""),
    ] {
        let site = tempfile::tempdir().unwrap();
        init(site.path(), &["--name", "First"]);
        let elsewhere = tempfile::tempdir().unwrap();
        let target = elsewhere.path().join("keep.txt");
        fs::write(&target, text).unwrap();
        let link = site.path().join(file);
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let output = sakka(site.path(), &["init"]);

        assert_eq!(fs::read_to_string(&target).unwrap(), text, "{file}");
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    }
}

#[test]
fn init_does_not_need_to_write_files_that_are_current() {
    let site = tempfile::tempdir().unwrap();
    init(site.path(), &["--name", "New"]);
    fs::remove_file(site.path().join("sakka.toml")).unwrap();
    let written = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let current = ["themes/vanilla-base/base.html", "themes/codex/theme.toml"]
        .map(|file| site.path().join(file));
    for path in &current {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(written).unwrap();
        let mut permissions = file.metadata().unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).unwrap();
    }

    init(site.path(), &["--name", "New"]);

    // Root can write to a read-only file. Then only the time shows it.
    for path in &current {
        let modified = fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(modified, written, "{}", path.display());
    }
}

/// A folder on another disk is a common use of a link.
#[test]
fn init_leaves_linked_content_alone() {
    let folder = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    link_folder(elsewhere.path(), &folder.path().join("content"));

    init(folder.path(), &["--name", "New"]);

    assert!(files(elsewhere.path()).is_empty());
    assert_eq!(title(folder.path()), "New");
}
