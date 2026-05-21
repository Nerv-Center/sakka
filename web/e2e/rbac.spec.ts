/**
 * RBAC E2E tests — full-stack verification across roles and visibility tiers.
 *
 * Spins up the dev server (via globalSetup), creates test users/spaces/posts
 * via the API, then verifies that the actual UI and API endpoints respect the
 * access rules defined by the locked RBAC model.
 *
 * Guiding principles:
 * - Tests exercise the full deployed stack (auth middleware → handler →
 *   serialization → Vue rendering), not just units.
 * - Cleanup happens in afterAll so test debris doesn't pollute other suites.
 * - Any test that requires infrastructure not yet implemented (e.g. a UI for
 *   sharing drafts) is marked test.fixme() with a clear TODO.
 *
 * User accounts created here use a unique suffix to avoid collisions with
 * other parallel E2E suites.
 */

import { test, expect, type APIRequestContext } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __dirname = dirname(fileURLToPath(import.meta.url))
const BASE_URL = `http://localhost:${process.env.TEST_PORT || 4445}`
const API = `${BASE_URL}/api`

// Unique suffix so parallel runs don't stomp on each other
const SUFFIX = Date.now()
const SPACE_SLUG = `rbac-e2e-${SUFFIX}`
const SPACE_NAME = `RBAC E2E ${SUFFIX}`

// Test user names
const ADMIN_USERNAME = `rbac-admin-${SUFFIX}`
const READER_USERNAME = `rbac-reader-${SUFFIX}`
const AUTHOR_USERNAME = `rbac-author-${SUFFIX}`
const TEST_PASSWORD = 'rbac-test-password-123'

// Post slugs
const PUBLIC_POST_SLUG = `rbac-public-${SUFFIX}`
const DRAFT_POST_SLUG = `rbac-draft-${SUFFIX}`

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

/** Headers for Node fetch() calls authenticated as the global admin. */
function adminHeaders(json = true): Record<string, string> {
  return {
    ...(json ? { 'Content-Type': 'application/json' } : {}),
    Cookie: adminSessionCookie(),
  }
}

