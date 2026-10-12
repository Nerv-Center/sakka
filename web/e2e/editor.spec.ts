import { test, expect, type Page } from './fixtures'
import { apiBase, apiFetch, seedPost, deletePost } from './_helpers'

// The post editor was rebuilt as the full-viewport "write" room
// (/_kanri/write/<space>/<cat>/<slug>). Auth is cookie-session (the _helpers
// carry the bootstrap admin's cookie). The old toolbar (Post-title input,
// Back-to-posts/More-options buttons, the .w-76 sidebar, the API-fed snippet
// bar) is gone; the current chrome is TopBar + LeftAppRail + EditorTabStrip +
// EditorStatusBar, with the post head (title/summary/tags) in ManuscriptHead
// and publish controls under the editor's Settings tab. These specs drive the
// current components.
//
// The release binary's write rate-limiter (per-IP token bucket: 60-burst,
// 1 token/sec sustained, on POST/PUT/PATCH/DELETE) caps how many mutating
// requests the e2e server accepts. All Playwright workers share one loopback
// IP, so they share ONE write bucket. This write-heavy file issues well over
// 60 mutations across a run, so the burst depletes and the 1/sec refill can't
// keep up: a non-deterministic subset of the mutate-and-verify tests get
// throttled (429) mid-flow (the throttled set rotates between runs — the
// heaviest test, the full create->edit->delete round-trip, is the most
// frequent casualty since its final delete lands when the bucket is driest).
// `--workers=1` removes the inter-worker contention and shrinks the throttled
// set, but does not fully eliminate it — a green run needs the server's write
// budget relaxed (the cfg(test) WRITE_BURST inflation does not reach this
// release binary; gating it on the already-set `[server] dev_mode` would).
// Read-only tests reuse the scaffold's `hello-world` post instead of seeding
// their own; only tests that mutate-and-verify create a dedicated post, to
// keep the write count down.
//
// Stable handles used below:
//   head-title / head-title-input        — post title (click to edit)
//   head-chip-add / head-chip-input      — tag chip editor
//   head-chip-<tag> / head-chip-remove-<tag>
//   tab-editor / tab-attachments / tab-versions / tab-settings
//   tab-save-btn / tab-publish-btn       — Save / Publish-now / Schedule
//   left-rail-back / left-rail-preview / left-rail-rail / left-rail-prefs
//   settings-nav-publishing / settings-nav-identity / settings-nav-danger

const HELLO = 'hello-world'

function openEditor(page: Page, slug: string) {
  return page.goto(`/_kanri/write/example/general/${slug}`)
}

/** Wait until the editor surface is mounted (CodeMirror present). */
async function expectEditorLoaded(page: Page) {
  await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
}

/** Open the editor's Settings tab on the given section. */
async function openSettings(page: Page, section: 'publishing' | 'identity' | 'danger') {
  await page.getByTestId('tab-settings').click()
  await page.getByTestId(`settings-nav-${section}`).click()
}

/** Set the head title via the inline editor and commit. */
async function setTitle(page: Page, value: string) {
  await page.getByTestId('head-title').click()
  const input = page.getByTestId('head-title-input')
  await input.fill(value)
  await input.press('Enter')
}

const STATUS_BAR = '.bg-\\[\\#1e1e2e\\]'
const savedIndicator = (page: Page) => page.locator(STATUS_BAR).getByText(/Saved/)
const unsavedIndicator = (page: Page) => page.locator(STATUS_BAR).getByText('Unsaved')

