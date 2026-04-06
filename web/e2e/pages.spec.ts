import { test, expect } from '@playwright/test'

const API = '/api'

test.describe('Standalone Pages', () => {
  // Clean up test pages before each test to avoid slug conflicts.
  test.beforeEach(async ({ page }) => {
    await page.request.delete(`${API}/admin/pages/e2e-about`).catch(() => {})
    await page.request.delete(`${API}/admin/pages/e2e-code`).catch(() => {})
  })

  test.afterEach(async ({ page }) => {
    await page.request.delete(`${API}/admin/pages/e2e-about`).catch(() => {})
    await page.request.delete(`${API}/admin/pages/e2e-code`).catch(() => {})
  })

  test('pages list shows empty state when no pages exist', async ({ page }) => {
    await page.goto('/_kanri/pages')
    await expect(page.getByText('No pages yet')).toBeVisible()
  })

  test('create page from template and verify in list', async ({ page }) => {
    await page.goto('/_kanri/pages')

    // Open new page modal
    await page.getByRole('button', { name: 'New Page' }).click()
    await expect(page.getByText('New Page')).toBeVisible()

    // Fill the form
    await page.locator('input[placeholder="About Us"]').fill('E2E About')
    await page.locator('input[placeholder="about"]').fill('e2e-about')

    // Select blank-block template (should be default)
    await page.getByRole('button', { name: 'Create' }).click()

    // Should navigate to the editor
    await expect(page).toHaveURL(/\/pages\/e2e-about/, { timeout: 5000 })
  })

  test('create page navigates to editor and can add blocks', async ({ page }) => {
    // Create via API first
    await page.request.post(`${API}/admin/pages`, {
      data: { slug: 'e2e-about', title: 'E2E About', template: 'blank-block' },
    })

    await page.goto('/_kanri/pages/e2e-about')

    // Verify editor loaded
    await expect(page.locator('input[value="E2E About"]')).toBeVisible({ timeout: 5000 })

    // Add a text block
    await page.getByRole('button', { name: 'Text' }).click()
    await expect(page.getByText('TEXT', { exact: false })).toBeVisible()

    // Fill the text block
    await page.locator('input[placeholder="Heading (optional)"]').fill('Welcome')
    await page.locator('textarea[placeholder="HTML content..."]').fill('<p>Hello world</p>')

    // Add an image block
    await page.getByRole('button', { name: 'Image' }).click()
    const imageBlocks = page.locator('input[placeholder="Image filename (from media library)"]')
    await expect(imageBlocks).toHaveCount(1)

    // Add a spacer block
    await page.getByRole('button', { name: 'Spacer' }).click()

    // Should have 3 blocks now
    const blockHeaders = page.locator('.text-\\[10px\\]')
    await expect(blockHeaders).toHaveCount(3)
  })

  test('save page and verify persistence', async ({ page }) => {
    // Create via API
    await page.request.post(`${API}/admin/pages`, {
      data: { slug: 'e2e-about', title: 'E2E About', template: 'blank-block' },
    })

    await page.goto('/_kanri/pages/e2e-about')
    await expect(page.locator('input[value="E2E About"]')).toBeVisible({ timeout: 5000 })

    // Add a text block
    await page.getByRole('button', { name: 'Text' }).click()
    await page.locator('textarea[placeholder="HTML content..."]').fill('<p>Persisted content</p>')

    // Toggle nav
    const toggle = page.locator('button[role="switch"]')
    await toggle.click()

    // Save
    await page.getByRole('button', { name: 'Save & Build' }).click()
    await expect(page.getByRole('button', { name: 'Saved' })).toBeVisible({ timeout: 10000 })

    // Reload and verify persistence
    await page.reload()
    await expect(page.locator('textarea[placeholder="HTML content..."]')).toHaveValue(
      '<p>Persisted content</p>',
      { timeout: 5000 },
    )
  })

  test('delete page from list', async ({ page }) => {
    // Create via API
    await page.request.post(`${API}/admin/pages`, {
      data: { slug: 'e2e-about', title: 'E2E About', template: 'blank-block' },
    })

    await page.goto('/_kanri/pages')
    await expect(page.getByText('E2E About')).toBeVisible({ timeout: 5000 })

    // Hover to reveal delete button, then click it
    const row = page.locator('a', { hasText: 'E2E About' })
    await row.hover()
    await row.locator('[title="Delete page"]').click()

    // Confirm deletion
    await expect(page.getByText('Permanently delete')).toBeVisible()
    await page.getByRole('button', { name: 'Delete' }).click()

    // Page should be gone
    await expect(page.getByText('E2E About')).not.toBeVisible({ timeout: 5000 })
  })

  test('create code mode page', async ({ page }) => {
    await page.goto('/_kanri/pages')

    // Open new page modal
    await page.getByRole('button', { name: 'New Page' }).click()
    await page.locator('input[placeholder="About Us"]').fill('E2E Code Page')
    await page.locator('input[placeholder="about"]').fill('e2e-code')

    // Select code template
    await page.locator('select').selectOption('blank-code')
    await page.getByRole('button', { name: 'Create' }).click()

    // Should navigate to editor
    await expect(page).toHaveURL(/\/pages\/e2e-code/, { timeout: 5000 })

    // Code mode should show textarea, not block controls
    await expect(page.locator('textarea[placeholder*="DOCTYPE"]')).toBeVisible({ timeout: 5000 })
    await expect(page.getByRole('button', { name: 'Text' })).not.toBeVisible()
  })

  test('templates endpoint returns expected templates', async ({ page }) => {
    const res = await page.request.get(`${API}/admin/pages/templates`)
    expect(res.ok()).toBe(true)
    const templates = await res.json()
    expect(templates).toHaveLength(3)
    const ids = templates.map((t: { id: string }) => t.id)
    expect(ids).toContain('blank-block')
    expect(ids).toContain('blank-code')
    expect(ids).toContain('contacts')
  })

  test('API rejects reserved slug', async ({ page }) => {
    const res = await page.request.post(`${API}/admin/pages`, {
      data: { slug: 'api', title: 'Bad', template: 'blank-block' },
    })
    expect(res.ok()).toBe(false)
    expect(res.status()).toBe(400)
  })

  test('API rejects duplicate slug', async ({ page }) => {
    await page.request.post(`${API}/admin/pages`, {
      data: { slug: 'e2e-about', title: 'First', template: 'blank-block' },
    })
    const res = await page.request.post(`${API}/admin/pages`, {
      data: { slug: 'e2e-about', title: 'Second', template: 'blank-block' },
    })
    expect(res.ok()).toBe(false)
    expect(res.status()).toBe(409)
  })

  test('full CRUD lifecycle via API', async ({ page }) => {
    // Create
    const createRes = await page.request.post(`${API}/admin/pages`, {
      data: { slug: 'e2e-about', title: 'About Us', template: 'blank-block' },
    })
    expect(createRes.ok()).toBe(true)
    const created = await createRes.json()
    expect(created.slug).toBe('e2e-about')

    // Read
    const getRes = await page.request.get(`${API}/admin/pages/e2e-about`)
    expect(getRes.ok()).toBe(true)
    const fetched = await getRes.json()
    expect(fetched.title).toBe('About Us')
    expect(fetched.mode).toBe('block')

    // Update
    const updateRes = await page.request.put(`${API}/admin/pages/e2e-about`, {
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
    const deleteRes = await page.request.delete(`${API}/admin/pages/e2e-about`)
    expect(deleteRes.ok()).toBe(true)

    // Verify gone
    const goneRes = await page.request.get(`${API}/admin/pages/e2e-about`)
    expect(goneRes.status()).toBe(404)
  })
})
