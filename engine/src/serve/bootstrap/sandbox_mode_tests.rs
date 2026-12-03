use super::sandbox_mode;
use sakka_content::config::SandboxMode;

#[test]
fn sandbox_mode_converts_every_variant_with_the_same_wire_string() {
    for mode in [
        SandboxMode::Enforced,
        SandboxMode::BestEffort,
        SandboxMode::Off,
    ] {
        assert_eq!(sandbox_mode(mode).as_str(), mode.as_str(), "{mode:?}");
    }
}
