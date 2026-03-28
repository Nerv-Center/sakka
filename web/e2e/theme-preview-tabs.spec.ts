import { test, expect } from '@playwright/test'

// The scope dropdown is a live preview filter, not a persisted setting.
// These tests verify the dynamic tab filtering behavior.
test.describe('Theme Editor - Preview tabs filter by page scope', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    // Wait for editor to load
    await expect(page.locator('[data-group-tabs]')).toBeVisible()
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
    // Change page scope to Homepage
    const scopeSelect = page.locator('select').filter({ hasText: 'All pages' })
    await scopeSelect.selectOption('homepage')

    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(1)
    await expect(page.locator('.preview-tab', { hasText: 'Homepage' })).toBeVisible()
  })

  test('login scope shows Login and Register tabs', async ({ page }) => {
    const scopeSelect = page.locator('select').filter({ hasText: 'All pages' })
    await scopeSelect.selectOption('login')

    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(2)
    await expect(page.locator('.preview-tab', { hasText: 'Login' })).toBeVisible()
    await expect(page.locator('.preview-tab', { hasText: 'Register' })).toBeVisible()
  })

  test('posts scope shows Blog, Wiki, Space tabs', async ({ page }) => {
    const scopeSelect = page.locator('select').filter({ hasText: 'All pages' })
    await scopeSelect.selectOption('posts')

    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(3)
    await expect(page.locator('.preview-tab', { hasText: 'Blog Post' })).toBeVisible()
    await expect(page.locator('.preview-tab', { hasText: 'Wiki Page' })).toBeVisible()
    await expect(page.locator('.preview-tab', { hasText: 'Space Index' })).toBeVisible()
  })

  test('invitation scope shows only Invitation tab', async ({ page }) => {
    const scopeSelect = page.locator('select').filter({ hasText: 'All pages' })
    await scopeSelect.selectOption('invitation')

    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(1)
    await expect(page.locator('.preview-tab', { hasText: 'Invitation' })).toBeVisible()
  })

  test('switching back to site-wide restores all tabs', async ({ page }) => {
    const scopeSelect = page.locator('select').filter({ hasText: 'All pages' })

    // Switch to homepage (1 tab)
    await scopeSelect.selectOption('homepage')
    await expect(page.locator('.preview-tab')).toHaveCount(1)

    // Switch back to site-wide (all tabs)
    await scopeSelect.selectOption('site')
    await expect(page.locator('.preview-tab')).toHaveCount(7)
  })
})
