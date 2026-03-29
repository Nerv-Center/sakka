import { test, expect } from '@playwright/test'

test.describe('Editor Settings', () => {
  test('shows editor settings', async ({ page }) => {
    await page.goto('/_kanri/settings/content')
    await expect(page.getByRole('heading', { name: 'Editor' })).toBeVisible()

    // Tinymist LSP checkbox should be visible and checked by default
    const lspCheckbox = page.getByRole('checkbox')
    await expect(lspCheckbox).toBeVisible()
    await expect(lspCheckbox).toBeChecked()

    // Tinymist path input should be visible
    await expect(page.getByPlaceholder('/usr/local/bin/tinymist')).toBeVisible()
  })

  test('tinymist path disabled when LSP unchecked', async ({ page }) => {
    await page.goto('/_kanri/settings/content')
    await expect(page.getByRole('heading', { name: 'Editor' })).toBeVisible()

    const lspCheckbox = page.getByRole('checkbox')
    const pathInput = page.getByPlaceholder('/usr/local/bin/tinymist')

    // Path should be enabled when LSP is checked
    await expect(pathInput).toBeEnabled()

    // Uncheck LSP
    await lspCheckbox.uncheck()
    await expect(pathInput).toBeDisabled()

    // Re-check to restore
    await lspCheckbox.check()
    await expect(pathInput).toBeEnabled()
  })

  test('save editor settings and verify persistence', async ({ page }) => {
    await page.goto('/_kanri/settings/content')
    await expect(page.getByRole('heading', { name: 'Editor' })).toBeVisible()

    const lspCheckbox = page.getByRole('checkbox')

    // Uncheck LSP
    await lspCheckbox.uncheck()
    await expect(lspCheckbox).not.toBeChecked()

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()

    // Reload and verify persistence
    await page.reload()
    await expect(page.getByRole('heading', { name: 'Editor' })).toBeVisible()
    await expect(page.getByRole('checkbox')).not.toBeChecked()

    // Restore: check LSP again and save
    await page.getByRole('checkbox').check()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()
  })
})

test.describe('Space Editor Persistence', () => {
  test('space editor saves name change', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    const nameInput = page.locator('input').first()
    await expect(nameInput).toHaveValue('Example')

    // Change name
    await nameInput.clear()
    await nameInput.fill('Example Renamed')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()

    // Reload and verify persistence
    await page.reload()
    await expect(page.getByText('Info')).toBeVisible()
    await expect(page.locator('input').first()).toHaveValue('Example Renamed')

    // Restore original name
    const restored = page.locator('input').first()
    await restored.clear()
    await restored.fill('Example')
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()
  })

  test('space editor saves description', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByText('Info')).toBeVisible()

    const descInput = page.getByPlaceholder('Optional description')

    // Set a description
    await descInput.clear()
    await descInput.fill('A test description for E2E')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()

    // Reload and verify persistence
    await page.reload()
    await expect(page.getByText('Info')).toBeVisible()
    await expect(page.getByPlaceholder('Optional description')).toHaveValue('A test description for E2E')

    // Restore: clear description
    await page.getByPlaceholder('Optional description').clear()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()
  })
})
