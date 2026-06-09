/**
 * Delegated space invitations — full-stack E2E.
 *
 * Verifies the three-pillar trust model end to end: a space-admin creates a
 * space-scoped invite, a new user redeems it and lands with the per-space role,
 * the redemption is recorded + audited, and an instance admin can see and revoke
 * any invite while a space-admin cannot reach another space's invite.
 *
 * Auth: the harness uses sakka_session cookies (planted by global-setup.ts into
 * .auth/state.json), NOT a localStorage Bearer token. adminFetch() reads the
 * session cookie from state.json and passes it as a Cookie header — exactly as
 * rbac.spec.ts and members.spec.ts do.
 */
import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __dirname = dirname(fileURLToPath(import.meta.url))
const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

// Unique suffix so parallel runs don't stomp on each other.
const SUFFIX = Date.now()
const SPACE       = `inv-e2e-${SUFFIX}`
const OTHER_SPACE = `inv-e2e-other-${SUFFIX}`
const SA_USER     = `inv-sa-${SUFFIX}`
const JOINER      = `inv-joiner-${SUFFIX}`
const PASS        = 'inv-e2e-password-123'

// ── Auth helpers ──────────────────────────────────────────────────────────────

/** Read the admin session cookie planted by globalSetup. */
function adminSessionCookie(): string {
  try {
    const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
    const cookie = (state.cookies as Array<{ name: string; value: string }>)
      .find(c => c.name === 'sakka_session')
    return cookie ? `sakka_session=${cookie.value}` : ''
  } catch {
    return ''
  }
}

/** Authenticated fetch wrapper for the global admin account. */
async function adminFetch(path: string, options: RequestInit = {}) {
  return fetch(`${API}${path}`, {
    ...options,
    headers: {
      'Content-Type': 'application/json',
      Cookie: adminSessionCookie(),
      ...((options.headers ?? {}) as Record<string, string>),
    },
  })
}

/** Log in as a test user and return their session cookie header value. */
async function loginAs(username: string, password: string): Promise<string> {
  const res = await fetch(`${API}/auth/login`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ username, password }),
  })
  if (!res.ok) throw new Error(`Login as ${username} failed: ${res.status} ${await res.text()}`)
  const setCookie = res.headers.get('set-cookie') ?? ''
  const match = setCookie.match(/sakka_session=([^;]+)/)
  if (!match?.[1]) throw new Error(`No sakka_session cookie in login response for ${username}`)
  return `sakka_session=${match[1]}`
}

/** Create a user via an admin site-wide invite + registration; return user id. */
async function createUser(username: string): Promise<number> {
  const invRes = await adminFetch('/admin/invitations', {
    method: 'POST',
    body: JSON.stringify({ role: 'user' }),
  })
  if (!invRes.ok) throw new Error(`Invite for ${username}: ${invRes.status} ${await invRes.text()}`)
  const { token } = await invRes.json() as { token: string }

  const regRes = await fetch(`${API}/auth/register`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ username, password: PASS, invitation_token: token }),
  })
  if (!regRes.ok) throw new Error(`Register ${username}: ${regRes.status} ${await regRes.text()}`)
  const { user } = await regRes.json() as { user: { id: number } }
  return user.id
}

// ── Suite ─────────────────────────────────────────────────────────────────────

