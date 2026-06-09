import { test, expect } from './fixtures'

const THEME_NAME = 'e2e-font-test'

test.describe('Theme Fonts - Custom theme', () => {
  test.beforeAll(async ({ request }) => {
    await request.post(`/api/themes`, {
      data: { name: THEME_NAME, from: 'vanilla-base' },
    })
  })

  test.afterAll(async ({ request }) => {
    await request.delete(`/api/themes/${THEME_NAME}`)
  })

  test('font list in theme editor UI', async ({ page }) => {
    await page.goto(`/_kanri/admin/themes/${THEME_NAME}/edit`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Switch to Typography group tab (labeled "Type")
    await page.getByRole('button', { name: 'Type' }).click()

    // Font management section should be visible (Select tab shows the picker)
    await expect(page.getByText('Font family')).toBeVisible({ timeout: 5_000 })
  })
})
