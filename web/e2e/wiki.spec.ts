import { test, expect, type Page } from './fixtures'
import { apiBase, apiFetch } from './_helpers'

// Auth is worker-aware: apiFetch() carries the current worker's session cookie
// and targets that worker's isolated server, so Node-side fetch calls below
// authenticate without reading any persisted state file.

// All four phases share one wiki space and a fixed set of post slugs, and each
// test resets that set with cleanupWikiPosts(). Under the parallel pool two
// phases on different workers would delete each other's seeds mid-flight, so
// pin the whole file to a single worker and run its tests in order.
test.describe.configure({ mode: 'serial' })

// ── Drag-and-drop helpers ─────────────────────────────────────────────────────
//
// The navigator tree uses native HTML5 drag-and-drop. Playwright's mouse-based
// dragTo() does not reliably synthesize the dragstart/dragover/drop sequence
// those handlers need, so dispatch real DragEvents with a shared DataTransfer
// (the same approach editor.spec.ts uses for media drops). The drop handler
// reads the dragged node from a Vue ref set on dragstart, so the events must
// share one DataTransfer and fire in order on the right elements.
//
// The dragstart is dispatched with bubbles:false on purpose. Every tree node is
// an <li> with its own @dragstart, and a nested node's <li> sits inside its
// parent's <li>. A real user drag fires exactly one dragstart on the grabbed
// element; a *bubbling* synthetic dragstart would re-fire on every ancestor <li>
// too, and the last handler (the outermost ancestor) would overwrite the drag
// source — so dragging a child would record its parent as the dragged node. The
// listener is attached directly to the target <li>, so bubbles:false still fires
// it on that node while leaving ancestors untouched. (dragover/drop/dragend are
// dispatched directly on their target elements, so their bubbling is harmless.)

/** Drag one tree node onto another by their data-testids (reparent). */
async function dragNodeOntoNode(page: Page, fromSlug: string, toSlug: string) {
  await page.evaluate(({ fromSlug, toSlug }) => {
    const from = document.querySelector(`[data-testid="nav-tree-node-${fromSlug}"]`)!
    const to = document.querySelector(`[data-testid="nav-tree-node-${toSlug}"]`)!
    const dt = new DataTransfer()
    from.dispatchEvent(new DragEvent('dragstart', { bubbles: false, dataTransfer: dt }))
    to.dispatchEvent(new DragEvent('dragover', { bubbles: true, dataTransfer: dt }))
    to.dispatchEvent(new DragEvent('drop', { bubbles: true, dataTransfer: dt }))
    from.dispatchEvent(new DragEvent('dragend', { bubbles: true, dataTransfer: dt }))
  }, { fromSlug, toSlug })
}

/**
 * Drag a tree node onto the top-level drop zone (promote to root). The zone is
 * v-if-gated on an active drag, so dispatch dragstart first, let Vue render the
 * zone, then dispatch dragover/drop on it with the same DataTransfer.
 */
async function dragNodeToTopLevel(page: Page, fromSlug: string) {
  await page.evaluate((fromSlug) => {
    const from = document.querySelector(`[data-testid="nav-tree-node-${fromSlug}"]`)!
    // Stash the DataTransfer so the second tick can reuse it.
    const dt = new DataTransfer()
    ;(window as unknown as { __dndDt: DataTransfer }).__dndDt = dt
    // bubbles:false — a nested child's <li> is inside its parent's <li>; a
    // bubbling dragstart would also fire the parent's handler and overwrite the
    // drag source with the parent (see the note above dragNodeOntoNode).
    from.dispatchEvent(new DragEvent('dragstart', { bubbles: false, dataTransfer: dt }))
  }, fromSlug)

  // Wait for the zone to appear now that a drag is active.
  await page.locator('[data-testid="nav-tree-toplevel-zone"]').waitFor({ state: 'visible' })

  await page.evaluate((fromSlug) => {
    const dt = (window as unknown as { __dndDt: DataTransfer }).__dndDt
    const zone = document.querySelector('[data-testid="nav-tree-toplevel-zone"]')!
    const from = document.querySelector(`[data-testid="nav-tree-node-${fromSlug}"]`)!
    zone.dispatchEvent(new DragEvent('dragover', { bubbles: true, dataTransfer: dt }))
    zone.dispatchEvent(new DragEvent('drop', { bubbles: true, dataTransfer: dt }))
    from.dispatchEvent(new DragEvent('dragend', { bubbles: true, dataTransfer: dt }))
  }, fromSlug)
}

