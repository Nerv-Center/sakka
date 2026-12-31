//! HMAC-signed share tokens for private post access.
//!
//! A share token encodes a post path, a per-post nonce, the id of the stored
//! link and an expiry timestamp, signed with the server secret via
//! HMAC-SHA256.
//!
//! ## Revocation
//!
//! Rotating a post's `share_nonce` in the database invalidates all
//! outstanding tokens for that post, and deleting a stored link invalidates
//! its token. After validation the caller must compare the returned
//! `SharePayload::nonce` with the current DB nonce and look up
//! `SharePayload::link_id`. This module does neither (it has no DB access).
//!
//! ## Wire format
//!
//! ```text
//! payload   = "{post_path}|{nonce}|link:{link_id}|{expires_ts}"   (UTF-8)
//! wire      = payload_bytes ++ 0x7C ++ hmac_sha256_32_bytes
//! token     = base58(wire)
//! ```
//!
//! Tokens made before links were stored have no `link:` part and stay valid
//! until they expire. A nonce holds letters and digits only, so a part that
//! starts with `link:` is never one.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

// ── Public types ─────────────────────────────────────────────────────────────

/// Decoded, verified contents of a share token.
#[derive(Debug, Clone, PartialEq)]
pub struct SharePayload {
    /// Post identifier, e.g. `"space/category/slug"`.
    pub post_path: String,
    /// Per-post nonce stored in the database. If this differs from the
    /// current DB value the token has been revoked.
    pub nonce: String,
    /// The stored link this token belongs to. `None` for a token made before
    /// links were stored.
    pub link_id: Option<String>,
    /// Unix timestamp at which the token expires.
    pub expires_at: u64,
}

/// Errors returned by [`validate_share_token`].
#[derive(Debug, Clone, PartialEq)]
pub enum ShareTokenError {
    /// Base58 decoding failed — not a valid token string.
    Decode,
    /// Decoded bytes are too short to contain a signature.
    TooShort,
    /// HMAC signature does not match — wrong secret or tampered token.
    BadSignature,
    /// Token is past its `expires_at` timestamp.
    Expired,
    /// Token decoded and signature verified but the payload text is invalid.
    MalformedPayload,
}

impl std::fmt::Display for ShareTokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode => write!(f, "token decode failed"),
            Self::TooShort => write!(f, "token too short"),
            Self::BadSignature => write!(f, "token signature invalid"),
            Self::Expired => write!(f, "token expired"),
            Self::MalformedPayload => write!(f, "token payload malformed"),
        }
    }
}

impl std::error::Error for ShareTokenError {}

// ── Public functions ──────────────────────────────────────────────────────────

/// Marks the link id in a token's payload.
const LINK_PREFIX: &str = "link:";

/// Create a signed share token encoding `post_path`, `nonce`, the stored
/// link's id and `expires_at`. Without `link_id` the token has the form used
/// before links were stored.
///
/// The returned string is safe to embed in URLs (base58 alphabet has no
/// `+`, `/`, or `=` characters).
pub fn create_share_token(
    server_secret: &[u8],
    post_path: &str,
    nonce: &str,
    link_id: Option<&str>,
    expires_at: u64,
) -> String {
    let payload = match link_id {
        Some(id) => format!("{post_path}|{nonce}|{LINK_PREFIX}{id}|{expires_at}"),
        None => format!("{post_path}|{nonce}|{expires_at}"),
    };
    let payload_bytes = payload.as_bytes();

    let mut mac = HmacSha256::new_from_slice(server_secret).expect("HMAC accepts any key length");
    mac.update(payload_bytes);
    let signature = mac.finalize().into_bytes();

    // wire = payload_bytes + separator + 32-byte signature
    let mut wire = Vec::with_capacity(payload_bytes.len() + 1 + 32);
    wire.extend_from_slice(payload_bytes);
    wire.push(b'|');
    wire.extend_from_slice(&signature);

    bs58::encode(&wire).into_string()
}

