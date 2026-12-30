import { test, expect } from './fixtures'
import { apiBase, apiFetch, seedPost, deletePost } from './_helpers'

// Auth is cookie-based (sakka_session) — the storageState from global-setup
// injects it automatically into every test context. Node-side seeding uses the
// shared `_helpers` (apiFetch/seedPost/deletePost), which carry the bootstrap
// admin's cookie. The editor SPA is served only under /_kanri/, so every
// page.goto() below is prefixed accordingly.

// ── Space / note lifecycle helpers ───────────────────────────────────────────

const SPACE_SLUG = 'research-e2e'
const SPACE_NAME = 'Research E2E'

/**
 * Idempotent: create the notes space, ignore 409 conflict. Creating a space
 * auto-grants the creator (the bootstrap admin) space-admin on it and a default
 * `general` category, so the seed helpers below can author there. (seedPost has
 * no space_type knob — the space must be created notes-typed here first.)
 */
async function ensureNotesSpace(): Promise<void> {
  const res = await apiFetch('/spaces', {
    method: 'POST',
    body: JSON.stringify({
      name: SPACE_NAME,
      slug: SPACE_SLUG,
      space_type: 'notes',
      description: 'E2E test notes space',
    }),
  })
  if (!res.ok && res.status !== 409) {
    throw new Error(`createNotesSpace failed: ${res.status} ${await res.text()}`)
  }
}

/**
 * Delete all posts in a category (both live and trash). There is no top-level
 * DELETE /spaces/:slug endpoint, so we clean up by removing all content and
 * leaving the empty space (harmless in the test DB).
 */
async function cleanupNoteSpace(): Promise<void> {
  for (const slug of ['topic-a', 'topic-b']) {
    await deletePost(slug, { space: SPACE_SLUG })
  }
}

// ── API helper: create a note directly (faster than navigating UI for setup) ─
// seedPost defaults to example/general; scope it to the notes space here.

async function createNote(slug: string, title: string, body = ''): Promise<void> {
  await seedPost(slug, title, { space: SPACE_SLUG, body })
}

/**
 * The EditorMetaRail (outline / backlinks / forward-links / graph sections) is
 * collapsed by default — `showRightRail` starts false. Click the left-rail
 * outline toggle to open it before asserting any `meta-section-*` content.
 * Waits for the rail to mount so callers can assert sub-sections immediately.
 */
async function openMetaRail(page: import('@playwright/test').Page): Promise<void> {
  await page.locator('[data-testid="left-rail-rail"]').click()
  await expect(page.locator('[data-testid="meta-section-forward-links"]')).toBeVisible({ timeout: 5_000 })
}

// ── Tests ─────────────────────────────────────────────────────────────────────

