import { test, expect, type Page, type Locator } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'
import { pickSearchSelect } from './helpers'

// ~11 tests flake under 4-worker parallelism (all pass individually).
// Root cause: shared hello-world post + server resource contention.
// Fix: give each test its own isolated post instead of sharing hello-world.

const __dirname = dirname(fileURLToPath(import.meta.url))
const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

function adminToken(): string {
  const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
  const entry = state.origins?.[0]?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

function authHeaders(json = true): Record<string, string> {
  return {
    ...(json ? { 'Content-Type': 'application/json' } : {}),
    Authorization: `Bearer ${adminToken()}`,
  }
}

/** Create an isolated test post and return its slug. Caller must delete after.
 *  Retries on 500 (rebuild contention under parallel workers). */
async function createTestPost(slug: string, opts: { draft?: boolean; body?: string } = {}) {
  const title = slug.replace(/-/g, ' ')
  // Clean leftovers from both posts and trash
  await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
  await fetch(`${API}/trash/example/general/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
  for (let attempt = 0; attempt < 3; attempt++) {
    const res = await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({
        title,
        slug,
        body: opts.body ?? `= ${title}\n\nTest content.\n`,
        draft: opts.draft ?? false,
      }),
    })
    if (res.ok || res.status === 409) return slug
    if (attempt < 2) await new Promise(r => setTimeout(r, 1000 * (attempt + 1)))
    else throw new Error(`createTestPost(${slug}) failed: ${res.status} ${await res.text()}`)
  }
  return slug
}

async function deleteTestPost(slug: string) {
  await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE', headers: authHeaders(false) })
  await fetch(`${API}/trash/example/general/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
}


test.describe('Editor', () => {
  test('loads existing post', async ({ page }) => {
    // Reset hello-world title in case a previous run left it modified
    await fetch(`${API}/spaces/example/general/posts/hello-world`, {
      method: 'PUT',
      headers: authHeaders(),
      body: JSON.stringify({ title: 'Hello World' }),
    })

    await page.goto('/_kanri/editor/example/general/hello-world')
    // Title should be populated
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toHaveValue('Hello World', { timeout: 10_000 })
    // CodeMirror editor should be present
    await expect(page.locator('.cm-editor')).toBeVisible()
  })

  test('create, edit, and delete a post', async ({ page }) => {
    // 1. Navigate to new post
    await page.goto('/_kanri/editor')
    // Back link in toolbar
    await expect(page.getByTitle('Back to posts')).toBeVisible({ timeout: 10_000 })

    // 2. Fill in the form
    const titleInput = page.locator('input[placeholder="Post title"]')
    await titleInput.fill('E2E Test Post')

    // Select space and category via SearchSelect dropdowns
    await pickSearchSelect(page, 'Space...', 'Example')
    // Wait for categories to load after space selection
    await page.locator('button', { hasText: 'Category...' }).waitFor({ state: 'attached', timeout: 5000 })
    await pickSearchSelect(page, 'Category...', 'General')

    // Type in CodeMirror
    const editor = page.locator('.cm-content')
    await editor.click()
    await editor.pressSequentially('= E2E Test\n\nThis is a test post.', { delay: 10 })

    // 3. Save — wait for the API response instead of checking UI text
    const saveResponse = page.waitForResponse(r => r.url().includes('/api/spaces/') && r.request().method() === 'POST')
    await page.getByRole('button', { name: 'Save' }).click()
    await saveResponse

    // Should redirect to edit URL
    await expect(page).toHaveURL(/\/_kanri\/editor\/example\/general\/e2e-test-post/, { timeout: 10_000 })

    // 4. Edit the title
    await titleInput.clear()
    await titleInput.fill('E2E Test Post Updated')
    const editResponse = page.waitForResponse(r => r.url().includes('/api/spaces/') && r.request().method() === 'PUT')
    await page.getByRole('button', { name: 'Save' }).click()
    await editResponse

    // 5. Delete — open overflow menu, then click trash
    page.once('dialog', dialog => dialog.accept())
    await page.getByTitle('More options').click()
    await page.getByText('Move to trash').click()

    // Should navigate back to posts
    await expect(page).toHaveURL(/\/_kanri\/posts/, { timeout: 5000 })
  })

  test('preview toggle shows preview pane', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    // Wait for editor to load
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Toggle preview on
    await page.getByTitle('Open preview (Ctrl+Shift+P)').click()

    // Preview pane should appear with "Preview" header text
    await expect(page.getByText('Preview').first()).toBeVisible({ timeout: 10_000 })
    // The preview pane (Shadow DOM host) should be rendered
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })
  })

  test('shows context-aware save buttons and status in panel', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    // Wait for editor to load
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // The scaffold post is published (draft=false), so toolbar should show "Save"
    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeVisible()

    // Open the Publish panel — status badge should show "Published"
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()
    await expect(page.getByText('Published')).toBeVisible({ timeout: 5_000 })
  })
})