/** Authenticated fetch wrapper for the global admin account. */
async function adminFetch(path: string, options: RequestInit = {}) {
  return fetch(`${API}${path}`, {
    ...options,
    headers: { ...adminHeaders(), ...((options.headers ?? {}) as Record<string, string>) },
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

// ── Suite setup ───────────────────────────────────────────────────────────────

let authorUserId  = -1
let readerUserId  = -1
let authorSession = ''  // cookie header value for author-user
let readerSession = ''  // cookie header value for reader-user

test.describe('RBAC — roles and visibility tiers', () => {
  test.beforeAll(async () => {
    // 1. Create the private test space
    const spaceRes = await adminFetch('/spaces', {
      method: 'POST',
      body: JSON.stringify({
        slug: SPACE_SLUG,
        name: SPACE_NAME,
        space_type: 'blog',
        visibility: 'private',
      }),
    })
    if (!spaceRes.ok && spaceRes.status !== 409) {
      throw new Error(`Failed to create RBAC test space: ${spaceRes.status} ${await spaceRes.text()}`)
    }

    // 2. Create test users via the invitation system
    async function createInvitedUser(username: string): Promise<number> {
      const email = `${username}@rbac-e2e.local`
      const invRes = await adminFetch('/admin/invitations', {
        method: 'POST',
        body: JSON.stringify({ email, role: 'author' }),
      })
      if (!invRes.ok) throw new Error(`Invitation for ${username} failed: ${invRes.status}`)
      const { token } = await invRes.json() as { token: string }

      const regRes = await fetch(`${API}/auth/register`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username, password: TEST_PASSWORD, invitation_token: token }),
      })
      if (!regRes.ok) throw new Error(`Registration for ${username} failed: ${regRes.status}`)
      const { user } = await regRes.json() as { user: { id: number } }
      return user.id
    }

    authorUserId = await createInvitedUser(AUTHOR_USERNAME)
    readerUserId = await createInvitedUser(READER_USERNAME)

    // 3. Grant author-user the "author" per-space role
    const grantRes = await adminFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${authorUserId}`, {
      method: 'PUT',
      body: JSON.stringify({ role: 'author' }),
    })
    if (!grantRes.ok) {
      throw new Error(`Failed to grant author role: ${grantRes.status} ${await grantRes.text()}`)
    }

    // 4. Log in as author and create a public post + a draft
    authorSession = await loginAs(AUTHOR_USERNAME, TEST_PASSWORD)

    // Create the "general" category if needed
    await adminFetch(`/spaces/${SPACE_SLUG}/categories`, {
      method: 'POST',
      body: JSON.stringify({ slug: 'general', name: 'General' }),
    }).catch(() => {}) // ignore if already exists

    const createPost = async (slug: string, draft: boolean) => {
      const res = await fetch(`${API}/spaces/${SPACE_SLUG}/general/posts`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Cookie: authorSession },
        body: JSON.stringify({ title: slug, slug, body: `= ${slug}\n\nRBAC test post.\n`, draft }),
      })
      if (!res.ok && res.status !== 409) {
        throw new Error(`Create post ${slug} failed: ${res.status} ${await res.text()}`)
      }
    }

    await createPost(PUBLIC_POST_SLUG, false)
    await createPost(DRAFT_POST_SLUG, true)

    // 5. Obtain reader session (no per-space role for reader-user yet)
    readerSession = await loginAs(READER_USERNAME, TEST_PASSWORD)
  })

  test.afterAll(async () => {
    // Delete posts from trash too (soft-deleted first)
    for (const slug of [PUBLIC_POST_SLUG, DRAFT_POST_SLUG]) {
      await adminFetch(`/spaces/${SPACE_SLUG}/general/posts/${slug}`, { method: 'DELETE' })
        .catch(() => {})
      await adminFetch(`/trash/${SPACE_SLUG}/general/${slug}`, { method: 'DELETE' })
        .catch(() => {})
    }

    // Delete test users
    for (const id of [authorUserId, readerUserId]) {
      if (id !== -1) {
        await adminFetch(`/admin/users/${id}`, { method: 'DELETE' }).catch(() => {})
      }
    }

    // NOTE: No space DELETE endpoint exists yet. Leave the space; it's
    // named with a unique SUFFIX so it won't collide across test runs.
  })

  // ── Test 1: Anonymous gets 401 on private space list ─────────────────────

  test('anonymous gets 401 on private space post list', async ({ page }) => {
    // Direct API call without any auth — must be rejected
    const res = await fetch(`${API}/spaces/${SPACE_SLUG}/posts/light`)
    expect(res.status).toBe(401)
  })

  // ── Test 2: reader-user with no per-space role cannot enumerate posts ─────

  test('reader-user with no per-space role cannot enumerate private space posts', async ({ page }) => {
    // reader-user has no space_permissions row for SPACE_SLUG
    const res = await fetch(`${API}/spaces/${SPACE_SLUG}/posts/light`, {
      headers: { Cookie: readerSession },
    })
    // Per model: private space → 404 (not 403, to avoid revealing space exists)
    expect(res.status).toBe(404)
  })

  // ── Test 3: author-user sees own posts ────────────────────────────────────

  test('author-user sees own posts in list_lightweight', async ({ page }) => {
    const res = await fetch(`${API}/spaces/${SPACE_SLUG}/posts/light`, {
      headers: { Cookie: authorSession },
    })
    expect(res.status).toBe(200)

    const posts = await res.json() as Array<{ slug: string }>
    const slugs = posts.map(p => p.slug)

    // Public post must appear
    expect(slugs).toContain(PUBLIC_POST_SLUG)
    // Own draft must appear (author sees their own drafts)
    expect(slugs).toContain(DRAFT_POST_SLUG)
  })

  // ── Test 4: author-user cannot see other users' posts in wrong space ──────

  test('reader-user invited to space cannot see author draft', async ({ page }) => {
    // Grant reader-user a reader role on the space
    const grantRes = await adminFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${readerUserId}`, {
      method: 'PUT',
      body: JSON.stringify({ role: 'reader' }),
    })
    expect(grantRes.ok).toBeTruthy()

    // Re-login to get a fresh session with the new role in effect
    const freshReaderSession = await loginAs(READER_USERNAME, TEST_PASSWORD)

    const res = await fetch(`${API}/spaces/${SPACE_SLUG}/posts/light`, {
      headers: { Cookie: freshReaderSession },
    })
    expect(res.status).toBe(200)

    const posts = await res.json() as Array<{ slug: string }>
    const slugs = posts.map(p => p.slug)

    // Public post should be visible to reader
    expect(slugs).toContain(PUBLIC_POST_SLUG)
    // Author's draft must NOT be visible to reader (not the author, no share)
    expect(slugs).not.toContain(DRAFT_POST_SLUG)

    // Cleanup: revoke reader's space role after this test
    await adminFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${readerUserId}`, {
      method: 'DELETE',
    }).catch(() => {})
  })

  // ── Test 5: system admin without per-space role gets 404 ─────────────────

  test('system admin with no per-space role gets 404 on private space', async ({ page }) => {
    // The global e2e_admin is already a system admin. We verify directly
    // that even they get 404 on a private space they have no role in.
    // (Note: e2e_admin created the space, but that doesn't auto-grant a role
    //  per the RBAC model. If admin auto-gets a role from creation, this test
    //  documents that behavior rather than asserting 404.)

    // Create a fresh private space that admin has NOT interacted with
    const freshSlug = `rbac-admin-gate-${SUFFIX}`
    const createRes = await adminFetch('/spaces', {
      method: 'POST',
      body: JSON.stringify({
        slug: freshSlug,
        name: freshSlug,
        space_type: 'blog',
        visibility: 'private',
      }),
    })
    // Either 201 or 409 (already exists) is fine
    if (!createRes.ok && createRes.status !== 409) {
      throw new Error(`Failed to create admin-gate space: ${createRes.status}`)
    }

    // Create a second admin to test (the main admin might be the space creator
    // which complicates the test; use a fresh admin account)
    const adminEmail = `rbac-admin2-${SUFFIX}@rbac-e2e.local`
    const adminInvRes = await adminFetch('/admin/invitations', {
      method: 'POST',
      body: JSON.stringify({ email: adminEmail, role: 'admin' }),
    })
    if (!adminInvRes.ok) {
      test.skip()
      return
    }
    const { token: adminToken } = await adminInvRes.json() as { token: string }
    const admin2Username = `rbac-admin2-${SUFFIX}`
    const admin2RegRes = await fetch(`${API}/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        username: admin2Username,
        password: TEST_PASSWORD,
        invitation_token: adminToken,
      }),
    })
    if (!admin2RegRes.ok) {
      test.skip()
      return
    }
    const { user: admin2 } = await admin2RegRes.json() as { user: { id: number } }
    const admin2Session = await loginAs(admin2Username, TEST_PASSWORD)

    // admin2 has NO per-space role on freshSlug → must get 404
    const gateRes = await fetch(`${API}/spaces/${freshSlug}/posts/light`, {
      headers: { Cookie: admin2Session },
    })
    expect(gateRes.status).toBe(404)

    // Cleanup
    await adminFetch(`/admin/users/${admin2.id}`, { method: 'DELETE' }).catch(() => {})
  })

  // ── Test 6: shared draft becomes visible after post_shares insert ─────────

  test.fixme(
    'shared draft becomes visible to invited reader after post_shares insert',
    async ({ page }) => {
      // TODO: Blocked — no API endpoint for inserting post_shares rows.
      // The `post_shares` table exists and the access.rs helper checks it,
      // but there is no POST /spaces/:s/:c/:slug/shares endpoint yet.
      // The admin panel's /admin/posts/:s/:c/:slug/access endpoints handle
      // the legacy `post_access` bitfield, not the new `post_shares` table.
      //
      // Once a share API exists, the test should:
      // 1. Have author create a draft
      // 2. Author calls POST /spaces/:s/general/:draft-slug/shares with reader's user_id
      // 3. Grant reader a reader role on the space
      // 4. Reader calls /spaces/:s/posts/light and verifies the draft slug appears
      // 5. Author revokes the share via DELETE /spaces/:s/general/:draft-slug/shares/:user_id
      // 6. Reader calls /posts/light again and verifies slug is gone
    },
  )

  // ── Test 7: PostLight response shape ─────────────────────────────────────

  test('list_lightweight response has correct PostLight shape (no field leaks)', async () => {
    // author-user has access to the space — use their session
    const res = await fetch(`${API}/spaces/${SPACE_SLUG}/posts/light`, {
      headers: { Cookie: authorSession },
    })
    expect(res.status).toBe(200)

    const posts = await res.json() as Array<Record<string, unknown>>
    // There must be at least one post (the public one we created in beforeAll)
    expect(posts.length).toBeGreaterThan(0)

    for (const post of posts) {
      // Required PostLight fields
      expect(typeof post['slug']).toBe('string')
      expect(typeof post['title']).toBe('string')
      expect(typeof post['category_slug']).toBe('string')
      expect(typeof post['updated_at']).toBe('number')
      expect(Array.isArray(post['tags'])).toBe(true)

      // Fields that MUST NOT appear (no leaks)
      expect(post).not.toHaveProperty('body')
      expect(post).not.toHaveProperty('draft')
      expect(post).not.toHaveProperty('author_id')
      expect(post).not.toHaveProperty('password_hash')
      expect(post).not.toHaveProperty('visibility')
    }
  })
})
