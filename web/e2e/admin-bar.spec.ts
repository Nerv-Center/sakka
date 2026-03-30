import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

async function triggerBuild(request: any) {
  for (let attempt = 0; attempt < 5; attempt++) {
    const res = await request.post(`${API}/build`)
    if (res.ok()) return
    if (attempt < 4) await new Promise(r => setTimeout(r, 2000 * (attempt + 1)))
    else {
      const body = await res.text()
      throw new Error(`Build failed after 5 attempts (${res.status()}): ${body}`)
    }
  }
}

test.describe('Reader button — all visitors', () => {
  test.use({ storageState: { cookies: [], origins: [] } })

  // Static pages need a build to exist — trigger once for the group
  test.beforeAll(async ({ request }) => {
    await triggerBuild(request)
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
})