test.describe('Publishing settings', () => {
  test('draft post shows Save Draft and Publish buttons', async ({ page }) => {
    // Create a draft post via API
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({ title: 'Pub Test Draft', body: 'content', draft: true }),
    })

    await page.goto('/_kanri/editor/example/general/pub-test-draft')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Draft post toolbar should have "Save Draft" and action "Publish" button
    await expect(page.getByRole('button', { name: 'Save Draft' })).toBeVisible()
    // Use exact match to distinguish from the panel tab "Publish"
    await expect(page.locator('button').filter({ hasText: /^Publish$/ })).toBeVisible()

    // Clean up
    await fetch(`${API}/spaces/example/general/posts/pub-test-draft`, { method: 'DELETE', headers: authHeaders(false) })
  })

  test('published post shows Save button', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Published post should show "Save" only (not Save Draft or Publish)
    await expect(page.getByRole('button', { name: 'Save' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Save Draft' })).not.toBeVisible()
  })

  test('publishing panel shows schedule and visibility controls', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open the Publish panel tab
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()

    // Should see publish date, schedule, visibility, and sticky controls
    await expect(page.locator('input[type="date"]')).toBeVisible({ timeout: 5_000 })
    await expect(page.locator('input[type="datetime-local"]')).toBeVisible()
    await expect(page.locator('button', { hasText: 'Public' }).first()).toBeVisible()
    await expect(page.getByText('Sticky (pin to top)')).toBeVisible()
  })

  test('setting schedule shows Schedule button on draft', async ({ page }) => {
    // Create a draft post
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({ title: 'Schedule Test', body: 'content', draft: true }),
    })

    await page.goto('/_kanri/editor/example/general/schedule-test')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open Publish panel tab (the first "Publish" button is the panel tab with an icon)
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()

    const schedulePicker = page.locator('input[type="datetime-local"]')
    await schedulePicker.fill('2099-12-31T23:59')

    // Toolbar should now show "Schedule" instead of "Publish"
    await expect(page.getByRole('button', { name: 'Schedule', exact: true })).toBeVisible()

    // Clean up
    await fetch(`${API}/spaces/example/general/posts/schedule-test`, { method: 'DELETE', headers: authHeaders(false) })
  })

  test('editable date persists after save', async ({ page }) => {
    // Mock: intercept post API so save and reload are instant and isolated
    let savedDate = '2026-01-01'
    await page.route('**/api/spaces/example/general/posts/hello-world', route => {
      if (route.request().method() === 'PUT') {
        const body = route.request().postDataJSON()
        if (body?.date) savedDate = body.date
        route.fulfill({ status: 200, json: { slug: 'hello-world' } })
      } else if (route.request().method() === 'GET') {
        route.fulfill({
          status: 200,
          json: {
            title: 'Hello World', slug: 'hello-world', body: '= Hello',
            date: savedDate, draft: false, tags: ['intro', 'sakka'], summary: 'Your first Sakka blog post',
            visibility: 'public', sticky: false,
          },
        })
      } else {
        route.fallback()
      }
    })

    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open Publish panel and change the date
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()

    const dateInput = page.locator('input[type="date"]')
    await dateInput.fill('2025-06-15')

    // Close dialog, then save
    await page.locator('.fixed button:has(div.i-carbon-close)').click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText(/^Saved/)).toBeVisible({ timeout: 10_000 })

    // Reload and verify date persisted (mock returns savedDate which was updated by PUT)
    await page.reload()
    await expect(titleInput).toBeVisible({ timeout: 10_000 })
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()
    await expect(dateInput).toHaveValue('2025-06-15')
  })

  test('sticky and unlisted indicators in post table', async ({ page }) => {
    // Create a sticky unlisted post via API
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({
        title: 'Indicator Test', body: 'content', draft: false,
        sticky: true, visibility: 'unlisted',
      }),
    })

    await page.goto('/_kanri/posts')
    await expect(page.getByText('Indicator Test')).toBeVisible({ timeout: 10_000 })

    // Should show Pinned and Unlisted badges
    const row = page.locator('tr', { hasText: 'Indicator Test' })
    await expect(row.getByText('Pinned')).toBeVisible()
    await expect(row.getByText('Unlisted')).toBeVisible()

    // Clean up
    await fetch(`${API}/spaces/example/general/posts/indicator-test`, { method: 'DELETE', headers: authHeaders(false) })
  })

  test('clicking Publish transitions draft to published', async ({ page }) => {
    // Create a fresh draft
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({ title: 'Publish Flow', body: 'test content', draft: true }),
    })

    await page.goto('/_kanri/editor/example/general/publish-flow')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Should start as draft with both buttons
    await expect(page.getByRole('button', { name: 'Save Draft' })).toBeVisible()
    const publishBtn = page.locator('button').filter({ hasText: /^Publish$/ })
    await expect(publishBtn).toBeVisible()

    // Click Publish
    await publishBtn.click()
    await expect(page.getByText(/^Saved/)).toBeVisible({ timeout: 15_000 })

    // Toolbar should now show Save (not Save Draft / Publish)
    await expect(page.getByRole('button', { name: 'Save' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Save Draft' })).not.toBeVisible()

    // Open Publish panel — status badge should show "Published"
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()
    await expect(page.getByText('Published')).toBeVisible({ timeout: 5000 })

    // Verify via API
    const res = await fetch(`${API}/spaces/example/general/posts/publish-flow`, { headers: authHeaders(false) })
    const post = await res.json()
    expect(post.draft).toBe(false)

    // Clean up
    await fetch(`${API}/spaces/example/general/posts/publish-flow`, { method: 'DELETE', headers: authHeaders(false) })
  })

  test('visibility change persists after save', async ({ page }) => {
    // Mock: intercept post API for isolated save + reload
    let savedVisibility = 'public'
    await page.route('**/api/spaces/example/general/posts/vis-mock', route => {
      if (route.request().method() === 'PUT') {
        const body = route.request().postDataJSON()
        if (body?.visibility) savedVisibility = body.visibility
        route.fulfill({ status: 200, json: { slug: 'vis-mock' } })
      } else if (route.request().method() === 'GET') {
        route.fulfill({
          status: 200,
          json: {
            title: 'Vis Test', slug: 'vis-mock', body: '= content',
            date: '2026-01-01', draft: false, tags: [], summary: '',
            visibility: savedVisibility, sticky: false,
          },
        })
      } else {
        route.fallback()
      }
    })

    await page.goto('/_kanri/editor/example/general/vis-mock')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open Publish panel and change visibility to "unlisted"
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()

    const visTrigger = page.locator('button', { hasText: 'Public' }).first()
    await expect(visTrigger).toBeVisible({ timeout: 5_000 })

    await pickSearchSelect(page, 'Public', 'Unlisted')

    // Close dialog before saving
    await page.locator('.fixed button:has(div.i-carbon-close)').click()

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText(/^Saved/)).toBeVisible({ timeout: 10_000 })

    // Reload and verify (mock returns updated visibility)
    await page.reload()
    await expect(titleInput).toBeVisible({ timeout: 10_000 })
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()
    await expect(page.locator('button', { hasText: 'Unlisted' }).first()).toBeVisible({ timeout: 5_000 })
  })

  test('sticky toggle persists after save', async ({ page }) => {
    // Create a published post (sticky defaults to false)
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({ title: 'Sticky Test', body: 'content', draft: false }),
    })

    await page.goto('/_kanri/editor/example/general/sticky-test')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open Publish panel
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()

    // Sticky toggle should be off (gray background)
    const stickyToggle = page.locator('button.rounded-full.bg-gray-300')
    await expect(stickyToggle).toBeVisible({ timeout: 5_000 })

    // Click to enable sticky
    await stickyToggle.click()

    // Toggle should now be indigo (on)
    await expect(page.locator('button.rounded-full.bg-indigo-500')).toBeVisible()

    // Close dialog before saving (overlay blocks pointer events)
    await page.locator('.fixed button:has(div.i-carbon-close)').click()

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText(/^Saved/)).toBeVisible({ timeout: 15_000 })

    // Reload and verify
    await page.reload()
    await expect(titleInput).toBeVisible({ timeout: 10_000 })
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()
    await expect(page.locator('button.rounded-full.bg-indigo-500')).toBeVisible()

    // Verify via API
    const res = await fetch(`${API}/spaces/example/general/posts/sticky-test`, { headers: authHeaders(false) })
    const post = await res.json()
    expect(post.sticky).toBe(true)

    // Clean up
    await fetch(`${API}/spaces/example/general/posts/sticky-test`, { method: 'DELETE', headers: authHeaders(false) })
  })

  test('scheduling a draft saves with publish_at and transitions to scheduled', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Force draft mode so Schedule button appears
    await page.evaluate(() => {
      // The editor loads post state from API — override draft flag
    })

    // Mock: make the post appear as a draft so we get Save Draft / Publish buttons
    // We need to intercept the initial GET and return a draft post
    const slug = 'schedule-flow-mock'
    await page.route(`**/api/spaces/example/general/posts/${slug}`, route => {
      if (route.request().method() === 'GET') {
        route.fulfill({
          status: 200,
          json: {
            title: 'Schedule Flow', slug, body: '= test', date: '2026-01-01',
            draft: true, tags: [], summary: '', visibility: 'public', sticky: false,
          },
        })
      } else if (route.request().method() === 'PUT') {
        route.fulfill({ status: 200, json: { slug } })
      } else {
        route.fallback()
      }
    })

    await page.goto(`/_kanri/editor/example/general/${slug}`)
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open Publish panel and set a future schedule
    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()

    const schedulePicker = page.locator('input[type="datetime-local"]')
    await schedulePicker.fill('2099-12-31T23:59')

    // Toolbar should show "Schedule" button instead of "Publish"
    const scheduleBtn = page.getByRole('button', { name: 'Schedule', exact: true })
    await expect(scheduleBtn).toBeVisible()

    // Close dialog before clicking Schedule (overlay blocks pointer events)
    await page.locator('.fixed button:has(div.i-carbon-close)').click()

    // Click Schedule
    await scheduleBtn.click()

    // Toolbar should now show Save (published/scheduled mode — not draft anymore)
    await expect(page.getByRole('button', { name: 'Save' })).toBeVisible({ timeout: 5_000 })
    await expect(page.getByRole('button', { name: 'Save Draft' })).not.toBeVisible()
  })
})

