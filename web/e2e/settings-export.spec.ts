import { test, expect } from './fixtures'

test('export downloads JSON and import refreshes an already edited row', async ({ page, request }) => {
  await page.goto('/_kanri/admin/settings/general')
  const title = page.locator('[data-setting-id="site.title"]').getByRole('textbox')
  const original = await title.inputValue()
  await title.fill('Before import')
  await title.press('Enter')
  await expect(page.locator('[data-setting-id="site.title"]')).toHaveAttribute('data-state', 'saved')
  const downloadPromise = page.waitForEvent('download')
  await page.getByRole('button', { name: 'Export Settings', exact: true }).click()
  expect((await downloadPromise).suggestedFilename()).toMatch(/^sakka-settings-.*\.json$/)
  const response = await request.get('/api/admin/settings/export')
  expect(response.ok()).toBe(true)
  const exported = await response.json()
  exported.settings['site.title'] = 'Imported title'
  await page.locator('input[type="file"]').setInputFiles({ name: 'settings.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(exported)) })
  await page.getByRole('button', { name: 'Confirm Import', exact: true }).click()
  await expect(title).toHaveValue('Imported title')
  await page.reload()
  await expect(title).toHaveValue('Imported title')
  await title.fill(original)
  await title.press('Enter')
  await expect(page.locator('[data-setting-id="site.title"]')).toHaveAttribute('data-state', 'saved')
})

// ── Git Settings ────────────────────────────────────────────────────

test.describe('Git Settings', () => {
  test('save git config and verify persistence', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/git')
    await expect(page.getByRole('heading', { name: 'Version History' })).toBeVisible()

    // Git autosave renders as a ToggleSwitch (role=switch), not a raw checkbox.
    const row = page.locator('[data-setting-id="git.enabled"]')
    const checkbox = row.getByRole('switch')
    const wasChecked = await checkbox.isChecked()

    // Toggle the checkbox
    if (wasChecked) {
      await checkbox.uncheck()
    } else {
      await checkbox.check()
    }

    await expect(row).toHaveAttribute('data-state', 'idle')

    // Reload and verify it persisted
    await page.reload()
    await expect(page.getByRole('heading', { name: 'Version History' })).toBeVisible()
    const newCheckbox = row.getByRole('switch')
    if (wasChecked) {
      await expect(newCheckbox).not.toBeChecked()
    } else {
      await expect(newCheckbox).toBeChecked()
    }

    // Restore original state
    if (wasChecked) {
      await newCheckbox.check()
    } else {
      await newCheckbox.uncheck()
    }
    await expect(row).toHaveAttribute('data-state', 'idle')
  })
})
