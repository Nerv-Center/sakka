use super::*;

#[test]
fn parses_local_operator_assignment_commands() {
    for args in [
        vec!["sakka", "operator", "grant", "owner"],
        vec!["sakka", "operator", "revoke", "owner"],
        vec!["sakka", "operator", "list"],
    ] {
        assert!(Cli::try_parse_from(&args).is_ok(), "{args:?}");
    }
}

#[test]
fn operator_assignment_requires_an_explicit_target() {
    assert!(Cli::try_parse_from(["sakka", "operator", "grant"]).is_err());
    assert!(Cli::try_parse_from(["sakka", "operator", "revoke"]).is_err());
    assert!(Cli::try_parse_from(["sakka", "operator", "unknown"]).is_err());
}
