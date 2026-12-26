//! Recovery artifacts remain private even with an old ignore file or index.

use super::*;

#[test]
fn private_journal_is_excluded_from_new_and_existing_project_commits() {
    for existing in [true, false] {
        let tmp = TempDir::new().unwrap();
        if existing {
            setup_project(tmp.path());
            std::fs::write(tmp.path().join(".gitignore"), "*.swp\n").unwrap();
        } else {
            std::fs::create_dir_all(tmp.path().join("themes/custom")).unwrap();
            std::fs::write(
                tmp.path().join("themes/custom/theme.toml"),
                "name='Custom'\n",
            )
            .unwrap();
        }
        let paths = [
            ".sakka-mutations/operations/proof/artifact",
            ".sakka-media-locks/lock",
            ".sakka-receiving/.tmp-upload",
        ];
        for private in paths {
            std::fs::create_dir_all(tmp.path().join(private).parent().unwrap()).unwrap();
            std::fs::write(tmp.path().join(private), b"synthetic private source").unwrap();
            if existing {
                let repo = Repository::open(tmp.path()).unwrap();
                let mut index = repo.index().unwrap();
                index.add_path(Path::new(private)).unwrap();
                index.write().unwrap();
            }
        }
        commit_content(tmp.path(), "Update source").unwrap();
        let repo = Repository::open(tmp.path()).unwrap();
        let tree = repo.head().unwrap().peel_to_tree().unwrap();
        for private in paths {
            assert!(
                tree.get_path(Path::new(private)).is_err(),
                "private artifact reached Git history (existing={existing})"
            );
            assert!(
                repo.index()
                    .unwrap()
                    .get_path(Path::new(private), 0)
                    .is_none()
            );
            assert!(
                std::fs::read_to_string(tmp.path().join(".gitignore"))
                    .unwrap()
                    .lines()
                    .any(|line| line.trim() == format!("/{}/", private.split('/').next().unwrap()))
            );
            assert_eq!(
                std::fs::read(tmp.path().join(private)).unwrap(),
                b"synthetic private source"
            );
        }
    }
}
