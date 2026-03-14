import { test, expect } from '@playwright/test'
import { pickSearchSelect } from './helpers'

test.describe('Settings', () => {
  test('shows site settings', async ({ page }) => {
    await page.goto('/_kanri/settings')
    await page.waitForURL('**/settings/site')
    await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible()
    await expect(page.getByText('Site Identity')).toBeVisible()

    // Title should be populated from sakka.toml
    const titleInput = page.locator('input').first()
    await expect(titleInput).toHaveValue('Test Blog')
  })

  test('tabs navigate between sections', async ({ page }) => {
    await page.goto('/_kanri/settings/site')
    await expect(page.getByText('Site Identity')).toBeVisible()

    // Switch to Versions tab
    await page.getByRole('link', { name: 'Versions' }).click()
    await page.waitForURL('**/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()

    // Switch back to Site (scoped to main to avoid sidebar "View Site" link)
    await page.getByRole('main').getByRole('link', { name: 'Site' }).click()
    await page.waitForURL('**/settings/site')
    await expect(page.getByText('Site Identity')).toBeVisible()
  })

  test('tabs include media section', async ({ page }) => {
    await page.goto('/_kanri/settings/site')
    await expect(page.getByText('Site Identity')).toBeVisible()

    // Switch to Media tab (scoped to main to avoid sidebar nav link)
    await page.getByRole('main').getByRole('link', { name: 'Media' }).click()
    await page.waitForURL('**/settings/media')
    await expect(page.getByRole('heading', { name: 'Storage Backend' })).toBeVisible()
  })

  test('media tab shows backend selector', async ({ page }) => {
    await page.goto('/_kanri/settings/media')
    await expect(page.getByRole('heading', { name: 'Storage Backend' })).toBeVisible()

    // Local should be selected by default (SearchSelect trigger shows label)
    await expect(page.locator('button', { hasText: 'Local filesystem' }).first()).toBeVisible()

    // S3 configuration section should not be visible
    await expect(page.getByText('S3 Configuration')).not.toBeVisible()
  })

  test('media tab shows restart hint', async ({ page }) => {
    await page.goto('/_kanri/settings/media')
    await expect(page.getByRole('heading', { name: 'Storage Backend' })).toBeVisible()

    // Should show restart hint
    await expect(page.getByText('requires a server restart')).toBeVisible()
  })

  test('media tab save footer hidden when clean', async ({ page }) => {
    await page.goto('/_kanri/settings/media')
    await expect(page.getByRole('heading', { name: 'Storage Backend' })).toBeVisible()

    // Save footer should not be visible when nothing changed
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Verify local backend is shown
    await expect(page.locator('button', { hasText: 'Local filesystem' }).first()).toBeVisible()
  })

  test('locale picker shows and defaults to auto', async ({ page }) => {
    await page.goto('/_kanri/settings/preferences')
    await expect(page.getByRole('heading', { name: 'Display' })).toBeVisible()

    // Language & Region field should be visible with "Auto" placeholder
    await expect(page.getByText('Language & Region')).toBeVisible()
    await expect(page.locator('button', { hasText: 'Auto (browser default)' }).first()).toBeVisible()
  })

  test('locale setting saves and persists', async ({ page }) => {
    await page.goto('/_kanri/settings/preferences')
    await expect(page.getByRole('heading', { name: 'Display' })).toBeVisible()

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
    await page.waitForURL('**/settings/site')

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
})
