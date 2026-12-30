use baitai_types::{BaitaiJobView, JobStatus};
use sakka_db::firewall::ConnectionLogEntry;
use sakka_db::honeypot::HoneypotEntry;
use sakka_db::logs::{AT_PER_SECOND, LogCategory, LogKey, LogOrder, LogSeverity, RowKey, at_to_ms};

use crate::api::audit_handler::AuditEntry;
use crate::api::logs_handler::{LogRow, merge::take_page};

const TIME: i64 = 20 * AT_PER_SECOND;

fn row(category: LogCategory, at: i64, id: i64) -> (LogKey, LogRow) {
    let ms = at_to_ms(at);
    let seconds = at.div_euclid(AT_PER_SECOND);
    let ip = format!("2001:DB8::{id}");
    let row = match category {
        LogCategory::Audit => LogRow::Audit {
            severity: LogSeverity::Info,
            at: ms,
            audit: AuditEntry {
                id,
                user_id: None,
                username: None,
                account_id: None,
                action: String::new(),
                resource_type: None,
                resource_id: None,
                detail: None,
                ip_addr: None,
                created_at: seconds,
            },
        },
        LogCategory::Firewall => LogRow::Firewall {
            severity: LogSeverity::Warning,
            at: ms,
            firewall: ConnectionLogEntry {
                id,
                ip: ip.clone(),
                reason: "vpn".into(),
                score: None,
                provider: String::new(),
                country: None,
                hits: 1,
                first_seen: String::new(),
                last_seen: String::new(),
            },
        },
        LogCategory::Honeypot => LogRow::Honeypot {
            severity: LogSeverity::Warning,
            at: ms,
            honeypot: HoneypotEntry {
                ip: ip.clone(),
                user_agent: String::new(),
                hits: 1,
                first_seen: seconds,
                last_seen: seconds,
            },
        },
        LogCategory::Encode => LogRow::Encode {
            severity: LogSeverity::Info,
            at: ms,
            encode: BaitaiJobView {
                id,
                media_filename: "photo.png".into(),
                space: None,
                backend: String::new(),
                kind: "avif".into(),
                status: JobStatus::Done,
                progress: 100,
                attempts: 1,
                last_error: None,
                created_at: seconds,
                completed_at: Some(seconds),
                claimed_at: None,
                params: None,
                output_path: None,
                outputs: vec![],
                error_log: None,
                source_specs: None,
            },
        },
    };
    let key = LogKey {
        at,
        category,
        row: match category {
            LogCategory::Honeypot => RowKey::Ip(ip),
            _ => RowKey::Id(id),
        },
    };
    (key, row)
}

fn row_identity(row: &LogRow) -> (LogCategory, RowKey) {
    match row {
        LogRow::Audit { audit, .. } => (LogCategory::Audit, RowKey::Id(audit.id)),
        LogRow::Firewall { firewall, .. } => (LogCategory::Firewall, RowKey::Id(firewall.id)),
        LogRow::Honeypot { honeypot, .. } => {
            (LogCategory::Honeypot, RowKey::Ip(honeypot.ip.clone()))
        }
        LogRow::Encode { encode, .. } => (LogCategory::Encode, RowKey::Id(encode.id)),
    }
}

#[test]
fn rows_merge_by_time_then_source_then_key() {
    use LogCategory::{Audit, Encode, Firewall, Honeypot};
    let entries = || {
        vec![
            row(Firewall, TIME, 90),
            row(Audit, TIME, 8),
            row(Encode, TIME, 2),
            row(Firewall, TIME + 1, 1),
            row(Honeypot, TIME, 3),
            row(Audit, TIME + AT_PER_SECOND, 2),
            row(Honeypot, TIME, 10),
            row(Audit, TIME, 1),
        ]
    };
    let expected = [
        (Audit, RowKey::Id(2)),
        (Firewall, RowKey::Id(1)),
        (Encode, RowKey::Id(2)),
        (Honeypot, RowKey::Ip("2001:DB8::3".into())),
        (Honeypot, RowKey::Ip("2001:DB8::10".into())),
        (Firewall, RowKey::Id(90)),
        (Audit, RowKey::Id(8)),
        (Audit, RowKey::Id(1)),
    ];
    let (page, _) = take_page(entries(), LogOrder::Desc, expected.len());
    assert!(page.iter().map(row_identity).eq(expected.iter().cloned()));
    let (page, _) = take_page(entries(), LogOrder::Asc, expected.len());
    assert!(page.iter().map(row_identity).eq(expected.into_iter().rev()));
}

#[test]
fn the_next_key_comes_only_with_a_full_page() {
    use LogCategory::Audit;
    let entries = || (1..=3).map(|id| row(Audit, TIME, id)).collect();
    for (limit, expected) in [(0, None), (2, Some(2)), (3, Some(1)), (4, None)] {
        let (page, next) = take_page(entries(), LogOrder::Desc, limit);
        assert_eq!(page.len(), limit.min(3));
        assert_eq!(next, expected.map(|id| row(Audit, TIME, id).0));
    }
    let (page, next) = take_page(Vec::new(), LogOrder::Asc, 1);
    assert!(page.is_empty());
    assert_eq!(next, None);
}
