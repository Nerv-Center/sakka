import { test, expect } from '@playwright/test'

test.describe('Profile Page', () => {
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
  test('TOTP setup button starts enrollment flow', async ({ page }) => {
    await page.goto('/_kanri/profile')
    await page.getByRole('button', { name: /set up authenticator/i }).click()
    // Should show the secret key and confirmation code input
    await expect(page.getByPlaceholder('000000')).toBeVisible({ timeout: 5_000 })
    await expect(page.getByRole('button', { name: /confirm/i })).toBeVisible()
  })

})
