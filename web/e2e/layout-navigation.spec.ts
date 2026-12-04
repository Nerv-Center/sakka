import { test, expect } from './fixtures'

test('the Layout screen keeps the side navigation at a wide window', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/layout')
  await expect(page.getByTestId('kanri-view-layout')).toBeVisible()
  expect(await page.evaluate(() => document.querySelector('.workspace-layout--horizontal'))).toBeNull()
})