test.describe('Editor', () => {
  // Reset hello-world's title once so a prior run that left it dirty can't skew
  // the read-only title assertions.
  test.beforeAll(async () => {
    await apiFetch(`/spaces/example/general/posts/${HELLO}`, {
      method: 'PUT',
      body: JSON.stringify({ title: 'Hello World' }),
    }).catch(() => {})
  })

  test('loads existing post', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)
    await expect(page.getByTestId('head-title')).toHaveText('Hello World')
  })

  test('create via new-post modal, edit, and delete a post', async ({ page }) => {
    const slug = 'e2e-test-post'
    await deletePost(slug)
    try {
      // New posts are created from the space Write panel's modal (space/category
      // are chosen there, then the editor opens at /write/<space>/<cat>).
      await page.goto('/_kanri/s/example/write')
      await page.getByTestId('kanri-write-new').click()
      await expect(page.getByRole('heading', { name: 'New Post' })).toBeVisible({ timeout: 5_000 })
      // example is pre-selected (single writable space for the scope); pick the
      // General category from its SearchSelect, then Create.
      await page.getByRole('button', { name: /Select category/ }).click()
      await page.locator('.max-h-48 > div').filter({ hasText: 'General' }).first().click()
      await page.getByRole('button', { name: 'Create' }).click()

      await expect(page).toHaveURL(/\/_kanri\/write\/example\/general/, { timeout: 10_000 })
      await expectEditorLoaded(page)

      await setTitle(page, 'E2E Test Post')

      // Type body in CodeMirror.
      const editor = page.locator('.cm-content')
      await editor.click()
      await editor.pressSequentially('= E2E Test\n\nThis is a test post.', { delay: 10 })

      // Save the new post (POST), then the URL should carry the slug.
      const saveResponse = page.waitForResponse(r => r.url().includes('/api/spaces/') && r.request().method() === 'POST')
      await page.getByTestId('tab-save-btn').click()
      await saveResponse
      await expect(page).toHaveURL(new RegExp(`/_kanri/write/example/general/${slug}`), { timeout: 10_000 })

      // Edit the title and save again (PUT).
      await setTitle(page, 'E2E Test Post Updated')
      const editResponse = page.waitForResponse(r => r.url().includes('/api/spaces/') && r.request().method() === 'PUT')
      await page.getByTestId('tab-save-btn').click()
      await editResponse

      // Verify the edit persisted via the API.
      const res = await apiFetch(`/spaces/example/general/posts/${slug}`)
      expect(res.ok).toBeTruthy()
      const post = await res.json()
      expect(post.title).toBe('E2E Test Post Updated')

      // Delete via the head ⋯ menu (accept the confirm dialogs).
      page.on('dialog', d => d.accept())
      await page.getByTestId('head-menu-trigger').click()
      await page.getByTestId('head-menu-delete').click()
      await expect(page).toHaveURL(/\/_kanri\/admin\/posts/, { timeout: 10_000 })
    } finally {
      await deletePost(slug)
    }
  })

  test('preview toggle shows preview pane', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-preview').click()
    // Split preview shows a "Preview" header and the editor stays mounted.
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-editor')).toBeVisible()
  })

  test('shows context-aware Save button + Published status', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    // A published post shows the single "Save" action (no "Save draft" / Publish).
    await expect(page.getByTestId('tab-save-btn')).toHaveText('Save')
    await expect(page.getByTestId('tab-publish-btn')).toHaveCount(0)

    // The Publishing settings section shows the Published status badge. Scope
    // to the publishing section: the head dateline also renders "PUBLISHED"
    // (upper-cased), so a bare getByText('Published') is a strict-mode clash.
    await openSettings(page, 'publishing')
    await expect(page.locator('.publishing-section').getByText('Published')).toBeVisible({ timeout: 5_000 })
  })
})