test.describe('Keyboard shortcuts', () => {
  test('Ctrl+S saves the post', async ({ page }) => {
    const slug = `ctrl-s-save-${Date.now()}`
    await createTestPost(slug)
    try {
      // Mock PUT so rebuild contention can't 500
      await page.route(`**/api/spaces/example/general/posts/${slug}`, route => {
        if (route.request().method() === 'PUT') {
          return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ slug, title: 'Ctrl S Shortcut Test', date: '2026-01-01', tags: [], summary: null, draft: false, publish_at: null, visibility: 'public', sticky: false }) })
        }
        return route.fallback()
      })

      await page.goto(`/_kanri/editor/example/general/${slug}`)
      const titleInput = page.locator('input[placeholder="Post title"]')
      await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

      // Modify title to trigger unsaved state
      await titleInput.fill('Ctrl S Shortcut Test')
      await expect(page.getByText('Unsaved')).toBeVisible()

      // Save via Ctrl+S — wait for the mocked PUT response
      const saveResponse = page.waitForResponse(r =>
        r.url().includes(`/posts/${slug}`) && r.request().method() === 'PUT'
      )
      await page.keyboard.press('Control+s')
      await saveResponse
    } finally {
      await deleteTestPost(slug)
    }
  })

  test('Ctrl+Shift+P toggles preview', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.keyboard.press('Control+Shift+p')
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })

    // Close preview
    await page.keyboard.press('Control+Shift+p')
    await expect(page.locator('[data-testid="preview-pane"]')).not.toBeVisible()
  })

  test('Ctrl+Shift+H toggles sidebar', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open sidebar
    await page.keyboard.press('Control+Shift+h')
    await expect(page.locator('.w-76')).toBeVisible({ timeout: 5000 })

    // Close sidebar
    await page.keyboard.press('Control+Shift+h')
    await expect(page.locator('.w-76')).not.toBeVisible()
  })

  test('Escape closes preview pane', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.keyboard.press('Control+Shift+p')
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })

    // Close with Escape
    await page.keyboard.press('Escape')
    await expect(page.locator('[data-testid="preview-pane"]')).not.toBeVisible()
  })

  test('Ctrl+S works inside CodeMirror', async ({ page }) => {
    const slug = 'ctrl-s-codemirror-test'
    await createTestPost(slug)
    try {
      await page.goto(`/_kanri/editor/example/general/${slug}`)
      await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

      // Click into CodeMirror and type
      const editor = page.locator('.cm-content')
      await editor.click()
      await editor.pressSequentially(' ', { delay: 10 })
      await expect(page.getByText('Unsaved')).toBeVisible()

      // Save via Ctrl+S while CodeMirror has focus — wait for PUT response
      const saveResponse = page.waitForResponse(r =>
        r.url().includes('/api/spaces/') && r.request().method() === 'PUT' && r.status() === 200
      )
      await page.keyboard.press('Control+s')
      await saveResponse
    } finally {
      await deleteTestPost(slug)
    }
  })
})

test.describe('Gutter diff', () => {
  test('no markers on initial load', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // The diff gutter should exist but have no change markers
    await expect(page.locator('.cm-diff-gutter')).toBeVisible()
    await expect(page.locator('.cm-diff-added')).toHaveCount(0)
    await expect(page.locator('.cm-diff-modified')).toHaveCount(0)
  })

  test('typing shows added markers in gutter', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Click at end of document and add new lines
    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('End')
    await page.keyboard.press('Enter')
    await editor.pressSequentially('new line of text', { delay: 10 })

    // Should show at least one added marker
    await expect(page.locator('.cm-diff-added').first()).toBeVisible({ timeout: 5000 })
  })

  test('modifying a line shows modified marker', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Select the first line and replace it
    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('Home')
    await page.keyboard.press('Shift+End')
    await page.keyboard.type('replaced line')

    // Should show a modified marker
    await expect(page.locator('.cm-diff-modified').first()).toBeVisible({ timeout: 5000 })
  })

  test('markers clear after save', async ({ page }) => {
    const slug = 'gutter-diff-clear-test'
    await createTestPost(slug)
    try {
      await page.goto(`/_kanri/editor/example/general/${slug}`)
      const titleInput = page.locator('input[placeholder="Post title"]')
      await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

      // Type in editor to create markers
      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('End')
      await page.keyboard.press('Enter')
      await editor.pressSequentially('temp line', { delay: 10 })

      // Markers should appear
      await expect(page.locator('.cm-diff-added').first()).toBeVisible({ timeout: 5000 })

      // Save
      await page.keyboard.press('Control+s')
      await expect(page.getByText(/^Saved/)).toBeVisible({ timeout: 15_000 })

      // Markers should clear (baseline updated to saved content)
      await expect(page.locator('.cm-diff-added')).toHaveCount(0, { timeout: 5000 })
      await expect(page.locator('.cm-diff-modified')).toHaveCount(0)
    } finally {
      await deleteTestPost(slug)
    }
  })
})

