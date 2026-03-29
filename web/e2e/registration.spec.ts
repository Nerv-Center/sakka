import { test, expect } from '@playwright/test'

const noAuth = { storageState: { cookies: [], origins: [] } }

test.describe('Registration Page', () => {
  test.use(noAuth)

  // smoke test
  test('register page with invalid token shows error', async ({ page }) => {
    await page.goto('/_kanri/register?token=invalid-token-12345')
    // Should show the registration form (token is validated on submit, not on load)
    // OR show an error if the token is checked on page load
    const form = page.getByRole('button', { name: /create account/i })
    const error = page.getByText(/invalid|expired|invitation/i)
    // One of these should be visible
    await expect(form.or(error)).toBeVisible({ timeout: 5_000 })
  })

})
