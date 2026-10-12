import { test, expect } from './fixtures'

for (const width of [1440, 540]) {
  for (const colorScheme of ['dark', 'light'] as const) {
    test(`native role selectors remain readable at ${width}px in ${colorScheme}`, async ({ page }, testInfo) => {
      await page.setViewportSize({ width, height: 900 })
      await page.emulateMedia({ colorScheme })
      for (const route of ['admin/users', 's/example/members']) {
        await page.goto(`/_kanri/${route}`)
        const roles = page.locator('select:visible').filter({ has: page.locator('option[value="admin"], option[value="space-admin"]') })
        await expect(roles.first()).toBeVisible()
        for (const select of await roles.all()) {
          const colors = await select.evaluate(el => {
            const style = getComputedStyle(el)
            const sample = document.createElement('span')
            sample.style.color = 'var(--admin-fg)'
            el.parentElement!.append(sample)
            const foreground = getComputedStyle(sample).color
            sample.remove()
            return { foreground, actual: style.color, background: style.backgroundColor,
              optionColor: getComputedStyle(el.querySelector('option')!).color }
          })
          expect.soft(colors.actual, `${route}: selected text`).toBe(colors.foreground)
          expect.soft(colors.optionColor, `${route}: option text`).toBe(colors.foreground)
          await expect.soft(select, `${route}: native popup theme`).toHaveCSS('color-scheme', colorScheme)
          const value = await select.inputValue()
          await select.focus()
          await select.press('Alt+ArrowDown')
          await select.press('Escape')
          await expect(select).toHaveValue(value)
        }
        await page.screenshot({ path: testInfo.outputPath(`${route.replaceAll('/', '-')}-${width}-${colorScheme}.png`) })
      }
    })
  }
}

test('native picker follows an explicit app theme that differs from the OS', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' })
  await page.addInitScript(() => localStorage.setItem('admin-theme-mode', 'dark'))
  await page.goto('/_kanri/admin/users')
  await expect(page.locator('html')).toHaveAttribute('data-admin-theme', 'dark')
  const role = page.locator('select:visible').filter({ has: page.locator('option[value="admin"]') }).first()
  await expect(role).toHaveCSS('color-scheme', 'dark')
  await expect(role).not.toHaveCSS('color', 'rgb(0, 0, 0)')
})
