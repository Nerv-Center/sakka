import { test, expect } from '@playwright/test'

// Tests that verify unauthenticated behaviour must run without the default
// storageState (which pre-injects the admin token). Override per describe block.
const noAuth = { storageState: { cookies: [], origins: [] } }

test.describe('Auth guard — unauthenticated', () => {
  test.use(noAuth)

  test('redirects to /login when no token is present', async ({ page }) => {
    await page.goto('/_kanri/')
    await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })
  })

  test('login page shows passkey button and password form', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/login')
    await expect(page.getByRole('button', { name: /sign in with passkey/i })).toBeVisible()
    await expect(page.getByLabel('Username')).toBeVisible()
    await expect(page.getByLabel('Password')).toBeVisible()
    await expect(page.getByRole('button', { name: /^sign in$/i })).toBeVisible()
  })

  test('password login succeeds and redirects to dashboard', async ({ page }) => {
    await page.goto('/_kanri/login')
    await page.getByLabel('Username').fill('e2e_admin')
    await page.getByLabel('Password').fill('e2e_password_123')
    await page.getByRole('button', { name: /^sign in$/i }).click()
    // After login an admin lands on the admin console dashboard
    // (landingForUser → /admin/dashboard for system admins).
    await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/, { timeout: 8_000 })
    await expect(page.getByRole('heading', { name: 'Dashboard' })).toBeVisible()
  })

  test('wrong password shows error message', async ({ page }) => {
    await page.goto('/_kanri/login')
    await page.getByLabel('Username').fill('e2e_admin')
    await page.getByLabel('Password').fill('wrong-password')
    await page.getByRole('button', { name: /^sign in$/i }).click()
    // Error banner should appear; we remain on /login.
    await expect(page.getByText(/invalid|credentials|password|failed/i)).toBeVisible({ timeout: 5_000 })
    await expect(page).toHaveURL(/\/login/)

    // Verify login actually failed — navigating to a protected page redirects
    // back to /login (the HttpOnly cookie is not accessible from JS).
    await page.goto('/_kanri/')
    await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })
  })

  // Logout test uses its own fresh login so the shared storageState session
  // token stays valid for the authenticated tests below.
  //
  // NOTE: the kanri shell has no visible "Sign out" control — the account rail
  // button routes to /profile, and ProfilePage has no sign-out action. The
  // logout capability lives only in the API (POST /auth/logout) + useAuth, so
  // we drive logout through that real mechanism: it deletes the session
  // server-side and clears the cookie, exactly what a sign-out button would
  // call. The security property under test — that ending the session bounces a
  // protected route to /login — is verified end-to-end regardless.
  test('logout clears the session and a protected route bounces to /login', async ({ page }) => {
    // Log in fresh (noAuth context, so no pre-existing session).
    await page.goto('/_kanri/login')
    await page.getByLabel('Username').fill('e2e_admin')
    await page.getByLabel('Password').fill('e2e_password_123')
    await page.getByRole('button', { name: /^sign in$/i }).click()
    await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/, { timeout: 8_000 })

    // Sign out via the real logout endpoint, in the page's own context so the
    // HttpOnly session cookie is sent (and cleared) here. Deletes the session
    // row server-side, so the cookie is dead even if the browser keeps a copy.
    const status = await page.evaluate(async () => {
      const res = await fetch('/api/auth/logout', { method: 'POST', credentials: 'include' })
      return res.status
    })
    expect(status).toBe(204)

    // Session is gone — navigating to a protected page redirects to /login
    // (the auth guard's /me check now returns 401).
    await page.goto('/_kanri/')
    await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })
  })
})

test.describe('Auth guard — authenticated', () => {
  // Default storageState (from playwright.config.ts) provides the admin token.

  test('profile page shows passkeys section', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/profile')
    // Use getByRole to avoid strict-mode ambiguity with partial text matches.
    await expect(page.getByRole('heading', { name: 'Passkeys' })).toBeVisible()
    await expect(page.getByRole('button', { name: /add passkey/i })).toBeVisible()
  })

  test('sidebar shows username', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/')
    // The account rail button shows the user's initial avatar; the full username
    // lives in its title, and it routes to /profile. Wait for loadUser().
    const account = page.getByTestId('kanri-rail-account')
    await expect(account).toBeVisible({ timeout: 8_000 })
    await expect(account).toHaveAttribute('title', /e2e_admin/)
  })
})