/// Validate a share token and return the decoded [`SharePayload`].
///
/// Checks performed (in order):
/// 1. Base58 decoding
/// 2. Minimum length (payload + `|` + 32-byte sig = at least 34 bytes)
/// 3. Separator byte at `wire.len() - 33`
/// 4. HMAC-SHA256 signature
/// 5. UTF-8 payload parsing
/// 6. Expiry (`now > expires_at` → [`ShareTokenError::Expired`];
///    `now == expires_at` is still valid)
///
/// The caller is responsible for checking `SharePayload::nonce` against
/// the post's current DB nonce and that `SharePayload::link_id` is still
/// stored.
pub fn validate_share_token(
    server_secret: &[u8],
    token: &str,
    now: u64,
) -> Result<SharePayload, ShareTokenError> {
    // 1. Base58 decode
    let wire = bs58::decode(token)
        .into_vec()
        .map_err(|_| ShareTokenError::Decode)?;

    // 2. Minimum length: at least 1 byte payload + 1 separator + 32 sig = 34
    if wire.len() < 34 {
        return Err(ShareTokenError::TooShort);
    }

    // 3. Split at separator: last 33 bytes = sep + 32-byte signature
    let sep_pos = wire.len() - 33;
    if wire[sep_pos] != b'|' {
        return Err(ShareTokenError::MalformedPayload);
    }
    let payload_bytes = &wire[..sep_pos];
    let signature_bytes = &wire[sep_pos + 1..];

    // 4. Verify HMAC
    #[allow(clippy::unwrap_in_result, reason = "HMAC accepts keys of any length")]
    let mut mac = HmacSha256::new_from_slice(server_secret).expect("HMAC accepts any key length");
    mac.update(payload_bytes);
    mac.verify_slice(signature_bytes)
        .map_err(|_| ShareTokenError::BadSignature)?;

    // 5. Parse payload: "{post_path}|{nonce}|link:{link_id}|{expires_ts}",
    //    or without the link part. Split from the right, so post_path may
    //    itself contain '|' (future-proofing).
    let payload_str =
        std::str::from_utf8(payload_bytes).map_err(|_| ShareTokenError::MalformedPayload)?;

    let (rest, expires_str) = payload_str
        .rsplit_once('|')
        .ok_or(ShareTokenError::MalformedPayload)?;
    let (rest, last) = rest
        .rsplit_once('|')
        .ok_or(ShareTokenError::MalformedPayload)?;
    let (post_path, nonce, link_id) = match last.strip_prefix(LINK_PREFIX) {
        Some(id) => {
            let (post_path, nonce) = rest
                .rsplit_once('|')
                .ok_or(ShareTokenError::MalformedPayload)?;
            (post_path, nonce, Some(id.to_owned()))
        }
        None => (rest, last, None),
    };

    let expires_at = expires_str
        .parse::<u64>()
        .map_err(|_| ShareTokenError::MalformedPayload)?;

    // 6. Expiry check (now == expires_at is still valid)
    if now > expires_at {
        return Err(ShareTokenError::Expired);
    }

    Ok(SharePayload {
        post_path: post_path.to_owned(),
        nonce: nonce.to_owned(),
        link_id,
        expires_at,
    })
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"test-server-secret-32bytes!!1234";

    // 1. Full round-trip: create → validate → check all fields.
    #[test]
    fn roundtrip_create_and_validate() {
        let token = create_share_token(SECRET, "space/cat/slug", "abc123", None, 9999);
        let payload = validate_share_token(SECRET, &token, 1000).unwrap();
        assert_eq!(payload.post_path, "space/cat/slug");
        assert_eq!(payload.nonce, "abc123");
        assert_eq!(payload.expires_at, 9999);
    }

    #[test]
    fn a_link_id_is_carried_beside_the_nonce() {
        let token = create_share_token(SECRET, "space/cat/slug", "abc123", Some("id7"), 9999);
        let payload = validate_share_token(SECRET, &token, 1000).unwrap();
        assert_eq!(payload.post_path, "space/cat/slug");
        assert_eq!(payload.nonce, "abc123");
        assert_eq!(payload.link_id.as_deref(), Some("id7"));
        assert_eq!(payload.expires_at, 9999);
    }

    #[test]
    fn a_token_without_a_link_id_names_none() {
        let token = create_share_token(SECRET, "space/cat/slug", "abc123", None, 9999);
        let payload = validate_share_token(SECRET, &token, 1000).unwrap();
        assert_eq!(payload.nonce, "abc123");
        assert_eq!(payload.link_id, None);
    }

    // 2. Expired: expires_at=1000, validate at now=2000 → Expired.
    #[test]
    fn expired_token_is_rejected() {
        let token = create_share_token(SECRET, "a/b/c", "nonce1", None, 1000);
        let err = validate_share_token(SECRET, &token, 2000).unwrap_err();
        assert_eq!(err, ShareTokenError::Expired);
    }

    // 3. Wrong secret → BadSignature.
    #[test]
    fn wrong_secret_is_rejected() {
        let token = create_share_token(SECRET, "a/b/c", "nonce1", None, 9999);
        let other_secret = b"different-secret-32bytes!!!!!!!!";
        let err = validate_share_token(other_secret, &token, 1000).unwrap_err();
        assert_eq!(err, ShareTokenError::BadSignature);
    }

    // 4. Tampered token → signature verification fails.
    #[test]
    fn tampered_token_is_rejected() {
        let token = create_share_token(SECRET, "a/b/c", "nonce1", None, 9999);
        // Flip a character near the middle of the base58 string.
        let mut chars: Vec<char> = token.chars().collect();
        let mid = chars.len() / 2;
        chars[mid] = if chars[mid] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        // Accept any error — the point is it does not succeed.
        assert!(validate_share_token(SECRET, &tampered, 1000).is_err());
    }

    // 5. Garbage base58 input → Decode error.
    #[test]
    fn garbage_input_returns_decode_error() {
        let err = validate_share_token(SECRET, "not-valid-base58!!!", 1000).unwrap_err();
        assert_eq!(err, ShareTokenError::Decode);
    }

    // 6. Very short input → TooShort or Decode or MalformedPayload.
    #[test]
    fn too_short_input_returns_error() {
        // "abc" decodes fine as base58 but is far too short.
        let err = validate_share_token(SECRET, "abc", 1000).unwrap_err();
        assert!(
            matches!(
                err,
                ShareTokenError::TooShort
                    | ShareTokenError::Decode
                    | ShareTokenError::MalformedPayload
            ),
            "unexpected error: {err:?}"
        );
    }

    // 7. Different post paths → different tokens.
    #[test]
    fn different_posts_produce_different_tokens() {
        let t1 = create_share_token(SECRET, "space/cat/post-a", "nonce1", None, 9999);
        let t2 = create_share_token(SECRET, "space/cat/post-b", "nonce1", None, 9999);
        assert_ne!(t1, t2);
    }

    // 8. Different nonces → different tokens.
    #[test]
    fn different_nonces_produce_different_tokens() {
        let t1 = create_share_token(SECRET, "space/cat/slug", "nonce-old", None, 9999);
        let t2 = create_share_token(SECRET, "space/cat/slug", "nonce-new", None, 9999);
        assert_ne!(t1, t2);
    }

    // 9. now == expires_at → still valid.
    #[test]
    fn token_valid_at_exact_expiry_boundary() {
        let token = create_share_token(SECRET, "a/b/c", "n", None, 5000);
        assert!(validate_share_token(SECRET, &token, 5000).is_ok());
    }

    // 10. now == expires_at + 1 → Expired.
    #[test]
    fn token_invalid_one_second_after_expiry() {
        let token = create_share_token(SECRET, "a/b/c", "n", None, 5000);
        let err = validate_share_token(SECRET, &token, 5001).unwrap_err();
        assert_eq!(err, ShareTokenError::Expired);
    }
}
