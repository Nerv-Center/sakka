import { finishBuild } from './_build'
import { test, expect } from './fixtures'

test.describe('Standalone Pages', () => {
  test.describe.configure({ mode: 'serial' })
  // Clean up test pages before each test to avoid slug conflicts.
  test.beforeEach(async ({ page }) => {
    for (const slug of ['e2e-about', 'e2e-code', 'e2e-delete', 'e2e-save']) {
      await page.request.delete(`/api/admin/pages/${slug}`).catch(() => {})
    }
  })

  test.afterEach(async ({ page }) => {
    for (const slug of ['e2e-about', 'e2e-code', 'e2e-delete', 'e2e-save']) {
      await page.request.delete(`/api/admin/pages/${slug}`).catch(() => {})
    }
  })

  test('pages list shows empty state when no pages exist', async ({ page }) => {
    await page.goto('/_kanri/pages')
    await expect(page.getByText('No pages yet')).toBeVisible()
  })

  // BLOCKED by an app bug: PagesPage navigates to /pages/:slug after Create,
  // but the kanri restructure only registers /admin/pages/:slug (and a /pages
  // -> /admin/pages list redirect, no :slug catch-all). So Create lands the
  // user on a blank, unrouted screen. The assertion below is the correct
  // Create pushes /pages/:slug, which now 301-redirects to /admin/pages/:slug
  // (the /pages/:pathMatch(.*)* catch-all, mirroring /themes/*).
  test('create page from template and verify in list', async ({ page }) => {
    await page.goto('/_kanri/pages')

    // Open new page modal. "New page" is both the trigger button and the modal
    // heading, so scope the visibility check to the heading to avoid a
    // strict-mode match on both.
    await page.getByRole('button', { name: 'New page' }).click()
    await expect(page.getByRole('heading', { name: 'New page' })).toBeVisible()

    // Fill the form
    await page.locator('input[placeholder="About us"]').fill('E2E About')
    await page.locator('input[placeholder="about"]').fill('e2e-about')

    // Select blank-block template (should be default)
    await page.getByRole('button', { name: 'Create' }).click()

    // Should navigate to the page editor (lives under /admin/pages/:slug).
    await expect(page).toHaveURL(/\/_kanri\/admin\/pages\/e2e-about/, { timeout: 5000 })

    // The page is listed with its title, path and space after a reload.
    await page.goto('/_kanri/pages')
    await page.reload()
    const row = page.locator('tbody tr', { hasText: 'E2E About' })
    await expect(row).toBeVisible({ timeout: 5000 })
    await expect(row).toContainText('/e2e-about')
    await expect(row).toContainText('No space')
  })

  test('create page navigates to editor and can add blocks', async ({ page }) => {
    // Create via API with unique slug to avoid parallelism conflicts
    const slug = `e2e-blocks-${Date.now()}`
    await page.request.post(`/api/admin/pages`, {
      data: { slug, title: 'E2E Blocks Test', template: 'blank-block' },
    })

    await page.goto(`/_kanri/admin/pages/${slug}`)

    // Verify editor loaded
    await expect(page.locator('input[placeholder="Page title"]')).toHaveValue('E2E Blocks Test', { timeout: 5000 })

    // Add a text block
    await page.getByRole('button', { name: 'Text' }).click()
    await expect(page.locator('input[placeholder="Heading (optional)"]')).toBeVisible()

    // Fill the text block
    await page.locator('input[placeholder="Heading (optional)"]').fill('Welcome')
    await page.locator('textarea[placeholder="HTML content..."]').fill('<p>Hello world</p>')

    // Add an image block
    await page.getByRole('button', { name: 'Image' }).click()
    await expect(page.locator('input[placeholder="Image filename (from media library)"]')).toHaveCount(1)

    // Add a spacer block
    await page.getByRole('button', { name: 'Spacer' }).click()

    // Should have 3 block headers (text, image, spacer)
    await expect(page.locator('input[placeholder="Heading (optional)"]')).toBeVisible()
    await expect(page.locator('input[placeholder="Image filename (from media library)"]')).toBeVisible()
    // Spacer has radio buttons
    await expect(page.locator('input[type="radio"][value="md"]')).toBeVisible()
  })

  test('save page and verify persistence', async ({ page }) => {
    // Unique slug to avoid parallelism conflicts
    const slug = `e2e-save-${Date.now()}`
    await page.request.post(`/api/admin/pages`, {
      data: { slug, title: 'E2E Save Test', template: 'blank-block' },
    })

    await page.goto(`/_kanri/admin/pages/${slug}`)
    await expect(page.locator('input[placeholder="Page title"]')).toHaveValue('E2E Save Test', { timeout: 5000 })

    // Add a text block
    await page.getByRole('button', { name: 'Text' }).click()
    await page.locator('textarea[placeholder="HTML content..."]').fill('<p>Persisted content</p>')

    // Toggle nav
    const toggle = page.locator('button[role="switch"]')
    await toggle.click()

    // Save — wait for the build to complete (button cycles: Publish → Publishing… → status Published)
    await page.getByRole('button', { name: 'Publish', exact: true }).click()
    await expect(page.getByTestId('publish-state')).toHaveText('Published', { timeout: 15000 })

    // Reload and verify persistence
    await page.reload()
    await expect(page.locator('textarea[placeholder="HTML content..."]')).toHaveValue(
      '<p>Persisted content</p>',
      { timeout: 8000 },
    )
  })

  test('delete page removes it from list', async ({ page }) => {
    // Create via API
    await page.request.post(`/api/admin/pages`, {
      data: { slug: 'e2e-delete', title: 'E2E Delete Test', template: 'blank-block' },
    })

    // Navigate and verify page is in list
    await page.goto('/_kanri/pages')
    const row = page.locator('tbody tr', { hasText: 'E2E Delete Test' })
    await expect(row).toBeVisible({ timeout: 5000 })

    // Delete from the row menu and confirm
    await row.getByRole('button', { name: 'Actions' }).click()
    await page.getByRole('menuitem', { name: 'Delete page' }).click()
    // The list drops the row once the site rebuild after the delete finishes.
    const built = page.waitForResponse(r => r.url().endsWith('/api/build') && r.request().method() === 'POST')
    await page.getByTestId('confirm-modal-confirm').click()
    expect((await finishBuild(page.request, await built)).status).toBe('succeeded')
    await expect(row).not.toBeVisible({ timeout: 5000 })

    // Reload and verify it's gone
    await page.reload()
    await expect(page.locator('a', { hasText: 'E2E Delete Test' })).not.toBeVisible()
    const res = await page.request.get(`/api/admin/pages/e2e-delete`)
    expect(res.status()).toBe(404)
  })

  // Create pushes /pages/:slug, which now 301-redirects to /admin/pages/:slug,
  // so the code editor mounts.
  test('create code mode page', async ({ page }) => {
    await page.goto('/_kanri/pages')

    // Open new page modal
    await page.getByRole('button', { name: 'New page' }).click()
    await page.locator('input[placeholder="About us"]').fill('E2E Code Page')
    await page.locator('input[placeholder="about"]').fill('e2e-code')

    // Select code template
    await page.locator('dialog .select-trigger').click()
    await page.locator('[role="option"][data-value="blank-code"]').click()
    await page.getByRole('button', { name: 'Create' }).click()

    // Should navigate to the page editor (lives under /admin/pages/:slug).
    await expect(page).toHaveURL(/\/_kanri\/admin\/pages\/e2e-code/, { timeout: 5000 })

    // Code mode should show textarea, not block controls
    await expect(page.locator('textarea[placeholder*="DOCTYPE"]')).toBeVisible({ timeout: 5000 })
    await expect(page.getByRole('button', { name: 'Text' })).not.toBeVisible()
  })

  test('templates endpoint returns expected templates', async ({ page }) => {
    const res = await page.request.get(`/api/admin/pages/templates`)
    expect(res.ok()).toBe(true)
    const templates = await res.json()
    const ids = templates.map((t: { id: string }) => t.id)
    expect(ids.sort()).toEqual(['blank-block', 'blank-code', 'blank-sections', 'contacts', 'game-release'])
  })

  test('API rejects reserved slug', async ({ page }) => {
    const res = await page.request.post(`/api/admin/pages`, {
      data: { slug: 'api', title: 'Bad', template: 'blank-block' },
    })
    expect(res.ok()).toBe(false)
    expect(res.status()).toBe(400)
  })

  test('API rejects duplicate slug', async ({ page }) => {
    await page.request.post(`/api/admin/pages`, {
      data: { slug: 'e2e-about', title: 'First', template: 'blank-block' },
    })
    const res = await page.request.post(`/api/admin/pages`, {
      data: { slug: 'e2e-about', title: 'Second', template: 'blank-block' },
    })
    expect(res.ok()).toBe(false)
    expect(res.status()).toBe(409)
  })

  test('full CRUD lifecycle via API', async ({ page }) => {
    // Create
    const createRes = await page.request.post(`/api/admin/pages`, {
      data: { slug: 'e2e-about', title: 'About Us', template: 'blank-block' },
    })
    expect(createRes.ok()).toBe(true)
    const created = await createRes.json()
    expect(created.slug).toBe('e2e-about')

    // Read
    const getRes = await page.request.get(`/api/admin/pages/e2e-about`)
    expect(getRes.ok()).toBe(true)
    const fetched = await getRes.json()
    expect(fetched.title).toBe('About Us')
    expect(fetched.mode).toBe('block')

    // Update
    const updateRes = await page.request.put(`/api/admin/pages/e2e-about`, {
      data: {
        title: 'About Our Bakery',
        mode: 'block',
        body: [{ type: 'text', heading: 'Welcome', body: '<p>Hi</p>' }],
        layout: 'default',
        in_nav: true,
        nav_order: 1,
      },
    })
    expect(updateRes.ok()).toBe(true)
    const updated = await updateRes.json()
    expect(updated.title).toBe('About Our Bakery')
    expect(updated.in_nav).toBe(true)

    // Delete
    const deleteRes = await page.request.delete(`/api/admin/pages/e2e-about`)
    expect(deleteRes.ok()).toBe(true)

    // Verify gone
    const goneRes = await page.request.get(`/api/admin/pages/e2e-about`)
    expect(goneRes.status()).toBe(404)
  })
})
