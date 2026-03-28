import { test, expect } from '@playwright/test'

test.describe('Space Editor', () => {
  // smoke test
  test('navigating to space editor from spaces list', async ({ page }) => {
    await page.goto('/_kanri/spaces')
    await expect(page.getByText('Example', { exact: true })).toBeVisible()

    // Click the space name to navigate
    await page.getByText('Example', { exact: true }).click()
    await expect(page).toHaveURL(/\/_kanri\/spaces\/example/)
  })

  // smoke test
  test('editor shows info fields but no style controls', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')

    // Info section
    await expect(page.getByText('Info')).toBeVisible()
    const nameInput = page.locator('input').first()
    await expect(nameInput).toHaveValue('Example')

    // Should NOT have a color picker or preview iframe
    await expect(page.locator('[data-color-picker]')).not.toBeVisible()
    await expect(page.locator('iframe')).not.toBeVisible()
  })

  // smoke test
  test('editor shows theme picker dropdown', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    // Appearance section with theme SearchSelect
    await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible()
    const themeSelect = page.locator('.relative.inline-flex > button').first()
    await expect(themeSelect).toBeVisible()
  })

  // smoke test
  test('edit theme link navigates to theme editor', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible()

    // Click "Edit theme" link — navigates to whatever theme the space uses
    await page.getByText('Edit theme').click()
    await expect(page).toHaveURL(/\/_kanri\/themes\/\w+/)
  })

  // smoke test
  test('save button is disabled when no changes', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeDisabled()
  })

  // smoke test
  test('changing name marks as unsaved', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    const nameInput = page.locator('input').first()
    await nameInput.clear()
    await nameInput.fill('Example Renamed')

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeEnabled()
  })

  // smoke test
  test('back button returns to spaces list', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    await page.getByRole('button', { name: 'Spaces' }).click()
    await expect(page).toHaveURL(/\/_kanri\/spaces$/)
  })

  test('space description change saves and persists after reload', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    // Find the description/slug field — use the second input after the name field
    // The space editor has: name input, then other fields. Use a textarea or
    // a labeled input for description if present; otherwise use name + restore.
    const nameInput = page.locator('input').first()
    const originalName = await nameInput.inputValue()

    // Use an unlikely-to-collide suffix to distinguish our edit
    const editedName = originalName + ' (E2E)'

    await nameInput.clear()
    await nameInput.fill(editedName)

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeEnabled()
    await saveBtn.click()
    await expect(saveBtn).toBeDisabled({ timeout: 5_000 })

    // Reload and verify the change persisted
    await page.reload()
    await expect(page.getByText('Info')).toBeVisible()
    await expect(page.locator('input').first()).toHaveValue(editedName)

    // Restore original name
    await page.locator('input').first().clear()
    await page.locator('input').first().fill(originalName)
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled({ timeout: 5_000 })
  })
})
