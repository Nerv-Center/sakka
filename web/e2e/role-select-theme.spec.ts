import { test, expect } from './fixtures'
import { apiFetch, seedSpaceRole, tokenColour } from './_helpers'

// Members has no role select in your own row, so another member is needed.
let memberId = -1
test.beforeAll(async () => {
  const invitation = await apiFetch('/admin/invitations', {
    method: 'POST', body: JSON.stringify({ email: `role-select-${Date.now()}@example.com`, role: 'user' }),
  })
  expect(invitation.ok, await invitation.clone().text()).toBe(true)
  const { token } = await invitation.json() as { token: string }
  const registered = await apiFetch('/auth/register', {
    method: 'POST',
    body: JSON.stringify({ username: `e2e_role_select_${Date.now()}_${process.pid}`, password: 'test_password_123', invitation_token: token }),
  })
  expect(registered.ok, await registered.clone().text()).toBe(true)
  memberId = (await registered.json() as { user: { id: number } }).user.id
  expect((await seedSpaceRole(memberId, 'author')).ok).toBe(true)
})

test.afterAll(async () => {
  if (memberId === -1) return
  await apiFetch(`/admin/spaces/example/permissions/${memberId}`, { method: 'DELETE' })
  await apiFetch(`/admin/users/${memberId}`, { method: 'DELETE' })
})

for (const width of [1440, 540]) {
  for (const colorScheme of ['dark', 'light'] as const) {
    test(`role selects remain readable at ${width}px in ${colorScheme}`, async ({ page }, testInfo) => {
      await page.setViewportSize({ width, height: 900 })
      await page.emulateMedia({ colorScheme })
      for (const route of ['admin/users', 's/example/members']) {
        await page.goto(`/_kanri/${route}`)
        const roles = page.getByRole('combobox', { name: /^Role / })
        await expect(roles.first()).toBeVisible()
        for (const trigger of await roles.all()) {
          if (!await trigger.isVisible()) continue
          const foreground = await tokenColour(page, '--admin-fg', trigger.locator('xpath=..'))
          const label = trigger.locator('span').first()
          await expect.soft(label, `${route}: chosen role text`).toHaveCSS('color', foreground)
          const value = await label.textContent()
          await trigger.focus()
          await trigger.press('Enter')
          await expect(trigger).toHaveAttribute('aria-expanded', 'true')
          await trigger.press('Escape')
          await expect(trigger).toHaveAttribute('aria-expanded', 'false')
          await expect(label).toHaveText(value ?? '')
        }
        await page.screenshot({ path: testInfo.outputPath(`${route.replaceAll('/', '-')}-${width}-${colorScheme}.png`) })
      }
    })
  }
}

test('role select follows an explicit app theme that differs from the OS', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' })
  await page.addInitScript(() => localStorage.setItem('admin-theme-mode', 'dark'))
  await page.goto('/_kanri/admin/users')
  await expect(page.locator('html')).toHaveAttribute('data-admin-theme', 'dark')
  const trigger = page.getByRole('combobox', { name: /^Role / }).first()
  const foreground = await tokenColour(page, '--admin-fg', trigger.locator('xpath=..'))
  await expect(trigger.locator('span').first()).toHaveCSS('color', foreground)
  await expect(trigger.locator('span').first()).not.toHaveCSS('color', 'rgb(0, 0, 0)')
})