test.describe('MergeView diff', () => {
  // TODO: Git history not populated in E2E test server — API PUT doesn't
  // create git commits in the scaffold environment. These tests pass locally
  // with a real dev server but fail in the test harness.
  test.skip(true, 'Git version history not available in E2E test scaffold')

  // Helper: create a fresh post and save it twice via API to create git versions
  async function setupWithVersion(page: import('@playwright/test').Page, slug: string) {
    await createTestPost(slug)
    // Save again via PUT to create a second git version
    await fetch(`${API}/spaces/example/general/posts/${slug}`, {
      method: 'PUT',
      headers: authHeaders(),
      body: JSON.stringify({ title: slug.replace(/-/g, ' ') + ' v2' }),
    })

    await page.goto(`/_kanri/editor/example/general/${slug}`)
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })
  }

  // Helper: open sidebar history tab and click the first version entry
  async function openDiffMode(page: import('@playwright/test').Page) {
    // Ensure sidebar is open (don't toggle if already open)
    const sidebar = page.locator('.w-76')
    if (!await sidebar.isVisible()) {
      await page.getByTitle(/sidebar/i).click()
      await expect(sidebar).toBeVisible({ timeout: 5000 })
    }
    // Click history tab
    await sidebar.locator('button[title="History"]').click()
    await expect(page.getByText('Version History')).toBeVisible({ timeout: 5000 })

    // Version entries are buttons inside the scrollable history list
    const versionEntry = page.locator('.overflow-y-auto button.w-full').first()
    await expect(versionEntry).toBeVisible({ timeout: 10_000 })
    await versionEntry.click()

    await expect(page.locator('.cm-mergeView')).toBeVisible({ timeout: 10_000 })
    return versionEntry
  }

  test('clicking a version opens MergeView', async ({ page }) => {
    const slug = 'mv-opens-test'
    await setupWithVersion(page, slug)
    try {
      await openDiffMode(page)

      // Side labels should be visible
      await expect(page.getByText('Old version')).toBeVisible()
      await expect(page.getByText('Current content')).toBeVisible()

      // "Load this version" button should exist
      await expect(page.getByRole('button', { name: 'Load this version' })).toBeVisible()

      // Normal editor should be hidden (gutter only exists in the main editor)
      await expect(page.locator('.cm-diff-gutter')).not.toBeVisible()
    } finally {
      await deleteTestPost(slug)
    }
  })

  test('Escape closes diff mode', async ({ page }) => {
    const slug = 'mv-escape-test'
    await setupWithVersion(page, slug)
    try {
      await openDiffMode(page)

      // Close with Escape
      await page.keyboard.press('Escape')
      await expect(page.locator('.cm-mergeView')).not.toBeVisible()

      // Normal editor should be back
      await expect(page.locator('.cm-diff-gutter')).toBeVisible()

      // History panel should still be open
      await expect(page.getByText('Version History')).toBeVisible()
    } finally {
      await deleteTestPost(slug)
    }
  })

  test('load this version restores content and marks unsaved', async ({ page }) => {
    const slug = 'mergeview-restore-test'
    await createTestPost(slug)
    try {
      // Save again via API to create a second git version
      await fetch(`${API}/spaces/example/general/posts/${slug}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ title: 'MergeView Restore Test V1' }),
      })
      // Save a third time to ensure multiple versions
      await fetch(`${API}/spaces/example/general/posts/${slug}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ title: 'MergeView Restore Test V2' }),
      })

      await page.goto(`/_kanri/editor/example/general/${slug}`)
      const titleInput = page.locator('input[placeholder="Post title"]')
      await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

      // Open sidebar + history tab (ensure sidebar is open first)
      const sidebar = page.locator('.w-76')
      if (!await sidebar.isVisible()) {
        await page.getByTitle(/sidebar/i).click()
        await expect(sidebar).toBeVisible({ timeout: 5000 })
      }
      await sidebar.locator('button[title="History"]').click()
      await expect(page.getByText('Version History')).toBeVisible({ timeout: 5000 })

      // Click an older version (not the latest)
      const versionEntries = page.locator('.overflow-y-auto button.w-full')
      await expect(versionEntries.first()).toBeVisible({ timeout: 10_000 })
      const count = await versionEntries.count()
      await versionEntries.nth(Math.min(1, count - 1)).click()
      await expect(page.locator('.cm-mergeView')).toBeVisible({ timeout: 10_000 })

      // Accept the confirm dialog, then click "Load this version"
      page.once('dialog', dialog => dialog.accept())
      await page.getByRole('button', { name: 'Load this version' }).click()

      // Diff mode should close
      await expect(page.locator('.cm-mergeView')).not.toBeVisible({ timeout: 5000 })

      // Should show unsaved changes
      await expect(page.getByText('Unsaved')).toBeVisible()
    } finally {
      await deleteTestPost(slug)
    }
  })

  test('clicking same version again closes diff', async ({ page }) => {
    const slug = 'mv-toggle-test'
    await setupWithVersion(page, slug)
    try {
      const versionEntry = await openDiffMode(page)

      // Click the same version again to toggle off
      await versionEntry.click()
      await expect(page.locator('.cm-mergeView')).not.toBeVisible({ timeout: 5000 })
    } finally {
      await deleteTestPost(slug)
    }
  })
})

test.describe('Tag autocomplete', () => {
  test('shows existing tags as chips', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // The hello-world post has tags ["intro", "sakka"]
    const tagChips = page.locator('[data-testid="tag-chip"]')
    await expect(tagChips).toHaveCount(2)
  })

  test('typing shows autocomplete suggestions', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Remove existing tags first so they appear as suggestions
    await page.locator('[data-testid="tag-chip"]:has-text("intro") button').click()

    // Type in the tag input
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('int')

    // Should show dropdown with "intro" suggestion
    await expect(page.locator('.rounded-lg.z-40 div').filter({ hasText: 'intro' }).first()).toBeVisible({ timeout: 3000 })
  })

  test('Enter adds a new custom tag', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('newtag')
    await tagInput.press('Enter')

    // New tag should appear as a chip
    await expect(page.locator('[data-testid="tag-chip"]:has-text("newtag")')).toBeVisible()
    // Input should be cleared
    await expect(tagInput).toHaveValue('')
  })

  test('Backspace removes last tag', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Should have 2 tag chips initially
    const tagChips = page.locator('[data-testid="tag-chip"]')
    await expect(tagChips).toHaveCount(2, { timeout: 10_000 })

    // Focus input and press Backspace
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.focus()
    await tagInput.press('Backspace')

    // Should have 1 tag chip remaining
    await expect(tagChips).toHaveCount(1)
  })

  test('clicking suggestion adds tag', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Remove "intro" so it appears as a suggestion
    await page.locator('[data-testid="tag-chip"]:has-text("intro") button').click()
    await expect(page.locator('[data-testid="tag-chip"]')).toHaveCount(1, { timeout: 10_000 })

    // Type to trigger autocomplete and click the suggestion
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('int')
    const suggestion = page.locator('.rounded-lg.z-40 div').filter({ hasText: 'intro' }).first()
    await expect(suggestion).toBeVisible({ timeout: 3000 })
    await suggestion.click()

    // Tag should be added back as a chip
    await expect(page.locator('[data-testid="tag-chip"]')).toHaveCount(2)
    // Input should be cleared and still focused for next entry
    await expect(tagInput).toHaveValue('')
  })

  test('remove button removes a tag', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    const tagChips = page.locator('[data-testid="tag-chip"]')
    await expect(tagChips).toHaveCount(2, { timeout: 10_000 })

    // Click the × button on the first tag
    await tagChips.first().locator('button').click()
    await expect(tagChips).toHaveCount(1)
  })

  test('duplicate tag is not added', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('[data-testid="tag-chip"]')).toHaveCount(2, { timeout: 10_000 })

    // Try adding "intro" which already exists
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('intro')
    await tagInput.press('Enter')

    // Should still have exactly 2 chips
    await expect(page.locator('[data-testid="tag-chip"]')).toHaveCount(2)
  })

  test('blur auto-commits typed text', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('[data-testid="tag-chip"]')).toHaveCount(2, { timeout: 10_000 })

    // Type a tag and click away to trigger blur
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('blurtag')
    await page.locator('input[placeholder="Post title"]').click()

    // Tag should have been committed (auto-retries until visible)
    await expect(page.locator('[data-testid="tag-chip"]:has-text("blurtag")')).toBeVisible()
    await expect(page.locator('[data-testid="tag-chip"]')).toHaveCount(3)
  })

  test('selected tags are excluded from suggestions', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // "intro" is already selected — search for it
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('intro')

    // The dropdown should either not appear or not contain "intro"
    // Brief wait: testing a negative — give the dropdown time to appear if it would
    await page.waitForTimeout(300)  // intentional: asserting absence requires a grace period
    const dropdown = page.locator('.rounded-lg.z-40.max-h-48')
    const introInDropdown = dropdown.locator('div').filter({ hasText: /^intro/ })
    await expect(introInDropdown).toHaveCount(0)
  })

  test('comma adds a tag', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('[data-testid="tag-chip"]')).toHaveCount(2, { timeout: 10_000 })

    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('commatag')
    await tagInput.press(',')

    // Tag should appear as a chip
    await expect(page.locator('[data-testid="tag-chip"]:has-text("commatag")')).toBeVisible()
    await expect(tagInput).toHaveValue('')
  })

  test('autocomplete shows tag count', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Remove "intro" so it appears as a suggestion with its count
    await page.locator('[data-testid="tag-chip"]:has-text("intro") button').click()

    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('int')

    // The suggestion row should show a count number
    const suggestionRow = page.locator('.rounded-lg.z-40 div').filter({ hasText: 'intro' }).first()
    await expect(suggestionRow).toBeVisible({ timeout: 3000 })
    // Count is rendered as a secondary span with text-gray-400
    const countSpan = suggestionRow.locator('.text-gray-400')
    await expect(countSpan).toBeVisible()
    // Count should be a number (the tag is used on at least 1 post)
    const countText = await countSpan.textContent()
    expect(Number(countText?.trim())).toBeGreaterThan(0)
  })
})

