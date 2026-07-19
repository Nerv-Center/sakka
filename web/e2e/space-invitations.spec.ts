/**
 * Delegated space invitations — full-stack E2E.
 *
 * Verifies the three-pillar trust model end to end: a space-admin creates a
 * space-scoped invite, a new user redeems it and lands with the per-space role,
 * the redemption is recorded + audited, and an instance admin can see and revoke
 * any invite while a space-admin cannot reach another space's invite.
 *
 * Auth: the harness uses sakka_session cookies, NOT a localStorage Bearer
 * token. apiFetch() (from ./_helpers) carries the current worker's admin
 * session cookie against that worker's isolated server; the space-admin
 * (`saSession`) and joiner flows below log in their own users and pass that
 * cookie explicitly against `apiBase()`.
 */
import { test, expect } from './fixtures'
import { apiBase, apiFetch, raiseRoleCeiling } from './_helpers'

// Unique suffix so parallel runs don't stomp on each other.
const SUFFIX = Date.now()
const SPACE       = `inv-e2e-${SUFFIX}`
const OTHER_SPACE = `inv-e2e-other-${SUFFIX}`
const CEILING_SPACE = `inv-e2e-ceiling-${SUFFIX}`
const SA_USER     = `inv-sa-${SUFFIX}`
const JOINER      = `inv-joiner-${SUFFIX}`
const CEILING_JOINER = `inv-ceiling-joiner-${SUFFIX}`
const PASS        = 'inv-e2e-password-123'

// ── Auth helpers ──────────────────────────────────────────────────────────────

