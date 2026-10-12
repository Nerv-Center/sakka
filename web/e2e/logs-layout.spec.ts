import { test, expect } from './fixtures'

test('log messages stay readable in narrow panels', async ({ page }, testInfo) => {
  for (const colorScheme of ['dark', 'light'] as const) {
    await page.emulateMedia({ colorScheme })
    for (const width of [493, 320]) {
      await page.setViewportSize({ width, height: 1000 })
      await page.goto('/_kanri/admin/logs?category=audit&search=role_ceiling')
      const message = page.getByText('role_ceiling set to space-admin', { exact: false }).first()
      await expect(message).toBeVisible()
      await message.scrollIntoViewIfNeeded()
      await expect(message).toBeInViewport({ ratio: 1 })
      expect(await message.evaluate(el => {
        const rect = el.getBoundingClientRect()
        return rect.width > 100 && rect.right <= window.innerWidth && el.scrollWidth <= el.clientWidth
      })).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`logs-${colorScheme}-${width}.png`) })
    }
  }
})

test('desktop logs use labelled columns and keyboard-accessible details', async ({ page }, testInfo) => {
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/logs?category=audit&search=role_ceiling')
  await expect(page.getByRole('columnheader')).toHaveText(['Time', 'Severity', 'Category', 'User / source', 'Message'])
  const toggle = page.getByRole('button', { name: /role_ceiling set to space-admin/ }).first()
  await toggle.focus()
  await page.keyboard.press('Enter')
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  await expect(page.getByTestId('log-detail').first()).toBeVisible()
  await page.screenshot({ path: testInfo.outputPath('logs-desktop.png') })
  await page.keyboard.press('Enter')
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
})
