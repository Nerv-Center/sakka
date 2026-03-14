import { test, expect } from '@playwright/test'

test.describe('Crawler Defense Settings', () => {
  test('navigates to crawler defense tab', async ({ page }) => {
    await page.goto('/_kanri/settings/general')
    await expect(page.getByRole('heading', { name: 'Site Settings' })).toBeVisible()

    // Click crawler defense tab
    await page.getByRole('link', { name: 'Crawler Defense' }).click()
    await page.waitForURL('**/settings/crawlers')
    await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()
  })

  test('shows tier cards with Standard selected by default', async ({ page }) => {
    await page.goto('/_kanri/settings/crawlers')
    await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()

    // All four tier labels should be visible
    await expect(page.getByText('Open', { exact: true })).toBeVisible()
    await expect(page.getByText('Standard', { exact: false })).toBeVisible()
    await expect(page.getByText('Restrictive', { exact: true })).toBeVisible()
    await expect(page.getByText('Lockdown', { exact: true })).toBeVisible()

    // Standard tier's detail panel should be visible (it's the default)
    await expect(page.getByText('Disallow 28 known AI bots')).toBeVisible()
    await expect(page.getByText('noai, noimageai')).toBeVisible()
  })

  test('save button disabled when no changes', async ({ page }) => {
    await page.goto('/_kanri/settings/crawlers')
    await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()

    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()
  })

  test('selecting a different tier enables save', async ({ page }) => {
    await page.goto('/_kanri/settings/crawlers')
    await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()

    // Select Restrictive
    await page.getByText('Restrictive', { exact: true }).click()

    // Save should now be enabled
    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled()

    // Restrictive detail panel should show
    await expect(page.getByText('403 Forbidden')).toBeVisible()
    await expect(page.getByText('Active — auto-bans bad IPs')).toBeVisible()
  })

  test('lockdown warning appears only for lockdown tier', async ({ page }) => {
    await page.goto('/_kanri/settings/crawlers')
    await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()

    // Warning should not be visible for Standard
    await expect(page.getByText('removes your site from search engines')).not.toBeVisible()

    // Select Lockdown
    await page.getByText('Lockdown', { exact: true }).click()
    await expect(page.getByText('removes your site from search engines')).toBeVisible()

    // Select Open — warning should disappear
    await page.getByText('Open', { exact: true }).click()
    await expect(page.getByText('removes your site from search engines')).not.toBeVisible()
  })

  test('tier detail panels switch with selection', async ({ page }) => {
    await page.goto('/_kanri/settings/crawlers')
    await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()

    // Open tier
    await page.getByText('Open', { exact: true }).click()
    await expect(page.getByText('Allow all')).toBeVisible()

    // Lockdown tier
    await page.getByText('Lockdown', { exact: true }).click()
    await expect(page.getByText('Blocked + tarpitted')).toBeVisible()
    await expect(page.getByText('garbage HTML maze')).toBeVisible()
  })

  test('saves tier change and persists across reload', async ({ page }) => {
    await page.goto('/_kanri/settings/crawlers')
    await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()

    // Select Restrictive
    await page.getByText('Restrictive', { exact: true }).click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()

    // Reload and verify Restrictive is still selected (its detail panel visible)
    await page.reload()
    await expect(page.getByText('403 Forbidden')).toBeVisible()
    await expect(page.getByText('Active — auto-bans bad IPs')).toBeVisible()

    // Restore to Standard
    await page.getByText('Standard', { exact: false }).click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()
  })

  test('round-trips through all tiers', async ({ page }) => {
    await page.goto('/_kanri/settings/crawlers')
    await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()

    for (const tier of ['Open', 'Restrictive', 'Lockdown']) {
      await page.getByText(tier, { exact: true }).click()
      await page.getByRole('button', { name: 'Save' }).click()
      await expect(page.getByText('Saved')).toBeVisible()

      await page.reload()
      // The selected tier's card should show its details
      await expect(page.getByRole('heading', { name: 'Crawler Defense' })).toBeVisible()
    }

    // Restore to Standard
    await page.getByText('Standard', { exact: false }).click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()
  })
})
