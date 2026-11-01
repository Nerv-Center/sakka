use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct BuildCache {
    pub posts: HashMap<String, CachedPost>,
    /// OG image input hashes — skip regeneration when inputs haven't changed.
    #[serde(default)]
    pub og_hashes: HashMap<String, u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CachedPost {
    pub hash: u64,
    pub html: String,
}

impl BuildCache {
    pub fn load(project_dir: &Path) -> Self {
        let path = project_dir.join(".sakka-cache");
        if let Ok(content) = std::fs::read_to_string(&path) {
            serde_json::from_str(&content).unwrap_or_default()
        } else {
            Self::default()
        }
    }

    pub fn save(&self, project_dir: &Path) -> anyhow::Result<()> {
        let path = project_dir.join(".sakka-cache");
        let content = serde_json::to_string(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    pub fn get(&self, key: &str, hash: u64) -> Option<&str> {
        self.posts
            .get(key)
            .filter(|cached| cached.hash == hash)
            .map(|cached| cached.html.as_str())
    }

    pub fn insert(&mut self, key: String, hash: u64, html: String) {
        self.posts.insert(key, CachedPost { hash, html });
    }
}

/// Hash multiple parts without allocating a single merged String.
/// Each part is hashed with a null separator for domain separation.
pub fn multi_hash(parts: &[&str]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            b'\0'.hash(&mut hasher);
        }
        part.hash(&mut hasher);
    }
    hasher.finish()
}

/// The input hash of one compiled post. The engine version stands for the
/// built-in helper, the sanitizer and Typst, none of which are read from the
/// project, so an upgrade compiles every post again. `captured_parts` holds a
/// managed post's envelope hash and its virtual data paths and hashes.
pub fn compile_hash(
    engine_version: &str,
    helper_hash: &str,
    spoiler_labels_json: &str,
    media_base: &str,
    body: &str,
    captured_parts: &[&str],
) -> u64 {
    let mut parts = vec![
        "isolated-compiler-v2",
        engine_version,
        helper_hash,
        spoiler_labels_json,
        media_base,
        body,
    ];
    parts.extend_from_slice(captured_parts);
    multi_hash(&parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_insert_and_get() {
        let mut cache = BuildCache::default();
        cache.insert("blog/hello".into(), 42, "<p>hi</p>".into());
        assert_eq!(cache.get("blog/hello", 42), Some("<p>hi</p>"));
    }

    #[test]
    fn cache_get_wrong_hash_returns_none() {
        let mut cache = BuildCache::default();
        cache.insert("blog/hello".into(), 42, "<p>hi</p>".into());
        assert_eq!(cache.get("blog/hello", 99), None);
    }

    #[test]
    fn cache_get_missing_key_returns_none() {
        let cache = BuildCache::default();
        assert_eq!(cache.get("nonexistent", 1), None);
    }

    #[test]
    fn cache_insert_overwrites() {
        let mut cache = BuildCache::default();
        cache.insert("k".into(), 1, "old".into());
        cache.insert("k".into(), 2, "new".into());
        assert_eq!(cache.get("k", 1), None);
        assert_eq!(cache.get("k", 2), Some("new"));
    }

    #[test]
    fn cache_roundtrip_json() {
        let mut cache = BuildCache::default();
        cache.insert("a".into(), 1, "<p>a</p>".into());
        cache.insert("b".into(), 2, "<p>b</p>".into());

        let json = serde_json::to_string(&cache).unwrap();
        let loaded: BuildCache = serde_json::from_str(&json).unwrap();

        assert_eq!(loaded.get("a", 1), Some("<p>a</p>"));
        assert_eq!(loaded.get("b", 2), Some("<p>b</p>"));
        assert_eq!(loaded.get("a", 99), None);
    }

    #[test]
    fn compile_hash_changes_with_captured_inputs() {
        let hash = |captured: &[&str]| {
            compile_hash("1.0.0", "helpers", "[]", "/media", "= Body", captured)
        };
        assert_ne!(hash(&[]), hash(&["envelope"]));
        assert_ne!(
            hash(&["envelope", "data.csv", "a"]),
            hash(&["envelope", "data.csv", "b"])
        );
    }

    #[test]
    fn compile_hash_changes_with_the_engine_version() {
        let hash = |version| compile_hash(version, "helpers", "[]", "/media", "= Body", &[]);
        assert_eq!(hash("1.0.0"), hash("1.0.0"));
        assert_ne!(hash("1.0.0"), hash("1.0.1"));
    }

    #[test]
    fn multi_hash_deterministic() {
        let a = multi_hash(&["hello", "world"]);
        let b = multi_hash(&["hello", "world"]);
        assert_eq!(a, b);
    }

    #[test]
    fn multi_hash_order_matters() {
        let a = multi_hash(&["hello", "world"]);
        let b = multi_hash(&["world", "hello"]);
        assert_ne!(a, b);
    }

    #[test]
    fn multi_hash_domain_separation() {
        // "ab" + "c" must differ from "a" + "bc" thanks to null separator
        let a = multi_hash(&["ab", "c"]);
        let b = multi_hash(&["a", "bc"]);
        assert_ne!(a, b);
    }

    #[test]
    fn multi_hash_empty_parts() {
        let a = multi_hash(&[]);
        let b = multi_hash(&[""]);
        let c = multi_hash(&["", ""]);
        // All three should be distinct
        assert_ne!(a, b);
        assert_ne!(b, c);
    }
}
