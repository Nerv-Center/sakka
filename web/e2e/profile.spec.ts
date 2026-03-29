import { test, expect } from '@playwright/test'

test.describe('Profile Page', () => {
  // smoke test
  test('shows account info section', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await expect(page.getByText('Account')).toBeVisible()
    await expect(page.getByText('Username')).toBeVisible()
    await expect(page.getByText('Role')).toBeVisible()
    await expect(page.locator('.font-mono', { hasText: 'e2e_admin' })).toBeVisible()
  })

  // smoke test
  test('shows passkeys section with add button', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await expect(page.getByRole('heading', { name: 'Passkeys' })).toBeVisible()
    await expect(page.getByRole('button', { name: /add passkey/i })).toBeVisible()
  })

  // smoke test
  test('add passkey button reveals name form', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await page.getByRole('button', { name: /add passkey/i }).click()
    await expect(page.getByPlaceholder(/passkey name/i)).toBeVisible()
    await expect(page.getByRole('button', { name: 'Register' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Cancel' })).toBeVisible()
  })

  // smoke test
  test('cancel hides passkey name form', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await page.getByRole('button', { name: /add passkey/i }).click()
    await expect(page.getByPlaceholder(/passkey name/i)).toBeVisible()
    await page.getByRole('button', { name: 'Cancel' }).click()
    await expect(page.getByPlaceholder(/passkey name/i)).not.toBeVisible()
  })

  // smoke test
  test('empty passkeys shows "no passkeys" message', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await expect(page.getByText(/no passkeys registered/i)).toBeVisible()
  })

  // smoke test
  test('shows two-factor authentication section', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await expect(page.getByRole('heading', { name: /two-factor/i })).toBeVisible()
  })

  // smoke test
  test('TOTP not enrolled shows setup button', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await expect(page.getByText(/no authenticator app configured/i)).toBeVisible()
    await expect(page.getByRole('button', { name: /set up authenticator/i })).toBeVisible()
  })

  // smoke test
  test('TOTP setup button starts enrollment flow', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await page.getByRole('button', { name: /set up authenticator/i }).click()
    // Should show the secret key and confirmation code input
    await expect(page.getByPlaceholder('000000')).toBeVisible({ timeout: 5_000 })
    await expect(page.getByRole('button', { name: /confirm/i })).toBeVisible()
  })

  // smoke test
  test('navigable via sidebar profile link', async ({ page }) => {
    await page.goto('/_kanri/')
    await page.locator('a[href*="profile"]').click()
    await page.waitForURL('**/profile')
    await expect(page.getByText('Account')).toBeVisible()
  })
})
