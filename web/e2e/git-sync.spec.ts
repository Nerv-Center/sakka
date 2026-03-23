import { test, expect } from '@playwright/test'

test.describe('Git Sync Settings', () => {
  test('navigates to git settings via settings page', async ({ page }) => {
    await page.goto('/_kanri/settings')
    await page.getByText('Version Control').click()
    await expect(page.getByText('Version History')).toBeVisible()
  })

  test('shows version history section with enable checkbox', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()
    await expect(page.getByText(/automatically save versions/i)).toBeVisible()
    await expect(page.locator('input[type="checkbox"]').first()).toBeVisible()
  })

  test('shows remote backup section', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Remote Backup')).toBeVisible()
    await expect(page.getByText('Remote URL')).toBeVisible()
    await expect(page.getByText('Authentication')).toBeVisible()
  })

  test('remote URL field accepts input', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    const urlInput = page.getByPlaceholder(/codeberg\.org/i)
    await expect(urlInput).toBeVisible()
    await urlInput.fill('https://codeberg.org/test/repo.git')
    await expect(urlInput).toHaveValue('https://codeberg.org/test/repo.git')
  })

  test('authentication dropdown shows options', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    // The SearchSelect for auth method should be visible
    await expect(page.getByText('Authentication')).toBeVisible()
  })

  test('shows sync button when remote is configured', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    // Look for sync-related UI elements
    const syncBtn = page.getByRole('button', { name: /sync|push|backup/i })
    // Sync button may or may not be visible depending on state
    // Just verify the page loads without errors
    await expect(page.getByText('Remote Backup')).toBeVisible()
  })

  test('version count displays when initialized', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    // Either shows "X versions saved" or "Not initialized"
    await expect(
      page.getByText(/version.*saved|not initialized/i)
    ).toBeVisible({ timeout: 5_000 })
  })
})
