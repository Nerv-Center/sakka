use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use super::ApiError;
use crate::serve::AppState;

const INDEX_URL: &str = "https://packages.typst.org/preview/index.json";
const CACHE_TTL: Duration = Duration::from_secs(3600); // 1 hour
const INDEX_FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_PER_PAGE: usize = 24;
const MAX_PER_PAGE: usize = 100;

/// A single package from the Typst Universe index.
#[derive(Clone, Serialize, schemars::JsonSchema)]
pub struct PackageInfo {
    pub name: String,
    pub version: String,
    pub entrypoint: String,
    pub description: String,
    pub authors: Vec<String>,
    pub license: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub categories: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub keywords: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compiler: Option<String>,
    pub installed: bool,
}

/// Paginated response for package search.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PackageListResponse {
    pub packages: Vec<PackageInfo>,
    pub total: usize,
    pub page: usize,
    pub per_page: usize,
    pub categories: Vec<String>,
}

/// Query params for GET /api/packages.
#[derive(Deserialize)]
pub struct PackageQuery {
    pub q: Option<String>,
    pub category: Option<String>,
    pub page: Option<usize>,
    pub per_page: Option<usize>,
}

/// Raw entry from the Typst Universe index.json.
#[derive(Deserialize)]
struct RawPackage {
    name: String,
    version: String,
    entrypoint: Option<String>,
    description: Option<String>,
    authors: Option<Vec<String>>,
    license: Option<String>,
    categories: Option<Vec<String>>,
    keywords: Option<Vec<String>>,
    repository: Option<String>,
    #[serde(rename = "updatedAt")]
    updated_at: Option<i64>,
    compiler: Option<String>,
}

/// Cached, deduplicated package index.
struct CachedIndex {
    packages: Vec<PackageEntry>,
    categories: Vec<String>,
    fetched_at: Instant,
}

/// Internal representation (without install status).
#[derive(Clone)]
struct PackageEntry {
    name: String,
    version: String,
    entrypoint: String,
    description: String,
    authors: Vec<String>,
    license: String,
    categories: Vec<String>,
    keywords: Vec<String>,
    repository: Option<String>,
    updated_at: Option<i64>,
    compiler: Option<String>,
}

pub struct PackageCache {
    /// None: there is no index to read, and every lookup takes the fallbacks.
    index_url: Option<String>,
    fetch_timeout: Duration,
    inner: Mutex<Option<CachedIndex>>,
}

impl PackageCache {
    pub fn new() -> Self {
        Self::reading(Some(INDEX_URL.to_string()), INDEX_FETCH_TIMEOUT)
    }

    /// For tests, which must not depend on packages.typst.org.
    #[cfg(test)]
    pub(crate) fn offline() -> Self {
        Self::reading(None, INDEX_FETCH_TIMEOUT)
    }

    fn reading(index_url: Option<String>, fetch_timeout: Duration) -> Self {
        Self {
            index_url,
            fetch_timeout,
            inner: Mutex::new(None),
        }
    }

    /// Get the cached index, refreshing if stale or missing.
    /// Returns stale data on fetch failure.
    fn get_or_refresh(&self) -> Result<(Vec<PackageEntry>, Vec<String>), ApiError> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());

        // Return cached if still fresh
        if let Some(ref cached) = *guard
            && cached.fetched_at.elapsed() < CACHE_TTL
        {
            return Ok((cached.packages.clone(), cached.categories.clone()));
        }

        // Try to fetch fresh data
        let fetched = match self.index_url.as_deref() {
            Some(url) => fetch_and_dedup(url, self.fetch_timeout),
            None => Err("no package index is configured".to_string()),
        };
        match fetched {
            Ok((packages, categories)) => {
                *guard = Some(CachedIndex {
                    packages: packages.clone(),
                    categories: categories.clone(),
                    fetched_at: Instant::now(),
                });
                Ok((packages, categories))
            }
            Err(e) => {
                // Return stale cache if available
                if let Some(ref cached) = *guard {
                    eprintln!("Package index fetch failed, using stale cache: {}", e);
                    Ok((cached.packages.clone(), cached.categories.clone()))
                } else {
                    Err(ApiError::bad_request(format!(
                        "Failed to fetch package index: {}",
                        e
                    )))
                }
            }
        }
    }

    /// Look up latest version and description for packages by name.
    /// Returns empty map on index fetch failure (callers should use fallbacks).
    pub fn lookup_packages(&self, names: &[&str]) -> HashMap<String, (String, String)> {
        let Ok((entries, _)) = self.get_or_refresh() else {
            return HashMap::new();
        };
        entries
            .into_iter()
            .filter(|e| names.contains(&e.name.as_str()))
            .map(|e| (e.name, (e.version, e.description)))
            .collect()
    }
}

