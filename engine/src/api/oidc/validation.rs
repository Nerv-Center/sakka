//! Check provider ID token claims for the OIDC callback. Exchange and sign-in stay in the parent module.

use super::base64url_decode;

/// Decode a JWT payload (middle segment) without signature verification.
///
/// Signature verification is unnecessary for the authorization code flow:
/// the token comes directly from the provider's token endpoint via a TLS
/// connection we initiated — not through the browser.
fn decode_jwt_claims(jwt: &str) -> Option<serde_json::Value> {
    let payload = jwt.split('.').nth(1)?;
    let bytes = base64url_decode(payload)?;
    serde_json::from_slice(&bytes).ok()
}

/// Validate id_token claims (iss, aud, exp, nonce, sub).
///
/// Returns the validated subject, or a descriptive error string.
/// Skips issuer check if `expected_issuer` is None (manual OAuth2 providers
/// that don't have a configured issuer URL).
pub(super) fn validate_id_token(
    id_token: &str,
    expected_issuer: Option<&str>,
    expected_audience: &str,
    expected_nonce: &str,
) -> Result<String, String> {
    let claims = decode_jwt_claims(id_token).ok_or("failed to decode id_token JWT payload")?;

    // iss: must match the provider's issuer URL (if known)
    if let Some(expected_iss) = expected_issuer {
        let iss = claims["iss"].as_str().ok_or("id_token missing iss")?;
        let expected_trimmed = expected_iss.trim_end_matches('/');
        let iss_trimmed = iss.trim_end_matches('/');
        if iss_trimmed != expected_trimmed {
            return Err(format!(
                "id_token iss mismatch: expected {expected_trimmed}, got {iss_trimmed}"
            ));
        }
    }

    // aud: must contain our client_id
    match &claims["aud"] {
        serde_json::Value::String(s) if s == expected_audience => {}
        serde_json::Value::Array(arr)
            if arr.iter().any(|v| v.as_str() == Some(expected_audience)) => {}
        _ => return Err(format!("id_token aud does not contain {expected_audience}")),
    }

    // exp: must be in the future (with 60s clock skew tolerance)
    let exp = claims["exp"].as_u64().ok_or("id_token missing exp")?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| format!("system clock is set before 1970: {e}"))?
        .as_secs();
    if exp.saturating_add(60) < now {
        return Err(format!("id_token expired: exp={exp}, now={now}"));
    }

    // nonce: must match what we sent in the auth request
    let nonce = claims["nonce"].as_str().ok_or("id_token missing nonce")?;
    if nonce != expected_nonce {
        return Err("id_token nonce mismatch".to_string());
    }

    let sub = claims["sub"].as_str().ok_or("id_token missing sub")?;
    Ok(sub.to_owned())
}
