import { test, expect } from '@playwright/test'

test.describe('Space Editor', () => {
  test('navigating to space editor from spaces list', async ({ page }) => {
    await page.goto('/_admin/spaces')
    await expect(page.getByText('Example', { exact: true })).toBeVisible()

    // Click the space name to navigate
    await page.getByText('Example', { exact: true }).click()
    await expect(page).toHaveURL(/\/_admin\/spaces\/example/)
  })

  test('editor shows info fields but no style controls', async ({ page }) => {
    await page.goto('/_admin/spaces/example')

    // Info section
    await expect(page.getByText('Info')).toBeVisible()
    const nameInput = page.locator('input').first()
    await expect(nameInput).toHaveValue('Example')

    // Should NOT have a color picker or preview iframe
    await expect(page.locator('[data-color-picker]')).not.toBeVisible()
    await expect(page.locator('iframe')).not.toBeVisible()
  })

  test('editor shows theme picker dropdown', async ({ page }) => {
    await page.goto('/_admin/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    // Appearance section with theme SearchSelect
    await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible()
    const themeSelect = page.locator('.relative.inline-flex > button').first()
    await expect(themeSelect).toBeVisible()
  })

  test('edit theme link navigates to theme editor', async ({ page }) => {
    await page.goto('/_admin/spaces/example')
    await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible()

    // Click "Edit theme" link — navigates to whatever theme the space uses
    await page.getByText('Edit theme').click()
    await expect(page).toHaveURL(/\/_admin\/themes\/\w+/)
  })

  test('save button is disabled when no changes', async ({ page }) => {
    await page.goto('/_admin/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeDisabled()
  })

  test('changing name marks as unsaved', async ({ page }) => {
    await page.goto('/_admin/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    const nameInput = page.locator('input').first()
    await nameInput.clear()
    await nameInput.fill('Example Renamed')

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeEnabled()
  })

  test('back button returns to spaces list', async ({ page }) => {
    await page.goto('/_admin/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    await page.getByRole('button', { name: 'Spaces' }).click()
    await expect(page).toHaveURL(/\/_admin\/spaces$/)
  })
})
