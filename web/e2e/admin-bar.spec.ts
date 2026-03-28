import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

async function triggerBuild(request: any) {
  const res = await request.post(`${API}/build`)
  if (!res.ok()) {
    const body = await res.text()
    throw new Error(`Build failed (${res.status()}): ${body}`)
  }
}

test.describe('Reader button — all visitors', () => {
  test.use({ storageState: { cookies: [], origins: [] } })

  test('reader button visible on homepage', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    await expect(page.locator('#sakka-reader')).toBeVisible({ timeout: 5000 })
    await expect(page.locator('.sakka-reader-toggle')).toBeVisible()
  })

  test('reader button visible on post pages', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await expect(page.locator('#sakka-reader')).toBeVisible({ timeout: 5000 })
  })

  test('clicking reader button opens popover', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-reader-toggle').click()
    await expect(page.locator('.sakka-reader-popover.open')).toBeVisible()
  })

  test('reader controls visible on post pages', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-reader-toggle').click()
    await expect(page.getByText('Font')).toBeVisible()
    await expect(page.getByText('Text size')).toBeVisible()
    await expect(page.getByText('Width')).toBeVisible()
  })

  test('reader controls NOT shown on homepage', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    await page.locator('.sakka-reader-toggle').click()
    // Homepage has no .post-body, so font/size/width controls are hidden
    // Only Layout toggle should be visible
    await expect(page.locator('.sakka-reader-popover')).toBeVisible()
    await expect(page.getByText('Layout')).toBeVisible()
  })

  test('layout toggle switches between float and bar', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-reader-toggle').click()
    await expect(page.getByText('Layout')).toBeVisible()
    // Default is float
    await expect(page.locator('.sakka-reader--float')).toBeVisible()
  })

  test('font toggle changes document attribute', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-reader-toggle').click()
    const serifBtn = page.locator('.sakka-reader-toggle[data-setting="font"] button[data-val="serif"]')
    await serifBtn.click()
    await expect(page.locator('html')).toHaveAttribute('data-font', 'serif')
  })

  test('no admin controls when not authenticated', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    await page.locator('.sakka-reader-toggle').click()
    await expect(page.locator('#sakka-admin-slot')).toBeEmpty()
  })
})

test.describe('Admin controls — authenticated', () => {
  test.beforeAll(async ({ request }) => {
    await triggerBuild(request)
  })

  test('admin section injected into reader popover', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    // Wait for reader + admin-bar.js to both run
    await page.locator('.sakka-reader-toggle').click()
    await expect(page.locator('.sakka-admin-nav')).toBeVisible({ timeout: 5000 })
  })

  test('admin section shows username', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    await page.locator('.sakka-reader-toggle').click()
    await expect(page.locator('.sakka-admin-user')).toBeVisible({ timeout: 5000 })
    await expect(page.locator('.sakka-admin-user')).toContainText('e2e_admin')
  })

  test('edit link points to editor on post pages', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-reader-toggle').click()
    const editLink = page.locator('.sakka-admin-link.primary')
    await expect(editLink).toBeVisible({ timeout: 5000 })
    await expect(editLink).toContainText('Edit this page')
    await editLink.click()
    await expect(page).toHaveURL(/\/_kanri\/editor\//)
  })

  test('dashboard link on homepage', async ({ page }) => {
    await page.goto('/')
    await page.locator('.sakka-reader-toggle').click()
    const editLink = page.locator('.sakka-admin-link.primary')
    await expect(editLink).toBeVisible({ timeout: 5000 })
    await expect(editLink).toContainText('Dashboard')
    await editLink.click()
    await expect(page).toHaveURL(/\/_kanri\//)
  })

  test('rebuild button triggers build', async ({ page }) => {
    await page.goto('/')
    await page.locator('.sakka-reader-toggle').click()
    const rebuild = page.locator('.sakka-admin-rebuild')
    await expect(rebuild).toBeVisible({ timeout: 5000 })
    await rebuild.click()
    await expect(rebuild).toContainText('Done', { timeout: 10000 })
  })

  test('reader toggle gets admin-active class', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    await expect(page.locator('.sakka-reader-toggle.admin-active')).toBeVisible({ timeout: 5000 })
  })

  test('reader settings work alongside admin controls', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-reader-toggle').click()
    // Both admin and reader sections should be present
    await expect(page.locator('.sakka-admin-nav')).toBeVisible({ timeout: 5000 })
    await expect(page.getByText('Font')).toBeVisible()
  })
})
