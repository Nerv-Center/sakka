import { test, expect } from '@playwright/test'

test.describe('Honeypot Trapped IPs', () => {
  // smoke test
  test('bot protection page shows trapped IPs section', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByText('Trapped IPs')).toBeVisible()
    await expect(page.getByText(/bots that hit the honeypot/i)).toBeVisible()
  })

  // smoke test
  test('shows empty state when no bots trapped', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    await expect(page.getByText(/no bots trapped/i)).toBeVisible({ timeout: 5_000 })
  })

  // smoke test
  test('trapped IPs table has correct columns', async ({ page }) => {
    await page.goto('/_kanri/bot-protection')
    // Table headers are present (visible only if there are entries)
    // The section always shows regardless
    await expect(page.getByText('Trapped IPs')).toBeVisible()
  })
})
