import { test, expect } from './fixtures'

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

  test('login page shows the さ mark and keeps Sign in readable on any accent', async ({ page }) => {
    await page.goto('/_kanri/login')
    await expect(page.locator('.auth-card .logo')).toHaveText('さ')

    const signIn = page.getByRole('button', { name: /^sign in$/i })
    const white = /^(color\(srgb-linear 1 1 1\)|rgb\(255, 255, 255\))$/
    const black = /^(color\(srgb-linear 0 0 0\)|rgb\(0, 0, 0\))$/
    const cases: Array<[string, RegExp]> = [['#2563eb', white], ['#60a5fa', black], ['#f5d90a', black]]
    for (const [accent, expected] of cases) {
      await page.locator('.auth-card').evaluate((el, value) => el.style.setProperty('--accent', value, 'important'), accent)
      const colour = await signIn.evaluate(el => getComputedStyle(el).color)
      expect(colour, `Sign in text on ${accent}`).toMatch(expected)
    }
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
  // Sign out via the account menu on the rail (Profile / Sign out). The item
  // calls useAuth.logout(), which deletes the session server-side, clears the
  // cookie, and routes to /login — the full UI workflow a user performs.
  test('signing out from the account menu clears the session', async ({ page }) => {
    // Log in fresh (noAuth context, so no pre-existing session).
    await page.goto('/_kanri/login')
    await page.getByLabel('Username').fill('e2e_admin')
    await page.getByLabel('Password').fill('e2e_password_123')
    await page.getByRole('button', { name: /^sign in$/i }).click()
    await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/, { timeout: 8_000 })

    // Open the account menu and sign out.
    await page.getByTestId('kanri-rail-account').click()
    await page.getByTestId('kanri-account-signout').click()
    await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })

    // Session is gone — navigating to a protected page stays bounced to /login.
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
