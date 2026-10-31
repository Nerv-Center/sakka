use super::*;
#[test]
fn diagnostics_preserve_the_host_release_and_environment_without_external_reporting() {
    let config = sakka_content::config::MonitoringConfig {
        environment: Some("fixture".into()),
        ..Default::default()
    };
    let reporter = diagnostics(&config);
    assert_eq!(
        reporter.metadata().release,
        concat!("sakka@", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(reporter.metadata().environment.as_deref(), Some("fixture"));
}
