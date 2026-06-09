import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`
const __dirname = dirname(fileURLToPath(import.meta.url))

// Authoring a post needs a per-space write role; the bootstrap admin session
// (granted space-admin on `example` in global-setup) supplies it. Dev-mode's
// unauthenticated __dev__ admin is a system admin and is NOT a space writer.
function authCookie(): string {
  try {
    const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
    const c = (state.cookies as Array<{ name: string; value: string }>)
      .find(c => c.name === 'sakka_session')
    return c ? `sakka_session=${c.value}` : ''
  } catch { return '' }
}
const COOKIE = authCookie()

function api(path: string, init: RequestInit = {}) {
  return fetch(`${API}${path}`, {
    ...init,
    headers: { 'Content-Type': 'application/json', Cookie: COOKIE, ...(init.headers as Record<string, string> ?? {}) },
  })
}

async function createPost(slug: string, title: string) {
  await api(`/spaces/example/general/posts/${slug}`, { method: 'DELETE' }).catch(() => {})
  // Retry up to 3 times (SQLite busy under parallel workers)
  for (let attempt = 0; attempt < 3; attempt++) {
    await new Promise(r => setTimeout(r, 200 * (attempt + 1)))
    const res = await api(`/spaces/example/general/posts`, {
      method: 'POST',
      body: JSON.stringify({ title, slug, body: `= ${title}\n\nContent.\n`, draft: false }),
    })
    if (res.ok) return
    if (res.status === 409) {
      await api(`/spaces/example/general/posts/${slug}`, { method: 'DELETE' }).catch(() => {})
      continue
    }
    if (attempt === 2) throw new Error(`createPost(${slug}) failed: ${res.status}`)
  }
}

async function deletePost(slug: string) {
  await api(`/spaces/example/general/posts/${slug}`, { method: 'DELETE' }).catch(() => {})
}

async function openEditor(page: import('@playwright/test').Page, slug: string) {
  await page.goto(`/_kanri/editor/example/general/${slug}`)
  await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
}

// --- Address bar navigation ---

test.describe.serial('Editor toolbar address bar', () => {
  const SLUG = 'pathbar-e2e'

  test.beforeAll(async () => { await createPost(SLUG, 'Pathbar E2E') })
  test.afterAll(async () => { await deletePost(SLUG) })

  test('shows space, category, and slug in toolbar', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)
    // Use title attributes to verify path-seg buttons exist
    await expect(page.locator(`button[title="All posts in example"]`)).toBeVisible()
    await expect(page.locator(`button[title*="general posts"]`)).toBeVisible()
    // Slug text (not a button)
    await expect(page.getByText(SLUG).first()).toBeVisible()
  })

  test('clicking space navigates to filtered posts', async ({ page }) => {
    await openEditor(page, SLUG)
    await page.locator('button[title="All posts in example"]').click()
    await expect(page).toHaveURL(/\/posts\?space=example/, { timeout: 5_000 })
    await expect(page.getByRole('heading', { name: 'Posts' })).toBeVisible()
    // Verify the filter is active — the space dropdown should reflect the selected space
    await expect(page.locator('button', { hasText: 'example' })).toBeVisible()
  })

  test('clicking category navigates to filtered posts', async ({ page }) => {
    await openEditor(page, SLUG)
    await page.locator('button[title*="general posts"]').click()
    await expect(page).toHaveURL(/\/posts\?space=example&category=general/, { timeout: 5_000 })
    await expect(page.getByRole('heading', { name: 'Posts' })).toBeVisible()
  })

  test('back button navigates to unfiltered posts', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)
    await page.locator('button[title="Back to posts"]').click()
    await expect(page).toHaveURL(/\/posts$/, { timeout: 5_000 })
    await expect(page.getByRole('heading', { name: 'Posts' })).toBeVisible()
  })
})

// --- Content page query param filters ---

test.describe('Content page query param filters', () => {
  test('space query param pre-filters', async ({ page }) => {
    await page.goto('/_kanri/posts?space=example')
    await expect(page.getByRole('heading', { name: 'Posts' })).toBeVisible()
    await expect(page.getByText('Hello World')).toBeVisible({ timeout: 5_000 })
  })

  test('space+category query params pre-filter', async ({ page }) => {
    await page.goto('/_kanri/posts?space=example&category=general')
    await expect(page.getByRole('heading', { name: 'Posts' })).toBeVisible()
    await expect(page.getByText('Hello World')).toBeVisible({ timeout: 5_000 })
  })
})

// --- Inline slug editing (uses the toolbar's Rename slug button) ---

test.describe.serial('Inline slug editing', () => {
  const SLUG = 'slug-edit-e2e'

  test.beforeAll(async () => { await createPost(SLUG, 'Slug Edit E2E') })
  test.afterAll(async () => {
    await deletePost(SLUG)
    await deletePost('slug-edit-renamed')
  })

  test('rename button appears and opens inline input', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)

    // Click "Rename slug" button (there should only be one in the toolbar now
    // since LocationBlock is hidden for existing posts)
    const pencil = page.locator('button[title="Rename slug"]').first()
    await expect(pencil).toBeVisible()
    await pencil.click()

    // The slug input should appear — find by placeholder
    const slugInput = page.getByPlaceholder('slug')
    await expect(slugInput).toBeVisible({ timeout: 3_000 })
    await expect(slugInput).toHaveValue(SLUG)
  })

  test('cancel button reverts to display mode', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)
    await page.locator('button[title="Rename slug"]').first().click()
    await expect(page.getByPlaceholder('slug')).toBeVisible({ timeout: 3_000 })

    // Cancel — could be toolbar's or LocationBlock's
    await page.locator('button[title="Cancel"]').first().click()

    await expect(page.getByPlaceholder('slug')).not.toBeVisible()
  })

  test('escape key cancels slug edit', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)
    await page.locator('button[title="Rename slug"]').first().click()

    const slugInput = page.getByPlaceholder('slug')
    await expect(slugInput).toBeVisible({ timeout: 3_000 })
    await slugInput.press('Escape')

    await expect(slugInput).not.toBeVisible()
  })

  test('slug rename persists after save', async ({ page }) => {
    await openEditor(page, SLUG)

    await page.locator('button[title="Rename slug"]').first().click()
    const input = page.getByPlaceholder('slug')
    await expect(input).toBeVisible({ timeout: 3_000 })
    await input.fill('slug-edit-renamed')
    await page.locator('button[title="Confirm"]').first().click()

    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page).toHaveURL(/slug-edit-renamed/, { timeout: 10_000 })

    // Verify after reload
    await page.reload()
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.getByText('slug-edit-renamed')).toBeVisible()
  })
})

// --- LocationBlock visibility ---

test.describe('LocationBlock visibility', () => {
  test('LocationBlock visible for new posts with space selector', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/editor')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('button:has-text("Space...")')).toBeVisible({ timeout: 5_000 })
  })
})

// --- Metadata toggle ---

test.describe.serial('Metadata fields toggle', () => {
  const SLUG = 'metadata-toggle-e2e'

  test.beforeAll(async () => { await createPost(SLUG, 'Metadata Toggle Test') })
  test.afterAll(async () => { await deletePost(SLUG) })

  test('metadata fields visible by default', { tag: '@smoke' }, async ({ page }) => {
    await openEditor(page, SLUG)
    // Title input should be visible in the header zone
    await expect(page.locator('input[placeholder*="title" i], input[aria-label*="title" i]').first()).toBeVisible({ timeout: 5_000 })
  })

  test('clicking metadata toggle hides the fields', async ({ page }) => {
    await openEditor(page, SLUG)
    await expect(page.locator('input[placeholder*="title" i], input[aria-label*="title" i]').first()).toBeVisible({ timeout: 5_000 })

    // Click the metadata toggle button
    const metaBtn = page.locator('button[title*="metadata" i]')
    await expect(metaBtn.first()).toBeVisible()
    await metaBtn.first().click()

    // Title input should now be hidden
    await expect(page.locator('input[placeholder*="title" i], input[aria-label*="title" i]').first()).not.toBeVisible({ timeout: 3_000 })
  })

  test('clicking metadata toggle again shows the fields', async ({ page }) => {
    await openEditor(page, SLUG)

    // Hide first
    const metaBtn = page.locator('button[title*="metadata" i]')
    await metaBtn.first().click()
    await expect(page.locator('input[placeholder*="title" i], input[aria-label*="title" i]').first()).not.toBeVisible({ timeout: 3_000 })

    // Show again
    await metaBtn.first().click()
    await expect(page.locator('input[placeholder*="title" i], input[aria-label*="title" i]').first()).toBeVisible({ timeout: 3_000 })
  })
})
