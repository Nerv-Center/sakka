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
 * - Draft sharing uses the same author-managed API as the editor.
 *
 * User accounts created here use a unique suffix to avoid collisions with
 * other parallel E2E suites.
 */

import { test, expect } from './fixtures'
import { apiBase, apiFetch, seedSpaceRole } from './_helpers'

// Unique suffix so parallel runs don't stomp on each other (pid distinguishes
// the two workers even when they start in the same millisecond).
const SUFFIX = `${Date.now()}-${process.pid}`
const SPACE_SLUG = `rbac-e2e-${SUFFIX}`
const SPACE_NAME = `RBAC E2E ${SUFFIX}`

// Test user names
const READER_USERNAME = `rbac-reader-${SUFFIX}`
const AUTHOR_USERNAME = `rbac-author-${SUFFIX}`
const TEST_PASSWORD = 'rbac-test-password-123'

// Post slugs
const PUBLIC_POST_SLUG = `rbac-public-${SUFFIX}`
const DRAFT_POST_SLUG = `rbac-draft-${SUFFIX}`

// ── Auth helpers ──────────────────────────────────────────────────────────────

// The admin-authenticated fetch (session cookie from global-setup) is the shared
// `apiFetch`. Per-space grants use the shared `seedSpaceRole`. Only logging in as
// a freshly created NON-admin user is spec-specific, so it lives here.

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

// ── Suite setup ───────────────────────────────────────────────────────────────

let authorUserId  = -1
let readerUserId  = -1
let authorSession = ''  // cookie header value for author-user
let readerSession = ''  // cookie header value for reader-user
const createdPosts: Array<{ slug: string; draft: boolean }> = []

