import { test, expect } from '@playwright/test'

test.describe('Settings', () => {
  test('tabs navigate between sections', async ({ page }) => {
    await page.goto('/_kanri/settings/general')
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
    await page.goto('/_kanri/settings/general')
    await expect(page.getByText('Site Identity')).toBeVisible()

    // Switch to Media tab (scoped to main to avoid sidebar nav link)
    await page.getByRole('main').getByRole('link', { name: 'Media' }).click()
    await page.waitForURL('**/settings/media')
    await expect(page.getByRole('heading', { name: 'Image Conversion' })).toBeVisible()
  })

  test('locale picker shows and defaults to auto', async ({ page }) => {
    await page.goto('/_kanri/settings/general')
    await expect(page.getByRole('heading', { name: 'Language' })).toBeVisible()

    // Site Language field should be visible with "Auto" placeholder
    await expect(page.getByText('Site Language')).toBeVisible()
    await expect(page.locator('button', { hasText: 'Auto (browser default)' }).first()).toBeVisible()
  })

  test('security tab shows WAN MFA warning for default config', async ({ page }) => {
    await page.goto('/_kanri/settings/security')
    await expect(page.getByRole('heading', { name: 'Access Control Policies' })).toBeVisible()

    // Default config has Editor + Author on WAN without MFA required
    const warning = page.getByTestId('wan-mfa-warning')
    await expect(warning).toBeVisible()
    await expect(warning).toContainText('Insecure WAN access')
    await expect(warning).toContainText('Editor can access from WAN without MFA required')
    await expect(warning).toContainText('Author can access from WAN without MFA required')
  })

  test('security tab shows role disclosure sections', async ({ page }) => {
    await page.goto('/_kanri/settings/security')
    await expect(page.getByRole('heading', { name: 'Access Control Policies' })).toBeVisible()

    // Three role sections
    await expect(page.getByRole('button', { name: /Admin/ })).toBeVisible()
    await expect(page.getByRole('button', { name: /Editor/ })).toBeVisible()
    await expect(page.getByRole('button', { name: /Author/ })).toBeVisible()

    // Admin defaults to 1/3 zones (only local)
    await expect(page.getByRole('button', { name: /Admin.*1\/3/ })).toBeVisible()
  })
})
