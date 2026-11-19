import { test, expect } from './fixtures'

test.describe('Editor Settings', () => {
  test('content tab exposes the Tinymist LSP toggle and detection status', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/content')
    await expect(page.getByRole('heading', { name: 'Editor' })).toBeVisible()

    const lsp = page.getByRole('switch', { name: 'Tinymist LSP' })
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

  test('switches between Profile and Editor in one navigation', async ({ page }) => {
    await page.goto('/_kanri/profile')
    const nav = page.getByRole('navigation', { name: 'Your settings' })
    await expect(page.getByRole('heading', { level: 2, name: 'Profile', exact: true })).toBeVisible()

    await nav.getByRole('button', { name: 'Editor' }).click()
    await expect(page.getByRole('heading', { level: 2, name: 'Editor', exact: true })).toBeVisible()
    await expect(page.locator('[data-setting-id="word-wrap"]')).toBeVisible()
    await expect(page).toHaveURL(/\/_kanri\/profile\?section=editor$/)

    await nav.getByRole('button', { name: 'Profile' }).click()
    await expect(page.locator('[data-setting-id="display_name"]').getByRole('textbox')).toBeVisible()
  })

  test('the paste preference persists after reload', async ({ page }) => {
    const saved = (value: string) => page.waitForResponse(response => response.url().includes('/api/settings/user')
      && response.request().method() === 'PATCH' && response.request().postData()?.includes(`"paste-mode":"${value}"`) === true && response.ok())

    await page.goto('/_kanri/settings/editor?section=editor')
    const row = page.locator('[data-setting-id="paste-mode"]')
    await expect(row).toContainText('Ctrl+V pastes')
    const plain = row.getByRole('radio', { name: 'As plain text' })
    const formatted = row.getByRole('radio', { name: 'With formatting' })

    const plainSaved = saved('plain')
    await plain.click()
    await plainSaved
    await page.evaluate(() => localStorage.removeItem('sakka-editor-paste-mode'))
    await page.reload()
    await expect(plain).toBeChecked()

    const formattedSaved = saved('formatted')
    await formatted.click()
    await formattedSaved
    await expect(formatted).toBeChecked()
  })
})
