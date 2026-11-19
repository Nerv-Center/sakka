import { test, expect } from './fixtures'
import { apiFetch, ensureNotesSpace, seedPost, deletePost } from './_helpers'

// The Typst editor at /_kanri/write/<space>/<cat>/<slug> edits notes, wiki
// pages and the posts the visual editor cannot read; blog posts open in the
// visual editor. These specs drive it on notes in a notes space. Its top chrome
// is TopBar (workspace-path crumbs) + LeftAppRail (back/preview/outline buttons).
// The address-bar path-seg buttons are now testid-tagged crumbs in TopBar; on a
// note the space crumb opens a new note in that space, and Back returns to the
// space's Posts panel (/s/<space>/posts). Slug rename moved out of the toolbar into the
// editor's Settings tab (PostIdentitySection). New-post space/category selection
// is the NewPostModal opened from a Posts/Write surface. These specs target the
// current components, not the retired toolbar.

const SPACE = 'toolbar-notes-e2e'
const note = { space: SPACE }

async function openEditor(page: import('@playwright/test').Page, slug: string) {
  await page.goto(`/_kanri/write/${SPACE}/general/${slug}`)
  await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
}

// --- TopBar workspace-path crumbs ---

test.describe.serial('Editor toolbar address bar', () => {
  const SLUG = 'pathbar-e2e'

  test.beforeAll(async () => { await ensureNotesSpace(SPACE, 'Toolbar Notes E2E'); await seedPost(SLUG, 'Pathbar E2E', note) })
  test.afterAll(async () => { await deletePost(SLUG, note) })

  test('shows space, category, and slug in toolbar', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)
    // TopBar crumbs carry stable testids; notes show the space name.
    await expect(page.getByTestId('top-bar-crumb-space')).toHaveText('Toolbar Notes E2E')
    await expect(page.getByTestId('top-bar-crumb-category')).toHaveText('general')
    await expect(page.getByTestId('top-bar-crumb-slug')).toHaveText(SLUG)
  })

  test('clicking space opens a new note in that space', async ({ page }) => {
    await openEditor(page, SLUG)
    await page.getByTestId('top-bar-crumb-space').click()
    await expect(page).toHaveURL(new RegExp(`/_kanri/write/${SPACE}$`), { timeout: 5_000 })
    // The Typst editor opens on the new, empty note.
    await expect(page.getByTestId('tab-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-editor')).toBeVisible()
    await expect(page.locator('.cm-content')).not.toContainText('Content.')
  })

  test('back button navigates to the space posts panel', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)
    // Back lives on the LeftAppRail (no "Back to posts" crumb). For a note in a
    // space it returns to that space's Posts panel.
    await page.getByTestId('left-rail-back').click()
    await expect(page).toHaveURL(new RegExp(`/s/${SPACE}/posts$`), { timeout: 5_000 })
    await expect(page.getByTestId('kanri-posts-count')).toBeVisible({ timeout: 5_000 })
  })
})

// --- Posts panel content ---

test.describe('Posts panel', () => {
  test('house posts surface lists the scaffold post', async ({ page }) => {
    // /_kanri/posts 301-redirects to /admin/posts, which renders the scope-aware
    // PostsPanel with no space scope (the cross-space readable set).
    await page.goto('/_kanri/posts')
    await expect(page).toHaveURL(/\/admin\/posts/, { timeout: 5_000 })
    await expect(page.getByTestId('kanri-posts-count')).toBeVisible({ timeout: 5_000 })
    await expect(page.getByRole('button', { name: 'Hello World' })).toBeVisible({ timeout: 5_000 })
  })

  test('space posts panel lists the scaffold post', async ({ page }) => {
    await page.goto('/_kanri/s/example/posts')
    await expect(page.getByTestId('kanri-posts-count')).toBeVisible({ timeout: 5_000 })
    await expect(page.getByRole('button', { name: 'Hello World' })).toBeVisible({ timeout: 5_000 })
  })
})

// --- Slug editing (editor Settings tab → Identity section) ---

