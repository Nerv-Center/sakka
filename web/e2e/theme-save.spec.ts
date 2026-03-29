import { test, expect } from '@playwright/test'

const THEME = 'e2e-save-test'
const PORT = process.env.TEST_PORT || '4445'
const API = `http://localhost:${PORT}/api`

/** Wait for the save to complete: "Unsaved changes" disappears and Save button becomes disabled. */
async function waitForSaveComplete(page: import('@playwright/test').Page) {
  await expect(page.getByText('Unsaved changes')).not.toBeVisible({ timeout: 15_000 })
  await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled()
}

test.describe('Theme Editor - Save Persistence', () => {
  test.beforeAll(async ({ request }) => {
    await request.post(`${API}/themes`, {
      data: { name: THEME, from: 'default' },
    })
  })

  test.afterAll(async ({ request }) => {
    await request.delete(`${API}/themes/${THEME}`)
  })

  test('color change persists after save and reload', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Read the original color from the hex text input
    const hexInput = page.locator('input[data-var="accent"]')
    await expect(hexInput).toBeVisible({ timeout: 10_000 })
    const originalColor = await hexInput.inputValue()

    // Pick a distinctive new color via the text input
    const newColor = originalColor === '#ff4400' ? '#00cc88' : '#ff4400'
    await hexInput.clear()
    await hexInput.fill(newColor)
    await hexInput.dispatchEvent('change')

    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save
    const saveBtn = page.getByRole('button', { name: 'Save', exact: true })
    await expect(saveBtn).toBeEnabled()
    await saveBtn.click()
    await waitForSaveComplete(page)

    // Reload the page
    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Verify the color persisted
    const reloadedInput = page.locator('input[data-var="accent"]')
    await expect(reloadedInput).toBeVisible({ timeout: 10_000 })
    await expect(reloadedInput).toHaveValue(newColor)
  })

  test('save updates the CSS file via API', async ({ page, request }) => {
    await page.goto(`/_kanri/themes/${THEME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Change accent color to a unique value we can grep for
    const uniqueColor = '#e2e001'
    const hexInput = page.locator('input[data-var="accent"]')
    await expect(hexInput).toBeVisible({ timeout: 10_000 })
    await hexInput.clear()
    await hexInput.fill(uniqueColor)
    await hexInput.dispatchEvent('change')

    // Save
    const saveBtn = page.getByRole('button', { name: 'Save', exact: true })
    await expect(saveBtn).toBeEnabled()
    await saveBtn.click()
    await waitForSaveComplete(page)

    // Fetch the CSS file via API and verify the value landed
    const res = await request.get(`${API}/themes/${THEME}/files/static/style.css`)
    expect(res.ok()).toBeTruthy()
    const body = await res.json()
    const css: string = body.content
    expect(css).toContain(`--accent: ${uniqueColor}`)
  })

  test('reset discards unsaved changes', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Read the current saved color (fg is in the Colors group, which is active by default)
    const hexInput = page.locator('input[data-var="fg"]')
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
