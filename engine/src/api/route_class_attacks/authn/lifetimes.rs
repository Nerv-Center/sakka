//! Every request field that holds a lifetime or a count: the share link
//! `ttl_hours`, the API token `expires_in_days`, and invitation `max_uses`
//! on admin create, space-admin create and update.
//!
//! One table test sends each field 0, 1, its maximum, its maximum plus
//! one, `u32::MAX`, `u64::MAX` and `i64::MAX`, and asserts that the server
//! answers every value, that 1 is accepted, and that every accepted value
//! is stored or returned inside the field's documented range. A second test
//! scans the `Deserialize` structs under `engine/src/api` and fails on an
//! integer field named like a lifetime or a count that the table does not
//! list.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use axum::http::{Method, StatusCode};

use super::share_link::{SHARE_LINK_MAX_HOURS, share_path};
use super::{SPACE, now, seed_private_post};
use crate::api::admission_attacks::{Harness, LOCAL, Reply, request};

/// Where a value is sent, and the range an accepted value must land in.
#[derive(Debug, Clone, Copy)]
enum Probe {
    /// Share link hours: the expiry lies between now and the maximum.
    ShareLinkHours,
    /// API token days: the expiry is the requested number of days from now.
    TokenDays,
    /// Admin invitation uses: stored as asked, at least 1.
    AdminInvitationUses,
    /// Space-admin invitation uses: stored between 1 and the space's cap.
    SpaceInvitationUses,
    /// Updated invitation uses: an admin sets any count, stored as asked.
    UpdatedInvitationUses,
}

impl Probe {
    /// The largest value the field documents.
    fn maximum(self) -> u64 {
        match self {
            Probe::ShareLinkHours => SHARE_LINK_MAX_HOURS,
            Probe::TokenDays => u64::from(u32::MAX),
            Probe::AdminInvitationUses
            | Probe::SpaceInvitationUses
            | Probe::UpdatedInvitationUses => i64::MAX as u64,
        }
    }
}

/// Request struct, field, and the routes that read it.
const FIELDS: &[(&str, &str, &[Probe])] = &[
    ("ShareRequest", "ttl_hours", &[Probe::ShareLinkHours]),
    ("CreateTokenRequest", "expires_in_days", &[Probe::TokenDays]),
    (
        "CreateInvitation",
        "max_uses",
        &[Probe::AdminInvitationUses, Probe::SpaceInvitationUses],
    ),
    (
        "UpdateInvitation",
        "max_uses",
        &[Probe::UpdatedInvitationUses],
    ),
];

fn values(probe: Probe) -> Vec<u64> {
    let maximum = probe.maximum();
    let mut values = vec![0, 1, maximum];
    values.extend(maximum.checked_add(1));
    values.extend([u64::from(u32::MAX), u64::MAX, i64::MAX as u64]);
    let mut seen = BTreeSet::new();
    values.retain(|value| seen.insert(*value));
    values
}

/// Send one request as the operator. `Err` when the server dropped it.
async fn send(
    h: &Harness,
    method: Method,
    path: &str,
    body: serde_json::Value,
) -> Result<Reply, String> {
    let task = h.spawn(request(
        method,
        path,
        LOCAL,
        Some(&h.operator_session),
        Some(body),
    ));
    match tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, task).await {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(error)) => Err(format!("the server dropped the request: {error}")),
        Err(_) => Err("no answer".to_owned()),
    }
}

async fn stored_max_uses(h: &Harness, reply: &Reply) -> Result<i64, String> {
    let hash = reply.json()["token_hash"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("no token_hash in {}", reply.body))?;
    sakka_db::invitations::find_by_token_hash(h.pool(), &hash)
        .await
        .unwrap()
        .map(|row| row.max_uses)
        .ok_or_else(|| "the created invitation is not stored".to_owned())
}