// ── Space lifecycle ──────────────────────────────────────────────────────────

const SPACE_SLUG = 'wiki-e2e'
const SPACE_NAME = 'Wiki E2E'

/** Idempotent: create the wiki space, ignore 409 conflict. */
async function ensureWikiSpace(): Promise<void> {
  const res = await apiFetch(`/spaces`, {
    method: 'POST',
    body: JSON.stringify({
      name: SPACE_NAME,
      slug: SPACE_SLUG,
      space_type: 'wiki',
      description: 'E2E test wiki space',
    }),
  })
  if (!res.ok && res.status !== 409) {
    throw new Error(`createWikiSpace failed: ${res.status} ${await res.text()}`)
  }
}

/** Delete any test posts left behind so reruns start clean. */
async function cleanupWikiPosts(): Promise<void> {
  for (const slug of ['intro', 'sessions', 'api', 'auth', 'parent', 'child', 'p', 'c',
                      'contrib-test', 'contrib-test-2',
                      'dnd-parent', 'dnd-child']) {
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts/${slug}`, {
      method: 'DELETE',
    }).catch(() => {})
    await apiFetch(`/trash/${SPACE_SLUG}/general/${slug}`, {
      method: 'DELETE',
    }).catch(() => {})
  }
}

async function saveWikiPage(
  page: Page,
  expected: { slug: string; title: string; body: string },
  parent: { parent_category: string; parent_slug: string } | undefined,
  action: () => Promise<void>,
  mode: 'create-or-update' | 'update' = 'create-or-update',
) {
  const posts = `/spaces/${SPACE_SLUG}/general/posts`
  const path = `${posts}/${expected.slug}`
  const base = apiBase()
  const [response] = await Promise.all([
    page.waitForResponse(response => {
      const request = response.request()
      // The title may already have created the page before typing finishes.
      const create = mode !== 'update' && !parent && request.method() === 'POST' && response.url() === base + posts
      const update = request.method() === 'PUT' && response.url() === base + path
      if (!create && !update) return false
      const data = request.postDataJSON()
      return data?.title === expected.title && data.body === expected.body && data.draft === false
        && (data.slug === undefined || data.slug === expected.slug)
        && (!parent || (data.parent_category === parent.parent_category && data.parent_slug === parent.parent_slug))
    }),
    action(),
  ])
  expect(response.ok()).toBe(true)
  const res = await apiFetch(path)
  expect(res.ok).toBe(true)
  const post = await res.json()
  expect(post).toMatchObject({ ...expected, draft: false })
  return post
}

// ── Tests ────────────────────────────────────────────────────────────────────

test.describe('Wiki phase 1 — chrome + persistence', () => {
  test.beforeAll(async () => {
    await ensureWikiSpace()
  })

  test.afterAll(async () => {
    await cleanupWikiPosts()
  })

  // ── Chrome differentiation ─────────────────────────────────────────────────
  //
  // The wiki-mode editor must render WikiPageHead (not NoteHead or
  // ManuscriptHead). Visual identity: breadcrumb row reserved with
  // italic "wiki page" placeholder, no publish/save chrome.

  test('wiki space loads WikiPageHead and suppresses publish chrome', async ({ page }) => {
    await cleanupWikiPosts()

    // The address of a category opens a new page in it.
    await page.goto(`/_kanri/write/${SPACE_SLUG}/general`)

    // WikiPageHead renders, not NoteHead or ManuscriptHead.
    await expect(page.locator('[data-testid="wikihead-title"]')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('[data-testid="notehead-title"]')).toHaveCount(0)
    await expect(page.locator('[data-testid="head-kicker"]')).toHaveCount(0)

    // A top-level wiki page has no ancestor chain, so the breadcrumb row is
    // omitted rather than rendering a lone crumb that duplicates the title.
    await expect(page.locator('[data-testid="wikihead-crumbs"]')).toHaveCount(0)

    // Publish-related controls must NOT be present in wiki mode.
    // The EditorTabStrip is rendered but its Save/Publish action area is
    // hidden via :show-save-actions="isBlogMode".
    await expect(page.locator('button:has-text("Save draft")')).toHaveCount(0)
    await expect(page.locator('button:has-text("Publish now")')).toHaveCount(0)
  })

  // ── Persistence + always-live default ──────────────────────────────────────
  //
  // The full round-trip: type a title + body, wait for autosave, reload, and
  // verify the wiki page (a) persisted and (b) saved with draft=false so it's
  // immediately live for space readers.

  test('typing and autosave round-trips with draft=false', async ({ page }) => {
    await cleanupWikiPosts()

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general`)
    await expect(page.locator('[data-testid="wikihead-title"]')).toBeVisible({ timeout: 15_000 })

    // Click the title and set it.
    await page.locator('[data-testid="wikihead-title"]').click()
    const titleInput = page.locator('[data-testid="wikihead-title-input"]')
    await expect(titleInput).toBeVisible()
    await titleInput.fill('Sessions')
    await titleInput.press('Enter')
    await expect(page.locator('[data-testid="wikihead-title"]')).toContainText('Sessions')

    // A new wiki page starts with a Typst import and a blank line.
    const editor = page.locator('.cm-content')
    const prelude = '#import "sakka.typ": youtube, media, accordion, sort-table'
    await expect(editor.locator('.cm-line')).toHaveText([prelude, '', ''])
    await editor.press('Control+End')
    const sentence = 'Auth sessions live in the sakka_session cookie.'
    const lines = [prelude, '', sentence]
    await saveWikiPage(page, { slug: 'sessions', title: 'Sessions', body: lines.join('\n') }, undefined,
      () => editor.pressSequentially(sentence, { delay: 10 }))

    // Reload and confirm UI reflects the saved state.
    await expect(page).toHaveURL(new RegExp(`/_kanri/write/${SPACE_SLUG}/general/sessions$`))
    await page.reload()
    await expect(page.locator('[data-testid="wikihead-title"]')).toHaveText('Sessions', { timeout: 10_000 })
    await expect(editor.locator('.cm-line')).toHaveText(lines)
  })

  test('the address of a missing page says so and creates nothing', async ({ page }) => {
    await cleanupWikiPosts()

    const missing = page.waitForResponse(response =>
      response.request().method() === 'GET' &&
      new URL(response.url()).pathname === `/api/spaces/${SPACE_SLUG}/general/posts/sessions`)
    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/sessions`)
    expect((await missing).status()).toBe(404)
    await expect(page.getByRole('alert')).toHaveText('Post not found', { timeout: 15_000 })
    await expect(page.locator('[data-testid="wikihead-title"]')).toHaveCount(0)
    expect((await apiFetch(`/spaces/${SPACE_SLUG}/general/posts/sessions`)).status).toBe(404)
  })

  // ── NavigatorPanel + EditorMetaRail also work in wiki mode (1.7) ───────────

  test('NavigatorPanel and EditorMetaRail render in wiki mode', async ({ page }) => {
    await cleanupWikiPosts()

    // Seed two pages so the navigator has content to show.
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'Intro', slug: 'intro', body: 'Welcome.', draft: false }),
    })

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/intro`)
    await expect(page.locator('[data-testid="wikihead-title"]')).toBeVisible({ timeout: 15_000 })

    // NavigatorPanel is open by default in live mode — its tree section renders
    // beside the editor without any toggle.
    await expect(page.locator('[data-testid="nav-section-tree"]')).toBeVisible({ timeout: 5_000 })

    // The meta rail (forward links / backlinks / tags) starts collapsed; open it
    // from the left app rail, then confirm its forward-links section renders in
    // wiki mode just like it does for notes.
    await page.locator('[data-testid="left-rail-rail"]').click()
    await expect(page.locator('[data-testid="meta-section-forward-links"]')).toBeVisible({ timeout: 5_000 })
  })
})

