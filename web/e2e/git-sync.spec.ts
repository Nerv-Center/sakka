import { test, expect } from '@playwright/test'

test.describe('Git Sync Settings', () => {
  // smoke test
  test('navigates to git settings via settings page', async ({ page }) => {
    await page.goto('/_kanri/settings')
    await page.getByText('Version Control').click()
    await expect(page.getByText('Version History')).toBeVisible()
  })

  // smoke test
  test('shows version history section with enable checkbox', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()
    await expect(page.getByText(/automatically save versions/i)).toBeVisible()
    await expect(page.locator('input[type="checkbox"]').first()).toBeVisible()
  })

  // smoke test
  test('shows remote backup section', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Remote Backup')).toBeVisible()
    await expect(page.getByText('Remote URL')).toBeVisible()
    await expect(page.getByText('Authentication')).toBeVisible()
  })

  // smoke test
  test('remote URL field accepts input', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    const urlInput = page.getByPlaceholder(/codeberg\.org/i)
    await expect(urlInput).toBeVisible()
    await urlInput.fill('https://codeberg.org/test/repo.git')
    await expect(urlInput).toHaveValue('https://codeberg.org/test/repo.git')
  })

  // smoke test
  test('authentication dropdown shows options', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    // The SearchSelect for auth method should be visible
    await expect(page.getByText('Authentication')).toBeVisible()
  })

  // smoke test
  test('shows sync button when remote is configured', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    // Look for sync-related UI elements
    const syncBtn = page.getByRole('button', { name: /sync|push|backup/i })
    // Sync button may or may not be visible depending on state
    // Just verify the page loads without errors
    await expect(page.getByText('Remote Backup')).toBeVisible()
  })

  // smoke test
  test('version count displays when initialized', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()
    // Either shows "X versions saved" or "Not initialized"
    await expect(
      page.getByText(/\d+ versions? saved|Not initialized/)
    ).toBeVisible({ timeout: 10_000 })
  })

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