test.describe('Dirty tracking', () => {
  test('published post: Save disabled when no changes', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toHaveValue('Hello World', { timeout: 10_000 })

    // Save button should be disabled (no changes since load)
    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeDisabled()

    // No status indicator should show
    await expect(page.getByText('Unsaved')).not.toBeVisible()
    await expect(page.getByText(/^Saved/)).not.toBeVisible()
  })

  test('published post: Save enables after editing', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toHaveValue('Hello World', { timeout: 10_000 })

    // Edit the title
    await titleInput.fill('Hello World Modified')

    // Save should now be enabled
    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeEnabled()
    await expect(page.getByText('Unsaved')).toBeVisible()

    // Restore (don't save — let dirty tracking detect the revert)
    await titleInput.fill('Hello World')
    await expect(saveBtn).toBeDisabled()
    await expect(page.getByText('Unsaved')).not.toBeVisible()
  })

  test('draft post: Save Draft disabled but Publish enabled when no changes', async ({ page }) => {
    const slug = 'dirty-track-draft'
    await createTestPost(slug, { draft: true })
    try {
      await page.goto(`/_kanri/editor/example/general/${slug}`)
      const titleInput = page.locator('input[placeholder="Post title"]')
      await expect(titleInput).toBeVisible({ timeout: 10_000 })

      // Save Draft disabled (no changes), Publish still enabled (state transition)
      await expect(page.getByRole('button', { name: 'Save Draft' })).toBeDisabled()
      await expect(page.locator('button').filter({ hasText: /^Publish$/ })).toBeEnabled()

      // Edit makes Save Draft enabled
      await titleInput.fill('Dirty Track Draft Edited')
      await expect(page.getByRole('button', { name: 'Save Draft' })).toBeEnabled()
    } finally {
      await deleteTestPost(slug)
    }
  })

  test('Ctrl+S is a no-op when nothing changed', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toHaveValue('Hello World', { timeout: 10_000 })

    // Press Ctrl+S — nothing should happen (no "Saved" indicator)
    await page.keyboard.press('Control+s')

    // Brief wait: testing that "Saved" does NOT appear — need grace period
    await page.waitForTimeout(500)  // intentional: asserting absence
    await expect(page.getByText(/^Saved/)).not.toBeVisible()
  })

  test('save disables button until next change', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Mock the save API — instant success, no server contention
    await page.route('**/api/spaces/example/general/posts/hello-world', route => {
      if (route.request().method() === 'PUT') {
        route.fulfill({ status: 200, json: { slug: 'hello-world' } })
      } else {
        route.fallback()
      }
    })

    const saveBtn = page.getByRole('button', { name: 'Save' })

    // Edit and save
    await titleInput.fill('Save Cycle Title')
    await expect(saveBtn).toBeEnabled()
    await saveBtn.click()

    // Button should be disabled again (snapshot updated after mock response)
    await expect(saveBtn).toBeDisabled({ timeout: 5_000 })

    // Edit again — button re-enables
    await titleInput.fill('Save Cycle Title 2')
    await expect(saveBtn).toBeEnabled()
    await expect(page.getByText('Unsaved')).toBeVisible()
  })

  test('body edits in CodeMirror enable save', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeDisabled()

    // Type in CodeMirror
    const editor = page.locator('.cm-content')
    await editor.click()
    await editor.pressSequentially(' ', { delay: 10 })

    // Save should now be enabled
    await expect(saveBtn).toBeEnabled()
    await expect(page.getByText('Unsaved')).toBeVisible()
  })
})

test.describe('Autosave draft', () => {
  test('editing a post and navigating away restores draft on return', async ({ page }) => {
    const slug = 'autosave-restore-mock'
    // Mock: return a consistent post so no server contention
    await page.route(`**/api/spaces/example/general/posts/${slug}`, route => {
      if (route.request().method() === 'GET') {
        route.fulfill({
          status: 200,
          json: {
            title: 'Autosave Test', slug, body: '= test', date: '2026-01-01',
            draft: false, tags: [], summary: '', visibility: 'public', sticky: false,
          },
        })
      } else {
        route.fallback()
      }
    })

    await page.goto(`/_kanri/editor/example/general/${slug}`)
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Modify title to trigger autosave
    await titleInput.clear()
    await titleInput.fill('Draft Restore Title')
    await expect(page.getByText('Unsaved')).toBeVisible()

    // Wait for debounced draft save (2s debounce + margin)
    await page.waitForTimeout(2500)  // intentional: autosave debounce is 2s

    // Navigate away
    await page.goto('/_kanri/posts')

    // Navigate back — draft should be silently restored
    await page.goto(`/_kanri/editor/example/general/${slug}`)
    await expect(titleInput).toHaveValue('Draft Restore Title', { timeout: 10_000 })
    await expect(page.getByText('Unsaved')).toBeVisible()
  })

  test('draft is cleared after save', async ({ page }) => {
    const slug = 'autosave-clear-mock'
    // Mock: return consistent post + accept saves instantly
    let savedTitle = 'Autosave Clear'
    await page.route(`**/api/spaces/example/general/posts/${slug}`, route => {
      if (route.request().method() === 'GET') {
        route.fulfill({
          status: 200,
          json: {
            title: savedTitle, slug, body: '= test', date: '2026-01-01',
            draft: false, tags: [], summary: '', visibility: 'public', sticky: false,
          },
        })
      } else if (route.request().method() === 'PUT') {
        const body = route.request().postDataJSON()
        if (body?.title) savedTitle = body.title
        route.fulfill({ status: 200, json: { slug } })
      } else {
        route.fallback()
      }
    })

    await page.goto(`/_kanri/editor/example/general/${slug}`)
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Modify and wait for autosave
    await titleInput.clear()
    await titleInput.fill('Draft Clear Test')
    await page.waitForTimeout(2500)  // intentional: autosave debounce is 2s

    // Save (mock responds instantly) — should clear the draft
    await page.keyboard.press('Control+s')
    await expect(page.getByText(/^Saved/)).toBeVisible({ timeout: 5_000 })

    // Brief pause: draft clearing in localStorage is async after save
    await page.waitForTimeout(500)  // intentional: localStorage propagation

    // Navigate away and back — should load server content (mock), not a draft
    await page.goto('/_kanri/posts')
    await page.goto(`/_kanri/editor/example/general/${slug}`)
    await expect(titleInput).toHaveValue('Draft Clear Test', { timeout: 10_000 })
    // Should NOT show unsaved (no draft restored)
    await expect(page.getByText('Unsaved')).not.toBeVisible()
  })

  test('new post draft is restored', async ({ page }) => {
    await page.goto('/_kanri/editor')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Fill in some content
    await titleInput.fill('Unsaved New Post')

    // Select space and category via SearchSelect dropdowns
    await pickSearchSelect(page, 'Space...', 'Example')
    // Wait for categories to load after space selection
    await page.locator('button', { hasText: 'Category...' }).waitFor({ state: 'attached', timeout: 5000 })
    await pickSearchSelect(page, 'Category...', 'General')

    // Wait for autosave
    await page.waitForTimeout(2500)  // intentional: autosave debounce is 2s

    // Navigate away
    await page.goto('/_kanri/posts')

    // Come back to new post — draft should be restored
    // (snapshot is taken after restore, so isDirty starts clean — no "Unsaved changes")
    await page.goto('/_kanri/editor')
    await expect(titleInput).toHaveValue('Unsaved New Post', { timeout: 10_000 })
  })
})