test.describe('Wiki phase 2 — hierarchy', () => {
  test.beforeAll(async () => {
    await ensureWikiSpace()
  })

  test.afterAll(async () => {
    await cleanupWikiPosts()
  })

  test('setting a parent persists + breadcrumb chain renders after reload', async ({ page }) => {
    await cleanupWikiPosts()
    // Seed both posts via API so 'auth' loads as an existing edit (not
    // new-note mode). The test must prove autosave fires on a parent
    // change ALONE — without touching any other watched field that
    // would otherwise drag the parent assignment along in its payload.
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'API', slug: 'api', body: 'Top.', draft: false }),
    })
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'Auth', slug: 'auth', body: 'Some text', draft: false }),
    })

    // Navigate to the existing 'auth' page (loads existing content)
    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/auth`)
    await expect(page.locator('[data-testid="wikihead-title"]')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('[data-testid="wikihead-title"]')).toContainText('Auth', { timeout: 10_000 })

    // Open settings → identity → set parent via picker (no other field touched)
    await page.locator('[data-testid="tab-settings"]').click()
    // Empty state shows the "no parent" placeholder; the adjacent trigger
    // button (not the placeholder span) opens the candidate dropdown.
    await expect(page.locator('[data-testid="parent-picker-empty"]')).toBeVisible()
    await page.locator('[data-testid="parent-picker-trigger"]').click()
    await expect(page.locator('[data-testid="parent-picker-dropdown"]')).toBeVisible()
    const post = await saveWikiPage(page,
      { slug: 'auth', title: 'Auth', body: 'Some text' },
      { parent_category: 'general', parent_slug: 'api' },
      () => page.getByTestId('parent-picker-option-api').click())
    expect(post.parent_category).toBe('general')
    expect(post.parent_slug).toBe('api')

    // Reload + verify breadcrumb chain in head
    await page.reload()
    await expect(page.locator('[data-testid="wikihead-title"]')).toContainText('Auth', { timeout: 10_000 })
    const crumbs = page.locator('[data-testid="wikihead-crumbs"]')
    await expect(crumbs).not.toHaveClass(/placeholder/)
    await expect(crumbs).toBeVisible()
    await expect(crumbs.locator('.crumb')).toHaveText(['API', 'Auth'])
  })

  test('NavigatorPanel tree mode shows nested children', async ({ page }) => {
    await cleanupWikiPosts()
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'Parent', slug: 'parent', body: '', draft: false }),
    })
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({
        title: 'Child', slug: 'child', body: '', draft: false,
        parent_category: 'general', parent_slug: 'parent',
      }),
    })
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'Sibling', slug: 'sibling', body: '', draft: false }),
    })

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/parent`)
    await expect(page.locator('[data-testid="wikihead-title"]')).toBeVisible({ timeout: 15_000 })

    // Tree section visible (categories section hidden)
    await expect(page.locator('[data-testid="nav-section-tree"]')).toBeVisible()
    await expect(page.locator('[data-testid="nav-section-categories"]')).toHaveCount(0)
    // Parent + child nodes visible
    await expect(page.locator('[data-testid="nav-tree-node-parent"]')).toBeVisible()
    await expect(page.locator('[data-testid="nav-tree-node-child"]')).toBeVisible()

    // The child is indented under its parent, and the open page is marked.
    const row = (slug: string) => page.locator(`[data-testid="nav-tree-node-${slug}"] > .nav-tree-row`)
    const left = async (slug: string) => (await row(slug).locator('.nav-tree-label').boundingBox())!.x
    expect(await left('child')).toBeGreaterThan(await left('parent'))
    await expect(row('sibling')).toBeVisible()
    expect(await left('sibling')).toBe(await left('parent'))
    const unmarked = 'rgba(0, 0, 0, 0)'
    await expect(row('parent')).not.toHaveCSS('border-left-color', unmarked)
    await expect(row('child')).toHaveCSS('border-left-color', unmarked)
  })

  // A PUT must send empty strings for both fields. Omission leaves the parent unchanged.
  test('clearing a parent persists the removal', async ({ page }) => {
    await cleanupWikiPosts()
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'P', slug: 'p', body: '', draft: false }),
    })
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({
        title: 'C', slug: 'c', body: '', draft: false,
        parent_category: 'general', parent_slug: 'p',
      }),
    })

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/c`)
    await expect(page.locator('[data-testid="wikihead-title"]')).toBeVisible({ timeout: 15_000 })

    await page.locator('[data-testid="tab-settings"]').click()
    // The chip + its clear button only render once the parent loaded into the
    // identity section; wait for it before clearing.
    await expect(page.locator('[data-testid="parent-picker-chip"]')).toBeVisible()
    const post = await saveWikiPage(page,
      { slug: 'c', title: 'C', body: '' },
      { parent_category: '', parent_slug: '' },
      () => page.getByTestId('parent-picker-clear').click())

    // The single-post GET omits cleared parent fields.
    expect(post.parent_category ?? null).toBeNull()
    expect(post.parent_slug ?? null).toBeNull()

    await page.reload()
    await expect(page.getByTestId('wikihead-title')).toHaveText('C', { timeout: 10_000 })
    // Wait for the shared hierarchy to load before asserting absence.
    await expect(page.getByTestId('nav-tree-node-c')).toBeVisible()
    await expect(page.getByTestId('wikihead-crumbs')).toHaveCount(0)
  })
})

async function editAsContributor(page: Page, slug: string, title: string) {
  await page.goto(`/_kanri/write/${SPACE_SLUG}/general/${slug}`)
  const heading = page.getByTestId('wikihead-title')
  await expect(heading).toBeVisible({ timeout: 15_000 })
  await saveWikiPage(page, { slug, title, body: 'x' }, undefined, async () => {
    await heading.click()
    const input = page.getByTestId('wikihead-title-input')
    await input.fill(title)
    await input.press('Enter')
  }, 'update')

  // The save and reload both refresh contributors. Read the stored edit
  // independently so navigating cannot discard the response body.
  const response = await apiFetch(`/spaces/${SPACE_SLUG}/general/posts/${slug}/contributors`)
  expect(response.ok).toBe(true)
  const { contributors, last_editor } = await response.json()
  expect(last_editor).toMatchObject({ identity: expect.stringMatching(/^e2e_admin@.+$/), is_local: true })
  // Creating the seed already recorded one edit, even before opting in.
  expect(last_editor.edit_count).toBeGreaterThan(1)
  expect(contributors).toContainEqual(last_editor)
  await page.reload()
  await expect(heading).toBeVisible({ timeout: 15_000 })
  await expect(heading).toHaveText(title)
  const stack = page.getByTestId('wikihead-contributors')
  await expect(stack).toBeVisible({ timeout: 5_000 })
  const identity = last_editor.identity
  const avatar = stack.getByTestId(`wikihead-contrib-${identity}`)
  await expect(avatar).toBeVisible({ timeout: 5_000 })
  return { avatar, identity }
}

test.describe('Wiki phase 3 — contributor tracking', () => {
  test.beforeAll(async () => { await ensureWikiSpace() })
  test.afterAll(async () => { await cleanupWikiPosts() })

  test('opting in surfaces editor; opting out hides them', async ({ page }) => {
    await cleanupWikiPosts()
    // Seed a post via the API.
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'Contributor Test', slug: 'contrib-test', body: 'x', draft: false }),
    })

    // Visit the post. The current admin hasn't opted in yet — the meta row
    // should not surface "by admin" anywhere.
    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/contrib-test`)
    await expect(page.locator('[data-testid="wikihead-title"]')).toBeVisible({ timeout: 15_000 })
    const metaBefore = (await page.locator('[data-testid="wikihead-meta"]').textContent()) ?? ''
    expect(metaBefore).not.toContain('admin')

    // Opt in from the Profile section of the user settings.
    await page.goto('/_kanri/profile')
    const preference = page.locator('[data-setting-id="public_contributions"]')
    await expect(preference.getByRole('switch')).not.toBeChecked()
    const optedIn = page.waitForResponse(response => response.url().endsWith('/api/profile') && response.request().method() === 'PATCH')
    await preference.getByRole('switch').click()
    expect((await optedIn).ok()).toBe(true)
    await expect(preference.getByRole('switch')).toBeChecked()

    await editAsContributor(page, 'contrib-test', 'Contributor Test (edited)')

    // Toggle opt-in back off so other tests don't leak state.
    await page.goto('/_kanri/profile')
    const optedOut = page.waitForResponse(response => response.url().endsWith('/api/profile') && response.request().method() === 'PATCH')
    await preference.getByRole('switch').click()
    expect((await optedOut).ok()).toBe(true)
    await expect(preference.getByRole('switch')).not.toBeChecked()
  })

  test('clicking a contributor opens the matching profile', async ({ page }) => {
    await cleanupWikiPosts()
    // Seed a post owned by the admin.
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'Click Target', slug: 'contrib-test-2', body: 'x', draft: false }),
    })

    // Opt in.
    await page.goto('/_kanri/profile')
    const preference = page.locator('[data-setting-id="public_contributions"]')
    await expect(preference.getByRole('switch')).not.toBeChecked()
    const optedIn = page.waitForResponse(response => response.url().endsWith('/api/profile') && response.request().method() === 'PATCH')
    await preference.getByRole('switch').click()
    expect((await optedIn).ok()).toBe(true)
    await expect(preference.getByRole('switch')).toBeChecked()

    const { avatar, identity } = await editAsContributor(page, 'contrib-test-2', 'Click Target (edited)')
    await avatar.click()
    await expect(page).toHaveURL(`/_kanri/u/${encodeURIComponent(identity)}`, { timeout: 5_000 })
    // Profile page should show "Local user" since the admin is the only contributor.
    await expect(page.locator('text=Local user')).toBeVisible({ timeout: 5_000 })

    // Toggle opt-in back off.
    await page.goto('/_kanri/profile')
    const optedOut = page.waitForResponse(response => response.url().endsWith('/api/profile') && response.request().method() === 'PATCH')
    await preference.getByRole('switch').click()
    expect((await optedOut).ok()).toBe(true)
    await expect(preference.getByRole('switch')).not.toBeChecked()
  })

  test('GET /api/users/:identity 404s for unknown identity', async ({ request }) => {
    const res = await request.get(`/api/users/${encodeURIComponent('ghost@nowhere.example')}`)
    expect(res.status()).toBe(404)
  })
})

