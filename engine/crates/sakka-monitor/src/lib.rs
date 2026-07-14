//! Error reporting for Sakka.
//!
//! Ships with a noop backend by default (zero overhead). Enable a backend
//! via feature flags:
//!
//! - `--features sentry`  → Sentry / Bugsink (Sentry-compatible DSN)
//! - `--features log`     → stdout via tracing (for dev)
//!
//! Bugsink uses the Sentry SDK under the hood — just point the DSN at your
//! Bugsink instance instead of sentry.io.

use serde::Deserialize;

// ── Config ──────────────────────────────────────────────────────────────────

/// `[monitoring]` section in sakka.toml.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct MonitorConfig {
    /// Enable error reporting. Default false.
    pub enabled: bool,
    /// DSN / endpoint URL for the error reporting service.
    pub dsn: String,
    /// Optional environment tag (e.g. "production", "staging").
    pub environment: Option<String>,
    /// Sample rate for error events (0.0–1.0). Default 1.0.
    pub sample_rate: Option<f32>,
}

// ── Backend trait ────────────────────────────────────────────────────────────

/// Trait implemented by each error reporting backend.
pub trait MonitorBackend: Send + Sync {
    /// Report an error with a message and optional metadata.
    fn report_error(&self, message: &str, context: Option<&str>);

    /// Flush any buffered events (call before shutdown).
    fn flush(&self);
}

// ── Noop backend (default, zero overhead) ───────────────────────────────────

/// Does nothing. Used when no feature is enabled or monitoring is disabled.
pub struct NoopBackend;

impl MonitorBackend for NoopBackend {
    #[inline]
    fn report_error(&self, _message: &str, _context: Option<&str>) {}

    #[inline]
    fn flush(&self) {}
}

// ── Sentry backend ──────────────────────────────────────────────────────────

#[cfg(feature = "sentry")]
mod sentry_backend {
    use super::*;

    /// Guard that keeps the Sentry client alive. Drop it on shutdown.
    pub struct SentryBackend {
        _guard: sentry::ClientInitGuard,
    }

    impl SentryBackend {
        pub fn init(config: &MonitorConfig) -> Self {
            let guard = sentry::init(sentry::ClientOptions {
                dsn: config.dsn.parse().ok(),
                environment: config.environment.clone().map(Into::into),
                sample_rate: config.sample_rate.unwrap_or(1.0),
                release: Some(env!("CARGO_PKG_VERSION").into()),
                ..Default::default()
            });
            Self { _guard: guard }
        }
    }

    impl MonitorBackend for SentryBackend {
        fn report_error(&self, message: &str, context: Option<&str>) {
            sentry::with_scope(
                |scope| {
                    if let Some(ctx) = context {
                        scope.set_extra("context", ctx.into());
                    }
                },
                || sentry::capture_message(message, sentry::Level::Error),
            );
        }

        fn flush(&self) {
            // sentry 0.48 removed the free `sentry::flush`; flush through the
            // current hub's client instead (no-op when uninitialised).
            if let Some(client) = sentry::Hub::current().client() {
                client.flush(Some(std::time::Duration::from_secs(2)));
            }
        }
    }
}

// ── Log backend (tracing) ───────────────────────────────────────────────────

#[cfg(feature = "log")]
mod log_backend {
    use super::*;

    pub struct LogBackend;

    impl MonitorBackend for LogBackend {
        fn report_error(&self, message: &str, context: Option<&str>) {
            if let Some(ctx) = context {
                tracing::error!(context = ctx, "{}", message);
            } else {
                tracing::error!("{}", message);
            }
        }

        fn flush(&self) {}
    }
}

// ── Factory ─────────────────────────────────────────────────────────────────

/// Create the appropriate backend based on config and compiled features.
pub fn create_backend(config: &MonitorConfig) -> Box<dyn MonitorBackend> {
    if !config.enabled || config.dsn.is_empty() {
        return Box::new(NoopBackend);
    }

    #[cfg(feature = "sentry")]
    {
        return Box::new(sentry_backend::SentryBackend::init(config));
    }

    #[cfg(feature = "log")]
    {
        return Box::new(log_backend::LogBackend);
    }

    #[cfg(not(any(feature = "sentry", feature = "log")))]
    {
        Box::new(NoopBackend)
    }
}

// ── Tests ───────────────────────────────────────────────────────────────────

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
}
