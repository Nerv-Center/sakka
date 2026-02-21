import { test, expect } from '@playwright/test'

test.describe('Settings', () => {
  test('shows site settings', async ({ page }) => {
    await page.goto('/_admin/settings')
    await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible()
    await expect(page.getByText('Site Settings')).toBeVisible()

    // Title should be populated from sakka.toml
    const titleInput = page.locator('input').first()
    await expect(titleInput).toHaveValue('Test Blog')
  })

  test('shows subblogs list', async ({ page }) => {
    await page.goto('/_admin/settings')
    await expect(page.getByText('Subblogs')).toBeVisible()
    // Scaffold has "example" subblog — use exact to avoid matching the slug "example" too
    await expect(page.getByText('Example', { exact: true })).toBeVisible()
  })

  test('save settings persists changes', async ({ page }) => {
    await page.goto('/_admin/settings')

    // Change the title
    const titleInput = page.locator('input').first()
    await titleInput.clear()
    await titleInput.fill('Updated Test Blog')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()

    // Reload and verify
    await page.reload()
    await expect(page.locator('input').first()).toHaveValue('Updated Test Blog')

    // Restore original value
    await page.locator('input').first().clear()
    await page.locator('input').first().fill('Test Blog')
    await page.getByRole('button', { name: 'Save' }).click()
  })

  test('create new subblog', async ({ page }) => {
    await page.goto('/_admin/settings')

    // Click Add
    await page.getByRole('button', { name: 'Add' }).click()

    // Fill name
    const nameInput = page.getByPlaceholder('e.g. Anime')
    await nameInput.fill('E2E Test Blog')

    // Create
    await page.getByRole('button', { name: 'Create' }).click()

    // Should appear in list
    await expect(page.getByText('E2E Test Blog')).toBeVisible({ timeout: 5000 })
    await expect(page.getByText('e2e-test-blog')).toBeVisible()
  })
})