test.describe('Publishing settings', () => {
  test('draft post shows Save draft + Publish buttons', async ({ page }) => {
    await seedPost('pub-test-draft', 'Pub Test Draft', { draft: true })
    try {
      await openEditor(page, 'pub-test-draft')
      await expectEditorLoaded(page)

      await expect(page.getByTestId('tab-save-btn')).toHaveText('Save draft')
      await expect(page.getByTestId('tab-publish-btn')).toBeVisible()
      await expect(page.getByTestId('tab-publish-btn')).toHaveText('Publish now')
    } finally {
      await deletePost('pub-test-draft')
    }
  })

  test('published post shows a single Save button', async ({ page }) => {
    // hello-world is published; reuse it (read-only).
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await expect(page.getByTestId('tab-save-btn')).toHaveText('Save')
    await expect(page.getByTestId('tab-publish-btn')).toHaveCount(0)
  })

  test('publishing section shows schedule + visibility + sticky controls', async ({ page }) => {
    // Read-only: open the controls, assert presence, don't save.
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await openSettings(page, 'publishing')
    await expect(page.locator('input[type="date"]')).toBeVisible({ timeout: 5_000 })
    await expect(page.locator('input[type="datetime-local"]')).toBeVisible()
    await expect(page.getByText('Public').first()).toBeVisible()
    await expect(page.getByText('Sticky (pin to top)')).toBeVisible()
  })

  test('setting a schedule flips Publish to Schedule on a draft', async ({ page }) => {
    await seedPost('schedule-test', 'Schedule Test', { draft: true })
    try {
      await openEditor(page, 'schedule-test')
      await expectEditorLoaded(page)

      await openSettings(page, 'publishing')
      await page.locator('input[type="datetime-local"]').fill('2099-12-31T23:59')

      await expect(page.getByTestId('tab-publish-btn')).toHaveText('Schedule', { timeout: 5_000 })
    } finally {
      await deletePost('schedule-test')
    }
  })

  test('editable date persists after save', async ({ page }) => {
    const slug = 'date-persist-e2e'
    await seedPost(slug, 'Date Persist E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await openSettings(page, 'publishing')
      await page.locator('input[type="date"]').fill('2025-06-15')

      await page.getByTestId('tab-editor').click()
      await page.getByTestId('tab-save-btn').click()
      await expect(savedIndicator(page)).toBeVisible({ timeout: 10_000 })

      await page.reload()
      await expectEditorLoaded(page)
      await openSettings(page, 'publishing')
      await expect(page.locator('input[type="date"]')).toHaveValue('2025-06-15')
    } finally {
      await deletePost(slug)
    }
  })

  test('sticky and unlisted indicators show in the posts table', async ({ page }) => {
    await seedPost('indicator-test', 'Indicator Test')
    try {
      await apiFetch('/spaces/example/general/posts/indicator-test', {
        method: 'PUT',
        body: JSON.stringify({ sticky: true, visibility: 'unlisted' }),
      })

      await page.goto('/_kanri/s/example/posts')
      await expect(page.getByRole('button', { name: 'Indicator Test' })).toBeVisible({ timeout: 10_000 })

      const row = page.locator('tr', { hasText: 'Indicator Test' })
      await expect(row.getByText('Pinned')).toBeVisible()
      await expect(row.getByText('Unlisted')).toBeVisible()
    } finally {
      await deletePost('indicator-test')
    }
  })

  test('clicking Publish transitions a draft to published', async ({ page }) => {
    const slug = 'publish-flow'
    await seedPost(slug, 'Publish Flow', { draft: true })
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await expect(page.getByTestId('tab-save-btn')).toHaveText('Save draft')
      // Publish opens a review modal — confirm it to actually publish.
      await page.getByTestId('tab-publish-btn').click()
      await page.getByTestId('publish-modal-confirm').click()
      await expect(savedIndicator(page)).toBeVisible({ timeout: 15_000 })

      await expect(page.getByTestId('tab-save-btn')).toHaveText('Save')
      await expect(page.getByTestId('tab-publish-btn')).toHaveCount(0)

      const res = await apiFetch(`/spaces/example/general/posts/${slug}`)
      const post = await res.json()
      expect(post.draft).toBe(false)
    } finally {
      await deletePost(slug)
    }
  })

  test('visibility change persists after save', async ({ page }) => {
    const slug = 'vis-persist-e2e'
    await seedPost(slug, 'Vis Persist E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await openSettings(page, 'publishing')
      // Change visibility Public -> Unlisted via the SearchSelect.
      await page.getByText('Public').first().click()
      await page.getByPlaceholder('Search...').fill('Unlisted')
      await page.locator('.max-h-48 > div').filter({ hasText: 'Unlisted' }).first().click()

      await page.getByTestId('tab-editor').click()
      await page.getByTestId('tab-save-btn').click()
      await expect(savedIndicator(page)).toBeVisible({ timeout: 10_000 })

      const res = await apiFetch(`/spaces/example/general/posts/${slug}`)
      const post = await res.json()
      expect(post.visibility).toBe('unlisted')
    } finally {
      await deletePost(slug)
    }
  })

  test('sticky toggle persists after save', async ({ page }) => {
    const slug = 'sticky-test'
    await seedPost(slug, 'Sticky Test')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await openSettings(page, 'publishing')
      const sticky = page.getByRole('switch')
      await expect(sticky).toHaveAttribute('aria-checked', 'false', { timeout: 5_000 })
      await sticky.click()
      await expect(sticky).toHaveAttribute('aria-checked', 'true')

      await page.getByTestId('tab-editor').click()
      await page.getByTestId('tab-save-btn').click()
      await expect(savedIndicator(page)).toBeVisible({ timeout: 15_000 })

      const res = await apiFetch(`/spaces/example/general/posts/${slug}`)
      const post = await res.json()
      expect(post.sticky).toBe(true)
    } finally {
      await deletePost(slug)
    }
  })

  test('scheduling a draft saves publish_at and leaves draft mode', async ({ page }) => {
    const slug = 'schedule-flow-e2e'
    await seedPost(slug, 'Schedule Flow', { draft: true })
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await openSettings(page, 'publishing')
      await page.locator('input[type="datetime-local"]').fill('2099-12-31T23:59')

      await page.getByTestId('tab-editor').click()
      const scheduleBtn = page.getByTestId('tab-publish-btn')
      await expect(scheduleBtn).toHaveText('Schedule')
      // Schedule opens the same review modal (mode=schedule) — confirm it.
      await scheduleBtn.click()
      await page.getByTestId('publish-modal-confirm').click()
      await expect(savedIndicator(page)).toBeVisible({ timeout: 15_000 })

      await expect(page.getByTestId('tab-save-btn')).toHaveText('Save')
      await expect(page.getByTestId('tab-publish-btn')).toHaveCount(0)

      const res = await apiFetch(`/spaces/example/general/posts/${slug}`)
      const post = await res.json()
      expect(post.draft).toBe(false)
      expect(post.publish_at).toBeTruthy()
    } finally {
      await deletePost(slug)
    }
  })
})

