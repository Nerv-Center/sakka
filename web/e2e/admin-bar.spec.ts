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

  test('reader bar hidden on homepage for unauthenticated visitors', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    // On non-post pages the bar is deferred until auth — visitors should not see it
    await expect(page.locator('.sakka-bar')).not.toBeVisible({ timeout: 5000 })
  })

  test('reader button visible on post pages', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await expect(page.locator('.sakka-bar')).toBeVisible({ timeout: 5000 })
    await expect(page.locator('.sakka-bar-toggle')).toBeVisible()
  })

  test('clicking reader button opens panel', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-bar-toggle').click()
    await expect(page.locator('.sakka-bar-panel.open')).toBeVisible()
  })

  test('reader controls visible on post pages', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-bar-toggle').click()
    await expect(page.getByText('Font')).toBeVisible()
    await expect(page.getByText('Size')).toBeVisible()
    await expect(page.getByText('Width')).toBeVisible()
  })

  test('bar style toggle visible on post pages', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-bar-toggle').click()
    await expect(page.locator('.sakka-bar-panel')).toBeVisible()
    await expect(page.getByText('Bar Style')).toBeVisible()
  })

  test('default mode is floating', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await expect(page.locator('.sakka-bar--floating')).toBeVisible()
  })

  test('font toggle changes document attribute', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-bar-toggle').click()
    const serifBtn = page.locator('.sakka-bar-reader-toggle[data-setting="font"] button[data-val="serif"]')
    await serifBtn.click()
    await expect(page.locator('html')).toHaveAttribute('data-font', 'serif')
  })

  test('no admin controls when not authenticated', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-bar-toggle').click()
    await expect(page.locator('#sakka-admin-slot')).toBeEmpty()
  })
})

test.describe('Admin controls — authenticated', () => {
  test.beforeAll(async ({ request }) => {
    await triggerBuild(request)
  })

  test('admin section injected into reader panel', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    // Wait for bar to become visible (deferred until auth on non-post pages)
    await expect(page.locator('.sakka-bar')).toBeVisible({ timeout: 10_000 })
    await page.locator('.sakka-bar-toggle').click()
    await expect(page.locator('.sakka-bar-nav')).toBeVisible({ timeout: 5000 })
  })

  test('admin section shows username', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/')
    await expect(page.locator('.sakka-bar')).toBeVisible({ timeout: 10_000 })
    await page.locator('.sakka-bar-toggle').click()
    await expect(page.locator('.sakka-bar-user')).toBeVisible({ timeout: 5000 })
    await expect(page.locator('.sakka-bar-user')).toContainText('e2e_admin')
  })

  test('edit link points to editor on post pages', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-bar-toggle').click()
    const editLink = page.locator('.sakka-bar-edit-link.primary')
    await expect(editLink).toBeVisible({ timeout: 5000 })
    await expect(editLink).toContainText('Edit this page')
    await editLink.click()
    await expect(page).toHaveURL(/\/_kanri\/editor\//)
  })

  test('dashboard link on homepage', async ({ page }) => {
    await page.goto('/')
    await expect(page.locator('.sakka-bar')).toBeVisible({ timeout: 10_000 })
    await page.locator('.sakka-bar-toggle').click()
    const editLink = page.locator('.sakka-bar-edit-link.primary')
    await expect(editLink).toBeVisible({ timeout: 5000 })
    await expect(editLink).toContainText('Dashboard')
    await editLink.click()
    await expect(page).toHaveURL(/\/_kanri\//)
  })

  test('rebuild button triggers build', async ({ page }) => {
    await page.goto('/')
    await expect(page.locator('.sakka-bar')).toBeVisible({ timeout: 10_000 })
    await page.locator('.sakka-bar-toggle').click()
    const rebuild = page.locator('.sakka-bar-rebuild')
    await expect(rebuild).toBeVisible({ timeout: 5000 })
    await rebuild.click()
    await expect(rebuild).toContainText('Done', { timeout: 10000 })
  })

  test('reader settings work alongside admin controls', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.locator('.sakka-bar-toggle').click()
    // Both admin and reader sections should be present
    await expect(page.locator('.sakka-bar-nav')).toBeVisible({ timeout: 5000 })
    await expect(page.getByText('Font')).toBeVisible()
  })
})