test.describe.serial('Slug editing', () => {
  const SLUG = 'slug-edit-e2e'

  async function openIdentity(page: import('@playwright/test').Page) {
    await openEditor(page, SLUG)
    await page.getByTestId('tab-settings').click()
    // Notes open Settings on Identity; the click keeps the step explicit.
    await page.getByTestId('settings-nav-identity').click()
  }

  test.beforeAll(async () => { await ensureNotesSpace(SPACE, 'Toolbar Notes E2E'); await seedPost(SLUG, 'Slug Edit E2E', note) })
  test.afterAll(async () => {
    await deletePost(SLUG, note)
    await deletePost('slug-edit-renamed', note)
  })

  test('rename button appears and opens inline input', { tag: '@smoke' }, async ({ page }) => {
    await openIdentity(page)

    // Identity shows the slug as a code chip + a "Rename" action.
    await expect(page.getByRole('code').filter({ hasText: SLUG })).toBeVisible()
    await page.getByRole('button', { name: 'Rename', exact: true }).click()

    // The slug input appears, pre-filled with the current slug.
    const slugInput = page.locator('.slug-input')
    await expect(slugInput).toBeVisible({ timeout: 3_000 })
    await expect(slugInput).toHaveValue(SLUG)
  })

  test('cancel button reverts to display mode', { tag: '@smoke' }, async ({ page }) => {
    await openIdentity(page)
    await page.getByRole('button', { name: 'Rename', exact: true }).click()
    await expect(page.locator('.slug-input')).toBeVisible({ timeout: 3_000 })

    await page.getByRole('button', { name: 'Cancel', exact: true }).click()

    await expect(page.locator('.slug-input')).not.toBeVisible()
    await expect(page.getByRole('code').filter({ hasText: SLUG })).toBeVisible()
  })

  test('escape key cancels slug edit', { tag: '@smoke' }, async ({ page }) => {
    await openIdentity(page)
    await page.getByRole('button', { name: 'Rename', exact: true }).click()

    const slugInput = page.locator('.slug-input')
    await expect(slugInput).toBeVisible({ timeout: 3_000 })
    await slugInput.press('Escape')

    await expect(slugInput).not.toBeVisible()
  })

  test('slug rename persists after confirming', async ({ page }) => {
    await openIdentity(page)

    await page.getByRole('button', { name: 'Rename', exact: true }).click()
    const input = page.locator('.slug-input')
    await expect(input).toBeVisible({ timeout: 3_000 })
    await input.fill('slug-edit-renamed')
    // Enter (or the Confirm button) opens the "this changes the URL" modal.
    await input.press('Enter')
    const dialog = page.getByRole('dialog', { name: 'Rename slug?', exact: true })
    await expect(dialog).toBeVisible()
    await dialog.getByRole('button', { name: 'Yes, rename', exact: true }).click()

    // The editor reloads at the new slug.
    await expect(page).toHaveURL(/slug-edit-renamed/, { timeout: 10_000 })
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Verify the rename persisted via the API (round-trip, not just the URL).
    const res = await apiFetch(`/spaces/${SPACE}/general/posts/slug-edit-renamed`)
    expect(res.ok).toBeTruthy()
  })
})

// --- New-post space selection (NewPostModal) ---

test.describe('New-post space selection', () => {
  test('new post modal exposes a space selector', { tag: '@smoke' }, async ({ page }) => {
    // The new-post flow picks space + category in a modal before routing to the
    // editor. The space's Write panel is the dedicated launchpad; its "New post"
    // button opens the modal with the space pre-scoped.
    await page.goto('/_kanri/s/example/write')
    await page.getByTestId('kanri-write-new').click()
    // BaseModal has no dialog role; key off its heading + standard footer button.
    await expect(page.getByRole('heading', { name: 'New post' })).toBeVisible({ timeout: 5_000 })
    await expect(page.getByText('Space', { exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Create' })).toBeVisible()
  })
})

// --- Metadata head (title / summary / tags) ---

test.describe.serial('Metadata head', () => {
  const SLUG = 'metadata-head-e2e'

  test.beforeAll(async () => { await ensureNotesSpace(SPACE, 'Toolbar Notes E2E'); await seedPost(SLUG, 'Metadata Head Test', note) })
  test.afterAll(async () => { await deletePost(SLUG, note) })

  test('title is shown in the note head by default', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)
    // Notes render NoteHead with the title as an editable heading.
    await expect(page.getByTestId('notehead-title')).toHaveText('Metadata Head Test')
    await expect(page.getByTestId('notehead-meta')).toBeVisible()
    await expect(page.getByTestId('notehead-tags')).toBeVisible()
  })

  test('clicking the title opens an inline editor', async ({ page }) => {
    await openEditor(page, SLUG)
    await page.getByTestId('notehead-title').click()
    const titleInput = page.getByTestId('notehead-title-input')
    await expect(titleInput).toBeVisible({ timeout: 3_000 })
    await expect(titleInput).toHaveValue('Metadata Head Test')
    // Escape reverts to display mode.
    await titleInput.press('Escape')
    await expect(page.getByTestId('notehead-title')).toBeVisible()
  })
})
