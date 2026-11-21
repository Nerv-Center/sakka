//! HMAC-signed stateless media capability tokens (presigned-URL style).
//!
//! A capability authorizes exactly ONE operation (read or write) on ONE
//! `backend`/`media_path`, for one canonical source revision until `expires_at`.
//! HMAC-SHA256 authenticates the payload; callers must also check the durable
//! source revision before accessing storage. Old unbound tokens are rejected.
//!
//! Mirrors [`super::share_token`] (same wire shape + crypto), specialised for
//! the baitai byte plane: a worker, holding no Sakka login, fetches a job's
//! source and pushes its variants using short-lived caps minted at claim time.
//!
//! ## Wire format
//!
//! ```text
//! payload = JSON [2, source_filename, source_version, media_path, backend, op, expires_at]
//! wire    = payload_bytes ++ 0x7C ++ hmac_sha256_32_bytes
//! token   = base58(wire)
//! ```
//! JSON preserves arbitrary UTF-8 filenames without delimiter ambiguity.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// The operation a capability authorizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapOp {
    /// Read (download) the path.
    Read,
    /// Write (upload to) the path.
    Write,
}

impl CapOp {
    fn as_str(self) -> &'static str {
        match self {
            Self::Read => "r",
            Self::Write => "w",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "r" => Some(Self::Read),
            "w" => Some(Self::Write),
            _ => None,
        }
    }
}

/// Decoded, verified contents of a media capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaCapPayload {
    /// Canonical original whose lifetime authorized this operation.
    pub source_filename: String,
    /// Durable source revision, checked against the database by the byte plane.
    pub source_version: String,
    /// Storage backend name (must exist in the server's configured backends).
    pub backend: String,
    /// The exact media path this cap authorizes (no other path is reachable).
    pub media_path: String,
    /// Whether the cap permits reading or writing that path.
    pub op: CapOp,
    /// Unix timestamp at which the cap expires.
    pub expires_at: u64,
}

/// Errors returned by [`validate_media_cap`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaCapError {
    /// Base58 decoding failed — not a valid token string.
    Decode,
    /// Decoded bytes are too short to contain a signature.
    TooShort,
    /// HMAC signature does not match — wrong secret or tampered token.
    BadSignature,
    /// Token is past its `expires_at` timestamp.
    Expired,
    /// Signature verified but the payload text is invalid.
    MalformedPayload,
}

impl std::fmt::Display for MediaCapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode => write!(f, "capability decode failed"),
            Self::TooShort => write!(f, "capability too short"),
            Self::BadSignature => write!(f, "capability signature invalid"),
            Self::Expired => write!(f, "capability expired"),
            Self::MalformedPayload => write!(f, "capability payload malformed"),
        }
    }
}

impl std::error::Error for MediaCapError {}

/// Create a signed capability for `op` on `backend`/`media_path`, expiring at
/// `expires_at`. The returned string is URL-safe (base58 has no `+`/`/`/`=`).
pub fn create_media_cap(
    secret: &[u8],
    backend: &str,
    media_path: &str,
    op: CapOp,
    expires_at: u64,
    source_filename: &str,
    source_version: &str,
) -> String {
    let payload_bytes = serde_json::to_vec(&(
        2u8,
        source_filename,
        source_version,
        media_path,
        backend,
        op.as_str(),
        expires_at,
    ))
    .expect("media capability fields serialize");

    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(&payload_bytes);
    let signature = mac.finalize().into_bytes();

    let mut wire = Vec::with_capacity(payload_bytes.len() + 1 + 32);
    wire.extend_from_slice(&payload_bytes);
    wire.push(b'|');
    wire.extend_from_slice(&signature);

    bs58::encode(&wire).into_string()
}

