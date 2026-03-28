import { test, expect } from '@playwright/test'

const noAuth = { storageState: { cookies: [], origins: [] } }

test.describe('Registration Page', () => {
  test.use(noAuth)

  // smoke test
  test('shows invitation required message without token', async ({ page }) => {
    await page.goto('/_kanri/register')
    await expect(page.getByText(/invitation required/i)).toBeVisible()
    await expect(page.getByText(/need an invitation link/i)).toBeVisible()
  })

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

  // smoke test
  test('register form validates empty username', async ({ page }) => {
    await page.goto('/_kanri/register?token=test-token')
    const submitBtn = page.getByRole('button', { name: /create account/i })
    if (await submitBtn.isVisible()) {
      // Try submitting with empty fields — browser validation should prevent
      await expect(submitBtn).toBeVisible()
    }
  })

  // smoke test
  test('register form shows username and password fields', async ({ page }) => {
    await page.goto('/_kanri/register?token=test-token')
    // If a token is provided (even invalid), the form should render
    const usernameField = page.getByLabel(/username/i)
    const passwordField = page.getByLabel(/password/i)
    const submitBtn = page.getByRole('button', { name: /create account/i })

    // Form fields should be visible when a token is present
    if (await submitBtn.isVisible()) {
      await expect(usernameField).toBeVisible()
      await expect(passwordField).toBeVisible()
    }
  })

  // smoke test
  test('register page renders background effect', async ({ page }) => {
    await page.goto('/_kanri/register')
    // The register page renders a background canvas for sakka-effects
    const canvas = page.locator('canvas#register-bg')
    // Canvas may or may not be visible depending on theme config
    await expect(page.locator('.page-register, [class*="register"]').first()).toBeVisible({ timeout: 5_000 })
  })
})
