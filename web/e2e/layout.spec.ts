import { test, expect } from './fixtures'

test.describe('Layout', () => {
  test('changing max width enables publish', async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: 'dark' })
    await page.goto('/_kanri/admin/layout')
    await expect(page.getByText('Page width', { exact: true })).toBeVisible()

    await expect(page.getByRole('button', { name: 'Publish', exact: true })).toBeDisabled()

    const slider = page.locator('input[type="range"]').first()
    await slider.fill('60')

    await expect(page.getByRole('button', { name: 'Publish', exact: true })).toBeEnabled()
    await page.getByRole('button', { name: 'Cards', exact: true }).click()
    await page.getByTestId('card-details').click()
    await page.setViewportSize({ width: 390, height: 844 })
    await page.getByRole('group', { name: 'Editor view', exact: true }).getByRole('button', { name: 'Controls', exact: true }).click()
    await expect(page.getByRole('spinbutton', { name: 'Minimum card width', exact: true })).toBeVisible()
    await page.screenshot({ path: testInfo.outputPath('cards-dark-phone.png') })
  })
})