test.describe('SearchSelect', () => {
  test('opens dropdown on click and shows options', async ({ page }) => {
    await page.goto('/_kanri/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Click the space SearchSelect trigger
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    // Dropdown should appear with search input and at least one option
    const searchInput = page.locator('input[placeholder="Search..."]')
    await expect(searchInput).toBeVisible({ timeout: 3000 })
    await expect(page.locator('.max-h-48 > div').first()).toBeVisible()
  })

  test('filters options by typing', async ({ page }) => {
    await page.goto('/_kanri/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Open space dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    const searchInput = page.locator('input[placeholder="Search..."]')
    await searchInput.fill('zzz_nonexistent')

    // Should show "No results"
    await expect(page.getByText('No results')).toBeVisible()
  })

  test('selects option and updates trigger label', async ({ page }) => {
    await page.goto('/_kanri/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Select a space
    await pickSearchSelect(page, 'Space...', 'Example')

    // Trigger should now show "Example" instead of "Space..."
    await expect(page.locator('button', { hasText: 'Example' }).first()).toBeVisible()
  })

  test('keyboard navigation works', async ({ page }) => {
    await page.goto('/_kanri/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Open space dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    const searchInput = page.locator('input[placeholder="Search..."]')
    await expect(searchInput).toBeVisible({ timeout: 3000 })

    // Arrow down to highlight first option
    await searchInput.press('ArrowDown')

    // The first option should be highlighted (bg-indigo-50)
    const firstOption = page.locator('.max-h-48 > div').first()
    await expect(firstOption).toHaveClass(/bg-indigo-50/)

    // Capture the text of the highlighted option before pressing Enter
    const optionText = await firstOption.locator('span').first().textContent()

    // Press Enter to select
    await searchInput.press('Enter')

    // Dropdown should close
    await expect(searchInput).not.toBeVisible()

    // Trigger should show the selected option text
    const breadcrumb = page.locator('.bg-gray-50.rounded-lg')
    await expect(breadcrumb.locator('button').first()).toContainText(optionText!, { timeout: 5000 })
  })

  test('Escape closes dropdown without selecting', async ({ page }) => {
    await page.goto('/_kanri/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Open space dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    const searchInput = page.locator('input[placeholder="Search..."]')
    await expect(searchInput).toBeVisible({ timeout: 3000 })

    // Press Escape
    await searchInput.press('Escape')

    // Dropdown should close
    await expect(searchInput).not.toBeVisible()

    // Trigger should still show placeholder
    await expect(page.locator('button', { hasText: 'Space...' }).first()).toBeVisible()
  })

  test('click outside closes dropdown', async ({ page }) => {
    await page.goto('/_kanri/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Open space dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    const searchInput = page.locator('input[placeholder="Search..."]')
    await expect(searchInput).toBeVisible({ timeout: 3000 })

    // Click outside (on the title input)
    await page.locator('input[placeholder="Post title"]').click()

    // Dropdown should close
    await expect(searchInput).not.toBeVisible()
  })

  test('category dropdown is disabled until space is selected', async ({ page }) => {
    await page.goto('/_kanri/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Category trigger should be disabled
    const categoryTrigger = page.locator('button', { hasText: 'Category...' }).first()
    await expect(categoryTrigger).toBeDisabled()

    // Select a space
    await pickSearchSelect(page, 'Space...', 'Example')

    // Now category should be enabled
    await expect(categoryTrigger).toBeEnabled({ timeout: 3000 })
  })

  // "shows checkmark on selected option" — removed: this tests SearchSelect
  // component internals (checkmark icon rendering), better as a vitest test.
})

test.describe('Drag-and-drop media', () => {
  test('drop overlay appears on file drag', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Simulate dragenter with a real DataTransfer via page.evaluate
    const editorContainer = page.locator('.cm-editor').locator('..')
    const box = await editorContainer.boundingBox()
    await page.evaluate(({ x, y }) => {
      const dt = new DataTransfer()
      // Add a dummy file so dt.types includes 'Files'
      dt.items.add(new File([''], 'test.png', { type: 'image/png' }))
      const target = document.elementFromPoint(x, y)!
      let el: Element | null = target
      while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
      if (!el) el = target
      el.dispatchEvent(new DragEvent('dragenter', { bubbles: true, dataTransfer: dt }))
    }, { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 })

    // Drop overlay should appear
    await expect(page.getByText('Drop to upload & insert')).toBeVisible({ timeout: 3000 })

    // Simulate dragleave
    await page.evaluate(({ x, y }) => {
      const target = document.elementFromPoint(x, y)!
      let el: Element | null = target
      while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
      if (!el) el = target
      el.dispatchEvent(new DragEvent('dragleave', { bubbles: true }))
    }, { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 })

    // Overlay should disappear
    await expect(page.getByText('Drop to upload & insert')).not.toBeVisible()
  })

  test('dropping an image uploads and inserts #media snippet', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Create a small 1x1 PNG in-memory
    const pngBase64 = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
    const filename = `e2e-drop-test-${Date.now()}.png`

    // Use Playwright's file drop via page.evaluate to create and drop a File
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
        // Walk up to find the drop handler container
        let el: Element | null = target
        while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
        if (!el) el = target

        el.dispatchEvent(new DragEvent('dragenter', { bubbles: true, dataTransfer: dt }))
        el.dispatchEvent(new DragEvent('dragover', { bubbles: true, dataTransfer: dt }))
        el.dispatchEvent(new DragEvent('drop', { bubbles: true, dataTransfer: dt }))
      },
      { pngBase64, filename, x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 },
    )

    // Wait for the #media snippet to appear in the CodeMirror editor.
    // The editor is on space "example", so uploads are scoped to media/example/.
    const cmContent = page.locator('.cm-content')
    await expect(cmContent).toContainText(`#media("/media/example/${filename}")`, { timeout: 10_000 })

    // Clean up: delete the uploaded file
    await fetch(`${API}/media/example/${filename}`, { method: 'DELETE', headers: authHeaders(false) })
  })
})

test.describe('Snippet Toolbar', () => {
  test('GET /api/snippets returns built-in snippets', async () => {
    const res = await fetch(`${API}/snippets`, { headers: authHeaders(false) })
    expect(res.ok).toBe(true)
    const snippets = await res.json()
    expect(Array.isArray(snippets)).toBe(true)
    expect(snippets.length).toBeGreaterThanOrEqual(3)

    const labels = snippets.map((s: any) => s.label)
    expect(labels).toContain('Table')
    expect(labels).toContain('Accordion')
    expect(labels).toContain('Spoiler')

    // Built-ins should be flagged
    for (const s of snippets.filter((s: any) => ['Table', 'Accordion', 'Spoiler'].includes(s.label))) {
      expect(s.builtin).toBe(true)
      expect(s.icon).toBeTruthy()
      expect(s.template).toBeTruthy()
    }
  })

  test('toolbar renders built-in snippet buttons', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Scope to the insert toolbar bar (the border-b row above the editor)
    const toolbar = page.locator('.cm-editor').locator('..').locator('> div').first()

    // Text formatting buttons should always be present
    await expect(page.getByRole('button', { name: 'Heading' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Bold' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Italic' })).toBeVisible()
    await expect(page.getByTitle('Insert media (Ctrl+M)')).toBeVisible()
    await expect(page.getByTitle('Insert link')).toBeVisible()

    // Built-in snippets from API (loaded async — wait)
    await expect(page.getByRole('button', { name: 'Table' })).toBeVisible({ timeout: 5000 })
    await expect(page.getByRole('button', { name: 'Accordion' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Spoiler' })).toBeVisible()
  })

  test('snippet buttons have correct titles from API data', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Built-in snippet buttons should have title attributes generated from API data
    await expect(page.locator('button[title="Insert table"]')).toBeVisible({ timeout: 5000 })
    await expect(page.locator('button[title="Insert accordion"]')).toBeVisible()
    await expect(page.locator('button[title="Insert spoiler"]')).toBeVisible()

    // Each should have an icon (div with i-carbon-* class)
    for (const title of ['Insert table', 'Insert accordion', 'Insert spoiler']) {
      const btn = page.locator(`button[title="${title}"]`)
      const iconDiv = btn.locator('div[class*="i-carbon-"]')
      await expect(iconDiv).toBeVisible()
    }
  })
})

test.describe('Editor toolbar redesign', () => {
  test('top bar shows compact layout with icon toggles and overflow menu', async ({ page }) => {
    // Mock the post API so this test doesn't depend on real server state
    await page.route('**/api/spaces/example/general/posts/hello-world', route => {
      if (route.request().method() === 'GET') {
        route.fulfill({
          status: 200,
          json: {
            title: 'Hello World', slug: 'hello-world', body: '= Hello',
            date: '2026-01-01', draft: false, tags: [], summary: '',
            visibility: 'public', sticky: false,
          },
        })
      } else {
        route.fallback()
      }
    })

    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Back button
    await expect(page.getByTitle('Back to posts')).toBeVisible()
    // Breadcrumb shows slug
    await expect(page.locator('.path-seg-current').first()).toContainText('hello-world')
    // Preview toggle (icon button)
    await expect(page.getByTitle(/preview/i)).toBeVisible()
    // Sidebar toggle (icon button)
    await expect(page.getByTitle(/sidebar/i)).toBeVisible()
    // Overflow menu
    await expect(page.getByTitle('More options')).toBeVisible()
    // Save button
    await expect(page.getByRole('button', { name: 'Save' })).toBeVisible()
  })

  test('overflow menu contains publish settings, license, cover, layout, delete', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    await page.getByTitle('More options').click()

    await expect(page.getByText('Publish settings')).toBeVisible()
    await expect(page.getByText('License')).toBeVisible()
    await expect(page.getByText('Cover image')).toBeVisible()
    await expect(page.getByText('Layout editor')).toBeVisible()
    await expect(page.getByText('Move to trash')).toBeVisible()
  })

  test('publish settings opens as dialog from overflow menu', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    await page.getByTitle('More options').click()
    await page.getByText('Publish settings').click()

    // Dialog should show with publish controls
    await expect(page.getByText('Publish Settings')).toBeVisible({ timeout: 5_000 })
    await expect(page.locator('input[type="date"]')).toBeVisible()
    await expect(page.getByText('Sticky (pin to top)')).toBeVisible()

    // Close with the X button
    const closeBtn = page.locator('.fixed button:has(div.i-carbon-close)')
    await closeBtn.click()
    await expect(page.getByText('Publish Settings')).not.toBeVisible()
  })

  test('status bar shows cursor position and language', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Status bar (dark bar at bottom) should show cursor position and language
    const statusBar = page.locator('.bg-\\[\\#1e1e2e\\]')
    await expect(statusBar).toBeVisible({ timeout: 5_000 })
    await expect(statusBar.getByText(/Ln \d+, Col \d+/)).toBeVisible()
    await expect(statusBar.getByText('Typst')).toBeVisible()
  })

  test('sidebar toggles with tabbed media/history/library', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open sidebar
    await page.getByTitle(/sidebar/i).click()

    // Should see tab icons for media, history, library
    const sidebar = page.locator('.w-76')
    await expect(sidebar).toBeVisible({ timeout: 5_000 })

    // Media tab should show the space media tab by default
    await expect(page.getByText('All Media')).toBeVisible()

    // Close sidebar via the X button inside the sidebar
    await sidebar.getByTitle('Close sidebar').click()
    await expect(sidebar).not.toBeVisible()
  })

  test('preview and sidebar can be open simultaneously', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.getByTitle(/preview/i).click()
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })

    // Open sidebar while preview is open
    await page.getByTitle(/sidebar/i).click()
    await expect(page.locator('.w-76')).toBeVisible({ timeout: 5_000 })

    // Both should be visible
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.w-76')).toBeVisible()
  })

  test('preview focus mode hides editor', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.getByTitle(/preview/i).click()
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })

    // Click focus button
    await page.getByTitle('Focus preview').click()

    // Editor should be hidden, preview takes full width
    await expect(page.locator('.cm-editor')).not.toBeVisible()
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })

    // Click exit focus to restore
    await page.getByTitle('Exit focus mode (Escape)').click()
    await expect(page.locator('.cm-editor')).toBeVisible()
  })

  test('preview restores from localStorage on page load', async ({ page, context }) => {
    // Override the beforeEach cleanup: inject preview=1 before every page load
    await context.addInitScript(() => {
      localStorage.setItem('sakka-editor-preview', '1')
    })

    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Preview should be open without clicking (restored from localStorage)
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })
  })

  test('resizable split has drag handle between editor and preview', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.getByTitle(/preview/i).click()
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })

    // Drag handle should be visible (the circle with draggable icon)
    const handle = page.locator('.cursor-col-resize')
    await expect(handle).toBeVisible()
    await expect(handle.locator('.i-carbon-draggable')).toBeVisible()
  })

  test('split lock toggle hides drag handle and prevents resize', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.getByTitle(/preview/i).click()
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })

    // Drag handle circle should be visible (unlocked)
    const handle = page.locator('.cursor-col-resize')
    await expect(handle).toBeVisible()
    await expect(handle.locator('.i-carbon-draggable')).toBeVisible()

    // Lock the split via the lock button in preview header
    await page.getByTitle('Lock split ratio').click()

    // Circle should disappear, handle should become inert
    await expect(page.locator('.i-carbon-draggable')).not.toBeVisible()
    // Lock button should now show locked state
    await expect(page.getByTitle('Unlock split ratio')).toBeVisible()

    // Unlock again
    await page.getByTitle('Unlock split ratio').click()
    await expect(handle.locator('.i-carbon-draggable')).toBeVisible()
  })

  test('import button visible in format bar', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Import button should be in the format bar
    await expect(page.locator('button[title="Import .typ file"]')).toBeVisible()
  })
})