test.describe('Keyboard shortcuts', () => {
  test('Ctrl+S saves the post', async ({ page }) => {
    const slug = 'ctrl-s-save-e2e'
    await seedPost(slug, 'Ctrl S Save E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await setTitle(page, 'Ctrl S Shortcut Test')
      await expect(unsavedIndicator(page)).toBeVisible()

      const saveResponse = page.waitForResponse(r =>
        r.url().includes(`/posts/${slug}`) && r.request().method() === 'PUT')
      await page.keyboard.press('Control+s')
      await saveResponse
    } finally {
      await deletePost(slug)
    }
  })

  test('Ctrl+Shift+P toggles preview', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.keyboard.press('Control+Shift+p')
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })

    await page.keyboard.press('Control+Shift+p')
    await expect(page.getByText('Preview', { exact: true })).toHaveCount(0)
  })

  test('Escape closes the preview pane', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.keyboard.press('Control+Shift+p')
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })

    await page.keyboard.press('Escape')
    await expect(page.getByText('Preview', { exact: true })).toHaveCount(0)
  })

  test('Ctrl+S works while CodeMirror has focus', async ({ page }) => {
    const slug = 'ctrl-s-codemirror-e2e'
    await seedPost(slug, 'Ctrl S CodeMirror E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('Control+End')
      await editor.pressSequentially(' edit', { delay: 10 })
      await expect(unsavedIndicator(page)).toBeVisible()

      const saveResponse = page.waitForResponse(r =>
        r.url().includes('/api/spaces/') && r.request().method() === 'PUT' && r.status() === 200)
      await page.keyboard.press('Control+s')
      await saveResponse
    } finally {
      await deletePost(slug)
    }
  })
})

test.describe('Gutter diff', () => {
  test('no markers on initial load', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await expect(page.locator('.cm-diff-gutter')).toBeVisible()
    await expect(page.locator('.cm-diff-added')).toHaveCount(0)
    await expect(page.locator('.cm-diff-modified')).toHaveCount(0)
  })

  test('typing shows added markers in the gutter', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('End')
    await page.keyboard.press('Enter')
    await editor.pressSequentially('new line of text', { delay: 10 })

    await expect(page.locator('.cm-diff-added').first()).toBeVisible({ timeout: 5_000 })
  })

  test('modifying a line shows a modified marker', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('Home')
    await page.keyboard.press('Shift+End')
    await page.keyboard.type('replaced line')

    await expect(page.locator('.cm-diff-modified').first()).toBeVisible({ timeout: 5_000 })
  })

  test('markers clear after save', async ({ page }) => {
    const slug = 'gutter-clear-e2e'
    await seedPost(slug, 'Gutter Clear E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('End')
      await page.keyboard.press('Enter')
      await editor.pressSequentially('temp line', { delay: 10 })
      await expect(page.locator('.cm-diff-added').first()).toBeVisible({ timeout: 5_000 })

      await page.keyboard.press('Control+s')
      await expect(savedIndicator(page)).toBeVisible({ timeout: 15_000 })

      await expect(page.locator('.cm-diff-added')).toHaveCount(0, { timeout: 5_000 })
      await expect(page.locator('.cm-diff-modified')).toHaveCount(0)
    } finally {
      await deletePost(slug)
    }
  })
})

