import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

async function triggerBuild(request: any) {
  const res = await request.post(`${API}/build`)
  if (!res.ok()) {
    const body = await res.text()
    throw new Error(`Build failed (${res.status()}): ${body}`)
  }
}

test.describe('Admin controls — authenticated', () => {
  test.beforeAll(async ({ request }) => {
    await triggerBuild(request)
  })

  test('reader button visible on home page', async ({ page }) => {
    await page.goto('/')
    await expect(page.locator('#reader-settings-btn')).toBeVisible({ timeout: 5000 })
  })

  test('admin controls injected into reader popover', async ({ page }) => {
    await page.goto('/')
    // Wait for admin-bar.js to authenticate and inject controls
    const adminSection = page.locator('.sakka-admin-section')
    await expect(adminSection).toBeVisible({ timeout: 5000 })
  })

  test('admin section shows username', async ({ page }) => {
    await page.goto('/')
    const adminUser = page.locator('.sakka-admin-user')
    await expect(adminUser).toBeVisible({ timeout: 5000 })
    await expect(adminUser).toContainText('e2e_admin')
  })

  test('edit link points to editor on post pages', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    const adminSection = page.locator('.sakka-admin-section')
    await expect(adminSection).toBeVisible({ timeout: 5000 })
    const editLink = adminSection.locator('.sakka-admin-link.primary')
    await expect(editLink).toHaveAttribute('href', '/_kanri/editor/example/general/hello-world')
    await expect(editLink).toContainText('Edit this page')
  })

  test('admin link points to space editor on space index', async ({ page }) => {
    await page.goto('/blogs/example/')
    const adminSection = page.locator('.sakka-admin-section')
    await expect(adminSection).toBeVisible({ timeout: 5000 })
    const editLink = adminSection.locator('.sakka-admin-link.primary')
    await expect(editLink).toHaveAttribute('href', '/_kanri/spaces/example')
    await expect(editLink).toContainText('Space settings')
  })

  test('dashboard link on home page (no edit target)', async ({ page }) => {
    await page.goto('/')
    const adminSection = page.locator('.sakka-admin-section')
    await expect(adminSection).toBeVisible({ timeout: 5000 })
    const editLink = adminSection.locator('.sakka-admin-link.primary')
    await expect(editLink).toHaveAttribute('href', '/_kanri/')
    await expect(editLink).toContainText('Dashboard')
  })

  test('rebuild button triggers build', async ({ page }) => {
    await page.goto('/')
    const adminSection = page.locator('.sakka-admin-section')
    await expect(adminSection).toBeVisible({ timeout: 5000 })
    const rebuild = adminSection.locator('.sakka-admin-rebuild')
    await rebuild.click()
    await expect(rebuild).toContainText('Done', { timeout: 10000 })
  })

  test('reader button gets admin-active class when authenticated', async ({ page }) => {
    await page.goto('/')
    const btn = page.locator('#reader-settings-btn')
    await expect(btn).toBeVisible({ timeout: 5000 })
    await expect(btn).toHaveClass(/admin-active/)
  })

  test('reader settings still work alongside admin controls', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    // Open the reader popover
    await page.locator('#reader-settings-btn').click()
    const popover = page.locator('#reader-settings-popover')
    await expect(popover).toBeVisible()

    // Reader controls should still be there
    const fontToggle = popover.locator('.setting-toggle[data-setting="font"]')
    await fontToggle.locator('button[data-val="serif"]').click()
    await expect(page.locator('html')).toHaveAttribute('data-font', 'serif')
  })
})

test.describe('Reader button — unauthenticated', () => {
  test.use({ storageState: { cookies: [], origins: [] } })

  test('reader button visible when not logged in', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.waitForLoadState('networkidle')
    await expect(page.locator('#reader-settings-btn')).toBeVisible()
  })

  test('no admin controls when not logged in', async ({ page }) => {
    await page.goto('/')
    await page.waitForLoadState('networkidle')
    await expect(page.locator('.sakka-admin-section')).not.toBeVisible()
  })

  test('reader button does NOT have admin-active class', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.waitForLoadState('networkidle')
    const btn = page.locator('#reader-settings-btn')
    await expect(btn).toBeVisible()
    await expect(btn).not.toHaveClass(/admin-active/)
  })
})

test.describe('Admin bar style setting in UI', () => {
  test('admin bar style dropdown visible in settings', async ({ page }) => {
    await page.goto('/_kanri/settings/preferences')
    await expect(page.getByText('Admin Toolbar')).toBeVisible()
  })
})
