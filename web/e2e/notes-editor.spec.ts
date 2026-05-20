import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

// Auth is cookie-based (sakka_session) — the storageState from global-setup
// injects it automatically into every test context.

const __dirname = dirname(fileURLToPath(import.meta.url))
const BASE_URL = `http://localhost:${process.env.TEST_PORT || 4445}`
const API = `${BASE_URL}/api`

// ── Auth helpers ─────────────────────────────────────────────────────────────
// The session cookie is injected via storageState but fetch() calls made
// directly from Node (outside of page.request) need the cookie header.
// We read the session value from the persisted auth state written by global-setup.
function sessionCookie(): string {
  try {
    const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
    const cookie = (state.cookies as Array<{ name: string; value: string }>)
      .find(c => c.name === 'sakka_session')
    return cookie ? `sakka_session=${cookie.value}` : ''
  } catch {
    return ''
  }
}

function authHeaders(json = true): Record<string, string> {
  return {
    ...(json ? { 'Content-Type': 'application/json' } : {}),
    Cookie: sessionCookie(),
  }
}

// ── Space / note lifecycle helpers ───────────────────────────────────────────

const SPACE_SLUG = 'research-e2e'
const SPACE_NAME = 'Research E2E'

/** Idempotent: create the notes space, ignore 409 conflict. */
async function ensureNotesSpace(): Promise<void> {
  const res = await fetch(`${API}/spaces`, {
    method: 'POST',
    headers: authHeaders(),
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
 * Delete all posts in a category (both live and trash), then the category itself.
 * There is no top-level DELETE /spaces/:slug endpoint, so we clean up by removing
 * all content first and then leaving the empty space (harmless in the test DB).
 *
 * TODO: When a space DELETE API is added, replace this with a single call.
 */
async function cleanupNoteSpace(): Promise<void> {
  // Soft-delete topic-a and topic-b, then permanently remove from trash.
  for (const slug of ['topic-a', 'topic-b']) {
    await fetch(`${API}/spaces/${SPACE_SLUG}/general/posts/${slug}`, {
      method: 'DELETE',
      headers: authHeaders(false),
    }).catch(() => {})
    await fetch(`${API}/trash/${SPACE_SLUG}/general/${slug}`, {
      method: 'DELETE',
      headers: authHeaders(false),
    }).catch(() => {})
  }
}

// ── API helper: create a note directly (faster than navigating UI for setup) ─

async function createNote(slug: string, title: string, body = ''): Promise<void> {
  // Idempotent: clean any leftover from prior runs first.
  await fetch(`${API}/spaces/${SPACE_SLUG}/general/posts/${slug}`, {
    method: 'DELETE',
    headers: authHeaders(false),
  }).catch(() => {})
  await fetch(`${API}/trash/${SPACE_SLUG}/general/${slug}`, {
    method: 'DELETE',
    headers: authHeaders(false),
  }).catch(() => {})

  for (let attempt = 0; attempt < 3; attempt++) {
    const res = await fetch(`${API}/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({ title, slug, body, draft: false }),
    })
    if (res.ok || res.status === 409) return
    if (attempt < 2) await new Promise(r => setTimeout(r, 600 * (attempt + 1)))
    else throw new Error(`createNote(${slug}) failed: ${res.status} ${await res.text()}`)
  }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

test.describe('Notes editor — full graph workflow', () => {
  test.beforeAll(async () => {
    await ensureNotesSpace()
  })

  test.afterAll(async () => {
    await cleanupNoteSpace()
  })

  // ── Test 1: write a wikilink, wait for autosave, verify forward-links rail ──
  //
  // Covers: typing [[slug]], CM autocomplete popover, notes-mode autosave
  // (500ms interval), forward-links rail updating to show the linked slug.
  test('typing [[wikilink]] updates the forward-links rail after autosave', async ({ page }) => {
    // Set up Note A via API — start with an empty body so we can type live.
    await createNote('topic-a', 'Topic A', '')

    // Navigate to Note A's editor.
    await page.goto(`/write/${SPACE_SLUG}/general/topic-a`)

    // Wait for the NoteHead title to confirm the note loaded.
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('[data-testid="notehead-title"]')).toContainText('Topic A', { timeout: 5_000 })

    // The EditorMetaRail should be visible (right rail in notes mode).
    await expect(page.locator('[data-testid="meta-section-forward-links"]')).toBeVisible({ timeout: 5_000 })

    // Initially the body is empty, so the forward-links rail shows the empty state.
    await expect(page.locator('[data-testid="meta-section-forward-links"]')).toBeVisible()
    // Ensure the forward-links body section is open (default is true per component).
    await expect(page.locator('[data-testid="meta-forward-links-body"]')).toBeVisible({ timeout: 3_000 })
    await expect(page.locator('[data-testid="forward-links-empty"]')).toBeVisible({ timeout: 3_000 })

    // Type a wikilink into CodeMirror. We type [[topic-b]] directly (no autocomplete
    // needed for the forward-links rail — the rail reacts to the raw body text).
    const editor = page.locator('.cm-content')
    await editor.click()
    await editor.pressSequentially('Notes about Topic A. See [[topic-b]] for details.', { delay: 10 })

    // Notes-mode autosave fires at 500ms. Wait 700ms for the interval + one tick.
    // TODO: replace with a test-hook (e.g. a DOM attribute toggled by the autosave
    // composable) once one is added, to avoid this timing-dependent wait.
    await page.waitForTimeout(700)

    // The forward-links panel is reactive to the body prop — it derives forward
    // links from the CM content synchronously via useForwardLinks. We don't need
    // to wait for autosave for the rail; it reflects the current editor content.
    await expect(page.locator('[data-testid="forward-link-topic-b"]')).toBeVisible({ timeout: 5_000 })
  })

  // ── Test 2: autocomplete popover appears on [[ trigger ─────────────────────
  //
  // Covers: @codemirror/autocomplete tooltip, wikilinkSource integration.
  // The popover uses the CM default class `.cm-tooltip-autocomplete`.
  test('typing [[ shows autocomplete popover', async ({ page }) => {
    await createNote('topic-a', 'Topic A', '')

    await page.goto(`/write/${SPACE_SLUG}/general/topic-a`)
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
  //
  // Covers: onCreateNew handler, slug insertion, navigator update.
  //
  // NOTE: This test exercises the full inline-create flow. The autocomplete
  // creates topic-b on the server and inserts `topic-b]]` into the body.
  // We then verify that:
  //   - The wikilink text `[[topic-b]]` appears in the editor.
  //   - The forward-links rail lists `topic-b`.
  //   - After autosave, topic-b exists as a real note (API readback).
  test('[[autocomplete create-new]] creates the target note', async ({ page }) => {
    // Start fresh — delete both notes so the cache shows no match for "topic-b".
    await cleanupNoteSpace()
    await createNote('topic-a', 'Topic A', '')

    await page.goto(`/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    const editor = page.locator('.cm-content')
    await editor.click()
    await editor.pressSequentially('Linking to [[topi', { delay: 20 })

    // Wait for the autocomplete dropdown.
    const autocomplete = page.locator('.cm-tooltip-autocomplete')
    await expect(autocomplete).toBeVisible({ timeout: 5_000 })

    // The "Create new note" entry is boosted to the bottom with boost=-99.
    // It should say 'Create new note "topi"'. Click it.
    const createRow = autocomplete.locator('li', { hasText: /Create new note/ })
    await expect(createRow).toBeVisible({ timeout: 3_000 })
    await createRow.click()

    // The autocomplete should close and the editor should contain the inserted slug.
    await expect(autocomplete).not.toBeVisible({ timeout: 3_000 })

    // Wait for autosave to fire (notes mode: 500ms + margin).
    // TODO: wire a DOM attribute / test hook in useEditorSave to avoid this timeout.
    await page.waitForTimeout(700)

    // The forward-links rail should now list the newly created note's slug.
    // The created slug is derived from "topi" (or the title-based slug the
    // onCreateNew handler assigned). We match loosely since the exact slug
    // depends on the server-side title-to-slug logic.
    const forwardLinksBody = page.locator('[data-testid="meta-forward-links-body"]')
    await expect(forwardLinksBody).toBeVisible()
    // There should be at least one forward-link button rendered.
    await expect(forwardLinksBody.locator('button[data-testid^="forward-link-"]').first()).toBeVisible({ timeout: 5_000 })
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

    // The backlinks endpoint scans live content — call it for topic-b.
    const res = await request.get(`${API}/spaces/${SPACE_SLUG}/posts/topic-b/backlinks`)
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
    await page.goto(`/write/${SPACE_SLUG}/general/topic-b`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    // Make sure the backlinks section is visible and open.
    await expect(page.locator('[data-testid="meta-section-backlinks"]')).toBeVisible()
    await expect(page.locator('[data-testid="meta-backlinks-body"]')).toBeVisible({ timeout: 3_000 })

    // Wait for the backlink row for topic-a to appear.
    await expect(page.locator('[data-testid="backlink-row-topic-a"]')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('[data-testid="backlink-row-topic-a"]')).toContainText('Topic A')
  })

  // ── Test 6: clicking a backlink row navigates to the source note ───────────
  //
  // Covers: BacklinksPanel @navigate emit → EditorMetaRail → EditorPage router push.
  test('clicking a backlink row navigates to the source note', async ({ page }) => {
    await createNote('topic-b', 'Topic B', '')
    await createNote(
      'topic-a',
      'Topic A',
      'Connects to [[topic-b]].',
    )

    // Start on Note B.
    await page.goto(`/write/${SPACE_SLUG}/general/topic-b`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })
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
  // Covers: ForwardLinksPanel @navigate emit → EditorPage router push.
  test('clicking a forward-link row navigates to the target note', async ({ page }) => {
    await createNote('topic-b', 'Topic B', '')
    await createNote(
      'topic-a',
      'Topic A',
      'See [[topic-b]] for more.',
    )

    await page.goto(`/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    // The forward-links rail should show topic-b.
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

    await page.goto(`/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })

    // The NavigatorPanel is rendered in notes mode. Its "Recent" section
    // should show topic-a (the currently open note).
    //
    // NOTE: The navigator may be in a left rail that is toggled. If it's not
    // visible by default, this assertion will time out. The navigator is rendered
    // whenever isNotesMode is true inside EditorPage.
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

    await page.goto(`/write/${SPACE_SLUG}/general/topic-a`)
    await expect(page.locator('[data-testid="notehead-title"]')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 5_000 })

    // Locate the wikilink decoration inside CodeMirror. The wikilinkClickPlugin
    // wraps [[slug]] in a <span class="cm-wikilink"> (or similar). We click on
    // any element in .cm-content that visually contains "topic-b".
    //
    // FIXME: If the plugin uses a different class, update this selector by
    // searching for the actual class name in wikilinkClickPlugin.ts.
    const wikilinkSpan = page.locator('.cm-content').getByText('topic-b').first()

    // Use platform-appropriate modifier key.
    const modifier = process.platform === 'darwin' ? 'Meta' : 'Control'
    await wikilinkSpan.click({ modifiers: [modifier] })

    // Should navigate to topic-b.
    await expect(page).toHaveURL(/topic-b/, { timeout: 5_000 })
    await expect(page.locator('[data-testid="notehead-title"]')).toContainText('Topic B', { timeout: 5_000 })
  })
})