test.describe('Tag chips', () => {
  // The blog post head (ManuscriptHead) renders tags as chips with an inline
  // add-chip input. hello-world ships with tags ["intro", "sakka"]; the
  // read-only chip tests reuse it. The persistence test seeds a throwaway post
  // so it doesn't mutate the scaffold.
  test('shows existing tags as chips', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)
    await expect(page.getByTestId('head-chip-intro')).toBeVisible()
    await expect(page.getByTestId('head-chip-sakka')).toBeVisible()
  })

  test('Enter adds a new tag chip (not yet saved)', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('head-chip-add').click()
    const input = page.getByTestId('head-chip-input')
    await input.fill('tmpchip')
    await input.press('Enter')

    // Appears in the head; we navigate away without saving so hello-world stays clean.
    await expect(page.getByTestId('head-chip-tmpchip')).toBeVisible()
  })

  test('remove button removes a tag chip (not yet saved)', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await expect(page.getByTestId('head-chip-intro')).toBeVisible()
    await page.getByTestId('head-chip-remove-intro').click()
    await expect(page.getByTestId('head-chip-intro')).toHaveCount(0)
    await expect(page.getByTestId('head-chip-sakka')).toBeVisible()
  })

  test('duplicate tag is not added', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('head-chip-add').click()
    const input = page.getByTestId('head-chip-input')
    await input.fill('intro')
    await input.press('Enter')

    await expect(page.getByTestId('head-chip-intro')).toHaveCount(1)
  })

  test('adding a tag persists after save', async ({ page }) => {
    const slug = 'tag-persist-e2e'
    await seedPost(slug, 'Tag Persist E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await page.getByTestId('head-chip-add').click()
      const input = page.getByTestId('head-chip-input')
      await input.fill('persisted')
      await input.press('Enter')
      await expect(page.getByTestId('head-chip-persisted')).toBeVisible()

      await page.getByTestId('tab-save-btn').click()
      await expect(savedIndicator(page)).toBeVisible({ timeout: 15_000 })

      const res = await apiFetch(`/spaces/example/general/posts/${slug}`)
      const post = await res.json()
      expect(post.tags).toContain('persisted')
    } finally {
      await deletePost(slug)
    }
  })
})

test.describe('Dirty tracking', () => {
  test('published post: Save disabled with no changes', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await expect(page.getByTestId('tab-save-btn')).toBeDisabled()
    await expect(unsavedIndicator(page)).toHaveCount(0)
  })

  test('published post: Save enables after editing, disables on revert', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)
    const save = page.getByTestId('tab-save-btn')

    await setTitle(page, 'Hello World Modified')
    await expect(save).toBeEnabled()
    await expect(unsavedIndicator(page)).toBeVisible()

    // Revert — dirty tracking should clear (do NOT save, so hello-world stays clean).
    await setTitle(page, 'Hello World')
    await expect(save).toBeDisabled()
    await expect(unsavedIndicator(page)).toHaveCount(0)
  })

  test('draft post: clean draft is not dirty; editing flips it dirty (Publish stays enabled)', async ({ page }) => {
    const slug = 'dirty-draft-e2e'
    await seedPost(slug, 'Dirty Draft E2E', { draft: true })
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      // A draft's "Save draft" stays enabled whenever the form is valid (a draft
      // is always re-persistable), so it is NOT the dirty signal — the status bar
      // is. A freshly-loaded draft is clean: no "Unsaved", and Publish is enabled.
      await expect(page.getByTestId('tab-save-btn')).toBeEnabled()
      await expect(page.getByTestId('tab-publish-btn')).toBeEnabled()
      await expect(unsavedIndicator(page)).toHaveCount(0)

      // Editing the title makes it dirty — the status bar flips to "Unsaved";
      // Save draft + Publish both remain enabled.
      await setTitle(page, 'Dirty Draft Edited')
      await expect(unsavedIndicator(page)).toBeVisible()
      await expect(page.getByTestId('tab-save-btn')).toBeEnabled()
      await expect(page.getByTestId('tab-publish-btn')).toBeEnabled()
    } finally {
      await deletePost(slug)
    }
  })

  test('body edits in CodeMirror enable Save', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)
    const save = page.getByTestId('tab-save-btn')
    await expect(save).toBeDisabled()

    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('Control+End')
    await editor.pressSequentially(' edit', { delay: 10 })

    await expect(save).toBeEnabled()
    await expect(unsavedIndicator(page)).toBeVisible()
  })
})

