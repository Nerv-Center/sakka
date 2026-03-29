import { test, expect } from '@playwright/test'

test.describe('Git Sync Settings', () => {
  test('save git enabled setting and verify persistence', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()

    // Read the current state of the enable checkbox
    const enableCheckbox = page.locator('input[type="checkbox"]').first()
    await expect(enableCheckbox).toBeVisible()
    const wasChecked = await enableCheckbox.isChecked()

    // Toggle it — this marks the form dirty, revealing the SaveFooter
    await enableCheckbox.click()
    expect(await enableCheckbox.isChecked()).toBe(!wasChecked)

    // The SaveFooter is teleported to <body> and appears when dirty
    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeVisible()
    await saveBtn.click()

    // SaveFooter shows "Saved" briefly after a successful save
    await expect(page.getByText('Saved', { exact: true })).toBeVisible({ timeout: 5_000 })

    // Reload and verify the new value persisted
    await page.reload()
    await expect(page.getByText('Version History')).toBeVisible()
    const isNowChecked = await page.locator('input[type="checkbox"]').first().isChecked()
    expect(isNowChecked).toBe(!wasChecked)

    // Restore original state
    await page.locator('input[type="checkbox"]').first().click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible({ timeout: 5_000 })
  })
})