test.describe('Delegated space invitations', () => {
  let saId = -1

  test.beforeAll(async () => {
    // Create the two test spaces (409 = already exists from a prior run, tolerate).
    for (const slug of [SPACE, OTHER_SPACE]) {
      const r = await adminFetch('/spaces', {
        method: 'POST',
        body: JSON.stringify({ slug, name: slug, space_type: 'blog', visibility: 'public' }),
      })
      if (!r.ok && r.status !== 409) {
        throw new Error(`Create space ${slug}: ${r.status} ${await r.text()}`)
      }
    }

    // Create the space-admin user.
    saId = await createUser(SA_USER)

    // Grant sa the space-admin role on SPACE.
    const grantRes = await adminFetch(`/admin/spaces/${SPACE}/permissions/${saId}`, {
      method: 'PUT',
      body: JSON.stringify({ role: 'space-admin' }),
    })
    if (!grantRes.ok) throw new Error(`Grant space-admin: ${grantRes.status} ${await grantRes.text()}`)
  })

  test.afterAll(async () => {
    // Best-effort cleanup: remove test users (spaces are left; they don't affect other suites).
    const listRes = await adminFetch('/admin/users?limit=200').catch(() => null)
    if (listRes?.ok) {
      const body = await listRes.json().catch(() => ({ users: [] })) as { users?: Array<{ id: number; username: string }> }
      const users = body.users ?? []
      for (const u of [SA_USER, JOINER]) {
        const found = users.find(x => x.username === u)
        if (found) await adminFetch(`/admin/users/${found.id}`, { method: 'DELETE' }).catch(() => {})
      }
    }
  })

  test('space-admin creates invite; new user redeems; role granted + audited; instance oversight + revoke', async () => {
    const saSession = await loginAs(SA_USER, PASS)

    // ── 1. space-admin creates a space-scoped invite at role 'author' ──────────
    const createRes = await fetch(`${API}/spaces/${SPACE}/invitations`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Cookie: saSession },
      body: JSON.stringify({ role: 'author', max_uses: 1 }),
    })
    expect(createRes.ok, `create invite: ${createRes.status} ${await createRes.clone().text()}`).toBeTruthy()
    const { token, token_hash } = await createRes.json() as { token: string; token_hash: string }

    // ── 2. brand-new user registers redeeming the invite ──────────────────────
    const regRes = await fetch(`${API}/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username: JOINER, password: PASS, invitation_token: token }),
    })
    expect(regRes.ok, `register joiner: ${regRes.status} ${await regRes.clone().text()}`).toBeTruthy()
    const { user: { id: joinerId } } = await regRes.json() as { user: { id: number } }

    // ── 3. joiner has the 'author' per-space role on SPACE ────────────────────
    const permsRes = await adminFetch(`/admin/spaces/${SPACE}/permissions`)
    expect(permsRes.ok).toBeTruthy()
    const perms = await permsRes.json() as Array<{ user_id: number; role: string }>
    const row = perms.find(p => p.user_id === joinerId)
    expect(row?.role, `joiner should have author role in ${SPACE}`).toBe('author')

    // ── 4a. instance admin sees the invite with the redeemer populated ─────────
    const instListRes = await adminFetch('/admin/invitations?limit=500')
    expect(instListRes.ok).toBeTruthy()
    const instList = await instListRes.json() as { invitations: Array<{ token_hash: string; redeemers?: Array<{ username: string }> }> }
    const entry = instList.invitations.find(i => i.token_hash === token_hash)
    expect(entry, 'invite visible to instance admin').toBeTruthy()
    expect(entry!.redeemers?.some(r => r.username === JOINER),
      'redeemers should include the joiner').toBeTruthy()

    // ── 4b. audit log contains invite.create (creator) and invite.redeem (redeemer) ─
    // GET /api/admin/audit returns a plain array of AuditEntry objects.
    const auditRes = await adminFetch('/admin/audit?limit=200')
    expect(auditRes.ok).toBeTruthy()
    const auditRows = await auditRes.json() as Array<{ action: string; resource_id: string | null }>
    expect(
      auditRows.some(r => r.action === 'invite.create' && r.resource_id === token_hash),
      'invite.create audit row should reference token_hash',
    ).toBeTruthy()
    expect(
      auditRows.some(r => r.action === 'invite.redeem' && r.resource_id === token_hash),
      'invite.redeem audit row should reference token_hash',
    ).toBeTruthy()

    // ── 5a. space-admin CANNOT revoke another space's invite (IDOR guard §12.4) ─
    // Create an OTHER_SPACE invite as the instance admin (system admin passes
    // require_space_admin), then try to delete it via the SPACE path as sa.
    const otherInvRes = await adminFetch(`/spaces/${OTHER_SPACE}/invitations`, {
      method: 'POST',
      body: JSON.stringify({ role: 'author' }),
    })
    expect(otherInvRes.ok, `other invite: ${otherInvRes.status} ${await otherInvRes.clone().text()}`).toBeTruthy()
    const { token_hash: otherHash } = await otherInvRes.json() as { token_hash: string }

    const crossRevokeRes = await fetch(`${API}/spaces/${SPACE}/invitations/${otherHash}`, {
      method: 'DELETE',
      headers: { Cookie: saSession },
    })
    expect(crossRevokeRes.status, 'sa cross-space revoke must be 404, not 204').toBe(404)

    // ── 5b. instance admin revokes any invite (oversight endpoint) ────────────
    const adminRevokeRes = await adminFetch(`/admin/invitations/${otherHash}`, { method: 'DELETE' })
    expect(adminRevokeRes.status, 'instance admin revoke should be 204').toBe(204)
  })
})
