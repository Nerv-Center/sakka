import { test, expect } from '@playwright/test'

test.describe.configure({ mode: 'serial' })

test.describe('Firewall Page', () => {
  // smoke test
  test('navigates to firewall via sidebar', async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('link', { name: 'Firewall' }).click()
    await page.waitForURL('**/firewall')
    await expect(page.getByRole('heading', { name: 'Firewall' })).toBeVisible()
  })

  // smoke test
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
    await page.getByRole('switch').first().click()
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Now controls should appear
    await expect(page.getByText('Sensitivity')).toBeVisible()
    await expect(page.getByText('Block Tor')).toBeVisible()
    await expect(page.getByText('Block VPN')).toBeVisible()

    // Save and wait for confirmation
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Verify via API that the setting was persisted
    const settingsRes = await page.request.get('/api/settings')
    const settings = await settingsRes.json() as { runtime_settings: Record<string, string> }
    expect(settings.runtime_settings['security.ip_reputation_enabled']).toBe('true')

    // Verify in-page: navigate away and back to force component remount
    await page.goto('/_kanri/dashboard')
    await page.goto('/_kanri/firewall')
    await page.waitForLoadState('networkidle')
    // Toggle must still be ON and controls visible after fresh load
    await expect(page.getByRole('switch').first()).toHaveAttribute('aria-checked', 'true')
    await expect(page.getByText('Sensitivity')).toBeVisible()
    await expect(page.getByText('Block Tor')).toBeVisible()
    await expect(page.getByText('Block VPN')).toBeVisible()

    // Cleanup: disable firewall and save
    await page.getByRole('switch').first().click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('toggling a setting shows save footer', async ({ page }) => {
    await page.goto('/_kanri/firewall')
    await expect(page.getByText('Enable Firewall')).toBeVisible()

    // No unsaved changes initially
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Toggle enable
    await page.getByRole('switch').first().click()

    // Save footer should appear
    await expect(page.getByText('Unsaved changes')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled()

    // Save and wait for confirmation
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    await page.goto('/_kanri/firewall')
    await page.waitForLoadState('networkidle')
    // Firewall is now enabled — controls should be visible
    await expect(page.getByText('Sensitivity')).toBeVisible()

    // Cleanup: disable firewall and save
    await page.getByRole('switch').first().click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('discard reverts changes and hides footer', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Toggle enable to create dirty state
    await page.getByRole('switch').first().click()
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Discard
    await page.getByRole('button', { name: 'Discard' }).click()

    // Footer should disappear
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Navigate away and back to verify original state is intact (firewall still disabled)
    await page.goto('/_kanri/dashboard')
    await page.goto('/_kanri/firewall')
    await page.waitForLoadState('networkidle')
    await expect(page.getByText('Sensitivity')).not.toBeVisible()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  // smoke test
  test('provider status shows not configured when no keys', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable firewall to see provider status
    await page.getByRole('switch').first().click()

    // Should show providers as not configured
    await expect(page.getByText('AbuseIPDB')).toBeVisible()
    await expect(page.getByText('CrowdSec').first()).toBeVisible()
    await expect(page.getByText('Not configured').first()).toBeVisible()
  })

  // smoke test
  test('dashboard not visible when firewall disabled', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Stats cards and data source toggle should not be visible when disabled
    await expect(page.getByText('Reputation', { exact: true })).not.toBeVisible()
    await expect(page.getByRole('button', { name: 'Live' })).not.toBeVisible()
  })

  // smoke test
  test('dashboard appears when firewall enabled', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable firewall
    await page.getByRole('switch').first().click()

    // Stats cards should appear
    await expect(page.getByText('Reputation', { exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: /Allowed/, exact: false }).first()).toBeVisible()

    // Live/History toggle should appear
    await expect(page.getByRole('button', { name: 'Live' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'History' })).toBeVisible()
  })

  // smoke test
  test('sensitivity slider has correct range labels', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable to see sensitivity
    await page.getByRole('switch').first().click()

    await expect(page.getByText('Lenient (0)')).toBeVisible()
    await expect(page.getByText('Recommended (20)')).toBeVisible()
    await expect(page.getByText('Aggressive (100)')).toBeVisible()
  })

  // smoke test
  test('live/history toggle switches data source', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable firewall
    await page.getByRole('switch').first().click()

    // Default is Live — empty state shown when no blocks recorded
    await expect(page.getByText('since last restart')).toBeVisible()

    // Switch to History
    await page.getByRole('button', { name: 'History' }).click()
    await expect(page.getByText('No persistent blocks recorded yet')).toBeVisible()

    // Switch back to Live
    await page.getByRole('button', { name: 'Live' }).click()
    await expect(page.getByText('since last restart')).toBeVisible()
  })

  // smoke test
  test('allow & block lists section visible', async ({ page }) => {
    await page.goto('/_kanri/firewall')
    await expect(page.getByText('Allow & Block Lists')).toBeVisible()
    // Open the disclosure section (starts collapsed)
    await page.getByRole('button', { name: /Allow.*Block Lists/ }).click({ force: true })
    await expect(page.getByText('Always Allow')).toBeVisible()
    await expect(page.getByText('Always Block')).toBeVisible()
  })

  // smoke test
  test('allow & block lists shows entry counts', async ({ page }) => {
    await page.goto('/_kanri/firewall')
    // Header right shows counts
    await expect(page.getByText(/\d+ allowed, \d+ blocked/)).toBeVisible()
  })

  test('can add and remove allowlist entry', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Open the disclosure section to access the inputs
    await page.getByRole('button', { name: /Allow.*Block Lists/ }).click()

    // Add an IP to the allowlist
    const allowInput = page.locator('input[placeholder="IP or CIDR"]').first()
    await allowInput.fill('203.0.113.50')
    await page.getByRole('button', { name: 'Add' }).first().click()

    // Should appear in the list
    await expect(page.getByText('203.0.113.50')).toBeVisible()

    // Verify via API that the entry was persisted
    const addResponse = await page.request.get('/api/admin/firewall/allowlist')
    const afterAdd = await addResponse.json() as Array<{ ip: string }>
    expect(afterAdd.some(e => e.ip === '203.0.113.50')).toBe(true)

    // Remove it — the remove button uses an icon (i-carbon-close), no text
    const entry = page.locator('text=203.0.113.50').locator('..')
    await entry.hover()
    await entry.locator('button:has(.i-carbon-close)').click()

    // Should be gone from UI
    await expect(page.getByText('203.0.113.50')).not.toBeVisible()

    // Verify via API that the entry was removed
    const removeResponse = await page.request.get('/api/admin/firewall/allowlist')
    const afterRemove = await removeResponse.json() as Array<{ ip: string }>
    expect(afterRemove.some(e => e.ip === '203.0.113.50')).toBe(false)
  })

  // smoke test
  test('layer status badges show when enabled', async ({ page }) => {
    await page.goto('/_kanri/firewall')

    // Enable firewall
    await page.getByRole('switch').first().click()

    // Layer badges should be visible
    await expect(page.getByText('Reputation: OFF')).toBeVisible()
    await expect(page.getByText('Tor: OFF')).toBeVisible()
    await expect(page.getByText('VPN: OFF')).toBeVisible()
  })
})

test.describe('Settings > Integrations', () => {
  // smoke test
  test('integrations tab visible in settings', async ({ page }) => {
    await page.goto('/_kanri/settings')
    await expect(page.getByText('Integrations')).toBeVisible()
  })

  // smoke test
  test('shows provider sections', async ({ page }) => {
    await page.goto('/_kanri/settings/integrations')
    await expect(page.getByText('AbuseIPDB')).toBeVisible()
    await expect(page.getByRole('heading', { name: 'CrowdSec' })).toBeVisible()
    await expect(page.getByText('GeoIP Database')).toBeVisible()
  })

  // smoke test
  test('shows not configured badges when no keys', async ({ page }) => {
    await page.goto('/_kanri/settings/integrations')
    const badges = page.getByText('Not configured')
    await expect(badges.first()).toBeVisible()
  })
})