/// Fetch the index and deduplicate to latest version per package name.
///
/// `timeout` covers the whole fetch, from the DNS lookup to the end of the
/// body. ureq sets no timeout by default, and the cache holds its lock while
/// it fetches, so a server that never answers would otherwise keep this
/// blocking thread and every later package request waiting forever.
fn fetch_and_dedup(
    index_url: &str,
    timeout: Duration,
) -> Result<(Vec<PackageEntry>, Vec<String>), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .into();
    let response = agent
        .get(index_url)
        .call()
        .map_err(|e| format!("HTTP request failed: {}", e))?;

    let text = response
        .into_body()
        .read_to_string()
        .map_err(|e| format!("Read body failed: {}", e))?;

    let body: Vec<RawPackage> =
        serde_json::from_str(&text).map_err(|e| format!("JSON parse failed: {}", e))?;

    // Group by name, keep highest version
    let mut by_name: HashMap<String, PackageEntry> = HashMap::new();
    let mut all_categories = std::collections::BTreeSet::new();

    for raw in body {
        let cats = raw.categories.unwrap_or_default();
        for c in &cats {
            all_categories.insert(c.clone());
        }

        let entry = PackageEntry {
            name: raw.name.clone(),
            version: raw.version.clone(),
            entrypoint: raw.entrypoint.unwrap_or_else(|| "lib.typ".into()),
            description: raw.description.unwrap_or_default(),
            authors: raw.authors.unwrap_or_default(),
            license: raw.license.unwrap_or_default(),
            categories: cats,
            keywords: raw.keywords.unwrap_or_default(),
            repository: raw.repository,
            updated_at: raw.updated_at,
            compiler: raw.compiler,
        };

        by_name
            .entry(raw.name)
            .and_modify(|existing| {
                if compare_versions(&entry.version, &existing.version)
                    == std::cmp::Ordering::Greater
                {
                    *existing = entry.clone();
                }
            })
            .or_insert(entry);
    }

    let mut packages: Vec<PackageEntry> = by_name.into_values().collect();
    packages.sort_by(|a, b| a.name.cmp(&b.name));

    let categories: Vec<String> = all_categories.into_iter().collect();

    Ok((packages, categories))
}

/// Compare two semver-like version strings (e.g. "1.2.3" vs "1.3.0").
pub(crate) fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> (u32, u32, u32) {
        let mut parts = s.split('.');
        let major = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        (major, minor, patch)
    };
    parse(a).cmp(&parse(b))
}

