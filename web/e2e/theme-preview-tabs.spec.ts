import { test, expect } from './fixtures'

// The theme editor's preview is a double-buffered FixturePreview with a fixed
// set of page tabs (Homepage / Blog / Wiki / Space / Login / Register /
// Invitation). The earlier "scope dropdown filters the visible tabs" behaviour
// was removed: the toolbar scope selector now chooses which token scope you edit
// (All pages / Homepage / a space), and all preview tabs stay available
// regardless. These tests verify the surviving behaviour — every tab is present
// and the active tab follows the user's selection.
test.describe('Theme Editor - Preview tabs', () => {
  // Live-preview editor loads compile HTML server-side; run serially so we don't
  // saturate the shared test server's preview pipeline.
  test.describe.configure({ mode: 'serial' })

  test.beforeEach(async ({ page }) => {
    await page.goto('/_kanri/admin/themes/vanilla-base/edit')
    await expect(page.locator('.activity-bar')).toBeVisible()
  })

  test('all seven page tabs are present', async ({ page }) => {
    const tabs = page.locator('.preview-tab')
    await expect(tabs).toHaveCount(7)
    for (const label of ['Homepage', 'Blog post', 'Wiki page', 'Space index', 'Login', 'Register', 'Invitation']) {
      await expect(page.locator('.preview-tab', { hasText: label })).toBeVisible()
    }
  })

  test('selecting a tab marks it active', async ({ page }) => {
    // Blog post is the default active tab.
    await expect(page.locator('.preview-tab-active')).toHaveText('Blog post')

    await page.locator('.preview-tab', { hasText: 'Login' }).click()
    await expect(page.locator('.preview-tab', { hasText: 'Login' })).toHaveClass(/preview-tab-active/)
    await expect(page.locator('.preview-tab', { hasText: 'Blog post' })).not.toHaveClass(/preview-tab-active/)

    await page.locator('.preview-tab', { hasText: 'Homepage' }).click()
    await expect(page.locator('.preview-tab', { hasText: 'Homepage' })).toHaveClass(/preview-tab-active/)
    await expect(page.locator('.preview-tab', { hasText: 'Login' })).not.toHaveClass(/preview-tab-active/)
  })

  test('the toolbar scope selector offers token scopes, not page scopes', async ({ page }) => {
    // The scope selector chooses which token scope is edited; it does not filter
    // the preview tabs. It always offers All pages and any scope that renders
    // with this theme (Homepage / a space).
    const trigger = page.locator('.ui-toolbar .select-trigger')
    await expect(trigger).toBeVisible()
    await trigger.click()
    const choices = page.getByRole('listbox', { name: 'All pages' })
    await expect(choices.getByRole('option', { name: 'All pages', exact: true })).toBeVisible()
    await expect(choices.getByRole('option', { name: 'Homepage', exact: true })).toBeVisible()
    await expect(choices.getByRole('option', { name: 'Blog post', exact: true })).toHaveCount(0)

    // Tabs remain unaffected by the scope selector being open.
    await expect(page.locator('.preview-tab')).toHaveCount(7)
  })
})
