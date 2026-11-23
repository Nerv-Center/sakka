//! HMAC-signed stateless media capability tokens (presigned-URL style).
//!
//! A capability authorizes exactly ONE operation (read or write) on ONE
//! `backend`/`media_path`, for one canonical source revision until `expires_at`,
//! on behalf of one job claim. HMAC-SHA256 authenticates the payload; callers
//! must also check that the claim is still live and the durable source
//! revision is current before accessing storage. Earlier versions are rejected.
//!
//! Mirrors [`super::share_token`] (same wire shape + crypto), specialised for
//! the baitai byte plane: a worker, holding no Sakka login, fetches a job's
//! source and pushes its variants using short-lived caps minted at claim time.
//!
//! ## Wire format
//!
//! ```text
//! payload = JSON [3, job_id, claim_digest|null, source_filename, source_version,
//!                 media_path, backend, op, expires_at]
//! wire    = payload_bytes ++ 0x7C ++ hmac_sha256_32_bytes
//! token   = base58(wire)
//! ```
//! `claim_digest` is the lowercase hex SHA-256 of the claim token the cap was
//! minted for, or `null` for a job claimed outside this server. JSON preserves
//! arbitrary UTF-8 filenames without delimiter ambiguity.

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

/// The payload version this module mints and accepts.
const WIRE_VERSION: u8 = 3;

/// Decoded, verified contents of a media capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaCapPayload {
    /// The job whose claim this cap acts for.
    pub job_id: i64,
    /// SHA-256 of the claim token the cap was minted for; `None` for a job
    /// claimed outside this server.
    pub claim_digest: Option<[u8; 32]>,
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

fn to_hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut digest = [0_u8; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(digest)
}

/// Create a signed capability for `cap`. The returned string is URL-safe
/// (base58 has no `+`/`/`/`=`).
pub fn create_media_cap(secret: &[u8], cap: &MediaCapPayload) -> String {
    let payload_bytes = serde_json::to_vec(&(
        WIRE_VERSION,
        cap.job_id,
        cap.claim_digest.as_ref().map(to_hex),
        &cap.source_filename,
        &cap.source_version,
        &cap.media_path,
        &cap.backend,
        cap.op.as_str(),
        cap.expires_at,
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

    type Wire = (
        u8,
        i64,
        Option<String>,
        String,
        String,
        String,
        String,
        String,
        u64,
    );
    let (
        wire_version,
        job_id,
        claim_digest,
        source_filename,
        source_version,
        media_path,
        backend,
        operation,
        expires_at,
    ): Wire = serde_json::from_slice(payload_bytes).map_err(|_| MediaCapError::MalformedPayload)?;
    let claim_digest = match claim_digest {
        Some(text) => Some(from_hex(&text).ok_or(MediaCapError::MalformedPayload)?),
        None => None,
    };
    if wire_version != WIRE_VERSION
        || job_id < 0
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
        job_id,
        claim_digest,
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

    fn payload(backend: &str, path: &str, op: CapOp, expiry: u64) -> MediaCapPayload {
        MediaCapPayload {
            job_id: 7,
            claim_digest: Some([0xab; 32]),
            source_filename: path.into(),
            source_version: "source-revision".into(),
            backend: backend.into(),
            media_path: path.into(),
            op,
            expires_at: expiry,
        }
    }

    fn bound_cap(secret: &[u8], backend: &str, path: &str, op: CapOp, expiry: u64) -> String {
        create_media_cap(secret, &payload(backend, path, op, expiry))
    }

    fn signed(payload: &[u8]) -> String {
        let mut mac = HmacSha256::new_from_slice(SECRET).unwrap();
        mac.update(payload);
        let mut wire = payload.to_vec();
        wire.push(b'|');
        wire.extend_from_slice(&mac.finalize().into_bytes());
        bs58::encode(wire).into_string()
    }

    #[test]
    fn version_two_capability_is_rejected() {
        let token = signed(br#"[2,"a.png","rev","a.png","local","r",9999]"#);
        assert_eq!(
            validate_media_cap(SECRET, &token, 1000),
            Err(MediaCapError::MalformedPayload)
        );
    }

    #[test]
    fn claim_binding_round_trips() {
        let bound = payload("local", "a.png", CapOp::Read, 9999);
        let token = create_media_cap(SECRET, &bound);
        assert_eq!(validate_media_cap(SECRET, &token, 1000), Ok(bound.clone()));

        let unclaimed = MediaCapPayload {
            claim_digest: None,
            ..bound
        };
        let token = create_media_cap(SECRET, &unclaimed);
        assert_eq!(validate_media_cap(SECRET, &token, 1000), Ok(unclaimed));
    }

    #[test]
    fn malformed_claim_digest_is_rejected() {
        let token = signed(br#"[3,7,"ABCD","a.png","rev","a.png","local","r",9999]"#);
        assert_eq!(
            validate_media_cap(SECRET, &token, 1000),
            Err(MediaCapError::MalformedPayload)
        );
    }

    const SECRET: &[u8] = b"test-server-secret-32bytes!!1234";

    #[test]
    fn unbound_legacy_capability_is_rejected() {
        let token = signed(b"photo.png|local|r|9999");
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