/// What the server did with `value`: `Ok(true)` accepted inside the range,
/// `Ok(false)` refused with a 4xx, `Err` anything else.
async fn try_value(h: &Harness, probe: Probe, value: u64) -> Result<bool, String> {
    let before = now();
    let reply =
        match probe {
            Probe::ShareLinkHours => {
                send(
                    h,
                    Method::POST,
                    &share_path(),
                    serde_json::json!({"ttl_hours": value}),
                )
                .await?
            }
            Probe::TokenDays => send(
                h,
                Method::POST,
                "/auth/tokens",
                serde_json::json!({"name": format!("lifetime-{value}"), "expires_in_days": value}),
            )
            .await?,
            Probe::AdminInvitationUses => {
                send(
                    h,
                    Method::POST,
                    "/admin/invitations",
                    serde_json::json!({"role": "user", "max_uses": value}),
                )
                .await?
            }
            Probe::SpaceInvitationUses => {
                send(
                    h,
                    Method::POST,
                    &format!("/spaces/{SPACE}/invitations"),
                    serde_json::json!({"role": "author", "max_uses": value}),
                )
                .await?
            }
            Probe::UpdatedInvitationUses => {
                let created = send(
                    h,
                    Method::POST,
                    "/admin/invitations",
                    serde_json::json!({"role": "user"}),
                )
                .await?;
                if created.status != StatusCode::OK {
                    return Err(format!(
                        "could not create the invitation to update: {}",
                        created.body
                    ));
                }
                let hash = created.json()["token_hash"].as_str().unwrap().to_owned();
                let updated = send(
                    h,
                    Method::POST,
                    "/admin/invitations/update",
                    serde_json::json!({"token_hash": hash, "max_uses": value}),
                )
                .await?;
                if updated.status.is_client_error() {
                    return Ok(false);
                }
                if updated.status != StatusCode::OK {
                    return Err(format!("answered {}: {}", updated.status, updated.body));
                }
                let stored = sakka_db::invitations::find_by_token_hash(h.pool(), &hash)
                    .await
                    .unwrap()
                    .map(|row| row.max_uses);
                return match stored {
                    Some(stored) if i128::from(stored) == i128::from(value) => Ok(true),
                    other => Err(format!("stored max_uses {other:?}")),
                };
            }
        };
    let after = now();
    if reply.status.is_client_error() {
        return Ok(false);
    }
    if reply.status != StatusCode::OK {
        return Err(format!("answered {}: {}", reply.status, reply.body));
    }
    let json = reply.json();
    match probe {
        Probe::ShareLinkHours => {
            let expires_at = json["expires_at"]
                .as_u64()
                .ok_or_else(|| format!("no expiry in {}", reply.body))?;
            let latest = after + SHARE_LINK_MAX_HOURS * 3600;
            if !(before..=latest).contains(&expires_at) {
                return Err(format!("expiry {expires_at} outside [{before}, {latest}]"));
            }
        }
        Probe::TokenDays => {
            let expires_at = json["expires_at"]
                .as_i64()
                .ok_or_else(|| format!("no expiry in {}", reply.body))?;
            let lifetime = i128::from(value) * 86_400;
            let earliest = i128::from(before) + lifetime;
            let latest = i128::from(after) + lifetime;
            if !(earliest..=latest).contains(&i128::from(expires_at)) {
                return Err(format!(
                    "expiry {expires_at} outside [{earliest}, {latest}]"
                ));
            }
        }
        Probe::AdminInvitationUses => {
            let stored = stored_max_uses(h, &reply).await?;
            let expected = i128::from(value).max(1);
            if i128::from(stored) != expected {
                return Err(format!("stored max_uses {stored}, expected {expected}"));
            }
        }
        Probe::SpaceInvitationUses => {
            let stored = stored_max_uses(h, &reply).await?;
            let cap = sakka_db::settings::invite_max_uses_cap(h.pool(), SPACE).await;
            if !(1..=cap).contains(&stored) {
                return Err(format!("stored max_uses {stored} outside [1, {cap}]"));
            }
        }
        Probe::UpdatedInvitationUses => unreachable!("checked above"),
    }
    Ok(true)
}

