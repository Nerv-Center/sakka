import { test, expect, type Page } from '@playwright/test'

/** Select a page scope from the SearchSelect dropdown in the theme editor toolbar. */
async function selectScope(page: Page, label: string) {
  // The scope picker is a SearchSelect button in the toolbar
  const toolbar = page.locator('.ui-toolbar')
  const trigger = toolbar.locator('.select-trigger')
  await trigger.click()
  // Click the option inside the SearchSelect dropdown (z-50 floating panel)
  const dropdown = page.locator('.z-50.rounded-lg')
  await dropdown.getByText(label, { exact: true }).click()
}

// The scope dropdown is a live preview filter, not a persisted setting.
// These tests verify the dynamic tab filtering behavior.
test.describe('Theme Editor - Preview tabs filter by page scope', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/_kanri/themes/vanilla-base')
    // Wait for editor to load
    await expect(page.locator('.activity-bar')).toBeVisible()
  })

  test('all tabs visible when page scope is site-wide (default)', async ({ page }) => {
    // Default scope is "All pages" — all preview tabs should show
    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(7)
    await expect(page.getByRole('button', { name: 'Homepage' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Blog Post' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Login' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Invitation' })).toBeVisible()
  })

  test('homepage scope shows only Homepage tab', async ({ page }) => {
    await selectScope(page, 'Homepage')

    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(1)
    await expect(page.locator('.preview-tab', { hasText: 'Homepage' })).toBeVisible()
  })

  test('login scope shows Login and Register tabs', async ({ page }) => {
    await selectScope(page, 'Login / Register')

    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(2)
    await expect(page.locator('.preview-tab', { hasText: 'Login' })).toBeVisible()
    await expect(page.locator('.preview-tab', { hasText: 'Register' })).toBeVisible()
  })

  test('posts scope shows Blog, Wiki, Space tabs', async ({ page }) => {
    await selectScope(page, 'Posts')

    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(3)
    await expect(page.locator('.preview-tab', { hasText: 'Blog Post' })).toBeVisible()
    await expect(page.locator('.preview-tab', { hasText: 'Wiki Page' })).toBeVisible()
    await expect(page.locator('.preview-tab', { hasText: 'Space Index' })).toBeVisible()
  })

  test('invitation scope shows only Invitation tab', async ({ page }) => {
    await selectScope(page, 'Invitation landing')

    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(1)
    await expect(page.locator('.preview-tab', { hasText: 'Invitation' })).toBeVisible()
  })

  test('switching back to site-wide restores all tabs', async ({ page }) => {
    // Switch to homepage (1 tab)
    await selectScope(page, 'Homepage')
    await expect(page.locator('.preview-tab')).toHaveCount(1)

    // Switch back to site-wide (all tabs)
    await selectScope(page, 'All pages (site-wide)')
    await expect(page.locator('.preview-tab')).toHaveCount(7)
  })
})
