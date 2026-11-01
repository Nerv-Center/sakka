import { test, expect } from './fixtures'

test.describe('Settings', () => {
  test('the Settings sidebar navigates between sections', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/general')
    await expect(page.getByRole('heading', { name: 'Deployment' })).toBeVisible()

    // Switch to Versions via the shell rail (buttons with stable testids)
    await page.getByTestId('kanri-view-git').click()
    await page.waitForURL('**/settings/git')
    await expect(page.getByRole('heading', { name: 'Version history' })).toBeVisible()

    // Switch back to General
    await page.getByTestId('kanri-view-general').click()
    await page.waitForURL('**/settings/general')
    await expect(page.getByRole('heading', { name: 'Deployment' })).toBeVisible()
  })

  test('Settings includes media processing', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/general')
    await expect(page.getByRole('heading', { name: 'Deployment' })).toBeVisible()

    // Switch to Media via the shell rail
    await page.getByTestId('kanri-view-media-settings').click()
    await page.waitForURL('**/settings/media')
    await expect(page.getByRole('heading', { name: 'Image conversion' })).toBeVisible()
  })

  test('Customize includes branding', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/general')
    await expect(page.getByRole('heading', { name: 'Deployment' })).toBeVisible()

    // Switch to Branding via the shell rail
    await page.getByTestId('kanri-tab-customize').click()
    await page.getByTestId('kanri-view-branding').click()
    await page.waitForURL('**/settings/branding')
    await expect(page.getByRole('heading', { name: 'Identity' })).toBeVisible()

    // Snippets has a direct link; Portal is a separate Customize view.
    await expect(page.getByRole('link', { name: 'Open Snippets' })).toBeVisible()
    await expect(page.locator('[data-setting-id="header.show_title"]')).toBeVisible()
    await page.getByTestId('kanri-view-portal').click()
    await page.waitForURL('**/admin/portal')
  })

  test('locale picker shows auto when the locale is unset', async ({ page, request }) => {
    const instance = await (await request.get('/api/settings/instance')).json()
    const previousLocale = instance.values['site.locale']
    try {
      expect((await request.patch('/api/settings/instance', { data: { 'site.locale': '' } })).ok()).toBe(true)
      await page.goto('/_kanri/admin/settings/identity')
      await expect(page.getByRole('heading', { name: 'Date formatting', exact: true })).toBeVisible()

      await expect(page.getByText('Language & region', { exact: true })).toBeVisible()
      await expect(page.locator('[data-setting-id="site.locale"] button', { hasText: 'Auto (browser default)' })).toBeVisible()
    } finally {
      expect((await request.patch('/api/settings/instance', { data: { 'site.locale': previousLocale } })).ok()).toBe(true)
    }
  })

  test('security tab shows WAN MFA warning for default config', async ({ page, request }) => {
    const instance = await (await request.get('/api/settings/instance')).json()
    const policyBefore = instance.values['security.mac_config'] ?? '{}'
    try {
      expect((await request.patch('/api/settings/instance', { data: { 'security.mac_config': '{}' } })).ok()).toBe(true)
      await page.goto('/_kanri/admin/settings/security')
      await expect(page.getByRole('heading', { name: 'Sign-in policies' })).toBeVisible()

      // After the 5->2-tier migration the only non-admin system role is `user`,
      // which defaults to all zones (incl. WAN) without MFA required.
      const warning = page.getByTestId('wan-mfa-warning')
      await expect(warning).toBeVisible()
      await expect(warning).toContainText('Internet sign-in does not require MFA')
      await expect(warning).toContainText('Accounts without MFA can sign in with a password alone')
    } finally {
      expect((await request.patch('/api/settings/instance', { data: { 'security.mac_config': policyBefore } })).ok()).toBe(true)
    }
  })

  test('security tab shows role disclosure sections', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/security')
    await expect(page.getByRole('heading', { name: 'Sign-in policies' })).toBeVisible()

    // Two system-tier roles after the 5->2-tier migration: admin + user.
    // Scope to <main> so /Admin/ doesn't also match the kanri "Admin" domain tab.
    const main = page.getByRole('main')
    await expect(main.getByRole('button', { name: /^Admin \d+\/3 networks allowed/ })).toBeVisible()
    await expect(main.getByRole('button', { name: /^User \d+\/3 networks allowed/ })).toBeVisible()

    // Admin can sign in from all networks, with MFA enforced on LAN and WAN.
    await expect(main.getByRole('button', { name: /Admin.*3\/3 networks allowed, 2 MFA required/ })).toBeVisible()
  })

  test('content tab exposes the site default post visibility control', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/content')

    // Regression: the site-wide default post visibility had no console control —
    // it existed in the data model (and an unmounted cascade surface) but an
    // instance admin had no live UI to set it. Confirm it now renders, reachable
    // on the Content tab, with the correct option set.
    await expect(page.getByText('Default Visibility')).toBeVisible()
    const control = page.locator('[data-setting-id="site.default_visibility"]')
    await expect(control).toBeVisible()
    // An empty stored value uses the application's default; explicit values
    // select the matching public or unlisted option.
    await expect(control.getByRole('radio', { checked: true })).toContainText(/Public|Unlisted|Default/)

    await expect(page.getByRole('button', { name: 'Save', exact: true })).toHaveCount(0)
  })
})
