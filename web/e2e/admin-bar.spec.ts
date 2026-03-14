import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

async function triggerBuild(request: any) {
  const res = await request.post(`${API}/build`)
  if (!res.ok()) {
    const body = await res.text()
    throw new Error(`Build failed (${res.status()}): ${body}`)
  }
}

test.describe('Admin bar — authenticated (floating)', () => {
  test.beforeAll(async ({ request }) => {
    // Ensure floating style is set
    await request.put(`${API}/settings`, {
      data: { admin_bar_style: 'floating' },
    })
    await triggerBuild(request)
  })

  test('floating bar appears on home page', async ({ page }) => {
    await page.goto('/')
    // Wait for admin bar JS to run and validate auth
    const bar = page.locator('#sakka-bar-floating')
    await expect(bar).toBeVisible({ timeout: 5000 })
  })

  test('floating bar shows username', async ({ page }) => {
    await page.goto('/')
    const bar = page.locator('#sakka-bar-floating')
    await expect(bar).toBeVisible({ timeout: 5000 })
    // Open the panel
    await bar.locator('.sakka-bar-toggle').click()
    await expect(bar.locator('.sakka-bar-user')).toContainText('e2e_admin')
  })

  test('reader settings button hidden when admin bar active', async ({ page }) => {
    await page.goto('/')
    const bar = page.locator('#sakka-bar-floating')
    await expect(bar).toBeVisible({ timeout: 5000 })
    // The standalone reader settings button should be hidden
    await expect(page.locator('#reader-settings-btn')).not.toBeVisible()
  })

  test('edit link points to editor on post pages', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    const bar = page.locator('#sakka-bar-floating')
    await expect(bar).toBeVisible({ timeout: 5000 })
    // Open panel
    await bar.locator('.sakka-bar-toggle').click()
    const editLink = bar.locator('.sakka-bar-edit-link')
    await expect(editLink).toHaveAttribute('href', '/_kanri/editor/example/general/hello-world')
    await expect(editLink).toContainText('Edit this page')
  })

  test('admin link points to space editor on space index', async ({ page }) => {
    await page.goto('/blogs/example/')
    const bar = page.locator('#sakka-bar-floating')
    await expect(bar).toBeVisible({ timeout: 5000 })
    await bar.locator('.sakka-bar-toggle').click()
    const editLink = bar.locator('.sakka-bar-edit-link')
    await expect(editLink).toHaveAttribute('href', '/_kanri/spaces/example')
    await expect(editLink).toContainText('Space settings')
  })

  test('dashboard link on home page (no edit target)', async ({ page }) => {
    await page.goto('/')
    const bar = page.locator('#sakka-bar-floating')
    await expect(bar).toBeVisible({ timeout: 5000 })
    await bar.locator('.sakka-bar-toggle').click()
    const editLink = bar.locator('.sakka-bar-edit-link')
    await expect(editLink).toHaveAttribute('href', '/_kanri/')
    await expect(editLink).toContainText('Dashboard')
  })

  test('rebuild button triggers build', async ({ page }) => {
    await page.goto('/')
    const bar = page.locator('#sakka-bar-floating')
    await expect(bar).toBeVisible({ timeout: 5000 })
    await bar.locator('.sakka-bar-toggle').click()
    const rebuild = bar.locator('.sakka-bar-rebuild')
    await rebuild.click()
    // Should show "Done" after successful build
    await expect(rebuild).toContainText('Done', { timeout: 10000 })
  })

  test('reader settings work inside admin bar panel', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    const bar = page.locator('#sakka-bar-floating')
    await expect(bar).toBeVisible({ timeout: 5000 })
    await bar.locator('.sakka-bar-toggle').click()

    // Click serif font toggle
    const fontToggle = bar.locator('.sakka-bar-reader-toggle[data-setting="font"]')
    await fontToggle.locator('button[data-val="serif"]').click()

    // Verify the data attribute was applied to <html>
    await expect(page.locator('html')).toHaveAttribute('data-font', 'serif')
  })
})

test.describe('Admin bar — strip variant', () => {
  test.afterAll(async ({ request }) => {
    // Restore floating style
    await request.put(`${API}/settings`, {
      data: { admin_bar_style: 'floating' },
    })
    await triggerBuild(request)
  })

  test('strip bar appears when style is set to strip', async ({ page, request }) => {
    await request.put(`${API}/settings`, {
      data: { admin_bar_style: 'strip' },
    })
    await triggerBuild(request)

    await page.goto('/')
    const bar = page.locator('#sakka-bar-strip')
    await expect(bar).toBeVisible({ timeout: 5000 })
    // Floating bar should NOT be visible
    await expect(page.locator('#sakka-bar-floating')).not.toBeVisible()
  })

  test('strip bar shows edit link on post page', async ({ page, request }) => {
    await request.put(`${API}/settings`, {
      data: { admin_bar_style: 'strip' },
    })
    await triggerBuild(request)

    await page.goto('/blogs/example/general/hello-world/')
    const bar = page.locator('#sakka-bar-strip')
    await expect(bar).toBeVisible({ timeout: 5000 })
    const editLink = bar.locator('.sakka-bar-edit')
    await expect(editLink).toHaveAttribute('href', '/_kanri/editor/example/general/hello-world')
  })

  test('strip bar adds body padding', async ({ page, request }) => {
    await request.put(`${API}/settings`, {
      data: { admin_bar_style: 'strip' },
    })
    await triggerBuild(request)

    await page.goto('/')
    const bar = page.locator('#sakka-bar-strip')
    await expect(bar).toBeVisible({ timeout: 5000 })
    // Body should have the strip-active class
    await expect(page.locator('body')).toHaveClass(/sakka-bar-strip-active/)
  })
})

test.describe('Admin bar — unauthenticated', () => {
  test.use({ storageState: { cookies: [], origins: [] } })

  test('admin bar not visible when not logged in', async ({ page }) => {
    await page.goto('/')
    // Wait for page to fully load
    await page.waitForLoadState('networkidle')
    // Neither bar should be visible — they have hidden attribute
    await expect(page.locator('#sakka-bar-floating')).toBeHidden()
    await expect(page.locator('#sakka-bar-strip')).toBeHidden()
  })

  test('reader settings button still works when not logged in', async ({ page }) => {
    await page.goto('/blogs/example/general/hello-world/')
    await page.waitForLoadState('networkidle')
    // Reader settings button should be visible (not hidden by admin bar)
    await expect(page.locator('#reader-settings-btn')).toBeVisible()
  })
})

test.describe('Admin bar style setting in UI', () => {
  test.afterAll(async ({ request }) => {
    await request.put(`${API}/settings`, {
      data: { admin_bar_style: 'floating' },
    })
    await triggerBuild(request)
  })

  test('admin bar style dropdown visible in settings', async ({ page }) => {
    await page.goto('/_kanri/settings/preferences')
    await expect(page.getByText('Admin Toolbar')).toBeVisible()
    await expect(page.locator('select').filter({ hasText: 'Floating button' })).toBeVisible()
  })

  test('change admin bar style and save', async ({ page, request }) => {
    await page.goto('/_kanri/settings/preferences')

    // Change to strip
    const select = page.locator('select').filter({ hasText: 'Floating button' }).first()
    await select.selectOption('strip')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })

    // Verify via API
    const res = await request.get(`${API}/settings`)
    const data = await res.json()
    expect(data.runtime_settings['site.admin_bar_style']).toBe('strip')

    // Restore
    await request.put(`${API}/settings`, {
      data: { admin_bar_style: 'floating' },
    })
  })
})
