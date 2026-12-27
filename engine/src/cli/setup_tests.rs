use super::*;

#[test]
fn setup_alone_still_creates_an_administrator() {
    let cli = Cli::try_parse_from(["sakka", "setup"]).unwrap();
    assert!(matches!(cli.command, Command::Setup { action: None }));
}

#[test]
fn setup_totp_names_one_account() {
    for name in ["flynn", "-flynn-"] {
        let cli = Cli::try_parse_from(["sakka", "setup", "totp", name]).unwrap();
        let Command::Setup {
            action: Some(SetupAction::Totp { username }),
        } = cli.command
        else {
            panic!("not parsed as `setup totp`")
        };
        assert_eq!(username, name);
    }
    for args in [
        vec!["sakka", "setup", "totp"],
        vec!["sakka", "setup", "totp", "flynn", "ada"],
        vec!["sakka", "setup", "flynn"],
    ] {
        assert!(Cli::try_parse_from(&args).is_err(), "{args:?}");
    }
}
