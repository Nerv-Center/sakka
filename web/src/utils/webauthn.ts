/**
 * Extract the publicKey from WebAuthn options returned by webauthn-rs.
 *
 * webauthn-rs wraps the credential options in `{ publicKey: ... }`, but
 * @simplewebauthn/browser v13 expects the inner object directly.
 */
export function extractPublicKey(
  options: unknown,
): PublicKeyCredentialRequestOptions | PublicKeyCredentialCreationOptions {
  return (
    options as {
      publicKey: PublicKeyCredentialRequestOptions | PublicKeyCredentialCreationOptions
    }
  ).publicKey
}
