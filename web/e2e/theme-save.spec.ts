import { test, expect } from '@playwright/test'

const THEME = 'e2e-save-test'
const PORT = process.env.TEST_PORT || '4445'
const API = `http://localhost:${PORT}/api`

test.describe('Theme Editor - Save Persistence', () => {
  test.beforeAll(async ({ request }) => {
    await request.post(`${API}/themes`, {
      data: { name: THEME, from: 'vanilla-base' },
    })
  })

  test.afterAll(async ({ request }) => {
    await request.delete(`${API}/themes/${THEME}`)
  })

  test('reset discards unsaved changes', async ({ page }) => {
    await page.goto(`/_kanri/admin/themes/${THEME}/edit`)
    await expect(page.locator('.ui-editor')).toBeVisible()

    // Colors is the default group. Drill into the Site scope, whose detail
    // exposes the site palette as hex text inputs (no data-var hooks anymore).
    const siteCard = page.locator('.color-scope-card', { hasText: 'Site' })
    await expect(siteCard).toBeVisible({ timeout: 10_000 })
    await siteCard.click()

    // First palette field (foreground). The detail wraps each hex input in .pl-9.
    const hexInput = page.locator('.pl-9 input[type="text"]').first()
    await expect(hexInput).toBeVisible({ timeout: 10_000 })
    const savedColor = await hexInput.inputValue()

    // Change the color
    const tempColor = savedColor === '#aabbcc' ? '#112233' : '#aabbcc'
    await hexInput.clear()
    await hexInput.fill(tempColor)
    await hexInput.dispatchEvent('change')

    await expect(page.getByText('Unsaved changes')).toBeVisible()
    await expect(hexInput).toHaveValue(tempColor)

    // Click Reset
    const resetBtn = page.getByRole('button', { name: 'Reset', exact: true })
    await expect(resetBtn).toBeVisible()
    await resetBtn.click()

    // Verify dirty state is cleared and value is restored
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
    await expect(hexInput).toHaveValue(savedColor)
  })
})