test.describe('Autosave draft', () => {
  test('editing then navigating away restores the draft on return', async ({ page }) => {
    const slug = 'autosave-restore-e2e'
    await seedPost(slug, 'Autosave Restore E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await setTitle(page, 'Draft Restore Title')
      await expect(unsavedIndicator(page)).toBeVisible()

      await page.waitForTimeout(2500)  // intentional: autosave debounce (blog = 2s)
      await page.goto('/_kanri/admin/posts')
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await expect(page.getByTestId('head-title')).toHaveText('Draft Restore Title', { timeout: 10_000 })
      await expect(unsavedIndicator(page)).toBeVisible()
    } finally {
      await deletePost(slug)
    }
  })

  test('draft is cleared after save', async ({ page }) => {
    const slug = 'autosave-clear-e2e'
    await seedPost(slug, 'Autosave Clear E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await setTitle(page, 'Draft Clear Test')
      await page.waitForTimeout(2500)  // intentional: autosave debounce (blog = 2s)

      await page.keyboard.press('Control+s')
      await expect(savedIndicator(page)).toBeVisible({ timeout: 15_000 })
      await page.waitForTimeout(500)  // intentional: localStorage draft-clear is async

      await page.goto('/_kanri/admin/posts')
      await openEditor(page, slug)
      await expectEditorLoaded(page)
      await expect(page.getByTestId('head-title')).toHaveText('Draft Clear Test', { timeout: 10_000 })
      await expect(unsavedIndicator(page)).toHaveCount(0)
    } finally {
      await deletePost(slug)
    }
  })
})

test.describe('New-post modal SearchSelect', () => {
  // The SearchSelect drives the new-post modal's space/category pickers. These
  // open the modal but never confirm, so they create no posts.
  async function openModal(page: Page) {
    await page.goto('/_kanri/s/example/write')
    await page.getByTestId('kanri-write-new').click()
    await expect(page.getByRole('heading', { name: 'New Post' })).toBeVisible({ timeout: 5_000 })
  }

  test('opens dropdown and shows options', async ({ page }) => {
    await openModal(page)
    // The space trigger button shows the pre-selected "Example"; open it.
    await page.getByRole('button', { name: 'Example' }).click()
    const searchInput = page.getByPlaceholder('Search...')
    await expect(searchInput).toBeVisible({ timeout: 3_000 })
    await expect(page.locator('.max-h-48 > div').first()).toBeVisible()
  })

  test('filters options by typing (No results)', async ({ page }) => {
    await openModal(page)
    await page.getByRole('button', { name: 'Example' }).click()
    await page.getByPlaceholder('Search...').fill('zzz_nonexistent')
    await expect(page.getByText('No results')).toBeVisible()
  })

  test('category select opens once a space is scoped', async ({ page }) => {
    await openModal(page)
    await page.getByRole('button', { name: /Select category/ }).click()
    await expect(page.getByPlaceholder('Search...')).toBeVisible({ timeout: 3_000 })
  })

  test('Escape closes the dropdown without selecting', async ({ page }) => {
    await openModal(page)
    await page.getByRole('button', { name: 'Example' }).click()
    const searchInput = page.getByPlaceholder('Search...')
    await expect(searchInput).toBeVisible({ timeout: 3_000 })
    await searchInput.press('Escape')
    await expect(searchInput).toHaveCount(0)
  })
})