/// GET /api/packages — search/browse the Typst Universe package index.
pub async fn search_packages(
    State(state): State<Arc<AppState>>,
    Query(params): Query<PackageQuery>,
) -> Result<Json<PackageListResponse>, ApiError> {
    let (entries, categories) = tokio::task::spawn_blocking({
        let cache = state.package_cache.clone();
        move || cache.get_or_refresh()
    })
    .await
    .map_err(|e| ApiError::bad_request(format!("Task join error: {}", e)))??;

    let lib_dir = state.project_dir.join("lib");

    // Filter by search query and category
    let query_lower = params.q.as_deref().unwrap_or("").to_lowercase();
    let category_filter = params.category.as_deref().unwrap_or("");

    let filtered: Vec<PackageInfo> = entries
        .into_iter()
        .filter(|p| {
            if !category_filter.is_empty() && !p.categories.iter().any(|c| c == category_filter) {
                return false;
            }
            if !query_lower.is_empty() {
                let name_match = p.name.to_lowercase().contains(&query_lower);
                let desc_match = p.description.to_lowercase().contains(&query_lower);
                let kw_match = p
                    .keywords
                    .iter()
                    .any(|k| k.to_lowercase().contains(&query_lower));
                return name_match || desc_match || kw_match;
            }
            true
        })
        .map(|p| {
            let installed = lib_dir.join(format!("{}.typ", p.name)).exists();
            PackageInfo {
                name: p.name,
                version: p.version,
                entrypoint: p.entrypoint,
                description: p.description,
                authors: p.authors,
                license: p.license,
                categories: p.categories,
                keywords: p.keywords,
                repository: p.repository,
                updated_at: p.updated_at,
                compiler: p.compiler,
                installed,
            }
        })
        .collect();

    let total = filtered.len();
    // Not routed through `api::pagination`: these are `usize` page/per_page
    // params (negatives are rejected during deserialization) paging an
    // in-memory Vec, not a SQL `LIMIT`/`OFFSET` pair.
    let per_page = params
        .per_page
        .unwrap_or(DEFAULT_PER_PAGE)
        .min(MAX_PER_PAGE);
    let page = params.page.unwrap_or(1).max(1);
    let skip = (page - 1) * per_page;

    let packages = filtered.into_iter().skip(skip).take(per_page).collect();

    Ok(Json(PackageListResponse {
        packages,
        total,
        page,
        per_page,
        categories,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert_eq!(
            compare_versions("1.2.3", "1.2.3"),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            compare_versions("1.3.0", "1.2.9"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(compare_versions("0.9.0", "1.0.0"), std::cmp::Ordering::Less);
        assert_eq!(
            compare_versions("2.0.0", "1.99.99"),
            std::cmp::Ordering::Greater
        );
    }

    #[test]
    fn dedup_keeps_latest() {
        // Simulate two versions of the same package
        let raw = vec![
            RawPackage {
                name: "test-pkg".into(),
                version: "0.1.0".into(),
                entrypoint: Some("lib.typ".into()),
                description: Some("old".into()),
                authors: None,
                license: None,
                categories: None,
                keywords: None,
                repository: None,
                updated_at: None,
                compiler: None,
            },
            RawPackage {
                name: "test-pkg".into(),
                version: "0.3.0".into(),
                entrypoint: Some("lib.typ".into()),
                description: Some("new".into()),
                authors: None,
                license: None,
                categories: None,
                keywords: None,
                repository: None,
                updated_at: None,
                compiler: None,
            },
            RawPackage {
                name: "test-pkg".into(),
                version: "0.2.0".into(),
                entrypoint: Some("lib.typ".into()),
                description: Some("mid".into()),
                authors: None,
                license: None,
                categories: None,
                keywords: None,
                repository: None,
                updated_at: None,
                compiler: None,
            },
        ];

        // Test dedup logic directly
        let mut by_name: HashMap<String, PackageEntry> = HashMap::new();
        for r in raw {
            let entry = PackageEntry {
                name: r.name.clone(),
                version: r.version.clone(),
                entrypoint: r.entrypoint.unwrap_or_default(),
                description: r.description.unwrap_or_default(),
                authors: r.authors.unwrap_or_default(),
                license: r.license.unwrap_or_default(),
                categories: r.categories.unwrap_or_default(),
                keywords: r.keywords.unwrap_or_default(),
                repository: r.repository,
                updated_at: r.updated_at,
                compiler: r.compiler,
            };
            by_name
                .entry(r.name)
                .and_modify(|existing| {
                    if compare_versions(&entry.version, &existing.version)
                        == std::cmp::Ordering::Greater
                    {
                        *existing = entry.clone();
                    }
                })
                .or_insert(entry);
        }

        let pkg = &by_name["test-pkg"];
        assert_eq!(pkg.version, "0.3.0");
        assert_eq!(pkg.description, "new");
    }

    /// Only for a call that never returns. The fetch under test gives up after
    /// 200 ms; this limit does not measure it.
    const HANG_LIMIT: Duration = Duration::from_secs(30);

    #[test]
    fn index_fetch_gives_up_on_a_server_that_never_answers() {
        // The kernel completes the connection, and nothing ever reads the
        // request or writes a response.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/index.json", listener.local_addr().unwrap());
        let cache = PackageCache::reading(Some(url), Duration::from_millis(200));
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(cache.get_or_refresh().map(|_| ()));
        });
        let result = finished
            .recv_timeout(HANG_LIMIT)
            .unwrap_or_else(|_| panic!("the index fetch did not return within {HANG_LIMIT:?}"));
        assert!(result.is_err(), "a server that never answers gave an index");
        drop(listener);
    }

    #[test]
    fn an_offline_cache_answers_without_an_index() {
        let cache = PackageCache::offline();
        assert!(cache.get_or_refresh().is_err());
        assert!(cache.lookup_packages(&["cetz"]).is_empty());
    }

    #[tokio::test]
    async fn the_test_app_state_reads_no_package_index() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = crate::serve::test_app_state(tmp.path(), pool).await;
        assert_eq!(state.package_cache.index_url, None);
    }

    #[test]
    #[ignore] // Requires network access
    fn fetch_live_index() {
        let (packages, categories) =
            fetch_and_dedup(INDEX_URL, INDEX_FETCH_TIMEOUT).expect("Failed to fetch index");
        assert!(
            packages.len() > 100,
            "Expected >100 deduplicated packages, got {}",
            packages.len()
        );
        assert!(
            categories.len() > 5,
            "Expected >5 categories, got {}",
            categories.len()
        );
        // Every package should have a non-empty name and version
        for p in &packages {
            assert!(!p.name.is_empty());
            assert!(!p.version.is_empty());
        }
    }
}
