//! Normalize same-site exact references without fetching content or probing existence.
use crate::api::{ApiError, validate_slug};
use sakka_db::investigations::ContentReference;
use url::Url;

pub(super) struct ParsedReference {
    pub reference: ContentReference,
    pub canonical_reference: String,
    pub post_prefix: Option<String>,
}

fn invalid() -> ApiError {
    ApiError::bad_request("Enter a post URL or an original file URL from this site")
}

fn decode(segment: &str) -> Result<String, ApiError> {
    let input = segment.as_bytes();
    let mut bytes = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' {
            let pair = input.get(index + 1..index + 3).ok_or_else(invalid)?;
            let high = (pair[0] as char).to_digit(16).ok_or_else(invalid)?;
            let low = (pair[1] as char).to_digit(16).ok_or_else(invalid)?;
            bytes.push((high * 16 + low) as u8);
            index += 3;
        } else {
            bytes.push(input[index]);
            index += 1;
        }
    }
    let segment = String::from_utf8(bytes).map_err(|_| invalid())?;
    validate_slug(&segment).map_err(|_| invalid())?;
    if segment.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(segment)
}

pub(super) fn normalize(input: &str, base_url: &str) -> Result<ParsedReference, ApiError> {
    let input = input.trim();
    if input.len() > 4096
        || input.starts_with("//")
        || input.contains(['\\', '?', '#'])
        || input.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let relative_only = base_url.trim().is_empty();
    if relative_only && !input.starts_with('/') {
        return Err(invalid());
    }
    let base = Url::parse(if relative_only {
        "http://investigation.invalid"
    } else {
        base_url
    })
    .map_err(|_| ApiError::service_unavailable("The site URL is unavailable"))?;
    if !matches!(base.scheme(), "http" | "https") {
        return Err(invalid());
    }
    // Check raw segments before the URL parser removes encoded dot segments.
    let raw_path = if input.starts_with('/') {
        input
    } else {
        let (_, authority) = input.split_once("://").ok_or_else(invalid)?;
        authority
            .find('/')
            .map(|at| &authority[at..])
            .ok_or_else(invalid)?
    };
    for segment in raw_path.trim_matches('/').split('/') {
        decode(segment)?;
    }
    let url = if input.starts_with('/') {
        base.join(input)
    } else {
        Url::parse(input)
    }
    .map_err(|_| invalid())?;
    if url.origin() != base.origin() || !url.username().is_empty() || url.password().is_some() {
        return Err(invalid());
    }
    let root: Vec<String> = base
        .path()
        .trim_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .map(decode)
        .collect::<Result<_, _>>()?;
    let all: Vec<String> = url
        .path()
        .trim_end_matches('/')
        .strip_prefix('/')
        .ok_or_else(invalid)?
        .split('/')
        .map(decode)
        .collect::<Result<_, _>>()?;
    let parts = all.strip_prefix(root.as_slice()).ok_or_else(invalid)?;
    let (reference, prefix, trailing) = match parts {
        [prefix, space, category, slug]
            if matches!(prefix.as_str(), "blogs" | "wikis" | "notes") =>
        {
            (
                ContentReference::Post {
                    space: space.clone(),
                    category: category.clone(),
                    slug: slug.clone(),
                },
                Some(prefix.clone()),
                true,
            )
        }
        [media, filename] if media == "media" => (
            ContentReference::Media {
                filename: filename.clone(),
            },
            None,
            false,
        ),
        [media, space, filename] if media == "media" => (
            ContentReference::Media {
                filename: format!("{space}/{filename}"),
            },
            None,
            false,
        ),
        _ => return Err(invalid()),
    };
    if let ContentReference::Media { filename } = &reference {
        let basename = filename.rsplit('/').next().ok_or_else(invalid)?;
        let checked = crate::api::media::sanitize_filename(basename).map_err(|_| invalid())?;
        if checked != basename {
            return Err(invalid());
        }
        if sakka_media::is_meta_path(filename)
            || sakka_media::is_variant_path(filename)
            || (filename.contains('/') && !sakka_media::is_scoped_path(filename))
        {
            return Err(invalid());
        }
    }
    let mut canonical = base.clone();
    canonical.set_query(None);
    canonical.set_fragment(None);
    {
        let mut path = canonical.path_segments_mut().map_err(|_| invalid())?;
        path.clear();
        for part in &all {
            path.push(part);
        }
        if trailing {
            path.push("");
        }
    }
    Ok(ParsedReference {
        reference,
        canonical_reference: if relative_only {
            canonical.path().to_owned()
        } else {
            canonical.to_string()
        },
        post_prefix: prefix,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_paths_preserve_exact_utf8_names_and_site_prefixes() {
        let result = normalize(
            "https://example.test/sakka/blogs/vault/general/%E6%97%A5%E6%9C%AC/",
            "https://example.test/sakka",
        )
        .unwrap();
        assert_eq!(
            result.reference,
            ContentReference::Post {
                space: "vault".into(),
                category: "general".into(),
                slug: "日本".into()
            }
        );
        assert_eq!(
            result.canonical_reference,
            "https://example.test/sakka/blogs/vault/general/%E6%97%A5%E6%9C%AC/"
        );
        let literal =
            normalize("/media/vault/literal%252Fname.png", "https://example.test").unwrap();
        assert_eq!(
            literal.canonical_reference,
            "https://example.test/media/vault/literal%252Fname.png"
        );
        assert!(normalize("/blogs/vault/general/secret/", "https://example.test/sakka").is_err());
    }

    #[test]
    fn empty_site_url_accepts_relative_references_without_guessing_an_origin() {
        assert_eq!(
            normalize("/blogs/vault/general/secret/", "")
                .unwrap()
                .canonical_reference,
            "/blogs/vault/general/secret/"
        );
        assert!(normalize("https://example.test/blogs/vault/general/secret/", "").is_err());
    }

    #[test]
    fn original_references_accept_existing_unicode_and_extensionless_filenames() {
        let unicode = normalize(
            "/media/vault/%E6%97%A5%E6%9C%AC.svg",
            "https://example.test",
        )
        .unwrap();
        assert_eq!(
            unicode.reference,
            ContentReference::Media {
                filename: "vault/日本.svg".into()
            }
        );
        let plain = normalize("/media/vault/README", "https://example.test").unwrap();
        assert_eq!(
            plain.reference,
            ContentReference::Media {
                filename: "vault/README".into()
            }
        );
    }
}
