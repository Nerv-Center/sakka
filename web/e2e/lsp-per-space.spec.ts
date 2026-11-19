/**
 * Per-space LSP scoping — @heavy E2E regression.
 *
 * Two behavioural paths are verified end-to-end against a real release binary:
 *
 * 1. Author positive path — a seeded non-admin author of space S opens one of
 *    their posts in the editor, the frontend posts to /api/auth/lsp-ticket (200)
 *    and then upgrades a WebSocket connection to /api/lsp. We additionally drive
 *    clearly invalid Typst into the CM surface and assert a CM lint diagnostic
 *    marker surfaces in the gutter, confirming tinymist is live and returning
 *    real diagnostics (not merely that the WS handshake succeeded).
 *
 * 2. Reader negative path — a seeded reader of the same space (no write role)
 *    opens a readable post in their browser. The frontend calls
 *    getMySpacePermission() → can_write=false, so it does NOT call
 *    /api/auth/lsp-ticket at all. We confirm no lsp-ticket 200 response occurs
 *    and no /api/lsp WS upgrade occurs during the editor load.
 *
 * Auth pattern: the bootstrap admin session is in storageState (carries admin
 * rights). For the author and reader we log in separately, then override the
 * browser page's cookies before navigating to the editor — same pattern as
 * rbac.spec.ts and space-invitations.spec.ts.
 *
 * Seeding: the note is created in a notes space, since notes open in the Typst
 * editor and blog posts open in the visual editor. The author user gets an
 * `author` per-space role on it; the reader gets a `reader` role.
 */
import { test, expect, type Page } from './fixtures'
import { apiBase, apiFetch, ensureNotesSpace, seedPost, deletePost, seedSpaceRole } from './_helpers'

// ── Unique suffix per worker run (avoids slug collisions across parallel runs) ─
const SUFFIX = `${Date.now()}-${process.pid}`

// Users
const AUTHOR_USERNAME = `lsp-author-${SUFFIX}`
const READER_USERNAME = `lsp-reader-${SUFFIX}`
const TEST_PASSWORD   = 'lsp-e2e-password-123'

// Post slug (seeded once; both author and reader tests reference it)
const POST_SLUG = `lsp-e2e-post-${SUFFIX}`
const SPACE     = 'lsp-notes-e2e'
const CATEGORY  = 'general'

// ── Auth helpers ──────────────────────────────────────────────────────────────

/** Log in and return the sakka_session cookie value for that user. */
async function loginAs(username: string, password: string): Promise<string> {
  const res = await fetch(`${apiBase()}/auth/login`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ username, password }),
  })
  if (!res.ok) throw new Error(`Login as ${username} failed: ${res.status} ${await res.text()}`)
  const setCookie = res.headers.get('set-cookie') ?? ''
  const match = setCookie.match(/sakka_session=([^;]+)/)
  if (!match?.[1]) throw new Error(`No sakka_session cookie for ${username}`)
  return match[1]
}

/** Create a user via the admin invitation path. Returns the user id. */
async function createUser(username: string): Promise<number> {
  const invRes = await apiFetch('/admin/invitations', {
    method: 'POST',
    body: JSON.stringify({ role: 'user' }),
  })
  if (!invRes.ok) throw new Error(`Invite for ${username}: ${invRes.status} ${await invRes.text()}`)
  const { token } = await invRes.json() as { token: string }

  const regRes = await apiFetch('/auth/register', {
    method: 'POST',
    body: JSON.stringify({ username, password: TEST_PASSWORD, invitation_token: token }),
  })
  if (!regRes.ok) throw new Error(`Register ${username}: ${regRes.status} ${await regRes.text()}`)
  const { user } = await regRes.json() as { user: { id: number } }
  return user.id
}

/** Override a browser context's session cookie so subsequent navigations
 *  run as that user, not as the bootstrap admin. */
async function switchToUser(page: Page, sessionValue: string): Promise<void> {
  await page.context().clearCookies()
  await page.context().addCookies([{
    name: 'sakka_session',
    value: sessionValue,
    domain: 'localhost',
    path: '/',
    httpOnly: true,
    secure: false,
    sameSite: 'Strict',
  }])
}

// ── Suite-level state ─────────────────────────────────────────────────────────

let authorId   = -1
let readerId   = -1
let authorSession = ''
let readerSession = ''

// ── Suite ─────────────────────────────────────────────────────────────────────

