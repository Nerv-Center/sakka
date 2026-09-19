import { test, expect } from './fixtures'

test.describe('Bot Protection Settings', () => {
  test.beforeEach(async ({ request }) => {
    const flags = await request.patch('/api/settings/instance', { data: { 'crawler.policy': 'custom', 'crawler.ai_403': false } })
    expect(flags.ok(), `${flags.status()}: ${await flags.text()}`).toBe(true)
    const reset = await request.patch('/api/settings/instance', { data: { 'crawler.policy': 'standard' } })
    expect(reset.ok()).toBe(true)
  })
  test.afterEach(async ({ request }) => {
    const reset = await request.patch('/api/settings/instance', { data: { 'crawler.policy': 'standard' } })
    expect(reset.ok(), `${reset.status()}: ${await reset.text()}`).toBe(true)
  })

  test('navigates to bot protection from the admin shell', async ({ page }) => {
    await page.goto('/_kanri/admin/dashboard')
    await page.getByTestId('kanri-tab-admin').click()
    await page.getByTestId('kanri-view-bot-protection').click()
    await page.waitForURL('**/settings/bot-protection')
    await expect(page.getByTestId('radio-card-standard')).toHaveAttribute('aria-checked', 'true')
  })

  test('shows five policies with preset flags disabled', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/bot-protection')
    for (const policy of ['open', 'standard', 'restrictive', 'lockdown', 'custom']) {
      await expect(page.getByTestId(`radio-card-${policy}`)).toBeVisible()
    }
    await expect(page.getByTestId('radio-card-standard')).toHaveAttribute('aria-checked', 'true')
    await expect(page.locator('[data-setting-id="crawler.honeypot"]').getByRole('switch')).toBeDisabled()
  })

  test('selecting a policy saves immediately and survives reload', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/bot-protection')
    await page.getByTestId('radio-card-restrictive').click()
    await expect(page.locator('[data-setting-id="crawler.policy"]')).toHaveAttribute('data-state', 'idle')
    await page.reload()
    await expect(page.getByTestId('radio-card-restrictive')).toHaveAttribute('aria-checked', 'true')
    await expect(page.getByRole('button', { name: 'Save', exact: true })).toHaveCount(0)
  })

  test('lockdown warning follows the selected policy', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/bot-protection')
    await expect(page.getByText('removes your site from search engines')).not.toBeVisible()
    await page.getByTestId('radio-card-lockdown').click()
    await expect(page.getByText('removes your site from search engines')).toBeVisible()
    await page.getByTestId('radio-card-open').click()
    await expect(page.getByText('removes your site from search engines')).not.toBeVisible()
  })

  test('custom policy enables individually persisted protections', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/bot-protection')
    await page.getByTestId('radio-card-custom').click()
    const row = page.locator('[data-setting-id="crawler.ai_403"]')
    await expect(row.getByRole('switch')).toBeEnabled()
    const initial = await row.getByRole('switch').isChecked()
    await row.getByRole('switch').click()
    await expect(row).toHaveAttribute('data-state', 'idle')
    await page.reload()
    await expect(row.getByRole('switch')).toBeChecked({ checked: !initial })
  })

  test('robots.txt preview opens and shows generated content', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/bot-protection')
    await page.getByText('Preview generated robots.txt').click()
    await expect(page.getByText('User-agent:')).toBeVisible()
    await expect(page.getByText('Disallow: /')).toBeVisible()
  })

  test('canary verification reports no token for plain text', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/bot-protection')
    await page.getByText('Canary token verification').click()
    await page.getByPlaceholder('Paste scraped HTML or text here...').fill('Plain text without a watermark.')
    await page.getByRole('button', { name: 'Verify' }).click()
    await expect(page.getByText('No canary token found')).toBeVisible()
  })
})
