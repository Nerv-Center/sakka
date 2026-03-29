import { test, expect } from '@playwright/test'

test.describe('Bot Protection Settings', () => {
  test('navigates to bot protection page', async ({ page }) => {
    await page.goto('/_kanri/settings/general')
    await expect(page.getByText('Site Identity')).toBeVisible()

    // Click bot protection sidebar link
    await page.getByRole('link', { name: 'Bot Protection' }).click()
    await page.waitForURL('**/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()
  })

  test('shows tier cards with Standard selected by default', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

    // All four tier labels should be visible
    await expect(page.getByText('Open', { exact: true })).toBeVisible()
    await expect(page.getByText('Standard', { exact: false })).toBeVisible()
    await expect(page.getByText('Restrictive', { exact: true })).toBeVisible()
    await expect(page.getByText('Lockdown', { exact: true })).toBeVisible()

    // Standard tier's detail panel should be visible (it's the default)
    await expect(page.getByText('Disallow 28 known AI bots')).toBeVisible()
    await expect(page.getByText('noai, noimageai')).toBeVisible()
  })

  test('save footer hidden when no changes', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

    // Sticky save footer should not be visible when nothing changed
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('selecting a different tier enables save', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

    // Select Restrictive
    await page.getByText('Restrictive', { exact: true }).click()

    // Save should now be enabled
    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled()

    // Restrictive detail panel should show
    await expect(page.getByText('403 Forbidden')).toBeVisible()
    await expect(page.getByText('Active — auto-bans bad IPs')).toBeVisible()
  })

  test('lockdown warning appears only for lockdown tier', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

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
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

    // Open tier
    await page.getByText('Open', { exact: true }).click()
    await expect(page.getByText('Allow all')).toBeVisible()

    // Lockdown tier
    await page.getByText('Lockdown', { exact: true }).click()
    await expect(page.getByText('Blocked + tarpitted')).toBeVisible()
    await expect(page.getByText('garbage HTML maze')).toBeVisible()
  })

  test('saves tier change and persists across reload', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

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
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

    for (const tier of ['Open', 'Restrictive', 'Lockdown']) {
      await page.getByText(tier, { exact: true }).click()
      await page.getByRole('button', { name: 'Save' }).click()
      await expect(page.getByText('Saved')).toBeVisible()

      await page.reload()
      // The selected tier's card should show its details
      await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()
    }

    // Restore to Standard
    await page.getByText('Standard', { exact: false }).click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()
  })

  test('robots.txt preview opens and shows content', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

    // Preview should be collapsed initially
    const previewToggle = page.getByText('Preview generated robots.txt')
    await expect(previewToggle).toBeVisible()

    // robots.txt content should not be visible yet
    await expect(page.getByText('User-agent:')).not.toBeVisible()

    // Open the preview
    await previewToggle.click()

    // Should show robots.txt content (Standard policy blocks AI bots)
    await expect(page.getByText('User-agent:')).toBeVisible()
    await expect(page.getByText('Disallow: /')).toBeVisible()
  })

  test('canary verification tool visible for non-Open tiers', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

    // Standard tier — canary tool should be visible
    await expect(page.getByText('Canary token verification')).toBeVisible()

    // Open tier — canary tool should disappear
    await page.getByText('Open', { exact: true }).click()
    await expect(page.getByText('Canary token verification')).not.toBeVisible()

    // Switch back to Standard
    await page.getByText('Standard', { exact: false }).click()
    await expect(page.getByText('Canary token verification')).toBeVisible()
  })

  test('canary verification reports no token for plain text', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByRole('heading', { name: 'Bot Protection', level: 1 })).toBeVisible()

    // Open canary verification panel
    await page.getByText('Canary token verification').click()

    // Paste plain text with no canary
    await page.getByPlaceholder('Paste scraped HTML or text here...').fill('Just some normal text without any watermark.')

    // Verify button should be enabled
    await page.getByRole('button', { name: 'Verify' }).click()

    // Should report no token found
    await expect(page.getByText('No canary token found')).toBeVisible()
  })
})
