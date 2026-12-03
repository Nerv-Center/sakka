import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import fc from 'fast-check'
import { base64urlToBuffer, bufferToBase64url, registerPasskey, signInWithPasskey } from './webauthn'

// The browser hands back ArrayBuffers; the server sends and expects base64url
// without padding. These fixtures cover '-', '_' and every padding length.
const bytes = (...values: number[]) => new Uint8Array(values).buffer
const text = (value: string) => new TextEncoder().encode(value).buffer
const decoded = (buffer: unknown) => Array.from(new Uint8Array(buffer as ArrayBuffer))

/** Registration options as webauthn-rs serializes them: wrapped in `publicKey`. */
function creationOptions(overrides: Partial<PublicKeyCredentialCreationOptionsJSON> = {}) {
  return {
    publicKey: {
      rp: { name: 'Sakka', id: 'cms.example.com' },
      user: { id: 'YWxpY2X-', name: 'alice', displayName: 'Alice' },
      challenge: '-_-_ECA',
      pubKeyCredParams: [{ type: 'public-key', alg: -7 }, { type: 'public-key', alg: -257 }],
      timeout: 300000,
      excludeCredentials: [{ type: 'public-key', id: '_-7d', transports: ['usb', 'hybrid'] }],
      authenticatorSelection: { residentKey: 'discouraged', requireResidentKey: false, userVerification: 'required' },
      attestation: 'none',
      extensions: { credProps: true },
      ...overrides,
    } satisfies PublicKeyCredentialCreationOptionsJSON,
  }
}

/** Sign-in options as webauthn-rs serializes them for a discoverable credential. */
function requestOptions(overrides: Partial<PublicKeyCredentialRequestOptionsJSON> = {}) {
  return {
    publicKey: {
      challenge: '-_-_ECA',
      timeout: 300000,
      rpId: 'cms.example.com',
      allowCredentials: [],
      userVerification: 'required',
      ...overrides,
    } satisfies PublicKeyCredentialRequestOptionsJSON,
  }
}

function attestationCredential(response: Record<string, unknown> = {}, attachment: string | null = 'platform') {
  return {
    id: 'AQID-_8',
    rawId: bytes(1, 2, 3, 0xfb, 0xff),
    type: 'public-key',
    authenticatorAttachment: attachment,
    response: {
      clientDataJSON: text('{"type":"webauthn.create"}'),
      attestationObject: bytes(0xa3, 0x63, 0x66, 0x6d, 0x74),
      getTransports: () => ['internal', 'hybrid'],
      getPublicKeyAlgorithm: () => -7,
      getPublicKey: () => bytes(0x30, 0x59, 0x30, 0x13),
      getAuthenticatorData: () => bytes(0x49, 0x96, 0x0d, 0xe5, 0x88),
      ...response,
    },
    getClientExtensionResults: () => ({ credProps: { rk: false } }),
  }
}

function assertionCredential(userHandle: ArrayBuffer | null = bytes(0x61, 0x6c, 0x69, 0x63, 0x65, 0xfe), attachment: string | null = 'cross-platform') {
  return {
    id: 'AQID-_8',
    rawId: bytes(1, 2, 3, 0xfb, 0xff),
    type: 'public-key',
    authenticatorAttachment: attachment,
    response: {
      clientDataJSON: text('{"type":"webauthn.get"}'),
      authenticatorData: bytes(0x49, 0x96, 0x0d, 0xe5, 0x88),
      signature: bytes(0x30, 0x45, 0x02, 0x20, 0xff),
      userHandle,
    },
    getClientExtensionResults: () => ({}),
  }
}

/** A browser error by name and message, the options that change how it is reported, and the message expected. */
type ErrorCase<Options> = [name: string, message: string, overrides: Partial<Options>, expected: string]

/** What the server receives: the JSON request body field, not the in-memory object. */
const wire = (value: unknown) => JSON.parse(JSON.stringify(value))

const create = vi.fn()
const get = vi.fn()

