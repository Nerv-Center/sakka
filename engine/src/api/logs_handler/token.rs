//! Encode list bounds and cursor positions. Every request still applies the
//! current actor's visibility filters to all rows and counts.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sakka_db::logs::{LogCategory, LogKey, LogOrder, LogSeverity, RowKey, column_unit};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::api::ApiError;

const TOKEN_MAX_BYTES: usize = 512;
const MAX_CLOCK_SKEW_MS: i64 = 60_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ListToken {
    pub until_ms: i64,
    pub audit_max_id: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<LogCategory>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CursorToken {
    at: i64,
    rank: usize,
    key: RowKey,
    hash: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    skip: Vec<LogCategory>,
}

pub(super) fn encode_list(token: &ListToken) -> String {
    encode_json(token)
}

pub(super) fn decode_list(text: &str, now_ms: i64) -> Result<ListToken, ApiError> {
    let invalid = || ApiError::bad_request("list is not valid");
    let token: ListToken = decode_json(text).ok_or_else(invalid)?;
    if token.until_ms < 0
        || token.until_ms > now_ms.saturating_add(MAX_CLOCK_SKEW_MS)
        || token.audit_max_id < 0
        || has_repeated_categories(&token.skip)
    {
        return Err(invalid());
    }
    Ok(token)
}

pub(super) fn encode_cursor(key: &LogKey, hash: &str, skip: &[LogCategory]) -> String {
    encode_json(&CursorToken {
        at: key.at,
        rank: key.category as usize,
        key: key.row.clone(),
        hash: hash.to_owned(),
        skip: skip.to_vec(),
    })
}

pub(super) fn decode_cursor(
    text: &str,
    list: &ListToken,
    params_hash: impl FnOnce(&str) -> String,
) -> Result<LogKey, ApiError> {
    let invalid = || ApiError::bad_request("cursor is not valid");
    let token: CursorToken = decode_json(text).ok_or_else(invalid)?;
    let &category = LogCategory::ALL.get(token.rank).ok_or_else(invalid)?;
    if matches!(token.key, RowKey::Ip(_)) != (category == LogCategory::Honeypot)
        || token.at.rem_euclid(column_unit(category)) != 0
        || has_repeated_categories(&token.skip)
        || matches!(&token.key, RowKey::Ip(ip) if ip.contains('\0'))
        || token.hash.contains('\0')
    {
        return Err(invalid());
    }
    let mismatched = || ApiError::bad_request("cursor belongs to other filters");
    if token
        .skip
        .iter()
        .any(|category| !list.skip.contains(category))
    {
        return Err(mismatched());
    }

    // Keep the latest list's bounds and verify the filters against the skip
    // set that was in force when the cursor was issued.
    let issued_list = ListToken {
        skip: token.skip,
        ..*list
    };
    if token.hash != params_hash(&encode_list(&issued_list)) {
        return Err(mismatched());
    }

    Ok(LogKey {
        at: token.at,
        category,
        row: token.key,
    })
}

fn has_repeated_categories(categories: &[LogCategory]) -> bool {
    categories
        .iter()
        .enumerate()
        .any(|(index, category)| categories[..index].contains(category))
}

/// Bind the cursor to the list and its normalized filters.
pub(super) fn params_hash(
    list: &str,
    days: i64,
    category: Option<LogCategory>,
    severities: &[LogSeverity],
    q: Option<&str>,
    order: LogOrder,
) -> String {
    let mut severity_names = severities.to_vec();
    severity_names.sort_unstable();
    let severity = severity_names
        .into_iter()
        .map(LogSeverity::as_str)
        .collect::<Vec<_>>()
        .join(",");
    let category = category.map_or("", LogCategory::as_str);
    let q = q.unwrap_or_default();
    let order = order.as_str();
    let context = format!("{list}\n{days}\n{category}\n{severity}\n{q}\n{order}");
    Sha256::digest(context)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn encode_json(token: &impl Serialize) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(token).expect("log tokens contain only JSON values"))
}

fn decode_json<T: DeserializeOwned>(text: &str) -> Option<T> {
    if text.len() > TOKEN_MAX_BYTES {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    // Derived structs can also deserialize from JSON arrays. The token format uses objects.
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}
