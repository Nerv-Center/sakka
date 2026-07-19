import { test, expect } from './fixtures'

// ── Git Settings ────────────────────────────────────────────────────

test.describe('Git Settings', () => {
  test('save git config and verify persistence', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/git')
    await expect(page.getByRole('heading', { name: 'Version History' })).toBeVisible()

    // Git autosave renders as a ToggleSwitch (role=switch), not a raw checkbox.
    const checkbox = page.locator('[data-setting-id="git-autosave"]').getByRole('switch')
    const wasChecked = await checkbox.isChecked()

    // Toggle the checkbox
    if (wasChecked) {
      await checkbox.uncheck()
    } else {
      await checkbox.check()
    }

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()

    // Reload and verify it persisted
    await page.reload()
    await expect(page.getByRole('heading', { name: 'Version History' })).toBeVisible()
    const newCheckbox = page.locator('[data-setting-id="git-autosave"]').getByRole('switch')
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
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()
  })
})
