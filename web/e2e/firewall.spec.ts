import { test, expect } from '@playwright/test'

test.describe('Firewall Page', () => {
  test('navigates to firewall via sidebar', async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('link', { name: 'Firewall' }).click()
    await page.waitForURL('**/firewall')
    await expect(page.getByRole('heading', { name: 'Firewall' })).toBeVisible()
  })

  test('shows configuration section', async ({ page }) => {
    await page.goto('/_kanri/firewall')
    await expect(page.getByText('Configuration')).toBeVisible()
    await expect(page.getByText('Enable Firewall')).toBeVisible()
  })

  test('enable toggle shows controls when turned on', async ({ page }) => {
    await page.goto('/_kanri/firewall')
    await expect(page.getByText('Enable Firewall')).toBeVisible()

    // Before enabling: sensitivity, Tor/VPN toggles should not be visible
    await expect(page.getByText('Sensitivity')).not.toBeVisible()

    // Enable firewall
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    // Now controls should appear
    await expect(page.getByText('Sensitivity')).toBeVisible()
    await expect(page.getByText('Block Tor')).toBeVisible()
    await expect(page.getByText('Block VPN')).toBeVisible()
  })

  test('toggling a setting shows save footer', async ({ page }) => {
    await page.goto('/_kanri/firewall')
    await expect(page.getByText('Enable Firewall')).toBeVisible()

    // No unsaved changes initially
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Toggle enable
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    // Save footer should appear
    await expect(page.getByText('Unsaved changes')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled()
  })

  test('discard reverts changes and hides footer', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Toggle enable to create dirty state
    await page.locator('.toggle-switch, [class*="peer"]').first().click()
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Discard
    await page.getByRole('button', { name: 'Discard' }).click()

    // Footer should disappear
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('provider status shows not configured when no keys', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable firewall to see provider status
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    // Should show providers as not configured
    await expect(page.getByText('AbuseIPDB')).toBeVisible()
    await expect(page.getByText('CrowdSec')).toBeVisible()
    await expect(page.getByText('Not configured').first()).toBeVisible()
  })

  test('dashboard not visible when firewall disabled', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Stats cards and data source toggle should not be visible when disabled
    await expect(page.getByText('Reputation', { exact: true })).not.toBeVisible()
    await expect(page.getByRole('button', { name: 'Live' })).not.toBeVisible()
  })

  test('dashboard appears when firewall enabled', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable firewall
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    // Stats cards should appear
    await expect(page.getByText('Reputation', { exact: true })).toBeVisible()
    await expect(page.getByText('Allowed')).toBeVisible()

    // Live/History toggle should appear
    await expect(page.getByRole('button', { name: 'Live' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'History' })).toBeVisible()
  })

  test('sensitivity slider has correct range labels', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable to see sensitivity
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    await expect(page.getByText('Lenient (0)')).toBeVisible()
    await expect(page.getByText('Recommended (20)')).toBeVisible()
    await expect(page.getByText('Aggressive (100)')).toBeVisible()
  })

  test('live/history toggle switches data source', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable firewall
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    // Default is Live
    await expect(page.getByText('since last restart')).toBeVisible()

    // Switch to History
    await page.getByRole('button', { name: 'History' }).click()
    await expect(page.getByText('survives restarts')).toBeVisible()

    // Switch back to Live
    await page.getByRole('button', { name: 'Live' }).click()
    await expect(page.getByText('since last restart')).toBeVisible()
  })

  test('allow & block lists section visible', async ({ page }) => {
    await page.goto('/_kanri/firewall')
    await expect(page.getByText('Allow & Block Lists')).toBeVisible()
    await expect(page.getByText('Always Allow')).toBeVisible()
    await expect(page.getByText('Always Block')).toBeVisible()
  })

  test('allow & block lists shows entry counts', async ({ page }) => {
    await page.goto('/_kanri/firewall')
    // Header right shows counts
    await expect(page.getByText(/\d+ allowed, \d+ blocked/)).toBeVisible()
  })

  test('can add and remove allowlist entry', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Add an IP to the allowlist
    const allowInput = page.locator('input[placeholder="IP or CIDR"]').first()
    await allowInput.fill('203.0.113.50')
    await page.getByRole('button', { name: 'Add' }).first().click()

    // Should appear in the list
    await expect(page.getByText('203.0.113.50')).toBeVisible()

    // Remove it
    const entry = page.locator('text=203.0.113.50').locator('..')
    await entry.hover()
    await entry.getByRole('button', { name: 'x' }).click()

    // Should be gone
    await expect(page.getByText('203.0.113.50')).not.toBeVisible()
  })

  test('layer status badges show when enabled', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable firewall
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    // Layer badges should be visible
    await expect(page.getByText('Reputation: OFF')).toBeVisible()
    await expect(page.getByText('Tor: OFF')).toBeVisible()
    await expect(page.getByText('VPN: OFF')).toBeVisible()
  })
})

test.describe('Settings > Integrations', () => {
  test('integrations tab visible in settings', async ({ page }) => {
    await page.goto('/_kanri/settings')
    await expect(page.getByText('Integrations')).toBeVisible()
  })

  test('shows provider sections', async ({ page }) => {
    await page.goto('/_kanri/settings/integrations')
    await expect(page.getByText('AbuseIPDB')).toBeVisible()
    await expect(page.getByText('CrowdSec')).toBeVisible()
    await expect(page.getByText('GeoIP Database')).toBeVisible()
  })

  test('shows not configured badges when no keys', async ({ page }) => {
    await page.goto('/_kanri/settings/integrations')
    const badges = page.getByText('Not configured')
    await expect(badges.first()).toBeVisible()
  })
})
