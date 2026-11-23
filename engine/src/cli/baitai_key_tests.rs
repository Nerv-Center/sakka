use super::*;

const CREATE: [&str; 7] = [
    "sakka",
    "baitai-key",
    "create",
    "--role",
    "submit",
    "--label",
    "ci",
];
const SET_SCOPE: [&str; 6] = ["sakka", "baitai-key", "set-scope", "3", "--owner", "ana"];

fn parses(base: &[&str], extra: &[&str]) -> bool {
    Cli::try_parse_from(base.iter().chain(extra)).is_ok()
}

#[test]
fn parses_baitai_key_commands() {
    for extra in [
        &["--space", "news", "--space", "blog"][..],
        &["--all-spaces"],
        &["--all-spaces", "--instance-media"],
        &["--instance-media"],
    ] {
        assert!(parses(&SET_SCOPE, extra), "set-scope {extra:?}");
        assert!(
            parses(&CREATE, &[&["--owner", "ana"][..], extra].concat()),
            "create {extra:?}"
        );
    }
    assert!(Cli::try_parse_from(["sakka", "baitai-key", "list"]).is_ok());
}

#[test]
fn listed_spaces_and_all_spaces_do_not_combine() {
    assert!(!parses(&SET_SCOPE, &["--space", "news", "--all-spaces"]));
    assert!(!parses(
        &CREATE,
        &["--owner", "ana", "--space", "news", "--all-spaces"]
    ));
}

#[test]
fn set_scope_needs_an_id_and_an_owner() {
    assert!(Cli::try_parse_from(["sakka", "baitai-key", "set-scope", "--owner", "ana"]).is_err());
    assert!(
        Cli::try_parse_from(["sakka", "baitai-key", "set-scope", "3", "--all-spaces"]).is_err()
    );
}
