//! Severity rules shared by log queries and their returned rows.

use crate::logs::{LogCategory, LogSeverity};

pub const FIREWALL_ERROR_REASONS: [&str; 2] = ["tor", "reputation"];
pub const FIREWALL_NOTICE_REASONS: [&str; 1] = ["geo"];
pub const ENCODE_STATUSES: [(&str, LogSeverity); 3] = [
    ("done", LogSeverity::Info),
    ("canceled", LogSeverity::Notice),
    ("failed", LogSeverity::Error),
];

pub fn of_firewall(reason: &str) -> LogSeverity {
    if FIREWALL_ERROR_REASONS.contains(&reason) {
        LogSeverity::Error
    } else if FIREWALL_NOTICE_REASONS.contains(&reason) {
        LogSeverity::Notice
    } else {
        LogSeverity::Warning
    }
}

pub fn of_encode_status(status: &str) -> Option<LogSeverity> {
    ENCODE_STATUSES
        .into_iter()
        .find_map(|(name, severity)| (name == status).then_some(severity))
}

pub fn may_match(category: LogCategory, severities: &[LogSeverity]) -> bool {
    if severities.is_empty() {
        return true;
    }

    match category {
        LogCategory::Audit => severities.contains(&LogSeverity::Info),
        LogCategory::Firewall => [
            LogSeverity::Error,
            LogSeverity::Notice,
            LogSeverity::Warning,
        ]
        .iter()
        .any(|severity| severities.contains(severity)),
        LogCategory::Honeypot => severities.contains(&LogSeverity::Warning),
        LogCategory::Encode => ENCODE_STATUSES
            .iter()
            .any(|(_, severity)| severities.contains(severity)),
    }
}

pub fn encode_statuses(severities: &[LogSeverity]) -> Vec<&'static str> {
    ENCODE_STATUSES
        .into_iter()
        .filter_map(|(status, severity)| {
            (severities.is_empty() || severities.contains(&severity)).then_some(status)
        })
        .collect()
}
