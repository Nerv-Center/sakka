use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct BuildCache {
    pub posts: HashMap<String, CachedPost>,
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

pub fn content_hash(content: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut hasher);
    hasher.finish()
}
