//! Frozen managed post inputs suppress mutable exports without giving the graph storage access.
use crate::{content::source_envelope::SourceEnvelope, source_error::SourceError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
/// The longest file name, in bytes, that common filesystems accept.
const MAX_FILE_NAME: usize = 255;
/// Captured content location; a document UUID is independent of this route.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostLocation {
    pub space: String,
    pub category: String,
    pub slug: String,
}
/// Exact captured source and its derived cache identity, never the current draft.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedPostInput {
    pub post_id: String,
    pub revision: String,
    pub location: PostLocation,
    #[serde(
        serialize_with = "serialize_envelope",
        deserialize_with = "deserialize_envelope"
    )]
    pub envelope: SourceEnvelope,
    pub envelope_hash: String,
    pub virtual_data_hashes: Vec<(String, String)>,
}
/// Public graph inputs plus every managed route that must ignore the filesystem.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedInputOverlay {
    pub suppressed: BTreeSet<PostLocation>,
    pub posts: Vec<PublishedPostInput>,
}
impl PostLocation {
    /// Validate independent path segments without normalizing their spelling.
    pub fn validate(&self) -> Result<(), SourceError> {
        for value in [&self.space, &self.category, &self.slug] {
            if value.len() > 255 {
                return Err(SourceError::Limit);
            }
            if value.is_empty()
                || value == "."
                || value == ".."
                || value
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '/' | '\\'))
            {
                return Err(invalid("Invalid post location"));
            }
        }
        Ok(())
    }
    /// The portable route key when the renderer and a source file can both use this
    /// location. Stored rows may fail this; every write must pass it.
    pub fn route_key(&self) -> anyhow::Result<String> {
        self.validate()?;
        anyhow::ensure!(
            self.slug.len() + ".typ".len() <= MAX_FILE_NAME,
            "Post source file name is too long"
        );
        crate::navigation::routes::output_file(&format!(
            "/{}/{}/{}/",
            self.space, self.category, self.slug
        ))
    }
}
impl PublishedPostInput {
    /// Capture a validated envelope and compute hashes from those exact bytes.
    pub fn new(
        post_id: String,
        revision: String,
        location: PostLocation,
        envelope: SourceEnvelope,
    ) -> Result<Self, SourceError> {
        let envelope_hash = hash(envelope.raw());
        let virtual_data_hashes = data_hashes(&envelope);
        let input = Self {
            post_id,
            revision,
            location,
            envelope,
            envelope_hash,
            virtual_data_hashes,
        };
        input.validate()?;
        Ok(input)
    }
    /// Reject corrupt identifiers, source hashes or independently relabelled data hashes.
    pub fn validate(&self) -> Result<(), SourceError> {
        let id = uuid::Uuid::parse_str(&self.post_id)
            .map_err(|_| invalid("Invalid published document ID"))?;
        if id.to_string() != self.post_id {
            return Err(invalid("Invalid published document ID"));
        }
        let revision = self
            .revision
            .parse::<i64>()
            .map_err(|_| invalid("Invalid published revision"))?;
        if revision <= 0 || revision.to_string() != self.revision {
            return Err(invalid("Invalid published revision"));
        }
        self.location.validate()?;
        if self.envelope_hash != hash(self.envelope.raw())
            || self.virtual_data_hashes != data_hashes(&self.envelope)
        {
            return Err(invalid("Published source hash mismatch"));
        }
        Ok(())
    }
}
impl PublishedInputOverlay {
    /// Validate identities and unique selected routes before graph construction or cache reuse.
    pub fn validate(&self) -> Result<(), SourceError> {
        let mut ids = std::collections::HashSet::new();
        let mut locations = BTreeSet::new();
        for location in &self.suppressed {
            location.validate()?;
        }
        for input in &self.posts {
            input.validate()?;
            if !ids.insert(&input.post_id)
                || !locations.insert(&input.location)
                || !self.suppressed.contains(&input.location)
            {
                return Err(invalid("Duplicate or unsuppressed published input"));
            }
        }
        Ok(())
    }
}
fn hash(raw: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(raw.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn data_hashes(envelope: &SourceEnvelope) -> Vec<(String, String)> {
    let mut hashes: Vec<_> = envelope
        .table_sources()
        .iter()
        .map(|binding| {
            (
                format!("/sakka-data/{}.csv", binding.id),
                binding.snapshot.sha256.clone(),
            )
        })
        .collect();
    hashes.sort();
    hashes
}
fn invalid(message: &str) -> SourceError {
    SourceError::Invalid(message.into())
}

fn serialize_envelope<S: serde::Serializer>(
    envelope: &SourceEnvelope,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(envelope.raw())
}
fn deserialize_envelope<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<SourceEnvelope, D::Error> {
    SourceEnvelope::parse(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_post_input_is_exact_and_rejects_relabelled_hashes() {
        let raw = "---\r\ntitle = \"Public\" # keep\r\ndate = \"2026-10-27\"\r\n---\r\nHello\r\n";
        let input = PublishedPostInput::new(
            uuid::Uuid::new_v4().to_string(),
            "1".into(),
            PostLocation {
                space: "news".into(),
                category: "general".into(),
                slug: "frozen".into(),
            },
            SourceEnvelope::parse(raw.into()).unwrap(),
        )
        .unwrap();
        assert_eq!(input.envelope.raw(), raw);
        input.validate().unwrap();
        let encoded = serde_json::to_string(&input).unwrap();
        let decoded: PublishedPostInput = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, input);
        let mut forged = decoded;
        forged.envelope_hash = "00".repeat(32);
        assert!(forged.validate().is_err());
        let mut overlay = PublishedInputOverlay {
            suppressed: BTreeSet::from([input.location.clone()]),
            posts: vec![input.clone()],
        };
        overlay.validate().unwrap();
        overlay.posts.push(input);
        assert!(overlay.validate().is_err());
    }
}
