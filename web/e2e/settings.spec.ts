import { test, expect } from './fixtures'

test.describe('Settings', () => {
  test('tabs navigate between sections', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/general')
    await expect(page.getByText('Site Identity')).toBeVisible()

    // Switch to Versions tab
    await page.getByRole('link', { name: 'Versions' }).click()
    await page.waitForURL('**/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()

    // Switch back to Site (scoped to main to avoid sidebar "View Site" link)
    await page.getByRole('main').getByRole('link', { name: 'General' }).click()
    await page.waitForURL('**/settings/general')
    await expect(page.getByText('Site Identity')).toBeVisible()
  })

  test('tabs include media section', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/general')
    await expect(page.getByText('Site Identity')).toBeVisible()

    // Switch to Media tab (scoped to main to avoid sidebar nav link)
    await page.getByRole('main').getByRole('link', { name: 'Media' }).click()
    await page.waitForURL('**/settings/media')
    await expect(page.getByRole('heading', { name: 'Image Conversion' })).toBeVisible()
  })

  test('tabs include branding section', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/general')
    await expect(page.getByText('Site Identity')).toBeVisible()

    // Switch to Branding tab (scoped to main to avoid sidebar nav link)
    await page.getByRole('main').getByRole('link', { name: 'Branding' }).click()
    await page.waitForURL('**/settings/branding')
    await expect(page.getByRole('heading', { name: 'Identity' })).toBeVisible()

    // Site tools cross-links to the pages that keep their own editors.
    await expect(page.getByRole('link', { name: /Open Portal/ })).toBeVisible()
    await expect(page.getByRole('link', { name: /Open Snippets/ })).toBeVisible()

    // The full load -> change -> dirty -> save -> persist round-trip is
    // covered deterministically in BrandingSettings.test.ts.
  })

  test('locale picker shows and defaults to auto', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/general')
    await expect(page.getByRole('heading', { name: 'Language' })).toBeVisible()

    // Site Language field should be visible with "Auto" placeholder
    await expect(page.getByText('Site Language')).toBeVisible()
    await expect(page.locator('button', { hasText: 'Auto (browser default)' }).first()).toBeVisible()
  })

  test('security tab shows WAN MFA warning for default config', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/security')
    await expect(page.getByRole('heading', { name: 'Access Control Policies' })).toBeVisible()

    // After the 5->2-tier migration the only non-admin system role is `user`,
    // which defaults to all zones (incl. WAN) without MFA required.
    const warning = page.getByTestId('wan-mfa-warning')
    await expect(warning).toBeVisible()
    await expect(warning).toContainText('Insecure WAN access')
    await expect(warning).toContainText('User can access from WAN without MFA required')
  })

  test('security tab shows role disclosure sections', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/security')
    await expect(page.getByRole('heading', { name: 'Access Control Policies' })).toBeVisible()

    // Two system-tier roles after the 5->2-tier migration: admin + user.
    // Scope to <main> so /Admin/ doesn't also match the kanri "Admin" domain tab.
    const main = page.getByRole('main')
    await expect(main.getByRole('button', { name: /Admin/ })).toBeVisible()
    await expect(main.getByRole('button', { name: /User/ })).toBeVisible()

    // Admin defaults to local-only (1 of 3 zones).
    await expect(main.getByRole('button', { name: /Admin.*1\/3/ })).toBeVisible()
  })

  test('content tab exposes the site default post visibility control', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/content')

    // Regression: the site-wide default post visibility had no console control —
    // it existed in the data model (and an unmounted cascade surface) but an
    // instance admin had no live UI to set it. Confirm it now renders, reachable
    // on the Content tab, with the correct option set.
    await expect(page.getByText('Default Visibility')).toBeVisible()
    const control = page.getByTestId('default-visibility')
    await expect(control).toBeVisible()
    // Renders with a concrete value (Public by default; a space/instance may
    // override it). Assert on the trigger only — the custom SearchSelect
    // duplicates the value text between its trigger and the open dropdown.
    await expect(control.locator('button.select-trigger')).toContainText(/Public|Unlisted/)

    // The full load -> change -> dirty -> save -> persist round-trip is covered
    // deterministically in ContentSettings.test.ts; driving the custom
    // SearchSelect dropdown plus the teleported SaveFooter is unreliable headless.
  })
})
