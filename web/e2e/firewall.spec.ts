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

    // Before enabling: threshold, Tor/VPN toggles should not be visible
    await expect(page.getByText('Block Threshold')).not.toBeVisible()

    // Enable firewall
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    // Now controls should appear
    await expect(page.getByText('Block Threshold')).toBeVisible()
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

  test('discard reverts changes', async ({ page }) => {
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

    // Stats cards should not be visible when disabled
    await expect(page.getByText('Blocked (Reputation)')).not.toBeVisible()
    await expect(page.getByText('Cache Hit Rate')).not.toBeVisible()
  })

  test('threshold slider has correct range labels', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable to see threshold
    await page.locator('.toggle-switch, [class*="peer"]').first().click()

    await expect(page.getByText('Aggressive (0)')).toBeVisible()
    await expect(page.getByText('Recommended (80)')).toBeVisible()
    await expect(page.getByText('Lenient (100)')).toBeVisible()
  })
})