const treeRoot = '[data-testid="nav-section-tree"] > ul'
const rootParent = treeRoot + ' > [data-testid="nav-tree-node-dnd-parent"]'
const rootChild = treeRoot + ' > [data-testid="nav-tree-node-dnd-child"]'
const nestedChild = rootParent + ' > ul > [data-testid="nav-tree-node-dnd-child"]'

async function moveWikiNode(page: Page, slug: string, parent: string | null, status: 200 | 409) {
  const path = `/spaces/${SPACE_SLUG}/general/posts/${slug}`
  const url = apiBase() + path
  const [response] = await Promise.all([
    page.waitForResponse(response => {
      const request = response.request()
      if (request.method() !== 'PUT' || response.url() !== url) return false
      // Only a two-field move counts, even if an editor save includes the same parent.
      const data = request.postDataJSON()
      return data?.parent_category === (parent === null ? '' : 'general')
        && data.parent_slug === (parent ?? '')
        && Object.keys(data).length === 2
    }),
    parent === null ? dragNodeToTopLevel(page, slug) : dragNodeOntoNode(page, slug, parent),
  ])
  expect(response.status()).toBe(status)
  const res = await apiFetch(path)
  expect(res.ok).toBe(true)
  const post = await res.json()
  expect(post.slug).toBe(slug)
  return post
}

