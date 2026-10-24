import { test, expect } from './fixtures'

// The Assign dialog's Login row saves an assignment the login page reads.

const THEME = 'e2e-assign-login'

test.describe('Theme Assign dialog', () => {
  test.afterAll(async ({ request }) => {
    await request.delete('/api/theme-assignments/login')
    await request.delete(`/api/themes/${THEME}`)
  })

  test('ticking Login makes the login page use the theme', async ({ page, request }) => {
    expect((await request.post('/api/themes', { data: { name: THEME, from: 'vanilla-base' } })).ok()).toBe(true)
    const loginTheme = async () => ((await (await request.get('/api/auth/login-theme')).json()) as { theme: string }).theme
    expect(await loginTheme()).not.toBe(THEME)

    await page.goto('/_kanri/admin/themes')
    const card = page.locator('.theme-card').filter({ has: page.locator('.theme-name', { hasText: new RegExp(`^${THEME}$`) }) })
    await card.getByTitle('Assign to scopes').click()
    const dialog = page.getByRole('dialog')
    await dialog.locator('.assign-row', { hasText: 'Login' }).click()
    // The row turns active once the save and the reload of the assignments
    // finish; only then is the absence of an error meaningful.
    await expect(dialog.locator('.assign-row', { hasText: 'Login' })).toHaveClass(/assign-row-active/)
    await expect(dialog.getByRole('alert')).toHaveCount(0)

    await expect.poll(loginTheme).toBe(THEME)
  })
})
