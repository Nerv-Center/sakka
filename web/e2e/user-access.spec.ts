import { randomUUID } from 'node:crypto'
import { expect, test as base, workerServer } from './fixtures'

const test = base.extend<{
  account: { id: number; username: string }
  adminTheme: (theme: string) => Promise<void>
}>({
  account: async ({ request }, use) => {
    const username = `accessfixtureaccountwithlongname${randomUUID().replaceAll('-', '')}`
    const invitation = await request.post('/api/admin/invitations', { data: { role: 'user' } })
    expect(invitation.ok()).toBe(true)
    const { token } = await invitation.json() as { token: string }
    // Keep the new account's registration cookie out of the admin request fixture.
    const registration = await fetch(`${workerServer().baseURL}/api/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username, password: 'access-fixture-password-123', invitation_token: token }),
    })
    expect(registration.ok).toBe(true)
    const { user: { id } } = await registration.json() as { user: { id: number } }
    try {
      await use({ id, username })
    } finally {
      expect((await request.delete(`/api/admin/users/${id}`)).ok()).toBe(true)
    }
  },
  adminTheme: async ({ request }, use) => {
    const settings = await request.get('/api/settings/user')
    expect(settings.ok()).toBe(true)
    const { values } = await settings.json() as { values: Record<string, string> }
    const setTheme = async (theme: string) => {
      expect((await request.patch('/api/settings/user', { data: { 'admin-theme-mode': theme } })).ok()).toBe(true)
    }
    try {
      await use(setTheme)
    } finally {
      await setTheme(values['admin-theme-mode'] ?? 'auto')
    }
  },
})

for (const { theme, width, rowSelector } of [
  { theme: 'light', width: 1440, rowSelector: 'tbody tr' },
  { theme: 'dark', width: 390, rowSelector: '.data-card' },
]) {
  test(`an administrator can disable and enable an account at ${width}px in ${theme} mode`, async ({ page, account, adminTheme }) => {
    const { id, username } = account
    await adminTheme(theme)
    await page.setViewportSize({ width, height: 844 })
    await page.goto('/_kanri/admin/users')
    await expect(page.locator(`[data-admin-theme="${theme}"]`).first()).toBeAttached()

    const row = page.locator(rowSelector).filter({ has: page.getByText(username, { exact: true }) })
    const admin = page.locator(rowSelector).filter({ has: page.getByText('e2e_admin', { exact: true }) })
    const action = (verb: 'Disable' | 'Enable') => row.getByRole('button', { name: `${verb} account ${username}` })
    const dialog = (verb: 'Disable' | 'Enable') => page.getByRole('dialog', { name: `${verb} account` })
    const status = row.getByText('Disabled', { exact: true })

    await expect(admin).toBeVisible()
    await expect(admin.getByRole('button', { name: /^(Disable|Enable) account/ })).toHaveCount(0)
    await expect(action('Disable').locator('.i-carbon-locked')).toBeVisible()
    await expect(action('Disable')).toHaveText(width === 390 ? 'Disable' : '')

    let writes = 0
    let releaseFailure!: () => void
    const delayedFailure = new Promise<void>(resolve => { releaseFailure = resolve })
    const accessRoute = `**/api/admin/users/${id}/access`
    await page.route(accessRoute, async route => {
      writes += 1
      if (writes === 1) {
        await delayedFailure
        await route.abort()
      } else {
        await route.continue()
      }
    })

    await action('Disable').click()
    const disable = dialog('Disable')
    await expect(disable.getByText('This signs them out.', { exact: true })).toBeVisible()
    await expect(disable.getByText('Their API tokens are revoked and their scheduled posts are blocked.', { exact: true })).toBeVisible()
    await expect(disable.locator('code')).toHaveText(username)
    expect.soft(await disable.evaluate(el => el.scrollWidth - el.clientWidth), 'Disable dialog overflow').toBeLessThanOrEqual(0)
    await disable.getByRole('button', { name: 'Cancel' }).click()
    await expect(disable).toBeHidden()
    await expect(status).toHaveCount(0)
    expect(writes).toBe(0)

    await action('Disable').click()
    const confirmDisable = disable.getByTestId('confirm-modal-confirm')
    await expect(confirmDisable).toHaveClass(/btn-danger/)
    try {
      await confirmDisable.click()
      await expect(confirmDisable).toBeDisabled()
      await expect(disable.getByRole('button', { name: 'Cancel' })).toBeDisabled()
      await page.keyboard.press('Escape')
      await expect(disable).toBeVisible()
      await expect(status).toHaveCount(0)
    } finally {
      releaseFailure()
    }

    await expect(disable.getByRole('alert')).toHaveText('Could not disable this account. Try again.')
    await expect(status).toHaveCount(0)
    await confirmDisable.click()
    await expect(disable).toBeHidden()
    await expect(status).toBeVisible()
    await expect(admin.getByText('Disabled', { exact: true })).toHaveCount(0)
    await expect(action('Enable').locator('.i-carbon-unlocked')).toBeVisible()
    await expect(action('Enable')).toHaveText(width === 390 ? 'Enable' : '')

    await page.reload()
    await expect(status).toBeVisible()
    await action('Enable').click()
    const enable = dialog('Enable')
    await expect(enable.getByText('They can sign in again.', { exact: true })).toBeVisible()
    await expect(enable.getByText('Revoked API tokens stay revoked.', { exact: true })).toBeVisible()
    await expect(enable.locator('code')).toHaveText(username)
    expect.soft(await enable.evaluate(el => el.scrollWidth - el.clientWidth), 'Enable dialog overflow').toBeLessThanOrEqual(0)
    const confirmEnable = enable.getByRole('button', { name: 'Enable', exact: true })
    await expect(confirmEnable).toHaveClass(/btn-primary/)
    await confirmEnable.click()
    await expect(enable).toBeHidden()
    await expect(action('Disable')).toBeVisible()
    await expect(status).toHaveCount(0)
    expect(writes).toBe(3)

    await page.reload()
    await expect(action('Disable')).toBeVisible()
    await expect(status).toHaveCount(0)
  })
}
