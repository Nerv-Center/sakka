/*!
 * Error messages, abort reason, extension warning and isValidDomain pattern from @simplewebauthn/browser 13.3.0:
 *
 * MIT License
 *
 * Copyright (c) 2020 Matthew Miller
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
 * associated documentation files (the "Software"), to deal in the Software without restriction,
 * including without limitation the rights to use, copy, modify, merge, publish, distribute,
 * sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in all copies or substantial
 * portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
 * NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
 * NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES
 * OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
 * CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
 */
/**
 * Passkey registration and sign-in through the browser's WebAuthn API.
 *
 * The server (webauthn-rs) sends its options wrapped in `{ publicKey }`, with
 * the challenge, user id and credential ids as unpadded base64url; the browser
 * takes and returns ArrayBuffers. These functions convert both ways and return
 * the credential in the JSON shape the server's finish endpoints read. One
 * ceremony runs at a time: starting one aborts any still waiting for the user.
 *
 * Browser errors keep their name; where the WebAuthn spec gives a reason for
 * that name under the options sent, the message states the reason.
 */

/** A new credential as the registration finish endpoint reads it. */
export interface RegistrationResponseJSON {
  id: string
  rawId: string
  response: {
    attestationObject: string
    clientDataJSON: string
    transports?: string[]
    publicKeyAlgorithm?: number
    publicKey?: string
    authenticatorData?: string
  }
  type: string
  clientExtensionResults: AuthenticationExtensionsClientOutputs
  authenticatorAttachment?: AuthenticatorAttachment
}

/** A signed assertion as the sign-in finish endpoint reads it. */
export interface AuthenticationResponseJSON {
  id: string
  rawId: string
  response: {
    authenticatorData: string
    clientDataJSON: string
    signature: string
    userHandle?: string
  }
  type: string
  clientExtensionResults: AuthenticationExtensionsClientOutputs
  authenticatorAttachment?: AuthenticatorAttachment
}

/** Unpadded base64url, the encoding webauthn-rs uses for binary fields. */
export function bufferToBase64url(buffer: ArrayBuffer): string {
  let binary = ''
  for (const byte of new Uint8Array(buffer)) binary += String.fromCharCode(byte)
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=/g, '')
}

/**
 * Decodes base64url, padded or not. atob also accepts standard base64 ('+' and
 * '/') and skips ASCII whitespace; other input that is not base64 throws.
 */
export function base64urlToBuffer(value: string): ArrayBuffer {
  const base64 = value.replace(/-/g, '+').replace(/_/g, '/')
  const binary = atob(base64.padEnd(base64.length + (4 - (base64.length % 4)) % 4, '='))
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i)
  return bytes.buffer
}

/**
 * Creates a passkey from the server's registration options and returns it for
 * the registration finish endpoint.
 */
export async function registerPasskey(serverOptions: unknown): Promise<RegistrationResponseJSON> {
  requireWebAuthn()
  const options = (serverOptions as { publicKey: PublicKeyCredentialCreationOptionsJSON }).publicKey
  const publicKey = {
    ...options,
    challenge: base64urlToBuffer(options.challenge),
    user: { ...options.user, id: base64urlToBuffer(options.user.id) },
    excludeCredentials: options.excludeCredentials?.map(toDescriptor),
  } as PublicKeyCredentialCreationOptions

  let credential: PublicKeyCredential | null
  try {
    credential = await navigator.credentials.create({ publicKey, signal: startCeremony() }) as PublicKeyCredential | null
  } catch (error) {
    throw registrationError(error, publicKey)
  }
  if (!credential) throw new Error('Registration was not completed')

  const response = credential.response as AuthenticatorAttestationResponse
  const transports = typeof response.getTransports === 'function' ? response.getTransports() : undefined
  const publicKeyAlgorithm = optionalResult(response, response.getPublicKeyAlgorithm, 'getPublicKeyAlgorithm()', algorithm => algorithm)
  const publicKeyEncoded = optionalResult(response, response.getPublicKey, 'getPublicKey()', key => key === null ? undefined : bufferToBase64url(key))
  const authenticatorData = optionalResult(response, response.getAuthenticatorData, 'getAuthenticatorData()', bufferToBase64url)
  return {
    id: credential.id,
    rawId: bufferToBase64url(credential.rawId),
    response: {
      attestationObject: bufferToBase64url(response.attestationObject),
      clientDataJSON: bufferToBase64url(response.clientDataJSON),
      transports,
      publicKeyAlgorithm,
      publicKey: publicKeyEncoded,
      authenticatorData,
    },
    type: credential.type,
    clientExtensionResults: credential.getClientExtensionResults(),
    authenticatorAttachment: knownAttachment(credential.authenticatorAttachment),
  }
}

/**
 * Signs the server's challenge with a passkey the user picks and returns the
 * assertion for the sign-in finish endpoint.
 */
export async function signInWithPasskey(serverOptions: unknown): Promise<AuthenticationResponseJSON> {
  requireWebAuthn()
  const options = (serverOptions as { publicKey: PublicKeyCredentialRequestOptionsJSON }).publicKey
  const publicKey = {
    ...options,
    challenge: base64urlToBuffer(options.challenge),
    // An empty list would stop the browser from offering discoverable passkeys.
    allowCredentials: options.allowCredentials?.length !== 0 ? options.allowCredentials?.map(toDescriptor) : undefined,
  } as PublicKeyCredentialRequestOptions

  let credential: PublicKeyCredential | null
  try {
    credential = await navigator.credentials.get({ publicKey, signal: startCeremony() }) as PublicKeyCredential | null
  } catch (error) {
    throw authenticationError(error, publicKey)
  }
  if (!credential) throw new Error('Authentication was not completed')

  const response = credential.response as AuthenticatorAssertionResponse
  return {
    id: credential.id,
    rawId: bufferToBase64url(credential.rawId),
    response: {
      authenticatorData: bufferToBase64url(response.authenticatorData),
      clientDataJSON: bufferToBase64url(response.clientDataJSON),
      signature: bufferToBase64url(response.signature),
      userHandle: response.userHandle ? bufferToBase64url(response.userHandle) : undefined,
    },
    type: credential.type,
    clientExtensionResults: credential.getClientExtensionResults(),
    authenticatorAttachment: knownAttachment(credential.authenticatorAttachment),
  }
}

