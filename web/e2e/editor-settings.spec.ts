import { test, expect } from '@playwright/test'

test.describe('Editor Settings', () => {
  test('tinymist path disabled when LSP unchecked', async ({ page }) => {
    await page.goto('/_kanri/settings/content')
    await expect(page.getByRole('heading', { name: 'Editor' })).toBeVisible()

    const lspCheckbox = page.getByRole('checkbox', { name: 'Tinymist LSP' })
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

})