/** Log in as a test user and return their session cookie header value. */
async function loginAs(username: string, password: string): Promise<string> {
  const res = await fetch(`${apiBase()}/auth/login`, {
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
  const invRes = await apiFetch('/admin/invitations', {
    method: 'POST',
    body: JSON.stringify({ role: 'user' }),
  })
  if (!invRes.ok) throw new Error(`Invite for ${username}: ${invRes.status} ${await invRes.text()}`)
  const { token } = await invRes.json() as { token: string }

  const regRes = await apiFetch('/auth/register', {
    method: 'POST',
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
      const r = await apiFetch('/spaces', {
        method: 'POST',
        body: JSON.stringify({ slug, name: slug, space_type: 'blog', visibility: 'public' }),
      })
      if (!r.ok && r.status !== 409) {
        throw new Error(`Create space ${slug}: ${r.status} ${await r.text()}`)
      }
    }

    // Create the space-admin user.
    saId = await createUser(SA_USER)

    // Grant sa the space-admin role on SPACE. The grant sits above the
    // default 'editor' delegation ceiling, so raise the space's ceiling
    // first — raiseRoleCeiling throws on failure, so a bad raise fails
    // loudly here rather than surfacing as a confusing 403 on the grant.
    await raiseRoleCeiling(SPACE, 'space-admin')
    const grantRes = await apiFetch(`/admin/spaces/${SPACE}/permissions/${saId}`, {
      method: 'PUT',
      body: JSON.stringify({ role: 'space-admin' }),
    })
    if (!grantRes.ok) throw new Error(`Grant space-admin: ${grantRes.status} ${await grantRes.text()}`)
  })

  test.afterAll(async () => {
    // Best-effort cleanup: remove test users (spaces are left; they don't affect other suites).
    const listRes = await apiFetch('/admin/users?limit=200').catch(() => null)
    if (listRes?.ok) {
      const body = await listRes.json().catch(() => ({ users: [] })) as { users?: Array<{ id: number; username: string }> }
      const users = body.users ?? []
      for (const u of [SA_USER, JOINER, CEILING_JOINER]) {
        const found = users.find(x => x.username === u)
        if (found) await apiFetch(`/admin/users/${found.id}`, { method: 'DELETE' }).catch(() => {})
      }
    }
  })

  test('space-admin creates invite; new user redeems; role granted + audited; instance oversight + revoke', async () => {
    const saSession = await loginAs(SA_USER, PASS)

    // ── 1. space-admin creates a space-scoped invite at role 'author' ──────────
    const createRes = await fetch(`${apiBase()}/spaces/${SPACE}/invitations`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Cookie: saSession },
      body: JSON.stringify({ role: 'author', max_uses: 1 }),
    })
    expect(createRes.ok, `create invite: ${createRes.status} ${await createRes.clone().text()}`).toBeTruthy()
    const { token, token_hash } = await createRes.json() as { token: string; token_hash: string }

    // ── 2. brand-new user registers redeeming the invite ──────────────────────
    const regRes = await fetch(`${apiBase()}/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username: JOINER, password: PASS, invitation_token: token }),
    })
    expect(regRes.ok, `register joiner: ${regRes.status} ${await regRes.clone().text()}`).toBeTruthy()
    const { user: { id: joinerId } } = await regRes.json() as { user: { id: number } }

    // ── 3. joiner has the 'author' per-space role on SPACE ────────────────────
    const permsRes = await apiFetch(`/admin/spaces/${SPACE}/permissions`)
    expect(permsRes.ok).toBeTruthy()
    const perms = await permsRes.json() as Array<{ user_id: number; role: string }>
    const row = perms.find(p => p.user_id === joinerId)
    expect(row?.role, `joiner should have author role in ${SPACE}`).toBe('author')

    // ── 4a. instance admin sees the invite with the redeemer populated ─────────
    const instListRes = await apiFetch('/admin/invitations?limit=500')
    expect(instListRes.ok).toBeTruthy()
    const instList = await instListRes.json() as { invitations: Array<{ token_hash: string; redeemers?: Array<{ username: string }> }> }
    const entry = instList.invitations.find(i => i.token_hash === token_hash)
    expect(entry, 'invite visible to instance admin').toBeTruthy()
    expect(entry!.redeemers?.some(r => r.username === JOINER),
      'redeemers should include the joiner').toBeTruthy()

    // ── 4b. audit log contains invite.create (creator) and invite.redeem (redeemer) ─
    // GET /api/admin/audit returns a plain array of AuditEntry objects.
    const auditRes = await apiFetch('/admin/audit?limit=200')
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
    const otherInvRes = await apiFetch(`/spaces/${OTHER_SPACE}/invitations`, {
      method: 'POST',
      body: JSON.stringify({ role: 'author' }),
    })
    expect(otherInvRes.ok, `other invite: ${otherInvRes.status} ${await otherInvRes.clone().text()}`).toBeTruthy()
    const { token_hash: otherHash } = await otherInvRes.json() as { token_hash: string }

    const crossRevokeRes = await fetch(`${apiBase()}/spaces/${SPACE}/invitations/${otherHash}`, {
      method: 'DELETE',
      headers: { Cookie: saSession },
    })
    expect(crossRevokeRes.status, 'sa cross-space revoke must be 404, not 204').toBe(404)

    // ── 5b. instance admin revokes any invite (oversight endpoint) ────────────
    const adminRevokeRes = await apiFetch(`/admin/invitations/${otherHash}`, { method: 'DELETE' })
    expect(adminRevokeRes.status, 'instance admin revoke should be 204').toBe(204)
  })

  test('instance admin raises the delegation ceiling on a fresh space; grant above it unlocks (red-first)', async () => {
    // A fresh space, not SPACE — SPACE's ceiling was already raised in
    // beforeAll to let the SA_USER space-admin grant through, so it can't
    // demonstrate the unraised default here. The instance admin (apiFetch's
    // session) passes require_space_admin on ANY space as a system admin, so
    // no dedicated space-admin user is needed to attempt the grant.
    const spaceRes = await apiFetch('/spaces', {
      method: 'POST',
      body: JSON.stringify({ slug: CEILING_SPACE, name: CEILING_SPACE, space_type: 'blog', visibility: 'public' }),
    })
    if (!spaceRes.ok && spaceRes.status !== 409) {
      throw new Error(`Create space ${CEILING_SPACE}: ${spaceRes.status} ${await spaceRes.text()}`)
    }

    const attemptGrant = () => apiFetch(`/spaces/${CEILING_SPACE}/invitations`, {
      method: 'POST',
      body: JSON.stringify({ role: 'space-admin', max_uses: 1 }),
    })

    // ── RED: default ceiling is 'editor'; a space-admin invite grant 403s —
    // even for the instance admin, since the ceiling binds every caller.
    const before = await attemptGrant()
    expect(before.status, 'space-admin grant must 403 before the ceiling is raised').toBe(403)

    // ── Instance admin raises CEILING_SPACE's ceiling via the new endpoint ──
    // (raiseRoleCeiling throws on failure, so reaching the next line already
    // proves the raise succeeded — just check the response shape.)
    const raiseRes = await raiseRoleCeiling(CEILING_SPACE, 'space-admin')
    const { role_ceiling } = await raiseRes.json() as { role_ceiling: string }
    expect(role_ceiling).toBe('space-admin')

    // ── GREEN: the identical grant now succeeds ─────────────────────────────
    const after = await attemptGrant()
    expect(after.ok, `grant at raised ceiling: ${after.status} ${await after.clone().text()}`).toBeTruthy()
    const { token } = await after.json() as { token: string }

    // ── A new user redeems the space-admin invite ───────────────────────────
    const regRes = await fetch(`${apiBase()}/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username: CEILING_JOINER, password: PASS, invitation_token: token }),
    })
    expect(regRes.ok, `register ${CEILING_JOINER}: ${regRes.status} ${await regRes.clone().text()}`).toBeTruthy()
    const { user: { id: joinerId } } = await regRes.json() as { user: { id: number } }

    // ── Persistence check: the joiner actually holds 'space-admin' on CEILING_SPACE ─
    const permsRes = await apiFetch(`/admin/spaces/${CEILING_SPACE}/permissions`)
    expect(permsRes.ok).toBeTruthy()
    const perms = await permsRes.json() as Array<{ user_id: number; role: string }>
    const row = perms.find(p => p.user_id === joinerId)
    expect(row?.role, `${CEILING_JOINER} should have space-admin role in ${CEILING_SPACE}`).toBe('space-admin')
  })
})