// Serial: every test shares the one notes space and the topic-a/topic-b slugs,
// and each createNote() deletes-then-recreates them. Run in parallel, two
// workers race on the same slugs (one deletes topic-b mid-flight while another
// reads its backlinks → a 404), so the suite must run one test at a time.
test.describe.serial('Notes editor — full graph workflow', () => {
  test.beforeAll(async () => {
    await ensureNotesSpace()
  })

  test.afterAll(async () => {
    await cleanupNoteSpace()
  })

  // The rail derives links from the current editor body, independently of autosave.
  test('typing [[wikilink]] updates the forward-links rail and autosaves the source note', async ({ page }) => {
    // Set up Note A via API — start with an empty body so we can type live.
    await createNote('topic-a', 'Topic A', '')

    // Navigate to Note A's editor.
    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/topic-a`)

    // Wait for the NoteHead title to confirm the note loaded.
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('[data-testid="notehead-title"]')).toContainText('Topic A', { timeout: 5_000 })

    // Open the meta rail (collapsed by default) to surface the link sections.
    await openMetaRail(page)

    // Initially the body is empty, so the forward-links rail shows the empty state.
    await expect(page.locator('[data-testid="meta-section-forward-links"]')).toBeVisible()
    // Ensure the forward-links body section is open (default is true per component).
    await expect(page.locator('[data-testid="meta-forward-links-body"]')).toBeVisible({ timeout: 3_000 })
    await expect(page.locator('[data-testid="forward-links-empty"]')).toBeVisible({ timeout: 3_000 })

    await page.locator('.cm-content').click()
    const body = 'Notes about Topic A. See [[topic-b]] for details.'
    const source = `${apiBase()}/spaces/${SPACE_SLUG}/general/posts/topic-a`
    const [saved] = await Promise.all([
      page.waitForResponse(response =>
        response.url() === source &&
        response.request().method() === 'PUT' &&
        response.request().postDataJSON()?.body === body,
      ),
      page.keyboard.insertText(body),
      expect(page.locator('[data-testid="forward-link-topic-b"]')).toBeVisible({ timeout: 5_000 }),
    ])
    expect(saved.ok()).toBe(true)
  })

  // ── Test 2: autocomplete popover appears on [[ trigger ─────────────────────
  //
  // Covers: @codemirror/autocomplete tooltip, wikilinkSource integration.
  // The popover uses the CM default class `.cm-tooltip-autocomplete`.
  test('typing [[ shows autocomplete popover', async ({ page }) => {
    await createNote('topic-a', 'Topic A', '')

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    const editor = page.locator('.cm-content')
    await editor.click()
    // Type [[ and a few chars to trigger the wikilink autocomplete source.
    await editor.pressSequentially('See [[topi', { delay: 20 })

    // The CM autocomplete popover should appear.
    // If no notes match yet, a "Create new note" row is expected.
    await expect(page.locator('.cm-tooltip-autocomplete')).toBeVisible({ timeout: 5_000 })
  })

  // ── Test 3: wikilink autocomplete "Create new note" flow ───────────────────
  test('[[autocomplete create-new]] creates the target note', async ({ page, request }) => {
    await cleanupNoteSpace()
    await createNote('topic-a', 'Topic A', '')

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    const editor = page.locator('.cm-content')
    await editor.click()
    // Enter the full query together so autocomplete cannot capture a partial slug.
    await page.keyboard.insertText('Linking to [[topic-b')

    const autocomplete = page.locator('.cm-tooltip-autocomplete')
    const createRow = autocomplete.locator('li', { hasText: 'Create new note "topic-b"' })
    await expect(createRow).toBeVisible({ timeout: 5_000 })

    const posts = `${apiBase()}/spaces/${SPACE_SLUG}/general/posts`
    const [created] = await Promise.all([
      page.waitForResponse(response =>
        response.url() === posts &&
        response.request().method() === 'POST' &&
        response.request().postDataJSON()?.slug === 'topic-b',
      ),
      createRow.click(),
    ])
    expect(created.ok()).toBe(true)
    expect(await created.json()).toMatchObject({ slug: 'topic-b' })
    await expect(autocomplete).not.toBeVisible({ timeout: 3_000 })
    await expect(editor).toContainText('[[topic-b]]')

    const target = await request.get(`${posts}/topic-b`)
    expect(target.ok()).toBe(true)
    expect(await target.json()).toMatchObject({ slug: 'topic-b', title: 'topic-b' })

    await openMetaRail(page)
    await expect(page.locator('[data-testid="forward-link-topic-b"]')).toBeVisible({ timeout: 5_000 })
  })

  // ── Test 4: backlinks API endpoint returns correct shape ───────────────────
  //
  // Covers: GET /api/spaces/:space/posts/:slug/backlinks (Auth-gated).
  // This is a pure API test — no browser needed. The request fixture carries
  // the sakka_session cookie via storageState automatically.
  test('backlinks API returns correct shape after wikilink is saved', async ({ request }) => {
    // Seed: Note A with a [[topic-b]] wikilink in its body, Note B exists.
    await createNote('topic-b', 'Topic B', '')
    await createNote(
      'topic-a',
      'Topic A',
      'Overview. See [[topic-b]] for details.',
    )

    const source = await request.get(`${apiBase()}/spaces/${SPACE_SLUG}/general/posts/topic-a`)
    expect(source.ok(), await source.text()).toBe(true)
    expect((await source.json()).body).toContain('[[topic-b]]')

    // The backlinks endpoint scans live content — call it for topic-b.
    const res = await request.get(`${apiBase()}/spaces/${SPACE_SLUG}/posts/topic-b/backlinks`)
    expect(res.ok()).toBe(true)

    const backlinks = await res.json()
    expect(Array.isArray(backlinks)).toBe(true)
    expect(backlinks.length).toBeGreaterThanOrEqual(1)

    // Find the backlink from topic-a.
    const fromA = backlinks.find((bl: { slug: string }) => bl.slug === 'topic-a')
    expect(fromA).toBeDefined()
    expect(fromA.title).toBe('Topic A')
    expect(typeof fromA.category_slug).toBe('string')
    // context_snippet is optional (null when body is very short or slug not found).
    expect('context_snippet' in fromA).toBe(true)
  })

  // ── Test 5: backlinks rail shows the linking note's title ─────────────────
  //
  // Covers: BacklinksPanel, EditorMetaRail wiring, backlink-row-<slug> testid.
  test('backlinks rail shows linking note after wikilink is saved', async ({ page }) => {
    // Seed both notes.
    await createNote('topic-b', 'Topic B', '')
    await createNote(
      'topic-a',
      'Topic A',
      'This note links to [[topic-b]] extensively.',
    )

    // Navigate to Note B — its backlinks rail should list Topic A.
    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/topic-b`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    // Open the meta rail; the backlinks section is open by default within it.
    await openMetaRail(page)
    await expect(page.locator('[data-testid="meta-section-backlinks"]')).toBeVisible()
    await expect(page.locator('[data-testid="meta-backlinks-body"]')).toBeVisible({ timeout: 3_000 })

    // Wait for the backlink row for topic-a to appear.
    await expect(page.locator('[data-testid="backlink-row-topic-a"]')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('[data-testid="backlink-row-topic-a"]')).toContainText('Topic A')
  })

  // ── Test 6: clicking a backlink row navigates to the source note ───────────
  //
  // Covers: BacklinksPanel @navigate emit → EditorMetaRail → usePostEditor router push.
  test('clicking a backlink row navigates to the source note', async ({ page }) => {
    await createNote('topic-b', 'Topic B', '')
    await createNote(
      'topic-a',
      'Topic A',
      'Connects to [[topic-b]].',
    )

    // Start on Note B.
    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/topic-b`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })
    await openMetaRail(page)
    await expect(page.locator('[data-testid="meta-backlinks-body"]')).toBeVisible({ timeout: 3_000 })
    await expect(page.locator('[data-testid="backlink-row-topic-a"]')).toBeVisible({ timeout: 10_000 })

    // Click the backlink row — should navigate to Topic A's editor.
    await page.locator('[data-testid="backlink-row-topic-a"]').click()

    // The URL should update to topic-a and the NoteHead should show "Topic A".
    await expect(page).toHaveURL(/topic-a/, { timeout: 5_000 })
    await expect(page.locator('[data-testid="notehead-title"]')).toContainText('Topic A', { timeout: 5_000 })
  })

  // ── Test 7: forward-link click navigates to target note ───────────────────
  //
  // Covers: ForwardLinksPanel @navigate emit → usePostEditor router push.
  test('clicking a forward-link row navigates to the target note', async ({ page }) => {
    await createNote('topic-b', 'Topic B', '')
    await createNote(
      'topic-a',
      'Topic A',
      'See [[topic-b]] for more.',
    )

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    // The forward-links rail should show topic-b (open the meta rail first).
    await openMetaRail(page)
    await expect(page.locator('[data-testid="meta-forward-links-body"]')).toBeVisible({ timeout: 3_000 })
    await expect(page.locator('[data-testid="forward-link-topic-b"]')).toBeVisible({ timeout: 5_000 })

    // Click the forward-link.
    await page.locator('[data-testid="forward-link-topic-b"]').click()

    await expect(page).toHaveURL(/topic-b/, { timeout: 5_000 })
    await expect(page.locator('[data-testid="notehead-title"]')).toContainText('Topic B', { timeout: 5_000 })
  })

  // ── Test 8: navigator "Recent" section shows the opened note ──────────────
  //
  // Covers: NavigatorPanel data-testid, nav-item-<slug> testid.
  test('navigator Recent section lists the current note', async ({ page }) => {
    await createNote('topic-a', 'Topic A', '')

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    // The NavigatorPanel is rendered in notes mode. Its "Recent" section
    // should show topic-a (the currently open note).
    //
    // NOTE: The navigator may be in a left rail that is toggled. If it's not
    // visible by default, this assertion will time out. The navigator is rendered
    // whenever isNotesMode is true inside EditorDocument.
    await expect(page.locator('[data-testid="nav-section-recent"]')).toBeVisible({ timeout: 5_000 })
    await expect(page.locator('[data-testid="nav-item-topic-a"]')).toBeVisible({ timeout: 10_000 })
  })

  // ── Test 9: Ctrl/Meta+click on [[slug]] in CM navigates to target ──────────
  //
  // Covers: wikilinkClickPlugin — Ctrl+Click (Win/Linux) or Meta+Click (macOS)
  // on a resolved wikilink inside CodeMirror triggers navigation.
  //
  // The exact modifier depends on the OS the test runner is on.
  test('Ctrl/Meta+click on [[slug]] wikilink navigates to target note', async ({ page }) => {
    await createNote('topic-b', 'Topic B', '')
    await createNote(
      'topic-a',
      'Topic A',
      // A clean wikilink on the first line so it's easy to click.
      '[[topic-b]]',
    )

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 5_000 })

    // wikilinkClickPlugin does NOT decorate `[[slug]]` — it reads the doc
    // position under the pointer on a Cmd/Ctrl+click and extracts the slug from
    // the surrounding `[[ ]]`. CodeMirror renders the body as a full-width
    // `.cm-line` block, so clicking its centre would land past the closing `]]`
    // (where the extractor returns null). Click near the left edge instead, on
    // the short `[[topic-b]]` token itself.
    const firstLine = page.locator('.cm-content .cm-line').first()
    await expect(firstLine).toContainText('[[topic-b]]')

    // Use platform-appropriate modifier key.
    const modifier = process.platform === 'darwin' ? 'Meta' : 'Control'
    await firstLine.click({ modifiers: [modifier], position: { x: 35, y: 8 } })

    // Should navigate to topic-b.
    await expect(page).toHaveURL(/topic-b/, { timeout: 5_000 })
    await expect(page.locator('[data-testid="notehead-title"]')).toContainText('Topic B', { timeout: 5_000 })
  })
})
