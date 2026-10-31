//! Bounded portable history; captured CSV travels inside exact source envelopes.
use sakka_content::{
    content::{
        published_inputs::PostLocation,
        source_envelope::{DocumentDraft, SourceEnvelope},
        table_sources::BindingResolution,
    },
    source_error::SourceError,
};
use sakka_db::post_documents::RevisionRecord;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
pub(super) const MAX_BUNDLE_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_BUNDLE_REVISIONS: usize = 100;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PortableBundle {
    pub version: u8,
    pub post_id: String,
    pub location: PostLocation,
    pub draft_revision: String,
    pub published_revision: Option<String>,
    pub selected_revision: String,
    pub revisions: Vec<RevisionRecord>,
    pub schedule: Option<sakka_db::post_documents::PostSchedule>,
}
fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn invalid() -> SourceError {
    SourceError::Invalid("Invalid portable bundle".into())
}
fn revision(value: &str) -> Option<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == value)
}
impl PortableBundle {
    pub(super) fn validate(&self) -> Result<(), SourceError> {
        if self.version != 1
            || uuid::Uuid::parse_str(&self.post_id)
                .ok()
                .is_none_or(|id| id.to_string() != self.post_id)
        {
            return Err(invalid());
        }
        self.location.validate()?;
        let head = revision(&self.draft_revision).ok_or_else(invalid)?;
        if revision(&self.selected_revision).is_none()
            || self
                .published_revision
                .as_ref()
                .is_some_and(|r| revision(r).is_none())
        {
            return Err(invalid());
        }
        if self.revisions.len() > MAX_BUNDLE_REVISIONS {
            return Err(SourceError::Limit);
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut bytes = 0usize;
        for record in &self.revisions {
            if revision(&record.revision).is_none_or(|r| r > head)
                || !seen.insert(record.revision.as_str())
            {
                return Err(invalid());
            }
            bytes = bytes
                .checked_add(record.raw_post.len())
                .ok_or(SourceError::Limit)?;
            if bytes > MAX_BUNDLE_BYTES {
                return Err(SourceError::Limit);
            }
            record.location.validate()?;
            if sha(record.raw_post.as_bytes()) != record.source_hash {
                return Err(invalid());
            }
            SourceEnvelope::parse(record.raw_post.clone())?;
        }
        if !seen.contains(self.draft_revision.as_str())
            || !seen.contains(self.selected_revision.as_str())
            || self
                .published_revision
                .as_ref()
                .is_some_and(|r| !seen.contains(r.as_str()))
        {
            return Err(invalid());
        }
        if let Some(schedule) = &self.schedule {
            if revision(&schedule.version).is_none()
                || !seen.contains(schedule.saved_revision.as_str())
                || chrono::DateTime::parse_from_rfc3339(&schedule.due_at).is_err()
                || schedule.operation_id.as_ref().is_some_and(|s| {
                    uuid::Uuid::parse_str(s)
                        .ok()
                        .is_none_or(|id| id.to_string() != *s)
                })
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
    pub(super) fn encode(&self) -> Result<Vec<u8>, SourceError> {
        self.validate()?;
        let mut writer = BoundedBytes(Vec::new());
        serde_json::to_writer(&mut writer, self).map_err(|_| SourceError::Limit)?;
        Ok(writer.0)
    }
    pub(super) fn decode(bytes: &[u8]) -> Result<Self, SourceError> {
        if bytes.len() > MAX_BUNDLE_BYTES {
            return Err(SourceError::Limit);
        }
        let bundle: Self = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        bundle.validate()?;
        Ok(bundle)
    }
    pub(super) fn restored_document(&self) -> Result<DocumentDraft, SourceError> {
        self.validate()?;
        let record = self
            .revisions
            .iter()
            .find(|r| r.revision == self.selected_revision)
            .ok_or_else(invalid)?;
        let source = SourceEnvelope::parse(record.raw_post.clone())?;
        let mut draft = source.draft();
        draft.metadata.draft = true;
        for binding in &mut draft.table_sources {
            binding.resolution = BindingResolution::Unresolved;
        }
        Ok(source.apply(&draft)?.draft())
    }
}
struct BoundedBytes(Vec<u8>);
impl std::io::Write for BoundedBytes {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self
            .0
            .len()
            .checked_add(bytes.len())
            .is_none_or(|n| n > MAX_BUNDLE_BYTES)
        {
            return Err(std::io::Error::other(
                "Portable bundle exceeds its size limit",
            ));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bundle() -> PortableBundle {
        let raw = r#"---
title = "Historical" # keep
date = "2026-10-27"
unknown = 17
---
A 😀
"#
        .replace('\n', "\r\n");
        PortableBundle {
            version: 1,
            post_id: "11111111-1111-4111-8111-111111111111".into(),
            location: PostLocation {
                space: "old".into(),
                category: "articles".into(),
                slug: "example".into(),
            },
            draft_revision: "1".into(),
            published_revision: None,
            selected_revision: "1".into(),
            revisions: vec![RevisionRecord {
                revision: "1".into(),
                location: PostLocation {
                    space: "old".into(),
                    category: "articles".into(),
                    slug: "example".into(),
                },
                source_hash: sha(raw.as_bytes()),
                raw_post: raw,
                created_by: 42,
                created_at: 1,
            }],
            schedule: None,
        }
    }
    #[test]
    fn portable_roundtrip_preserves_exact_raw_history() {
        let a = bundle();
        let b = PortableBundle::decode(&a.encode().unwrap()).unwrap();
        assert_eq!(a.revisions, b.revisions);
        assert_eq!(a.selected_revision, b.selected_revision);
    }
    #[test]
    fn portable_corruption_duplicate_and_unknown_fields_fail() {
        let mut b = bundle();
        b.revisions[0].raw_post.push('x');
        assert!(b.validate().is_err());
        let mut b = bundle();
        b.revisions.push(b.revisions[0].clone());
        assert!(b.validate().is_err());
        let mut json = serde_json::to_value(bundle()).unwrap();
        json["endpoint"] = "https://example.com/secret".into();
        assert!(PortableBundle::decode(&serde_json::to_vec(&json).unwrap()).is_err());
    }
    #[test]
    fn portable_limits_apply_before_json_parse() {
        assert!(matches!(
            PortableBundle::decode(&vec![b' '; MAX_BUNDLE_BYTES + 1]),
            Err(SourceError::Limit)
        ));
    }
    #[test]
    fn portable_restore_makes_bindings_unresolved_and_preserves_body() {
        let mut b = bundle();
        let source = SourceEnvelope::parse(b.revisions[0].raw_post.clone()).unwrap();
        let mut draft = source.draft();
        draft.table_sources = vec![sakka_content::content::table_sources::TableBindingV1 {
            version: 1,
            id: "22222222-2222-4222-8222-222222222222".into(),
            connection_id: "33333333-3333-4333-8333-333333333333".into(),
            connection_revision: "2".into(),
            resolution: BindingResolution::Linked,
            snapshot: sakka_content::content::table_sources::TableSnapshotV1 {
                id: "44444444-4444-4444-8444-444444444444".into(),
                csv_utf8: "0012,=1+1\n".into(),
                sha256: sha(b"0012,=1+1\n"),
                fetched_at: "2026-10-27T00:00:00Z".into(),
            },
        }];
        let raw = source.apply(&draft).unwrap().raw().to_string();
        b.revisions[0].source_hash = sha(raw.as_bytes());
        b.revisions[0].raw_post = raw;
        let mut newer = SourceEnvelope::parse(b.revisions[0].raw_post.clone())
            .unwrap()
            .draft();
        newer.body = "Private B\n".into();
        newer.table_sources[0].snapshot.csv_utf8 = "latest,99\n".into();
        newer.table_sources[0].snapshot.sha256 = sha(b"latest,99\n");
        newer.table_sources[0].snapshot.id = "55555555-5555-4555-8555-555555555555".into();
        let raw = SourceEnvelope::from_draft(&newer)
            .unwrap()
            .raw()
            .to_string();
        let mut second = b.revisions[0].clone();
        second.revision = "2".into();
        second.source_hash = sha(raw.as_bytes());
        second.raw_post = raw;
        b.revisions.push(second);
        b.draft_revision = "2".into();
        let restored = b.restored_document().unwrap();
        assert_eq!(restored.body, "A 😀\r\n");
        assert!(restored.frontmatter.raw.contains("unknown = 17"));
        assert!(restored.metadata.draft);
        assert_eq!(
            restored.table_sources[0].resolution,
            BindingResolution::Unresolved
        );
        assert_eq!(restored.table_sources[0].snapshot.csv_utf8, "0012,=1+1\n");
    }
}
