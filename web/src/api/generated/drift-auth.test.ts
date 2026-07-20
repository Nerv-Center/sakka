// Drift tests for the auth/passkey/TOTP/OIDC/LSP/bootstrap/auth-theme
// domain's GENERATED API contracts. Same pattern as drift.test.ts: these
// assert the failure modes a hand-written validation layer would have
// caught (missing field, retyped field, additive forward-compat) - now
// against the schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional in the generated contract, so
// missing-field rejection is only asserted for genuinely-required fields.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  LoginResult, AuthResponse, PasskeyInfo, TotpStatusResponse, AuthTheme,
  StateOptions, TotpSetupResponse, LspStatus, BootstrapStatus, OidcProviderInfo,
} from './index'

describe('LoginResult (/api/auth/login, /api/auth/passkey/authenticate/finish)', () => {
  const success = { token: 'tok-abc123', user: { id: 1, username: 'alice', role: 'admin' } }
  const mfaRequired = { needs_totp: true, mfa_token: 'mfa-token-xyz' }

  it('accepts a complete session payload (the success branch)', () => {
    expect(Value.Check(LoginResult, success)).toBe(true)
  })
  it('accepts a complete MFA-challenge payload (the other branch of the untagged union)', () => {
    expect(Value.Check(LoginResult, mfaRequired)).toBe(true)
  })
  it('rejects a payload matching neither branch (missing required fields on both)', () => {
    expect(Value.Check(LoginResult, {})).toBe(false)
    expect(Value.Check(LoginResult, { token: 'tok-abc123' })).toBe(false)
    expect(Value.Check(LoginResult, { needs_totp: true })).toBe(false)
  })
  it('rejects a retyped field on either branch', () => {
    expect(Value.Check(LoginResult, { ...success, token: 42 })).toBe(false)
    expect(Value.Check(LoginResult, { ...mfaRequired, mfa_token: 42 })).toBe(false)
  })
  it('accepts an additive backend field on either branch (forward-compatible)', () => {
    expect(Value.Check(LoginResult, { ...success, new_backend_field: 42 })).toBe(true)
    expect(Value.Check(LoginResult, { ...mfaRequired, new_backend_field: 42 })).toBe(true)
  })
})

describe('AuthResponse (/api/auth/register, /api/auth/oidc/exchange, /api/auth/totp/verify)', () => {
  const valid = { token: 'tok-abc123', user: { id: 1, username: 'alice', role: 'admin' } }
  it('accepts a complete payload', () => {
    expect(Value.Check(AuthResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { token: _t, ...drifted } = valid
    expect(Value.Check(AuthResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(AuthResponse, { ...valid, token: 42 })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(AuthResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PasskeyInfo (/api/auth/passkey/register/finish, /api/auth/passkeys)', () => {
  const valid = { id: 1, user_id: 2, name: 'YubiKey 5', created_at: 1700000000, last_used_at: 1700100000 }
  it('accepts a complete payload', () => {
    expect(Value.Check(PasskeyInfo, valid)).toBe(true)
  })
  it('accepts last_used_at as null or omitted (never-used passkey)', () => {
    expect(Value.Check(PasskeyInfo, { ...valid, last_used_at: null })).toBe(true)
    const { last_used_at: _l, ...withoutLastUsed } = valid
    expect(Value.Check(PasskeyInfo, withoutLastUsed)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { user_id: _u, ...drifted } = valid
    expect(Value.Check(PasskeyInfo, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PasskeyInfo, { ...valid, id: '1' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PasskeyInfo, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('TotpStatusResponse (/api/auth/totp/status)', () => {
  const valid = { enabled: true, enrolled_at: 1700000000 }
  it('accepts a complete payload', () => {
    expect(Value.Check(TotpStatusResponse, valid)).toBe(true)
  })
  it('accepts enrolled_at as null or omitted (not enrolled)', () => {
    expect(Value.Check(TotpStatusResponse, { enabled: false, enrolled_at: null })).toBe(true)
    expect(Value.Check(TotpStatusResponse, { enabled: false })).toBe(true)
  })
  it('rejects a missing required field', () => {
    expect(Value.Check(TotpStatusResponse, { enrolled_at: 1700000000 })).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(TotpStatusResponse, { ...valid, enabled: 'true' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(TotpStatusResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('AuthTheme (/api/auth/login-theme, /api/auth/invite-theme)', () => {
  const valid = { theme: 'vanilla-base', effect: { effect: 'starfield', stars: 600 }, cardStyle: 'glass-default', tokens: ':root{--accent:#000}' }
  it('accepts a complete payload', () => {
    expect(Value.Check(AuthTheme, valid)).toBe(true)
  })
  it('accepts effect as null or omitted (no animated background)', () => {
    expect(Value.Check(AuthTheme, { ...valid, effect: null })).toBe(true)
    const { effect: _e, ...withoutEffect } = valid
    expect(Value.Check(AuthTheme, withoutEffect)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { cardStyle: _c, ...drifted } = valid
    expect(Value.Check(AuthTheme, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(AuthTheme, { ...valid, tokens: 42 })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(AuthTheme, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Flat trivial responses — slim pairs ─────────────────────────────────

describe('StateOptions (/api/auth/passkey/register/start, /api/auth/passkey/authenticate/start)', () => {
  const valid = { state_id: 'state-abc123', options: { challenge: 'xyz', rp: { id: 'sakka.example' } } }
  it('accepts a complete payload', () => {
    expect(Value.Check(StateOptions, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(StateOptions, { ...valid, state_id: 42 })).toBe(false)
  })
})

describe('TotpSetupResponse (/api/auth/totp/setup/start)', () => {
  const valid = { secret: 'JBSWY3DPEHPK3PXP', otpauth_uri: 'otpauth://totp/Sakka:alice?secret=JBSWY3DPEHPK3PXP' }
  it('accepts a complete payload', () => {
    expect(Value.Check(TotpSetupResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(TotpSetupResponse, { ...valid, secret: 42 })).toBe(false)
  })
})

describe('LspStatus (/api/lsp/status)', () => {
  const valid = { enabled: true, path: '/usr/local/bin/tinymist', source: 'path' }
  it('accepts a complete payload', () => {
    expect(Value.Check(LspStatus, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(LspStatus, { ...valid, enabled: 'true' })).toBe(false)
  })
  it('rejects a source outside the closed 2-value vocabulary', () => {
    expect(Value.Check(LspStatus, { ...valid, source: 'downloaded' })).toBe(false)
  })
})

describe('BootstrapStatus (/api/auth/bootstrap)', () => {
  const valid = { needs_setup: true }
  it('accepts a complete payload', () => {
    expect(Value.Check(BootstrapStatus, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(BootstrapStatus, { needs_setup: 'true' })).toBe(false)
  })
})

describe('OidcProviderInfo (/api/auth/oidc/providers)', () => {
  const valid = { name: 'github', display_name: 'GitHub' }
  it('accepts a complete payload', () => {
    expect(Value.Check(OidcProviderInfo, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(OidcProviderInfo, { ...valid, display_name: 42 })).toBe(false)
  })
})