function requireWebAuthn(): void {
  if (typeof globalThis.PublicKeyCredential !== 'function') {
    throw new Error('WebAuthn is not supported in this browser')
  }
}

let ceremony: AbortController | undefined

/** Aborts the ceremony still in progress, if any, and returns the signal for a new one. */
function startCeremony(): AbortSignal {
  if (ceremony) {
    const reason = new Error('Cancelling existing WebAuthn API call for new one')
    reason.name = 'AbortError'
    ceremony.abort(reason)
  }
  ceremony = new AbortController()
  return ceremony.signal
}

function toDescriptor(descriptor: PublicKeyCredentialDescriptorJSON): PublicKeyCredentialDescriptor {
  return { ...descriptor, id: base64urlToBuffer(descriptor.id) } as PublicKeyCredentialDescriptor
}

function knownAttachment(attachment: string | null): AuthenticatorAttachment | undefined {
  return attachment === 'platform' || attachment === 'cross-platform' ? attachment : undefined
}

/**
 * The converted result of a WebAuthn Level 3 response method, or undefined
 * when the browser lacks the method or the call or conversion throws.
 * Password-manager extensions that take over navigator.credentials sometimes
 * implement these wrongly.
 */
function optionalResult<T, R>(
  response: AuthenticatorAttestationResponse,
  method: (() => T) | undefined,
  name: string,
  convert: (value: T) => R,
): R | undefined {
  if (typeof method !== 'function') return undefined
  try {
    return convert(method.call(response))
  } catch (error) {
    console.warn(`The browser extension that intercepted this WebAuthn API call incorrectly implemented ${name}. You should report this error to them.\n`, error)
    return undefined
  }
}

/** An error the browser raised, which is a DOMException unless an extension threw something else. */
type BrowserError = { name?: unknown; message?: string }

function withReason(cause: unknown, message: string | undefined): Error {
  const error = new Error(message, { cause })
  error.name = (cause as BrowserError).name as string
  return error
}

function registrationError(cause: unknown, publicKey: PublicKeyCredentialCreationOptions): unknown {
  const { name, message } = cause as BrowserError
  const selection = publicKey.authenticatorSelection
  switch (name) {
    case 'AbortError':
      return withReason(cause, 'Registration ceremony was sent an abort signal')
    case 'ConstraintError':
      if (selection?.requireResidentKey === true) {
        return withReason(cause, 'Discoverable credentials were required but no available authenticator supported it')
      }
      if (selection?.userVerification === 'required') {
        return withReason(cause, 'User verification was required but no available authenticator supported it')
      }
      return cause
    case 'InvalidStateError':
      return withReason(cause, 'The authenticator was previously registered')
    case 'NotAllowedError':
      // Browsers use this for a cancelled prompt, a timeout and more; their own message says which.
      return withReason(cause, message)
    case 'NotSupportedError':
      return publicKey.pubKeyCredParams.some(param => param.type === 'public-key')
        ? withReason(cause, 'No available authenticator supported any of the specified pubKeyCredParams algorithms')
        : withReason(cause, 'No entry in pubKeyCredParams was of type "public-key"')
    case 'SecurityError':
      return domainError(cause, publicKey.rp.id) ?? cause
    case 'TypeError': {
      const userIdLength = (publicKey.user.id as ArrayBuffer).byteLength
      return userIdLength < 1 || userIdLength > 64 ? withReason(cause, 'User ID was not between 1 and 64 characters') : cause
    }
    case 'UnknownError':
      return withReason(cause, 'The authenticator was unable to process the specified options, or could not create a new credential')
    default:
      return cause
  }
}

function authenticationError(cause: unknown, publicKey: PublicKeyCredentialRequestOptions): unknown {
  const { name, message } = cause as BrowserError
  switch (name) {
    case 'AbortError':
      return withReason(cause, 'Authentication ceremony was sent an abort signal')
    case 'NotAllowedError':
      return withReason(cause, message)
    case 'SecurityError':
      return domainError(cause, publicKey.rpId) ?? cause
    case 'UnknownError':
      return withReason(cause, 'The authenticator was unable to process the specified options, or could not create a new assertion signature')
    default:
      return cause
  }
}

/** The reason for a SecurityError when the page's host or the RP ID is wrong, else undefined. */
function domainError(cause: unknown, rpId: string | undefined): Error | undefined {
  const host = globalThis.location.hostname
  if (!isValidDomain(host)) return withReason(cause, `${host} is an invalid domain`)
  if (rpId !== host) return withReason(cause, `The RP ID "${rpId}" is invalid for this domain`)
  return undefined
}

/** localhost, or a dotted name of ASCII or punycode labels (https://url.spec.whatwg.org/#valid-domain). */
function isValidDomain(hostname: string): boolean {
  return hostname === 'localhost'
    || /^((xn--[a-z0-9-]+|[a-z0-9]+(-[a-z0-9]+)*)\.)+([a-z]{2,}|xn--[a-z0-9-]+)$/i.test(hostname)
}