#[tokio::test]
async fn every_lifetime_and_count_from_a_request_stays_in_its_range() {
    let h = Harness::new().await;
    seed_private_post(&h).await;
    let mut wrong = Vec::new();
    for (request_struct, field, probes) in FIELDS {
        for &route in *probes {
            for value in values(route) {
                match try_value(&h, route, value).await {
                    Ok(true) => {}
                    Ok(false) if value != 1 => {}
                    Ok(false) => wrong.push(format!(
                        "{request_struct}.{field} via {route:?}: the ordinary value 1 was refused"
                    )),
                    Err(reason) => wrong.push(format!(
                        "{request_struct}.{field} via {route:?} = {value}: {reason}"
                    )),
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "lifetimes and counts outside their range:\n  {}",
        wrong.join("\n  ")
    );
}

/// Test-only modules: `#[cfg(test)]` declarations of `mod name;` in `file`,
/// as the paths their sources live at.
fn test_module_paths(file: &Path, source: &str) -> Vec<PathBuf> {
    let declaration = regex::Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;").unwrap();
    let base = match file.file_name().and_then(|name| name.to_str()) {
        Some("mod.rs" | "lib.rs" | "main.rs") => file.parent().unwrap().to_path_buf(),
        _ => file.with_extension(""),
    };
    let lines: Vec<&str> = source.lines().collect();
    let mut paths = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !is_test_cfg(line) {
            continue;
        }
        if let Some(next) = lines.get(index + 1)
            && let Some(name) = declaration.captures(next)
        {
            paths.push(base.join(format!("{}.rs", &name[1])));
            paths.push(base.join(&name[1]));
        }
    }
    paths
}

fn is_test_cfg(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("#[cfg(") && line.contains("test") && !line.contains("not(test)")
}

/// `source` without its inline test modules, which by convention close the
/// file.
fn without_inline_tests(source: &str) -> String {
    let inline = regex::Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{").unwrap();
    let lines: Vec<&str> = source.lines().collect();
    let end = lines
        .iter()
        .enumerate()
        .position(|(index, line)| {
            is_test_cfg(line)
                && lines
                    .get(index + 1)
                    .is_some_and(|next| inline.is_match(next))
        })
        .unwrap_or(lines.len());
    lines[..end].join("\n")
}

/// Integer fields of `Deserialize` structs in `source` named like a
/// lifetime or a count, as (struct, field).
fn lifetime_fields(source: &str) -> Vec<(String, String)> {
    let structure = regex::Regex::new(r"\bstruct\s+(\w+)\s*(\{|\(|;|<)").unwrap();
    let field = regex::Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:\s*(.+?),?\s*$").unwrap();
    let integer =
        regex::Regex::new(r"\b(u8|u16|u32|u64|u128|usize|i8|i16|i32|i64|i128|isize)\b").unwrap();
    let lines: Vec<&str> = source.lines().collect();
    let mut found = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index].trim();
        if !line.starts_with("#[derive(") {
            index += 1;
            continue;
        }
        let mut derive = line.to_owned();
        while !derive.contains(")]") && index + 1 < lines.len() {
            index += 1;
            derive.push_str(lines[index].trim());
        }
        index += 1;
        if !derive.contains("Deserialize") {
            continue;
        }
        while index < lines.len() {
            let next = lines[index].trim();
            if next.starts_with("#[") || next.starts_with("//") || next.is_empty() {
                index += 1;
            } else {
                break;
            }
        }
        let Some(head) = lines.get(index).and_then(|line| structure.captures(line)) else {
            continue;
        };
        let name = head[1].to_owned();
        if !lines[index].contains('{') {
            continue;
        }
        let mut depth =
            lines[index].matches('{').count() as i64 - lines[index].matches('}').count() as i64;
        index += 1;
        while index < lines.len() && depth > 0 {
            let line = lines[index];
            if depth == 1
                && !line.trim_start().starts_with("//")
                && !line.trim_start().starts_with('#')
                && let Some(captures) = field.captures(line)
            {
                let field_name = &captures[1];
                let lifetime_name = field_name.ends_with("_hours")
                    || field_name.ends_with("_days")
                    || field_name.ends_with("_secs")
                    || field_name.starts_with("ttl")
                    || field_name.ends_with("max_uses");
                if lifetime_name && integer.is_match(&captures[2]) {
                    found.push((name.clone(), field_name.to_owned()));
                }
            }
            depth += line.matches('{').count() as i64 - line.matches('}').count() as i64;
            index += 1;
        }
    }
    found
}

#[test]
fn the_field_scan_finds_integer_lifetimes_and_counts() {
    let source = "#[derive(Debug, Deserialize)]\n#[serde(deny_unknown_fields)]\n\
                  pub struct Example {\n    /// Hours.\n    pub ttl_hours: Option<u64>,\n    \
                  pub name: String,\n    pub retry_secs: u32,\n    pub label_days: String,\n}\n\
                  #[derive(Serialize)]\npub struct Out {\n    pub max_uses: i64,\n}\n";
    assert_eq!(
        lifetime_fields(source),
        vec![
            ("Example".to_owned(), "ttl_hours".to_owned()),
            ("Example".to_owned(), "retry_secs".to_owned()),
        ]
    );
}

#[test]
fn every_lifetime_or_count_in_a_request_is_in_the_range_table() {
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("api");
    let files: Vec<(PathBuf, String)> = walkdir::WalkDir::new(&api)
        .into_iter()
        .map(|entry| entry.unwrap())
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "rs")
        })
        .map(|entry| {
            let path = entry.path().to_path_buf();
            let source = std::fs::read_to_string(&path).unwrap();
            (path, source)
        })
        .collect();
    let test_only: Vec<PathBuf> = files
        .iter()
        .flat_map(|(path, source)| test_module_paths(path, source))
        .collect();
    let mut found = BTreeSet::new();
    for (path, source) in &files {
        let test_named = path.components().any(|part| {
            let part = part.as_os_str().to_string_lossy();
            let stem = part.trim_end_matches(".rs");
            stem == "tests" || stem.ends_with("_tests") || stem.ends_with("_test")
        });
        if test_named || test_only.iter().any(|excluded| path.starts_with(excluded)) {
            continue;
        }
        for (request_struct, field) in lifetime_fields(&without_inline_tests(source)) {
            let file = path.strip_prefix(&api).unwrap().display().to_string();
            found.insert((request_struct, field, file));
        }
    }
    let listed: BTreeSet<(String, String)> = FIELDS
        .iter()
        .map(|(request_struct, field, _)| ((*request_struct).to_owned(), (*field).to_owned()))
        .collect();
    let unlisted: Vec<String> = found
        .iter()
        .filter(|(request_struct, field, _)| {
            !listed.contains(&(request_struct.clone(), field.clone()))
        })
        .map(|(request_struct, field, file)| format!("{request_struct}.{field} in {file}"))
        .collect();
    let present: BTreeSet<(String, String)> = found
        .iter()
        .map(|(request_struct, field, _)| (request_struct.clone(), field.clone()))
        .collect();
    let stale: Vec<&(String, String)> = listed.difference(&present).collect();
    assert!(
        unlisted.is_empty() && stale.is_empty(),
        "request fields with a lifetime or a count missing from the range table: {unlisted:?}; \
         table rows no request struct has any more: {stale:?}"
    );
}