/// Validate a capability and return its decoded payload. Checks: base58 decode →
/// minimum length → separator byte → HMAC (constant-time) → payload parse →
/// expiry (`now > expires_at` → [`MediaCapError::Expired`]; `==` is still valid).
/// The caller must additionally enforce the op (a read cap must not write).
pub fn validate_media_cap(
    secret: &[u8],
    token: &str,
    now: u64,
) -> Result<MediaCapPayload, MediaCapError> {
    let wire = bs58::decode(token)
        .into_vec()
        .map_err(|_| MediaCapError::Decode)?;
    if wire.len() < 34 {
        return Err(MediaCapError::TooShort);
    }
    let sep_pos = wire.len() - 33;
    if wire[sep_pos] != b'|' {
        return Err(MediaCapError::MalformedPayload);
    }
    let payload_bytes = &wire[..sep_pos];
    let signature_bytes = &wire[sep_pos + 1..];

    #[allow(clippy::unwrap_in_result, reason = "HMAC accepts keys of any length")]
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(payload_bytes);
    mac.verify_slice(signature_bytes)
        .map_err(|_| MediaCapError::BadSignature)?;

    let (wire_version, source_filename, source_version, media_path, backend, operation, expires_at):
        (u8, String, String, String, String, String, u64) =
        serde_json::from_slice(payload_bytes).map_err(|_| MediaCapError::MalformedPayload)?;
    if wire_version != 2
        || source_filename.is_empty()
        || source_version.is_empty()
        || media_path.is_empty()
        || backend.is_empty()
    {
        return Err(MediaCapError::MalformedPayload);
    }
    let op = CapOp::parse(&operation).ok_or(MediaCapError::MalformedPayload)?;

    if now > expires_at {
        return Err(MediaCapError::Expired);
    }

    Ok(MediaCapPayload {
        source_filename,
        source_version,
        backend,
        media_path,
        op,
        expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound_cap(secret: &[u8], backend: &str, path: &str, op: CapOp, expiry: u64) -> String {
        create_media_cap(secret, backend, path, op, expiry, path, "source-revision")
    }

    const SECRET: &[u8] = b"test-server-secret-32bytes!!1234";

    #[test]
    fn unbound_legacy_capability_is_rejected() {
        let payload = b"photo.png|local|r|9999";
        let mut mac = HmacSha256::new_from_slice(SECRET).unwrap();
        mac.update(payload);
        let mut wire = payload.to_vec();
        wire.push(b'|');
        wire.extend_from_slice(&mac.finalize().into_bytes());
        let token = bs58::encode(wire).into_string();
        assert_eq!(
            validate_media_cap(SECRET, &token, 1000),
            Err(MediaCapError::MalformedPayload)
        );
    }

    #[test]
    fn roundtrip_read_and_write_preserve_fields() {
        let r = bound_cap(SECRET, "local", "blog/cat.png", CapOp::Read, 9999);
        let p = validate_media_cap(SECRET, &r, 1000).unwrap();
        assert_eq!(p.backend, "local");
        assert_eq!(p.media_path, "blog/cat.png");
        assert_eq!(p.op, CapOp::Read);
        assert_eq!(p.expires_at, 9999);
        assert_eq!(p.source_filename, "blog/cat.png");
        assert_eq!(p.source_version, "source-revision");

        let w = bound_cap(
            SECRET,
            "s3",
            "blog/.variants/cat.png.avif",
            CapOp::Write,
            9999,
        );
        let p = validate_media_cap(SECRET, &w, 1000).unwrap();
        assert_eq!(p.op, CapOp::Write);
        assert_eq!(p.media_path, "blog/.variants/cat.png.avif");
    }

    #[test]
    fn expired_is_rejected() {
        let t = bound_cap(SECRET, "local", "a.png", CapOp::Read, 1000);
        assert_eq!(
            validate_media_cap(SECRET, &t, 2000).unwrap_err(),
            MediaCapError::Expired
        );
        // Exact boundary is still valid.
        assert!(validate_media_cap(SECRET, &t, 1000).is_ok());
    }

    #[test]
    fn wrong_secret_is_rejected() {
        let t = bound_cap(SECRET, "local", "a.png", CapOp::Read, 9999);
        let other = b"different-secret-32bytes!!!!!!!!";
        assert_eq!(
            validate_media_cap(other, &t, 1000).unwrap_err(),
            MediaCapError::BadSignature
        );
    }

    #[test]
    fn tampered_token_is_rejected() {
        let t = bound_cap(SECRET, "local", "a.png", CapOp::Write, 9999);
        let mut chars: Vec<char> = t.chars().collect();
        let mid = chars.len() / 2;
        chars[mid] = if chars[mid] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        assert!(validate_media_cap(SECRET, &tampered, 1000).is_err());
    }

    #[test]
    fn media_path_with_pipe_survives() {
        let t = bound_cap(SECRET, "local", "weird|name.png", CapOp::Read, 9999);
        let p = validate_media_cap(SECRET, &t, 1000).unwrap();
        assert_eq!(p.media_path, "weird|name.png");
        assert_eq!(p.backend, "local");
    }

    #[test]
    fn garbage_input_returns_decode_error() {
        assert_eq!(
            validate_media_cap(SECRET, "not-valid-base58!!!", 1000).unwrap_err(),
            MediaCapError::Decode
        );
    }

    #[test]
    fn different_paths_produce_different_caps() {
        let a = bound_cap(SECRET, "local", "a.png", CapOp::Read, 9999);
        let b = bound_cap(SECRET, "local", "b.png", CapOp::Read, 9999);
        assert_ne!(a, b);
    }
}