test.describe('Drag-and-drop media', () => {
  test('drop overlay appears on file drag', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    const editorContainer = page.locator('.cm-editor').locator('..')
    const box = await editorContainer.boundingBox()
    await page.evaluate(({ x, y }) => {
      const dt = new DataTransfer()
      dt.items.add(new File([''], 'test.png', { type: 'image/png' }))
      const target = document.elementFromPoint(x, y)!
      let el: Element | null = target
      while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
      if (!el) el = target
      el.dispatchEvent(new DragEvent('dragenter', { bubbles: true, dataTransfer: dt }))
    }, { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 })

    await expect(page.getByText('Drop to upload & insert')).toBeVisible({ timeout: 3_000 })

    await page.evaluate(({ x, y }) => {
      const target = document.elementFromPoint(x, y)!
      let el: Element | null = target
      while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
      if (!el) el = target
      el.dispatchEvent(new DragEvent('dragleave', { bubbles: true }))
    }, { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 })

    await expect(page.getByText('Drop to upload & insert')).not.toBeVisible()
  })

  test('dropping an image uploads and inserts a #media snippet', async ({ page }) => {
    // Uses a fresh post so the inserted snippet doesn't dirty hello-world.
    const slug = 'dnd-upload-e2e'
    await seedPost(slug, 'DnD Upload E2E')
    const filename = `e2e-drop-test-${Date.now()}.png`
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const pngBase64 = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
      const editorContainer = page.locator('.cm-editor').locator('..')
      const box = await editorContainer.boundingBox()

      await page.evaluate(
        async ({ pngBase64, filename, x, y }) => {
          const binary = atob(pngBase64)
          const bytes = new Uint8Array(binary.length)
          for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i)
          const file = new File([bytes], filename, { type: 'image/png' })
          const dt = new DataTransfer()
          dt.items.add(file)
          const target = document.elementFromPoint(x, y)!
          let el: Element | null = target
          while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
          if (!el) el = target
          el.dispatchEvent(new DragEvent('dragenter', { bubbles: true, dataTransfer: dt }))
          el.dispatchEvent(new DragEvent('dragover', { bubbles: true, dataTransfer: dt }))
          el.dispatchEvent(new DragEvent('drop', { bubbles: true, dataTransfer: dt }))
        },
        { pngBase64, filename, x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 },
      )

      const cmContent = page.locator('.cm-content')
      await expect(cmContent).toContainText(`#media("/media/example/${filename}")`, { timeout: 10_000 })
    } finally {
      await apiFetch(`/media/example/${filename}`, { method: 'DELETE' }).catch(() => {})
      await deletePost(slug)
    }
  })
})

test.describe('Snippet toolbar', () => {
  test('GET /api/snippets returns built-in snippets', async () => {
    // The endpoint is public; no auth header needed.
    const res = await fetch(`${apiBase()}/snippets`)
    expect(res.ok).toBe(true)
    const snippets = await res.json()
    expect(Array.isArray(snippets)).toBe(true)
    expect(snippets.length).toBeGreaterThanOrEqual(3)

    const labels = snippets.map((s: { label: string }) => s.label)
    expect(labels).toContain('Table')
    expect(labels).toContain('Accordion')
    expect(labels).toContain('Spoiler')
  })

  test('toolbar renders format + structure + insert buttons', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await expect(page.getByTestId('toolbar-btn-bold')).toBeVisible()
    await expect(page.getByTestId('toolbar-btn-italic')).toBeVisible()
    await expect(page.getByTestId('toolbar-btn-h1')).toBeVisible()
    await expect(page.getByTestId('toolbar-btn-media')).toBeVisible()
    await expect(page.getByTestId('toolbar-btn-accordion')).toBeVisible()
  })

  test('clicking a toolbar button inserts its snippet', async ({ page }) => {
    // Uses a fresh post so the inserted snippet doesn't dirty hello-world.
    const slug = 'toolbar-insert-e2e'
    await seedPost(slug, 'Toolbar Insert E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('Control+End')
      await page.getByTestId('toolbar-btn-media').click()

      await expect(editor).toContainText('#media(', { timeout: 5_000 })
    } finally {
      await deletePost(slug)
    }
  })
})

test.describe('Editor chrome', () => {
  test('top bar shows path crumbs + Save; left rail has back/preview/outline', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await expect(page.getByTestId('top-bar-crumb-space')).toHaveText('example')
    await expect(page.getByTestId('top-bar-crumb-slug')).toHaveText(HELLO)
    await expect(page.getByTestId('left-rail-back')).toBeVisible()
    await expect(page.getByTestId('left-rail-preview')).toBeVisible()
    await expect(page.getByTestId('left-rail-rail')).toBeVisible()
    await expect(page.getByTestId('tab-save-btn')).toBeVisible()
  })

  test('settings tab exposes publishing / identity / danger sections', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('tab-settings').click()
    await expect(page.getByTestId('settings-nav-publishing')).toBeVisible()
    await expect(page.getByTestId('settings-nav-identity')).toBeVisible()
    await expect(page.getByTestId('settings-nav-danger')).toBeVisible()
  })

  test('status bar shows cursor position and language', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    const statusBar = page.locator(STATUS_BAR)
    await expect(statusBar).toBeVisible({ timeout: 5_000 })
    await expect(statusBar.getByText(/Ln \d+, Col \d+/)).toBeVisible()
    await expect(statusBar.getByText('Typst')).toBeVisible()
  })

  test('outline rail toggles from the left rail', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    // Toggle the outline rail on; the OutlinePanel surfaces the post's headings.
    await page.getByTestId('left-rail-rail').click()
    await expect(page.getByText('What is Sakka?').first()).toBeVisible({ timeout: 5_000 })

    await page.getByTestId('left-rail-rail').click()
  })

  test('preview focus mode hides the editor', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-preview').click()
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })
    await page.getByRole('button', { name: 'Focus preview', exact: true }).click()

    // Editor hidden in focus:preview; the focus tab bar's Editor tab brings it back.
    await expect(page.locator('.cm-editor')).not.toBeVisible()
    await page.getByRole('button', { name: 'Editor', exact: true }).click()
    await expect(page.locator('.cm-editor')).toBeVisible()
  })

  test('split preview has a drag handle', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-preview').click()
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })

    const handle = page.locator('.cursor-col-resize')
    await expect(handle).toBeVisible()
    await expect(handle.locator('.i-carbon-draggable')).toBeVisible()
  })

  test('split lock hides the drag handle', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-preview').click()
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.i-carbon-draggable')).toBeVisible()

    await page.getByRole('button', { name: 'Lock split ratio', exact: true }).click()
    await expect(page.locator('.i-carbon-draggable')).not.toBeVisible()
    await expect(page.getByRole('button', { name: 'Unlock split ratio', exact: true })).toBeVisible()

    await page.getByRole('button', { name: 'Unlock split ratio', exact: true }).click()
    await expect(page.locator('.i-carbon-draggable')).toBeVisible()
  })
})

