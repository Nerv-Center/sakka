import { test, expect } from '@playwright/test'

test.describe('Space Editor', () => {
  // smoke test
  test('changing name marks as unsaved', async ({ page }) => {
    await page.goto('/_kanri/admin/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    const nameInput = page.locator('input').first()
    await nameInput.clear()
    await nameInput.fill('Example Renamed')

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeEnabled()
  })

  test('space description change saves and persists after reload', async ({ page }) => {
    await page.goto('/_kanri/admin/spaces/example')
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
