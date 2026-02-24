import { test, expect } from '@playwright/test'

test.describe('Space Editor (info-only)', () => {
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

    // Should NOT show a style overrides editing section — that's in the theme editor now
    // (The "Edit style overrides" link text is fine, we're checking there's no editing UI)
    await expect(page.locator('h3:has-text("Style Overrides")')).not.toBeVisible()

    // Should NOT have a color picker or preview iframe
    await expect(page.locator('[data-color-picker]')).not.toBeVisible()
    await expect(page.locator('iframe')).not.toBeVisible()
  })

  test('editor shows theme picker dropdown', async ({ page }) => {
    await page.goto('/_admin/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    // Appearance section with theme select
    await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible()
    const themeSelect = page.locator('select')
    await expect(themeSelect).toBeVisible()
  })

  test('edit style overrides link navigates to theme editor', async ({ page }) => {
    await page.goto('/_admin/spaces/example')
    await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible()

    // Click "Edit style overrides" link
    await page.getByText('Edit style overrides').click()
    await expect(page).toHaveURL(/\/_admin\/themes\/.*\?space=example/)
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
