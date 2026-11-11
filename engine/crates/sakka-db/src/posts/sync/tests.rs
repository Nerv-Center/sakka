//! Source observations retain only the current file, and later errors stay local.

use super::*;

fn managed_text(observed: Result<Observed>) -> String {
    match observed.unwrap() {
        Observed::Managed(raw) => raw,
        _ => panic!("expected a managed source"),
    }
}

#[test]
fn later_source_is_read_after_the_preceding_observation_is_consumed() {
    let tmp = tempfile::TempDir::new().unwrap();
    let first = tmp.path().join("first.typ");
    let later = tmp.path().join("later.typ");
    std::fs::write(&first, "First source").unwrap();
    std::fs::write(&later, "Before first observation").unwrap();
    let mut observations = observe_sources(vec![(first, true, None), (later.clone(), true, None)]);

    assert_eq!(managed_text(observations.next().unwrap()), "First source");
    std::fs::write(&later, "After first observation").unwrap();
    assert_eq!(
        managed_text(observations.next().unwrap()),
        "After first observation"
    );
    assert!(observations.next().is_none());
}

#[test]
fn later_read_failure_does_not_discard_an_earlier_observation() {
    let tmp = tempfile::TempDir::new().unwrap();
    let first = tmp.path().join("first.typ");
    let later = tmp.path().join("later.typ");
    std::fs::write(&first, "Retained source").unwrap();
    std::fs::write(&later, "Not read yet").unwrap();
    let mut observations = observe_sources(vec![(first, true, None), (later.clone(), true, None)]);

    assert_eq!(
        managed_text(observations.next().unwrap()),
        "Retained source"
    );
    std::fs::remove_file(later).unwrap();
    assert!(observations.next().unwrap().is_err());
    assert!(observations.next().is_none());
}
