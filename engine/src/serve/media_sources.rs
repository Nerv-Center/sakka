//! The S3 storages a page may load files from, as sources for the `img-src`
//! and `media-src` directives of its content security policy. The policies
//! allow images from any https address, so there the storages matter for
//! those with an http address, such as one in the local network.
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

/// The policy sources of the S3 storages, each with a space before it to
/// follow the sources a directive already has, and the stamp of the
/// configuration file they were read from.
#[derive(Default)]
pub struct MediaSources(tokio::sync::RwLock<(Option<Stamp>, String)>);

impl MediaSources {
    /// Reads the configuration once for each change of the file. When it
    /// cannot be read, the sources read before stay in use.
    async fn read(&self, project_dir: &Path) -> String {
        let stamp = match tokio::fs::metadata(project_dir.join("sakka.toml")).await {
            Ok(file) => file.modified().ok().map(|time| (time, file.len())),
            Err(_) => None,
        };
        {
            let known = self.0.read().await;
            if stamp.is_none() || known.0 == stamp {
                return known.1.clone();
            }
        }
        // Requests that saw the same change wait here for the first one.
        let mut known = self.0.write().await;
        if known.0 != stamp {
            match crate::site_config::load(project_dir).await {
                Ok(config) => known.1 = s3_sources(&config),
                Err(error) => {
                    tracing::warn!(%error, "could not read the media storages for the content security policy");
                }
            }
            known.0 = stamp;
        }
        known.1.clone()
    }
}

fn s3_sources(config: &SiteConfig) -> String {
    let policy = config.headers.content_security_policy.as_deref();
    let mut sources = std::collections::BTreeSet::new();
    for (name, storage) in config.media.resolved_backends() {
        let Some(address) = storage.public_url.filter(|_| storage.backend_type == "s3") else {
            continue;
        };
        let Some(public) = source(&address) else {
            tracing::warn!(
                storage = %name,
                "browsers can block files on this storage: its public address cannot be used in the content security policy"
            );
            continue;
        };
        for (directive, files) in [("img-src", "images"), ("media-src", "videos")] {
            if policy.is_some_and(|policy| !names(policy, directive, &public)) {
                tracing::warn!(
                    storage = %name,
                    "content_security_policy in [headers] does not name {public} in {directive}, so browsers can block {files} on this storage"
                );
            }
        }
        sources.insert(public);
    }
    sources
        .into_iter()
        .map(|source| format!(" {source}"))
        .collect()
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

/// Whether the directive `kind` of `policy` lets a page load files from
/// `source`, by its scheme, its host or a folder above it. Host wildcards are
/// not resolved.
fn names(policy: &str, kind: &str, source: &str) -> bool {
    let directive = |name: &str| {
        policy.split(';').find_map(|directive| {
            let mut words = directive.split_whitespace();
            words
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case(name))
                .then_some(words)
        })
    };
    let Some(mut allowed) = directive(kind).or_else(|| directive("default-src")) else {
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

/// The public addresses of the S3 storages, the same for every page and every
/// reader. The address files are signed for can be an internal one, so it is
/// never named: a private video plays only when that address has the host of
/// the storage's public address.
pub(crate) async fn for_pages(state: &AppState) -> String {
    state.media_sources.read(&state.project_dir).await
}

/// `policy`, which has no `media-src`, with `storages` from [`for_pages`]
/// added to its images and allowed for its videos and audio.
pub(crate) fn with_storages(policy: &str, storages: &str) -> String {
    if storages.is_empty() {
        return policy.to_owned();
    }
    let mut directives = Vec::new();
    for directive in policy.split("; ") {
        let sources = if directive.starts_with("img-src ") {
            storages
        } else {
            ""
        };
        directives.push(format!("{directive}{sources}"));
    }
    directives.push(format!("media-src 'self'{storages}"));
    directives.join("; ")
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
    // A 304 for a theme file has no document to protect.
    let theme_file = req.uri().path().starts_with("/static/");
    let mut response = next.run(req).await;
    // A browser can take the policy of a page it kept from the 304.
    let page = policy::is_html(&response)
        || (response.status() == StatusCode::NOT_MODIFIED && !theme_file);
    let Some(default) = default.filter(|_| page) else {
        return response;
    };
    let Ok(default) = default.to_str() else {
        return response;
    };
    if response
        .headers()
        .contains_key(header::CONTENT_SECURITY_POLICY)
    {
        return response;
    }
    let sources = for_pages(&state).await;
    if sources.is_empty() {
        return response;
    }
    let policy = with_storages(default, &sources);
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_str(&policy).expect("sources hold only visible ASCII"),
    );
    response
}

#[cfg(test)]
mod tests;
