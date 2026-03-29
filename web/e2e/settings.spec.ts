import { test, expect } from '@playwright/test'
import { pickSearchSelect } from './helpers'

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

  test('locale setting saves and persists', async ({ page }) => {
    await page.goto('/_kanri/settings/general')
    await expect(page.getByRole('heading', { name: 'Language' })).toBeVisible()

    // Pick German locale
    await pickSearchSelect(page, 'Auto (browser default)', 'Deutsch')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()

    // Reload and verify it persisted
    await page.reload()
    await expect(page.locator('button', { hasText: 'Deutsch' }).first()).toBeVisible()

    // Restore to Auto
    await pickSearchSelect(page, 'Deutsch', 'Auto')
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()
  })

  test('save settings persists changes', async ({ page }) => {
    await page.goto('/_kanri/settings')
    await page.waitForURL('**/settings/general')

    // Change the title
    const titleInput = page.locator('input').first()
    await titleInput.clear()
    await titleInput.fill('Updated Test Blog')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()

    // Reload and verify
    await page.reload()
    await expect(page.locator('input').first()).toHaveValue('Updated Test Blog')

    // Restore original value
    await page.locator('input').first().clear()
    await page.locator('input').first().fill('Test Blog')
    await page.getByRole('button', { name: 'Save' }).click()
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