test.describe('Quick settings popover', () => {
  test('opens from the left rail prefs button showing the six controls', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-prefs').click()
    const popover = page.getByTestId('quick-settings-popover')
    await expect(popover).toBeVisible({ timeout: 5_000 })

    await expect(popover.getByText('Preview layout')).toBeVisible()
    await expect(popover.getByText('Split ratio')).toBeVisible()
    // The font-size control's row label is "Font size" ("Editor font size" is
    // only the settings-search catalog label, not the rendered row).
    await expect(popover.getByText('Font size')).toBeVisible()
    await expect(popover.getByText('Word wrap')).toBeVisible()
    await expect(popover.getByText('Vim mode')).toBeVisible()
    await expect(popover.getByText('Autosave')).toBeVisible()
  })

  test('word-wrap toggle in the popover persists to the API', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-prefs').click()
    const popover = page.getByTestId('quick-settings-popover')
    await expect(popover).toBeVisible({ timeout: 5_000 })

    const wordWrapRow = popover.locator('.flex.items-center.justify-between', { hasText: 'Word wrap' })
    await wordWrapRow.getByRole('switch').click()
    await page.waitForTimeout(1000)  // intentional: debounced preference save

    const res = await apiFetch('/settings/user')
    const data = await res.json() as { values: Record<string, string> }
    expect(data.values['word-wrap']).toBe('1')

    // Reset the preference.
    await apiFetch('/settings/user', {
      method: 'PATCH',
      body: JSON.stringify({ 'word-wrap': '0' }),
    }).catch(() => {})
  })

  test('"All editor settings" link navigates to /settings/editor with the Editor section visible', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-prefs').click()
    const popover = page.getByTestId('quick-settings-popover')
    await expect(popover).toBeVisible({ timeout: 5_000 })

    await popover.getByRole('link', { name: 'All editor settings' }).click()
    await expect(page).toHaveURL(/\/settings\/editor$/)

    // Lands on the shared settings shell (defaults to the Layout section);
    // switch to Editor and confirm its real content renders, not just the
    // rail item.
    await page.getByTestId('shell-rail-item-editor').click()
    await expect(page.getByText('Word wrap')).toBeVisible()
  })
})

test.describe('Editor metadata display', () => {
  test('post head shows the creation dateline', async ({ page }) => {
    await openEditor(page, HELLO)
    await expectEditorLoaded(page)

    // ManuscriptHead renders a dateline (date · word count · status).
    await expect(page.getByTestId('head-dateline')).toBeVisible()
    await expect(page.getByTestId('head-dateline')).toContainText('WORDS')
  })

  test('status bar shows a relative save time after saving', async ({ page }) => {
    const slug = 'meta-savetime-e2e'
    await seedPost(slug, 'Meta SaveTime E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await setTitle(page, 'Save Time Test Modified')
      await page.keyboard.press('Control+s')
      await expect(page.locator(STATUS_BAR).getByText(/Saved just now/)).toBeVisible({ timeout: 10_000 })
    } finally {
      await deletePost(slug)
    }
  })
})
