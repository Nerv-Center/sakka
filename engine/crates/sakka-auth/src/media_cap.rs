//! HMAC-signed stateless media capability tokens (presigned-URL style).
//!
//! A capability authorizes exactly ONE operation (read or write) on ONE
//! `backend`/`media_path`, until `expires_at`. It is signed with the server
//! secret via HMAC-SHA256, so no database row is needed to validate it — the
//! server recomputes the HMAC. The path lives INSIDE the signed payload, so the
//! holder cannot redirect the operation to a different path (no traversal).
//!
//! Mirrors [`super::share_token`] (same wire shape + crypto), specialised for
//! the baitai byte plane: a worker, holding no Sakka login, fetches a job's
//! source and pushes its variants using short-lived caps minted at claim time.
//!
//! ## Wire format
//!
//! ```text
//! payload = "{media_path}|{backend}|{op}|{expires_at}"   (op = "r" | "w")
//! wire    = payload_bytes ++ 0x7C ++ hmac_sha256_32_bytes
//! token   = base58(wire)
//! ```
//! `media_path` is placed first so it may itself contain `|` (absorbed by the
//! `rsplitn` remainder during validation).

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
) -> String {
    // media_path FIRST so it may contain '|' (absorbed by rsplitn on validate).
    let payload = format!("{media_path}|{backend}|{}|{expires_at}", op.as_str());
    let payload_bytes = payload.as_bytes();

    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(payload_bytes);
    let signature = mac.finalize().into_bytes();

    let mut wire = Vec::with_capacity(payload_bytes.len() + 1 + 32);
    wire.extend_from_slice(payload_bytes);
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

    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(payload_bytes);
    mac.verify_slice(signature_bytes)
        .map_err(|_| MediaCapError::BadSignature)?;

    let payload_str =
        std::str::from_utf8(payload_bytes).map_err(|_| MediaCapError::MalformedPayload)?;

    // "{media_path}|{backend}|{op}|{expires_at}" — rsplitn(4) so media_path may
    // contain '|' (it lands in the leftmost remainder).
    let mut parts = payload_str.rsplitn(4, '|');
    let expires_str = parts.next().ok_or(MediaCapError::MalformedPayload)?;
    let op_str = parts.next().ok_or(MediaCapError::MalformedPayload)?;
    let backend = parts.next().ok_or(MediaCapError::MalformedPayload)?;
    let media_path = parts.next().ok_or(MediaCapError::MalformedPayload)?;

    let op = CapOp::parse(op_str).ok_or(MediaCapError::MalformedPayload)?;
    let expires_at = expires_str
        .parse::<u64>()
        .map_err(|_| MediaCapError::MalformedPayload)?;

    if now > expires_at {
        return Err(MediaCapError::Expired);
    }

    Ok(MediaCapPayload {
        backend: backend.to_owned(),
        media_path: media_path.to_owned(),
        op,
        expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"test-server-secret-32bytes!!1234";

    #[test]
    fn roundtrip_read_and_write_preserve_fields() {
        let r = create_media_cap(SECRET, "local", "blog/cat.png", CapOp::Read, 9999);
        let p = validate_media_cap(SECRET, &r, 1000).unwrap();
        assert_eq!(p.backend, "local");
        assert_eq!(p.media_path, "blog/cat.png");
        assert_eq!(p.op, CapOp::Read);
        assert_eq!(p.expires_at, 9999);

        let w = create_media_cap(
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
        let t = create_media_cap(SECRET, "local", "a.png", CapOp::Read, 1000);
        assert_eq!(
            validate_media_cap(SECRET, &t, 2000).unwrap_err(),
            MediaCapError::Expired
        );
        // Exact boundary is still valid.
        assert!(validate_media_cap(SECRET, &t, 1000).is_ok());
    }

    #[test]
    fn wrong_secret_is_rejected() {
        let t = create_media_cap(SECRET, "local", "a.png", CapOp::Read, 9999);
        let other = b"different-secret-32bytes!!!!!!!!";
        assert_eq!(
            validate_media_cap(other, &t, 1000).unwrap_err(),
            MediaCapError::BadSignature
        );
    }

    #[test]
    fn tampered_token_is_rejected() {
        let t = create_media_cap(SECRET, "local", "a.png", CapOp::Write, 9999);
        let mut chars: Vec<char> = t.chars().collect();
        let mid = chars.len() / 2;
        chars[mid] = if chars[mid] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        assert!(validate_media_cap(SECRET, &tampered, 1000).is_err());
    }

    #[test]
    fn media_path_with_pipe_survives() {
        let t = create_media_cap(SECRET, "local", "weird|name.png", CapOp::Read, 9999);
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
        let a = create_media_cap(SECRET, "local", "a.png", CapOp::Read, 9999);
        let b = create_media_cap(SECRET, "local", "b.png", CapOp::Read, 9999);
        assert_ne!(a, b);
    }
}