beforeEach(() => {
  create.mockReset()
  get.mockReset()
  vi.stubGlobal('PublicKeyCredential', function PublicKeyCredential() {})
  vi.stubGlobal('navigator', { credentials: { create, get } })
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('base64url conversions', () => {
  it('encode as unpadded base64url, the same as Node', () => {
    fc.assert(fc.property(fc.uint8Array({ maxLength: 70 }), array => {
      expect(bufferToBase64url(array.buffer)).toBe(Buffer.from(array).toString('base64url'))
    }))
  })

  it('decode what they encode, with or without padding', () => {
    fc.assert(fc.property(fc.uint8Array({ maxLength: 70 }), array => {
      const encoded = Buffer.from(array).toString('base64url')
      expect(decoded(base64urlToBuffer(encoded))).toEqual(Array.from(array))
      expect(decoded(base64urlToBuffer(Buffer.from(array).toString('base64')))).toEqual(Array.from(array))
    }))
  })

  it('refuse input that is not base64', () => {
    expect(() => base64urlToBuffer('ab*d')).toThrow()
    expect(() => base64urlToBuffer('abcde')).toThrow()
  })
})

describe('registerPasskey', () => {
  it('passes the server options to navigator.credentials.create with the ids and challenge decoded', async () => {
    create.mockResolvedValue(attestationCredential())
    await registerPasskey(creationOptions())

    expect(create).toHaveBeenCalledTimes(1)
    const options = create.mock.calls[0]![0]
    expect(options.signal).toBeInstanceOf(AbortSignal)
    expect(options.mediation).toBeUndefined()
    const { publicKey } = options
    expect(decoded(publicKey.challenge)).toEqual([0xfb, 0xff, 0xbf, 0x10, 0x20])
    expect(decoded(publicKey.user.id)).toEqual([0x61, 0x6c, 0x69, 0x63, 0x65, 0xfe])
    expect(publicKey.user).toMatchObject({ name: 'alice', displayName: 'Alice' })
    expect(publicKey.excludeCredentials).toHaveLength(1)
    expect(decoded(publicKey.excludeCredentials[0].id)).toEqual([0xff, 0xee, 0xdd])
    expect(publicKey.excludeCredentials[0]).toMatchObject({ type: 'public-key', transports: ['usb', 'hybrid'] })
    expect(publicKey).toMatchObject({
      rp: { name: 'Sakka', id: 'cms.example.com' },
      pubKeyCredParams: [{ type: 'public-key', alg: -7 }, { type: 'public-key', alg: -257 }],
      timeout: 300000,
      authenticatorSelection: { residentKey: 'discouraged', requireResidentKey: false, userVerification: 'required' },
      attestation: 'none',
      extensions: { credProps: true },
    })
  })

  it('passes no excluded credentials when the server lists none', async () => {
    create.mockResolvedValue(attestationCredential())
    await registerPasskey(creationOptions({ excludeCredentials: undefined }))
    expect(create.mock.calls[0]![0].publicKey.excludeCredentials).toBeUndefined()
  })

  it('returns the new credential as base64url JSON for the server', async () => {
    create.mockResolvedValue(attestationCredential())
    expect(wire(await registerPasskey(creationOptions()))).toStrictEqual({
      id: 'AQID-_8',
      rawId: 'AQID-_8',
      response: {
        attestationObject: 'o2NmbXQ',
        clientDataJSON: 'eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIn0',
        transports: ['internal', 'hybrid'],
        publicKeyAlgorithm: -7,
        publicKey: 'MFkwEw',
        authenticatorData: 'SZYN5Yg',
      },
      type: 'public-key',
      clientExtensionResults: { credProps: { rk: false } },
      authenticatorAttachment: 'platform',
    })
  })

  it('leaves out the response fields a browser does not provide', async () => {
    create.mockResolvedValue(attestationCredential({
      getTransports: undefined,
      getPublicKeyAlgorithm: undefined,
      getPublicKey: () => null,
      getAuthenticatorData: undefined,
    }, 'roaming'))
    expect(wire(await registerPasskey(creationOptions()))).toStrictEqual({
      id: 'AQID-_8',
      rawId: 'AQID-_8',
      response: {
        attestationObject: 'o2NmbXQ',
        clientDataJSON: 'eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIn0',
      },
      type: 'public-key',
      clientExtensionResults: { credProps: { rk: false } },
    })
  })

  it('leaves out a response field whose getter throws, and warns about the extension that broke it', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const broken = () => { throw new Error('not implemented') }
    create.mockResolvedValue(attestationCredential({
      getPublicKeyAlgorithm: broken,
      getPublicKey: broken,
      getAuthenticatorData: broken,
    }))
    const body = wire(await registerPasskey(creationOptions()))
    expect(body.response).toStrictEqual({
      attestationObject: 'o2NmbXQ',
      clientDataJSON: 'eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIn0',
      transports: ['internal', 'hybrid'],
    })
    expect(warn.mock.calls.map(call => call[0])).toEqual([
      expect.stringContaining('incorrectly implemented getPublicKeyAlgorithm()'),
      expect.stringContaining('incorrectly implemented getPublicKey()'),
      expect.stringContaining('incorrectly implemented getAuthenticatorData()'),
    ])
    warn.mockRestore()
  })

  it('leaves out a response field whose getter returns something that is not a buffer, and warns', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    create.mockResolvedValue(attestationCredential({
      getPublicKey: () => -1,
      getAuthenticatorData: () => -1,
    }))
    const body = wire(await registerPasskey(creationOptions()))
    expect(body.response).not.toHaveProperty('publicKey')
    expect(body.response).not.toHaveProperty('authenticatorData')
    expect(warn.mock.calls.map(call => call[0])).toEqual([
      expect.stringContaining('incorrectly implemented getPublicKey()'),
      expect.stringContaining('incorrectly implemented getAuthenticatorData()'),
    ])
    warn.mockRestore()
  })

  it('sends an empty string for a public key or authenticator data getter that returns undefined', async () => {
    create.mockResolvedValue(attestationCredential({
      getPublicKey: () => undefined,
      getAuthenticatorData: () => undefined,
    }))
    const body = wire(await registerPasskey(creationOptions()))
    expect(body.response).toMatchObject({ publicKey: '', authenticatorData: '' })
  })

  it('refuses to start when the browser has no WebAuthn', async () => {
    vi.stubGlobal('PublicKeyCredential', undefined)
    await expect(registerPasskey(creationOptions())).rejects.toThrow('WebAuthn is not supported in this browser')
    expect(create).not.toHaveBeenCalled()
  })

  it('fails when the browser returns no credential', async () => {
    create.mockResolvedValue(null)
    await expect(registerPasskey(creationOptions())).rejects.toThrow('Registration was not completed')
  })

  it.each<ErrorCase<PublicKeyCredentialCreationOptionsJSON>>([
    ['AbortError', 'any', {}, 'Registration ceremony was sent an abort signal'],
    ['NotAllowedError', 'The operation either timed out or was not allowed.', {}, 'The operation either timed out or was not allowed.'],
    ['InvalidStateError', 'any', {}, 'The authenticator was previously registered'],
    ['ConstraintError', 'any', { authenticatorSelection: { requireResidentKey: true } }, 'Discoverable credentials were required but no available authenticator supported it'],
    ['ConstraintError', 'any', { authenticatorSelection: { userVerification: 'required' } }, 'User verification was required but no available authenticator supported it'],
    ['ConstraintError', 'left alone', { authenticatorSelection: { userVerification: 'preferred' } }, 'left alone'],
    ['NotSupportedError', 'any', { pubKeyCredParams: [{ type: 'other' as PublicKeyCredentialType, alg: -7 }] }, 'No entry in pubKeyCredParams was of type "public-key"'],
    ['NotSupportedError', 'any', {}, 'No available authenticator supported any of the specified pubKeyCredParams algorithms'],
    ['SecurityError', 'any', { rp: { name: 'Sakka', id: 'other.example.com' } }, 'The RP ID "other.example.com" is invalid for this domain'],
    ['SecurityError', 'left alone', {}, 'left alone'],
    ['TypeError', 'any', { user: { id: '', name: 'alice', displayName: 'Alice' } }, 'User ID was not between 1 and 64 characters'],
    ['TypeError', 'left alone', {}, 'left alone'],
    ['UnknownError', 'any', {}, 'The authenticator was unable to process the specified options, or could not create a new credential'],
    ['DataError', 'left alone', {}, 'left alone'],
  ])('reports a %s from the browser (message %s, options %o) as: %s', async (name, message, overrides, expected) => {
    vi.stubGlobal('location', { hostname: 'cms.example.com' })
    const browserError = new DOMException(message, name)
    create.mockRejectedValue(browserError)
    const error = await registerPasskey(creationOptions(overrides)).catch((e: unknown) => e)
    expect(error).toBeInstanceOf(Error)
    expect((error as Error).message).toBe(expected)
    expect((error as Error).name).toBe(name)
    if (message === 'left alone') expect(error).toBe(browserError)
    else expect((error as Error).cause).toBe(browserError)
  })

  it('reports a SecurityError on a host that is not a valid domain', async () => {
    vi.stubGlobal('location', { hostname: '127.0.0.1' })
    create.mockRejectedValue(new DOMException('any', 'SecurityError'))
    await expect(registerPasskey(creationOptions())).rejects.toThrow('127.0.0.1 is an invalid domain')
  })

  it('aborts a ceremony still waiting when a new one starts', async () => {
    create.mockImplementationOnce(({ signal }: { signal: AbortSignal }) => new Promise((_, reject) => {
      signal.addEventListener('abort', () => reject(signal.reason))
    }))
    create.mockResolvedValueOnce(attestationCredential())
    const first = registerPasskey(creationOptions())
    const second = registerPasskey(creationOptions())
    await expect(first).rejects.toThrow('Registration ceremony was sent an abort signal')
    await expect(second).resolves.toMatchObject({ id: 'AQID-_8' })
    expect(create.mock.calls[0]![0].signal.aborted).toBe(true)
    expect(create.mock.calls[1]![0].signal.aborted).toBe(false)
  })
})