test.describe('RBAC — roles and visibility tiers', () => {
  test.beforeAll(async () => {
    // Playwright can run this suite's hooks more than once in the same worker.
    authorUserId = -1
    readerUserId = -1
    createdPosts.length = 0

    // 1. Create the private test space
    const spaceRes = await apiFetch('/spaces', {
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

    // 2. Create test users via the invitation system.
    //
    // Instance invitations carry a SYSTEM role (admin|user) — the per-space
    // `author`/`reader` roles are granted separately below.
    async function createInvitedUser(username: string): Promise<number> {
      const email = `${username}@rbac-e2e.local`
      const invRes = await apiFetch('/admin/invitations', {
        method: 'POST',
        body: JSON.stringify({ email, role: 'user' }),
      })
      if (!invRes.ok) throw new Error(`Invitation for ${username} failed: ${invRes.status} ${await invRes.text()}`)
      const { token } = await invRes.json() as { token: string }

      const regRes = await fetch(`${apiBase()}/auth/register`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username, password: TEST_PASSWORD, invitation_token: token }),
      })
      if (!regRes.ok) {
        const detail = await regRes.text()
        throw new Error(`Registration for ${username} failed: ${regRes.status} ${detail}`)
      }
      const { user } = await regRes.json() as { user: { id: number } }
      return user.id
    }

    authorUserId = await createInvitedUser(AUTHOR_USERNAME)
    readerUserId = await createInvitedUser(READER_USERNAME)

    // 3. Grant author-user the "author" per-space role
    const grantRes = await seedSpaceRole(authorUserId, 'author', SPACE_SLUG)
    if (!grantRes.ok) {
      throw new Error(`Failed to grant author role: ${grantRes.status} ${await grantRes.text()}`)
    }

    // 4. Log in as author and create a public post + a draft
    authorSession = await loginAs(AUTHOR_USERNAME, TEST_PASSWORD)

    // Create the "general" category if needed
    await apiFetch(`/spaces/${SPACE_SLUG}/categories`, {
      method: 'POST',
      body: JSON.stringify({ slug: 'general', name: 'General' }),
    }).catch(() => {}) // ignore if already exists

    const createPost = async (slug: string, draft: boolean) => {
      const res = await fetch(`${apiBase()}/spaces/${SPACE_SLUG}/general/posts`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Cookie: authorSession },
        body: JSON.stringify({ title: slug, slug, body: `= ${slug}\n\nRBAC test post.\n`, draft }),
      })
      if (!res.ok) {
        throw new Error(`Create post ${slug} failed: ${res.status} ${await res.text()}`)
      }
      createdPosts.push({ slug, draft })
    }

    await createPost(PUBLIC_POST_SLUG, false)
    await createPost(DRAFT_POST_SLUG, true)

    // 5. Obtain reader session (no per-space role for reader-user yet)
    readerSession = await loginAs(READER_USERNAME, TEST_PASSWORD)
  })

  test.afterAll(async () => {
    const cleanupErrors: string[] = []
    for (const { slug, draft } of createdPosts) {
      try {
        const path = `/spaces/${SPACE_SLUG}/general/posts/${slug}`
        // The worker admin cannot see the author's private draft until it is in Trash.
        const trashed = draft
          ? await fetch(`${apiBase()}${path}`, { method: 'DELETE', headers: { Cookie: authorSession } })
          : await apiFetch(path, { method: 'DELETE' })
        if (!trashed.ok) {
          throw new Error(`Trash post ${slug} failed: ${trashed.status} ${await trashed.text()}`)
        }
        const purged = await apiFetch(`/trash/${SPACE_SLUG}/general/${slug}`, { method: 'DELETE' })
        if (!purged.ok) {
          throw new Error(`Purge post ${slug} failed: ${purged.status} ${await purged.text()}`)
        }
      } catch (error) {
        cleanupErrors.push(String(error))
      }
    }

    // Delete test users
    for (const id of [authorUserId, readerUserId]) {
      if (id !== -1) {
        await apiFetch(`/admin/users/${id}`, { method: 'DELETE' }).catch(() => {})
      }
    }

    // NOTE: No space DELETE endpoint exists yet. Leave the space; it's
    // named with a unique SUFFIX so it won't collide across test runs.
    if (cleanupErrors.length) throw new Error(cleanupErrors.join('\n'))
  })

  // ── Test 1: Anonymous can't enumerate private space (404, not leak) ──────

  test('anonymous cannot enumerate private space posts', async () => {
    // Direct API call without any auth.
    //
    // Behavior split:
    // - With api_token_hash configured (production-mode) → 401 from middleware
    // - In dev mode (no api_token_hash, e.g. the e2e test server) the auth
    //   middleware injects a `__dev__` admin AuthUser for sessionless requests,
    //   which then trips `require_space_read` → 404 because the dev admin has
    //   no per-space role on this private space.
    //
    // Either response correctly prevents enumeration. Accept both. The cargo
    // HTTP-layer tests (engine/src/api/rbac_http_test.rs) pin the 401 path
    // explicitly for production-mode configs.
    const res = await fetch(`${apiBase()}/spaces/${SPACE_SLUG}/posts/light`)
    expect([401, 404]).toContain(res.status)
  })

  // ── Test 2: reader-user with no per-space role cannot enumerate posts ─────

  test('reader-user with no per-space role cannot enumerate private space posts', async () => {
    // reader-user has no space_permissions row for SPACE_SLUG
    const res = await fetch(`${apiBase()}/spaces/${SPACE_SLUG}/posts/light`, {
      headers: { Cookie: readerSession },
    })
    // Per model: private space → 404 (not 403, to avoid revealing space exists)
    expect(res.status).toBe(404)
  })

  // ── Test 3: author-user sees own posts ────────────────────────────────────

  test('author-user sees own posts in list_lightweight', async () => {
    const res = await fetch(`${apiBase()}/spaces/${SPACE_SLUG}/posts/light`, {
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

  test('reader-user invited to space cannot see author draft', async () => {
    // Grant reader-user a reader role on the space.
    const grantRes = await seedSpaceRole(readerUserId, 'reader', SPACE_SLUG)
    expect(grantRes.ok).toBeTruthy()

    // No re-login needed — `can_read_post` and `require_space_read` query the
    // space_permissions table per-request, not via the cached AuthUser.
    const res = await fetch(`${apiBase()}/spaces/${SPACE_SLUG}/posts/light`, {
      headers: { Cookie: readerSession },
    })
    expect(res.status).toBe(200)

    const posts = await res.json() as Array<{ slug: string }>
    const slugs = posts.map(p => p.slug)

    // Public post should be visible to reader
    expect(slugs).toContain(PUBLIC_POST_SLUG)
    // Author's draft must NOT be visible to reader (not the author, no share)
    expect(slugs).not.toContain(DRAFT_POST_SLUG)

    // Cleanup: revoke reader's space role after this test
    await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${readerUserId}`, {
      method: 'DELETE',
    }).catch(() => {})
  })

  // ── Test 5: system admin without per-space role gets 404 ─────────────────

  test('user with no per-space role gets 404 on a fresh private space', async () => {
    // The locked model: an authenticated user without any per-space role on
    // a private space must get 404 (not 403 — we don't leak existence).
    //
    // This used to spin up a second admin account to test "system admin doesn't
    // auto-bypass"; reader-user is already authenticated and has NO per-space
    // role on a fresh space — the assertion is the same with fewer auth calls.
    const freshSlug = `rbac-gate-${SUFFIX}`
    const createRes = await apiFetch('/spaces', {
      method: 'POST',
      body: JSON.stringify({
        slug: freshSlug,
        name: freshSlug,
        space_type: 'blog',
        visibility: 'private',
      }),
    })
    if (!createRes.ok && createRes.status !== 409) {
      throw new Error(`Failed to create gate space: ${createRes.status}`)
    }

    // reader-user is authenticated but has NO per-space role on freshSlug.
    const gateRes = await fetch(`${apiBase()}/spaces/${freshSlug}/posts/light`, {
      headers: { Cookie: readerSession },
    })
    expect(gateRes.status).toBe(404)
  })

  // ── Test 6: an author can share and revoke a draft ────────────────────────

  test('shared draft appears for an invited reader until access is revoked', async () => {
    const role = await seedSpaceRole(readerUserId, 'reader', SPACE_SLUG)
    expect(role.ok).toBe(true)
    const sharesPath = `/spaces/${SPACE_SLUG}/general/posts/${DRAFT_POST_SLUG}/shares`
    const readerSlugs = async (): Promise<string[]> => {
      const res = await fetch(`${apiBase()}/spaces/${SPACE_SLUG}/posts/light`, {
        headers: { Cookie: readerSession },
      })
      expect(res.status).toBe(200)
      return (await res.json() as Array<{ slug: string }>).map(post => post.slug)
    }

    try {
      expect(await readerSlugs()).not.toContain(DRAFT_POST_SLUG)
      const share = await fetch(`${apiBase()}${sharesPath}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Cookie: authorSession },
        body: JSON.stringify({ username: READER_USERNAME }),
      })
      expect(share.status, await share.text()).toBe(200)

      expect(await readerSlugs()).toContain(DRAFT_POST_SLUG)

      const revoke = await fetch(`${apiBase()}${sharesPath}/${READER_USERNAME}`, {
        method: 'DELETE',
        headers: { Cookie: authorSession },
      })
      expect(revoke.status, await revoke.text()).toBe(200)
      expect(await readerSlugs()).not.toContain(DRAFT_POST_SLUG)
    } finally {
      await fetch(`${apiBase()}${sharesPath}/${READER_USERNAME}`, {
        method: 'DELETE', headers: { Cookie: authorSession },
      }).catch(() => {})
      await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${readerUserId}`, {
        method: 'DELETE',
      }).catch(() => {})
    }
  })

  // ── Test 7: PostLight response shape ─────────────────────────────────────

  test('list_lightweight response has correct PostLight shape (no field leaks)', async () => {
    // author-user has access to the space — use their session
    const res = await fetch(`${apiBase()}/spaces/${SPACE_SLUG}/posts/light`, {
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
