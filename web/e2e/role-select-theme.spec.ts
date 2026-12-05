import { test, expect } from './fixtures'
import { tokenColour } from './_helpers'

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
