//! The S3 storages a page may play videos and audio from, as sources for the
//! `media-src` directive of its content security policy.
//!
//! The storages are read from the saved configuration, so a change in the
//! settings reaches the next response. Each source is the storage's own
//! folder: another bucket on the same host stays blocked. An address that
//! cannot be a source is left out and logged, never written to a header.

use crate::serve::*;
use std::path::Path;
use std::time::SystemTime;
use url::{Host, Url};

/// When the configuration file was written, and its size.
type Stamp = (SystemTime, u64);

struct Storage {
    name: String,
    public: Option<String>,
}

/// The S3 storages of the configuration file as last read.
#[derive(Default)]
pub struct MediaSources(tokio::sync::RwLock<Option<(Stamp, Arc<[Storage]>)>>);

impl MediaSources {
    /// Reads the configuration only when the file changed. When it cannot be
    /// read, the storages read before stay in use.
    async fn storages(&self, project_dir: &Path) -> Arc<[Storage]> {
        let stamp = match tokio::fs::metadata(project_dir.join("sakka.toml")).await {
            Ok(file) => file.modified().ok().map(|time| (time, file.len())),
            Err(_) => None,
        };
        let known = match &*self.0.read().await {
            Some((read_at, storages)) if Some(*read_at) == stamp => return storages.clone(),
            Some((_, storages)) => storages.clone(),
            None => Arc::from([]),
        };
        let Some(stamp) = stamp else {
            return known;
        };
        let config = match crate::site_config::load(project_dir).await {
            Ok(config) => config,
            Err(error) => {
                tracing::warn!(%error, "could not read the media storages for the content security policy");
                return known;
            }
        };
        let storages: Arc<[Storage]> = s3_storages(&config).into();
        *self.0.write().await = Some((stamp, storages.clone()));
        storages
    }
}

fn s3_storages(config: &SiteConfig) -> Vec<Storage> {
    let policy = config.headers.content_security_policy.as_deref();
    let mut storages: Vec<Storage> = config
        .media
        .resolved_backends()
        .into_iter()
        .filter(|(_, storage)| storage.backend_type == "s3")
        .map(|(name, storage)| {
            let public = storage.public_url.as_deref().and_then(source);
            match &public {
                Some(public) if policy.is_some_and(|policy| !names(policy, public)) => {
                    tracing::warn!(
                        storage = %name,
                        "content_security_policy in [headers] does not name {public} in media-src, so browsers can block videos on this storage"
                    );
                }
                None if storage.public_url.is_some() => {
                    tracing::warn!(
                        storage = %name,
                        "browsers block videos on this storage: its public address cannot be used in the content security policy"
                    );
                }
                _ => {}
            }
            Storage { name, public }
        })
        .collect();
    storages.sort_by(|a, b| a.name.cmp(&b.name));
    storages
}

/// The folder at `address` as a policy source. `None` for an address that is
/// not http or https, has a query or fragment, or whose host is an IPv6
/// address or has characters outside a host name, such as a wildcard.
fn source(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = match url.host()? {
        Host::Domain(name)
            if name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_')) =>
        {
            name.to_owned()
        }
        Host::Ipv4(ip) => ip.to_string(),
        _ => return None,
    };
    let mut source = format!("{}://{host}", url.scheme());
    if let Some(port) = url.port() {
        source.push_str(&format!(":{port}"));
    }
    // Browsers decode a source's path before they compare it.
    for byte in url.path().trim_end_matches('/').bytes() {
        if byte.is_ascii_alphanumeric() || b"/%-._~!$&()*+=:@".contains(&byte) {
            source.push(char::from(byte));
        } else {
            source.push_str(&format!("%{byte:02X}"));
        }
    }
    source.push('/');
    Some(source)
}

/// The folder of the object at `address`, a signed address.
fn signed_source(address: &str) -> Option<String> {
    let mut url = Url::parse(address).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    let folder = url.path().rsplit_once('/')?.0.to_owned();
    url.set_path(&folder);
    source(url.as_str())
}

/// Whether `policy` lets a page play media from `source`, by its scheme, its
/// host or a folder above it. Host wildcards are not resolved.
fn names(policy: &str, source: &str) -> bool {
    let directive = |name: &str| {
        policy.split(';').find_map(|directive| {
            let mut words = directive.split_whitespace();
            words
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case(name))
                .then_some(words)
        })
    };
    let Some(mut allowed) = directive("media-src").or_else(|| directive("default-src")) else {
        return true;
    };
    let (scheme, folder) = source.split_once("://").unwrap_or_default();
    allowed.any(|word| {
        if word == "*" || word.strip_suffix(':') == Some(scheme) {
            return true;
        }
        let word = match word.split_once("://") {
            Some((other, _)) if other != scheme => return false,
            Some((_, word)) => word,
            None => word,
        };
        folder
            .strip_prefix(word.trim_end_matches('/'))
            .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// Each source once, with a space before it, to follow the sources a
/// directive already has.
fn join(sources: Vec<String>) -> String {
    let mut joined = String::new();
    for (index, source) in sources.iter().enumerate() {
        if !sources[..index].contains(source) {
            joined.push(' ');
            joined.push_str(source);
        }
    }
    joined
}

/// The public addresses, for previews and for visitors who are not signed in.
/// `/media` never redirects either to a signed address: a preview's sandbox
/// keeps the session cookie off its requests.
pub(crate) async fn for_pages(state: &AppState) -> String {
    let storages = state.media_sources.storages(&state.project_dir).await;
    join(storages.iter().filter_map(|s| s.public.clone()).collect())
}

/// The public addresses and the ones private files are signed for, for the
/// admin pages and for published pages sent with a session cookie: `/media`
/// redirects a member there to a signed address.
pub(super) async fn for_members(state: &AppState) -> String {
    let storages = state.media_sources.storages(&state.project_dir).await;
    let mut sources = Vec::new();
    for storage in storages.iter() {
        sources.extend(storage.public.clone());
        let Some(client) = state.backend(&storage.name) else {
            continue;
        };
        let signed = client
            .presigned_url("video", api::media::PRESIGNED_URL_EXPIRY_SECS)
            .await;
        sources.extend(signed.as_deref().and_then(signed_source));
    }
    join(sources)
}

/// Adds the storages to the default policy of a page. `default` is `None`
/// when the operator configured a policy, which is sent as written. Without a
/// storage the response is left for the default headers.
pub(super) async fn page_policy(
    axum::extract::State((state, default)): axum::extract::State<(
        Arc<AppState>,
        Option<HeaderValue>,
    )>,
    req: Request,
    next: Next,
) -> axum::response::Response {
    let session = api::auth::extract_cookie_token(req.headers(), state.is_https).is_some();
    let mut response = next.run(req).await;
    // A browser can take the policy of a page it kept from the 304.
    let page = policy::is_html(&response) || response.status() == StatusCode::NOT_MODIFIED;
    let Some(default) = default.filter(|_| page) else {
        return response;
    };
    if response
        .headers()
        .contains_key(header::CONTENT_SECURITY_POLICY)
    {
        return response;
    }
    let sources = if session {
        for_members(&state).await
    } else {
        for_pages(&state).await
    };
    if sources.is_empty() {
        return response;
    }
    let mut policy = default.as_bytes().to_vec();
    policy.extend_from_slice(b"; media-src 'self'");
    policy.extend_from_slice(sources.as_bytes());
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_bytes(&policy).expect("sources hold only visible ASCII"),
    );
    response
}

#[cfg(test)]
mod tests;