describe('signInWithPasskey', () => {
  it('passes the server options to navigator.credentials.get with the challenge decoded and no empty allow list', async () => {
    get.mockResolvedValue(assertionCredential())
    await signInWithPasskey(requestOptions())

    expect(get).toHaveBeenCalledTimes(1)
    const options = get.mock.calls[0]![0]
    expect(options.signal).toBeInstanceOf(AbortSignal)
    expect(options.mediation).toBeUndefined()
    expect(decoded(options.publicKey.challenge)).toEqual([0xfb, 0xff, 0xbf, 0x10, 0x20])
    expect(options.publicKey.allowCredentials).toBeUndefined()
    expect(options.publicKey).toMatchObject({ timeout: 300000, rpId: 'cms.example.com', userVerification: 'required' })
  })

  it('decodes the ids of allowed credentials', async () => {
    get.mockResolvedValue(assertionCredential())
    await signInWithPasskey(requestOptions({ allowCredentials: [{ type: 'public-key', id: '_-7d', transports: ['internal'] }] }))
    const [allowed] = get.mock.calls[0]![0].publicKey.allowCredentials
    expect(decoded(allowed.id)).toEqual([0xff, 0xee, 0xdd])
    expect(allowed).toMatchObject({ type: 'public-key', transports: ['internal'] })
  })

  it('returns the assertion as base64url JSON for the server', async () => {
    get.mockResolvedValue(assertionCredential())
    expect(wire(await signInWithPasskey(requestOptions()))).toStrictEqual({
      id: 'AQID-_8',
      rawId: 'AQID-_8',
      response: {
        authenticatorData: 'SZYN5Yg',
        clientDataJSON: 'eyJ0eXBlIjoid2ViYXV0aG4uZ2V0In0',
        signature: 'MEUCIP8',
        userHandle: 'YWxpY2X-',
      },
      type: 'public-key',
      clientExtensionResults: {},
      authenticatorAttachment: 'cross-platform',
    })
  })

  it('leaves out a missing user handle and an unknown attachment', async () => {
    get.mockResolvedValue(assertionCredential(null, null))
    const body = wire(await signInWithPasskey(requestOptions()))
    expect(body.response).not.toHaveProperty('userHandle')
    expect(body).not.toHaveProperty('authenticatorAttachment')
  })

  it('refuses to start when the browser has no WebAuthn', async () => {
    vi.stubGlobal('PublicKeyCredential', undefined)
    await expect(signInWithPasskey(requestOptions())).rejects.toThrow('WebAuthn is not supported in this browser')
    expect(get).not.toHaveBeenCalled()
  })

  it('fails when the browser returns no credential', async () => {
    get.mockResolvedValue(null)
    await expect(signInWithPasskey(requestOptions())).rejects.toThrow('Authentication was not completed')
  })

  it.each<ErrorCase<PublicKeyCredentialRequestOptionsJSON>>([
    ['AbortError', 'any', {}, 'Authentication ceremony was sent an abort signal'],
    ['NotAllowedError', 'The operation either timed out or was not allowed.', {}, 'The operation either timed out or was not allowed.'],
    ['SecurityError', 'any', { rpId: 'other.example.com' }, 'The RP ID "other.example.com" is invalid for this domain'],
    ['SecurityError', 'left alone', {}, 'left alone'],
    ['UnknownError', 'any', {}, 'The authenticator was unable to process the specified options, or could not create a new assertion signature'],
    ['InvalidStateError', 'left alone', {}, 'left alone'],
  ])('reports a %s from the browser (message %s, options %o) as: %s', async (name, message, overrides, expected) => {
    vi.stubGlobal('location', { hostname: 'cms.example.com' })
    const browserError = new DOMException(message, name)
    get.mockRejectedValue(browserError)
    const error = await signInWithPasskey(requestOptions(overrides)).catch((e: unknown) => e)
    expect(error).toBeInstanceOf(Error)
    expect((error as Error).message).toBe(expected)
    expect((error as Error).name).toBe(name)
    if (message === 'left alone') expect(error).toBe(browserError)
    else expect((error as Error).cause).toBe(browserError)
  })

  it('reports a SecurityError on a host that is not a valid domain', async () => {
    vi.stubGlobal('location', { hostname: '127.0.0.1' })
    get.mockRejectedValue(new DOMException('any', 'SecurityError'))
    await expect(signInWithPasskey(requestOptions())).rejects.toThrow('127.0.0.1 is an invalid domain')
  })

  it('aborts a registration still waiting when a sign-in starts', async () => {
    create.mockImplementationOnce(({ signal }: { signal: AbortSignal }) => new Promise((_, reject) => {
      signal.addEventListener('abort', () => reject(signal.reason))
    }))
    get.mockResolvedValueOnce(assertionCredential())
    const registration = registerPasskey(creationOptions())
    const signIn = signInWithPasskey(requestOptions())
    await expect(registration).rejects.toThrow('Registration ceremony was sent an abort signal')
    await expect(signIn).resolves.toMatchObject({ id: 'AQID-_8' })
  })
})
