import { test, expect } from '@playwright/test'

test.describe('Editor Settings', () => {
  test('content tab exposes the Tinymist LSP toggle and detection status', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/content')
    await expect(page.getByRole('heading', { name: 'Editor' })).toBeVisible()

    const lsp = page.getByRole('checkbox', { name: 'Tinymist LSP' })
    await expect(lsp).toBeVisible()

    // The standalone tinymist-path input was replaced by auto-detection; the
    // status line reports whether the binary was found on PATH (or via env).
    await expect(page.getByTestId('tinymist-status')).toBeVisible()

    // The toggle flips and restores.
    const wasChecked = await lsp.isChecked()
    await lsp.click()
    await expect(lsp).toBeChecked({ checked: !wasChecked })
    await lsp.click()
    await expect(lsp).toBeChecked({ checked: wasChecked })
  })
})