test.describe('Per-space LSP scoping', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(async () => {
    // 1. Create the test users.
    authorId = await createUser(AUTHOR_USERNAME)
    readerId = await createUser(READER_USERNAME)

    // 2. Grant per-space roles on the notes space.
    //    author → write-capable (editor threshold); reader → read-only.
    await ensureNotesSpace(SPACE, 'LSP Notes E2E')
    const grantAuthor = await seedSpaceRole(authorId, 'author', SPACE)
    if (!grantAuthor.ok) throw new Error(`Grant author role: ${grantAuthor.status}`)

    const grantReader = await seedSpaceRole(readerId, 'reader', SPACE)
    if (!grantReader.ok) throw new Error(`Grant reader role: ${grantReader.status}`)

    // 3. Create the test note as the bootstrap admin (creating the space made
    //    them its space-admin, so apiFetch carries their session).
    await seedPost(POST_SLUG, 'LSP E2E Post', {
      space: SPACE,
      category: CATEGORY,
      body: '= LSP E2E Post\n\nContent for LSP testing.\n',
    })

    // 4. Obtain login sessions for both test users.
    authorSession = await loginAs(AUTHOR_USERNAME, TEST_PASSWORD)
    readerSession = await loginAs(READER_USERNAME, TEST_PASSWORD)
  })

  test.afterAll(async () => {
    await deletePost(POST_SLUG, { space: SPACE, category: CATEGORY })
    for (const id of [authorId, readerId]) {
      if (id !== -1) {
        await apiFetch(`/admin/spaces/${SPACE}/permissions/${id}`, { method: 'DELETE' }).catch(() => {})
        await apiFetch(`/admin/users/${id}`, { method: 'DELETE' }).catch(() => {})
      }
    }
  })

  // ── Test 1: author gets LSP + real diagnostic ────────────────────────────────
  //
  // Full workflow: POST /api/auth/lsp-ticket → 200, WS /api/lsp upgrades,
  // invalid Typst → CM lint gutter marker appears.

  test('author with write role gets lsp-ticket 200 and live diagnostic in the editor', async ({ page }) => {
    // Collect network evidence before navigating.
    const ticketResponses: number[] = []
    const wsConnections: string[] = []

    page.on('response', res => {
      if (res.url().includes('/api/auth/lsp-ticket')) ticketResponses.push(res.status())
    })
    page.on('websocket', ws => {
      if (ws.url().includes('/api/lsp')) wsConnections.push(ws.url())
    })

    // Switch to the author's session.
    await switchToUser(page, authorSession)

    // Navigate to the editor.
    const editorUrl = `/_kanri/write/${SPACE}/${CATEGORY}/${POST_SLUG}`
    await page.goto(editorUrl)

    // Wait for the CodeMirror surface to mount. The LSP handshake
    // (ticket + WS) fires during initCM(), which renders the editor, so the
    // ticket call may have already completed by the time this assertion
    // resolves. The page.on('response', ...) listener above captures it
    // regardless of timing — we don't need a separate waitForResponse.
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 30_000 })

    // Drive a real LSP diagnostic: type clearly invalid Typst into CodeMirror.
    // `#let` at end-of-file (no binding name) is always a Typst parse error
    // that tinymist flags immediately. We avoid `#{}` because closeBrackets()
    // auto-inserts '}', turning it into `#{}` — a valid empty code block that
    // produces no diagnostic.
    // We drive the input BEFORE asserting ticket/WS because the lint marker
    // appearing is the strongest evidence the entire chain worked
    // (ticket → WS upgrade → tinymist live → diagnostic published).
    const cmContent = page.locator('.cm-content')
    await cmContent.click()
    await page.keyboard.press('Control+End')
    await cmContent.pressSequentially('\n#let', { delay: 50 })

    // Wait for a lint/diagnostic gutter marker — tinymist parses quickly but
    // spawning and initializing may take a few seconds on first use.
    await expect(page.locator('.cm-lint-marker')).toBeVisible({ timeout: 45_000 })

    // After the lint marker is visible, the ticket call has definitely
    // completed (it's a prerequisite for the WS connection that tinymist
    // uses to emit the diagnostic). Assert from the collected events.
    expect(ticketResponses).toContain(200)
    expect(ticketResponses).not.toContain(403)

    // At least one WS connection to /api/lsp must have been established.
    expect(wsConnections.length).toBeGreaterThan(0)
  })

  // ── Test 2: reader gets no LSP ────────────────────────────────────────────────
  //
  // The frontend gates lsp on `can_write`; a reader (no write role) should not
  // call /api/auth/lsp-ticket at all during editor load.

  test('reader without write role gets no lsp-ticket request and no lsp WS', async ({ page }) => {
    // Capture any lsp-ticket calls and any /api/lsp WS connections.
    const ticketRequests: string[] = []
    const wsConnections: string[]  = []

    page.on('request', req => {
      if (req.url().includes('/api/auth/lsp-ticket')) ticketRequests.push(req.url())
    })
    page.on('websocket', ws => {
      if (ws.url().includes('/api/lsp')) wsConnections.push(ws.url())
    })

    // Switch to the reader's session.
    await switchToUser(page, readerSession)

    // Navigate to the same note (the reader role on the space lets them read it).
    const editorUrl = `/_kanri/write/${SPACE}/${CATEGORY}/${POST_SLUG}`
    await page.goto(editorUrl)

    // Wait for the CodeMirror surface to mount (the editor opens for readers
    // too; they just cannot save or get LSP).
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 30_000 })

    // Allow the full init sequence to settle before asserting absence of lsp-ticket.
    // The editor's onMounted() calls getSettings() then getMySpacePermission()
    // before deciding to call lsp-ticket. We wait for the permissions/me response
    // (the last API call before the LSP decision) as a reliable proxy.
    // If it already arrived before we registered (race), the 5s fallback covers it.
    await page.waitForResponse(
      res => res.url().includes('/permissions/me'),
      { timeout: 15_000 },
    ).catch(() => {
      // permissions/me may have already been observed; the timeout below covers it.
    })
    // Additional settle: let initCM() and any synchronous side effects complete.
    await page.waitForTimeout(2_000)

    // The reader must not have triggered any lsp-ticket request.
    expect(ticketRequests).toHaveLength(0)

    // No LSP WebSocket must have been opened.
    expect(wsConnections).toHaveLength(0)

    // Also assert the lsp-ticket API directly returns 403 for the reader
    // (belt-and-suspenders: the gate test lives in the Rust unit tests too,
    // but let's confirm the full network path in the @heavy pass as well).
    const ticketRes = await fetch(`${apiBase()}/auth/lsp-ticket`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Cookie: `sakka_session=${readerSession}` },
      body: JSON.stringify({ space: SPACE }),
    })
    expect(ticketRes.status).toBe(403)
  })
})
