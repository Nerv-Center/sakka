import { test, expect } from '@playwright/test'

test.describe('Layout', () => {
  test('changing max width enables save', async ({ page }) => {
    await page.goto('/_kanri/admin/layout')
    await expect(page.getByText('Content Max Width')).toBeVisible()

    await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled()

    const slider = page.locator('input[type="range"]').first()
    await slider.fill('60')

    await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeEnabled()
  })
})