test.describe('Wiki phase 4 — drag-and-drop reparenting', () => {
  test.beforeAll(async () => { await ensureWikiSpace() })
  test.afterAll(async () => { await cleanupWikiPosts() })

  test('drag a child onto another node reparents via the API', async ({ page }) => {
    await cleanupWikiPosts()
    // Seed two top-level posts.
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'DnD Parent', slug: 'dnd-parent', body: 'p', draft: false }),
    })
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'DnD Child', slug: 'dnd-child', body: 'c', draft: false }),
    })

    // Open the parent in the editor so the navigator tree is visible.
    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/dnd-parent`)
    await expect(page.locator('[data-testid="nav-section-tree"]')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('[data-testid="nav-tree-node-dnd-child"]')).toBeVisible()
    await expect(page.locator('[data-testid="nav-tree-node-dnd-parent"]')).toBeVisible()

    await expect(page.locator(rootChild)).toBeVisible()
    const post = await moveWikiNode(page, 'dnd-child', 'dnd-parent', 200)
    await expect(page.locator(nestedChild)).toBeVisible()
    expect(post.parent_category).toBe('general')
    expect(post.parent_slug).toBe('dnd-parent')
  })

  test('drag a child onto the top-level zone promotes it to root', async ({ page }) => {
    await cleanupWikiPosts()
    // Seed parent with a child.
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'DnD Parent', slug: 'dnd-parent', body: 'p', draft: false }),
    })
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({
        title: 'DnD Child', slug: 'dnd-child', body: 'c', draft: false,
        parent_category: 'general', parent_slug: 'dnd-parent',
      }),
    })

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/dnd-parent`)
    await expect(page.locator('[data-testid="nav-section-tree"]')).toBeVisible({ timeout: 15_000 })

    await expect(page.locator(nestedChild)).toBeVisible()
    const post = await moveWikiNode(page, 'dnd-child', null, 200)
    await expect(page.locator(rootChild)).toBeVisible()
    // Single-post reads omit unset parent fields.
    expect(post.parent_category ?? null).toBeNull()
    expect(post.parent_slug ?? null).toBeNull()
  })

  test('cycle attempt is rejected and the tree reverts', async ({ page }) => {
    await cleanupWikiPosts()
    // Seed parent → child.
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title: 'P', slug: 'dnd-parent', body: 'p', draft: false }),
    })
    await apiFetch(`/spaces/${SPACE_SLUG}/general/posts`, {
      method: 'POST',
      body: JSON.stringify({
        title: 'C', slug: 'dnd-child', body: 'c', draft: false,
        parent_category: 'general', parent_slug: 'dnd-parent',
      }),
    })

    await page.goto(`/_kanri/write/${SPACE_SLUG}/general/dnd-parent`)
    await expect(page.locator('[data-testid="nav-section-tree"]')).toBeVisible({ timeout: 15_000 })

    const parent = page.locator(rootParent)
    const error = page.getByTestId('nav-tree-reparent-error')
    await expect(parent).toBeVisible()
    await expect(page.locator(nestedChild)).toBeVisible()
    await expect(error).toBeHidden()
    // The optimistic cycle has no root. Keep the original element so even a
    // fast rollback must have removed it before rendering the restored branch.
    const original = await parent.evaluateHandle(node => node)
    const post = await moveWikiNode(page, 'dnd-parent', 'dnd-child', 409)
    expect(post.parent_category ?? null).toBeNull()
    expect(post.parent_slug ?? null).toBeNull()

    await expect(error).toBeVisible()
    await expect(parent).toBeVisible()
    await expect(page.locator(nestedChild)).toBeVisible()
    expect(await original.evaluate(node => node.isConnected)).toBe(false)
    await original.dispose()
  })
})