test.describe('Editor settings', () => {
  test('settings dialog opens from overflow menu', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open overflow menu → Editor settings
    await page.getByTitle('More options').click()
    await page.getByText('Editor settings').click()

    // Dialog should open with title
    await expect(page.getByText('Editor Settings')).toBeVisible({ timeout: 5_000 })

    // Should have Layout and Editor tabs
    await expect(page.getByRole('button', { name: 'Layout' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Editor' })).toBeVisible()

    // Should show sidebar settings on Layout tab by default
    // Layout tab has "Sidebar" and "Preview" section headers with settings underneath
    await expect(page.getByText('Sidebar', { exact: true })).toBeVisible()
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible()
  })

  test('editor tab shows word wrap and font size', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    await page.getByTitle('More options').click()
    await page.getByText('Editor settings').click()
    await expect(page.getByText('Editor Settings')).toBeVisible({ timeout: 5_000 })

    // Switch to Editor tab
    await page.getByRole('button', { name: 'Editor' }).click()

    // Should show word wrap and font size controls
    await expect(page.getByText('Word wrap')).toBeVisible()
    await expect(page.getByText('Font size')).toBeVisible()
  })

  test('sidebar mode toggle changes between inline and floating', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    await page.getByTitle('More options').click()
    await page.getByText('Editor settings').click()
    await expect(page.getByText('Editor Settings')).toBeVisible({ timeout: 5_000 })

    // Click Floating
    await page.getByRole('button', { name: 'Floating' }).click()

    // Close dialog
    await page.locator('.fixed button:has(div.i-carbon-close)').click()

    // Open sidebar — should be floating (has backdrop)
    await page.getByTitle(/sidebar/i).click()
    await expect(page.locator('.floating-sidebar-backdrop')).toBeVisible({ timeout: 5_000 })

    // Reset to inline for other tests
    await page.evaluate(() => localStorage.setItem('sakka-sidebar-mode', 'inline'))
  })

  test('preview layout toggle switches between split and tab', async ({ page }) => {
    const slug = 'preview-layout-mock'
    // Mock: instant post load, no server contention
    await page.route(`**/api/spaces/example/general/posts/${slug}`, route => {
      if (route.request().method() === 'GET') {
        route.fulfill({
          status: 200,
          json: {
            title: 'Preview Layout', slug, body: '= test', date: '2026-01-01',
            draft: false, tags: [], summary: '', visibility: 'public', sticky: false,
          },
        })
      } else {
        route.fallback()
      }
    })

    await page.goto(`/_kanri/editor/example/general/${slug}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Set to tab mode via settings
    await page.getByTitle('More options').click()
    await page.getByText('Editor settings').click()
    await expect(page.getByText('Editor Settings')).toBeVisible({ timeout: 5_000 })
    await page.getByRole('button', { name: 'Tab', exact: true }).click()
    await page.locator('.fixed button:has(div.i-carbon-close)').click()

    // Toggle preview on
    await page.getByTitle(/preview/i).click()

    // Should show tab bar with Editor/Preview tabs (not a split view)
    await expect(page.getByRole('button', { name: 'Editor', exact: true })).toBeVisible({ timeout: 5_000 })
    await expect(page.getByRole('button', { name: 'Preview', exact: true })).toBeVisible()

    // No drag handle in tab mode
    await expect(page.locator('.cursor-col-resize')).not.toBeVisible()

    // Click Preview tab — should show preview content
    await page.getByRole('button', { name: 'Preview', exact: true }).click()
    await expect(page.locator('[data-testid="preview-pane"]')).toBeVisible({ timeout: 10_000 })

    // Reset to split for other tests
    await page.evaluate(() => localStorage.setItem('sakka-editor-preview-layout', 'split'))
  })

  test('preferences persist to API and reload', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Set a preference via settings dialog
    await page.getByTitle('More options').click()
    await page.getByText('Editor settings').click()
    await expect(page.getByText('Editor Settings')).toBeVisible({ timeout: 5_000 })

    // Switch to Editor tab and toggle word wrap on
    await page.getByRole('button', { name: 'Editor' }).click()
    // Find and click the word wrap toggle (ToggleSwitch)
    const wordWrapRow = page.locator('.flex.items-center.justify-between', { hasText: 'Word wrap' })
    await wordWrapRow.locator('button[role="switch"]').click()

    // Wait for debounced API save
    await page.waitForTimeout(1000)

    // Close dialog
    await page.locator('.fixed button:has(div.i-carbon-close)').click()

    // Verify via API that preference was saved
    const token = await page.evaluate(() => localStorage.getItem('sakka_token'))
    const res = await fetch(`${API}/user/preferences`, {
      headers: { Authorization: `Bearer ${token}` },
    })
    const data = await res.json() as { preferences: Record<string, string> }
    expect(data.preferences['word-wrap']).toBe('1')

    // Reset
    await fetch(`${API}/user/preferences`, {
      method: 'PUT',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${token}`,
      },
      body: JSON.stringify({ preferences: { 'word-wrap': '0' } }),
    })
    await page.evaluate(() => localStorage.setItem('sakka-editor-wordwrap', '0'))
  })
})

test.describe('Editor metadata display', () => {
  test('toolbar shows creation date', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toHaveValue('Hello World', { timeout: 10_000 })

    // Date should be present as a subtle gray span after the breadcrumb
    const dateSpan = page.locator('span.text-xs.text-gray-300.shrink-0')
    await expect(dateSpan).toBeVisible()
  })

  test('status bar shows relative save time after saving', async ({ page }) => {
    await page.goto('/_kanri/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Mock the save API — respond instantly without hitting the real server.
    // This test only cares that the status bar reacts to a successful save,
    // not that the save actually persists.
    await page.route('**/api/spaces/example/general/posts/hello-world', route => {
      if (route.request().method() === 'PUT') {
        route.fulfill({ status: 200, json: { slug: 'hello-world' } })
      } else {
        route.fallback()
      }
    })

    // Edit to make dirty
    const titleInput = page.locator('input[placeholder="Post title"]')
    await titleInput.fill('Save Time Test Modified')

    // Save (instant response from mock)
    await page.keyboard.press('Control+s')

    // Status bar should show "Saved just now"
    const statusBar = page.locator('.bg-\\[\\#1e1e2e\\]')
    await expect(statusBar.getByText(/Saved just now/)).toBeVisible({ timeout: 5_000 })
  })
})
