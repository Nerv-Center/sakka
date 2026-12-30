import { test, expect } from './fixtures'
import { raiseRoleCeiling } from './_helpers'

test.beforeEach(async () => {
  // Earlier tests can push the worker's initial audit entry off the first page.
  await raiseRoleCeiling('example', 'space-admin')
})

test('log messages stay on one line inside narrow panels', async ({ page }, testInfo) => {
  for (const colorScheme of ['dark', 'light'] as const) {
    await page.emulateMedia({ colorScheme })
    for (const width of [493, 320]) {
      await page.setViewportSize({ width, height: 1000 })
      await page.goto('/_kanri/admin/logs?category=audit&search=role_ceiling')
      const message = page.getByText('Changed the role ceiling of space example', { exact: false }).first()
      await expect(message).toBeVisible()
      await message.scrollIntoViewIfNeeded()
      await expect(message).toBeInViewport({ ratio: 1 })
      // One line: a long message ends in an ellipsis instead of wrapping or
      // pushing the card past the viewport.
      expect(await message.evaluate(el => {
        const rect = el.getBoundingClientRect(), style = getComputedStyle(el)
        return rect.width > 100 && rect.right <= window.innerWidth &&
          style.whiteSpace === 'nowrap' && style.textOverflow === 'ellipsis'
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
  const toggle = page.getByRole('button', { name: /Changed the role ceiling of space example/ }).first()
  await toggle.focus()
  await page.keyboard.press('Enter')
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  const detail = page.getByTestId('log-detail').first()
  await expect(detail).toBeVisible()
  await expect(detail).toContainText('space.role_ceiling_update')
  await expect(detail).toContainText('role_ceiling set to space-admin')
  await page.screenshot({ path: testInfo.outputPath('logs-desktop.png') })
  await page.keyboard.press('Enter')
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
})
