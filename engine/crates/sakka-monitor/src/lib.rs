//! Sakka compatibility facade for shared optional error reporting.
//! Configuration and backend selection are portable; this facade supplies the
//! application release for callers of the historical factory.
#![warn(missing_docs)]
pub use shared_monitor::{MonitorBackend, MonitorConfig, NoopBackend, create_backend_with_release};
/// Retain Sakka's factory while identifying the actual application release.
pub fn create_backend(config: &MonitorConfig) -> Box<dyn MonitorBackend> {
    create_backend_with_release(config, concat!("sakka@", env!("CARGO_PKG_VERSION")))
}
#[cfg(test)]
mod tests {
    use super::*;

    // ── NoopBackend ──────────────────────────────────────────────────────

    #[test]
    fn noop_report_error_without_context() {
        let backend = NoopBackend;
        backend.report_error("test error", None);
    }

    #[test]
    fn noop_report_error_with_context() {
        let backend = NoopBackend;
        backend.report_error("test error", Some("request handler"));
    }

    #[test]
    fn noop_report_error_with_empty_message() {
        let backend = NoopBackend;
        backend.report_error("", None);
    }

    #[test]
    fn noop_report_error_with_unicode() {
        let backend = NoopBackend;
        backend.report_error("エラー発生 🔥", Some("ユニコード"));
    }

    #[test]
    fn noop_flush_is_safe() {
        let backend = NoopBackend;
        backend.flush();
        backend.flush(); // double flush should be fine
    }

    #[test]
    fn noop_multiple_errors() {
        let backend = NoopBackend;
        for i in 0..100 {
            backend.report_error(&format!("error {i}"), Some("bulk test"));
        }
        backend.flush();
    }

    // ── MonitorConfig ────────────────────────────────────────────────────

    #[test]
    fn default_config_is_disabled() {
        let config = MonitorConfig::default();
        assert!(!config.enabled);
        assert!(config.dsn.is_empty());
        assert!(config.environment.is_none());
        assert!(config.sample_rate.is_none());
    }

    #[test]
    fn config_deserializes_from_toml_minimal() {
        let toml_str = r#"
            enabled = true
            dsn = "https://key@sentry.io/123"
        "#;
        let config: MonitorConfig = toml::from_str(toml_str).unwrap();
        assert!(config.enabled);
        assert_eq!(config.dsn, "https://key@sentry.io/123");
        assert!(config.environment.is_none());
        assert!(config.sample_rate.is_none());
    }

    #[test]
    fn config_deserializes_from_toml_full() {
        let toml_str = r#"
            enabled = true
            dsn = "https://key@bugsink.example.com/1"
            environment = "production"
            sample_rate = 0.5
        "#;
        let config: MonitorConfig = toml::from_str(toml_str).unwrap();
        assert!(config.enabled);
        assert_eq!(config.dsn, "https://key@bugsink.example.com/1");
        assert_eq!(config.environment.as_deref(), Some("production"));
        assert_eq!(config.sample_rate, Some(0.5));
    }

    #[test]
    fn config_deserializes_empty_table() {
        let toml_str = "";
        let config: MonitorConfig = toml::from_str(toml_str).unwrap();
        assert!(!config.enabled);
        assert!(config.dsn.is_empty());
    }

    #[test]
    fn config_sample_rate_zero() {
        let toml_str = r#"
            enabled = true
            dsn = "https://example.com"
            sample_rate = 0.0
        "#;
        let config: MonitorConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(config.sample_rate, Some(0.0));
    }

    #[test]
    fn config_sample_rate_one() {
        let toml_str = r#"
            enabled = true
            dsn = "https://example.com"
            sample_rate = 1.0
        "#;
        let config: MonitorConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(config.sample_rate, Some(1.0));
    }

    // ── create_backend factory ───────────────────────────────────────────

    #[test]
    fn disabled_config_returns_noop() {
        let config = MonitorConfig {
            enabled: false,
            dsn: "https://example.com".into(),
            ..Default::default()
        };
        let backend = create_backend(&config);
        // Should not panic
        backend.report_error("test", None);
        backend.flush();
    }

    #[test]
    fn empty_dsn_returns_noop() {
        let config = MonitorConfig {
            enabled: true,
            dsn: String::new(),
            ..Default::default()
        };
        let backend = create_backend(&config);
        backend.report_error("test", None);
        backend.flush();
    }

    #[test]
    fn enabled_without_features_returns_noop() {
        // When no backend feature is compiled in, we fall back to noop
        // even with a valid-looking config
        let config = MonitorConfig {
            enabled: true,
            dsn: "https://key@sentry.io/123".into(),
            environment: Some("test".into()),
            sample_rate: Some(1.0),
        };
        let backend = create_backend(&config);
        // This is noop on default feature set — should not panic
        backend.report_error("test error", Some("factory test"));
        backend.flush();
    }

    // ── MonitorBackend trait ─────────────────────────────────────────────

    #[test]
    fn trait_is_object_safe() {
        // Verify MonitorBackend can be used as dyn trait object
        let _: Box<dyn MonitorBackend> = Box::new(NoopBackend);
    }

    #[test]
    fn trait_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<NoopBackend>();
    }

    #[test]
    fn boxed_backend_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Box<dyn MonitorBackend>>();
    }
    #[test]
    fn portable_factory_accepts_the_explicit_host_release() {
        let config = MonitorConfig {
            enabled: false,
            ..Default::default()
        };
        let backend = create_backend_with_release(&config, "sakka-fixture@1.2.3");
        backend.report_error("local disabled fixture", None);
        backend.flush();
    }
}
