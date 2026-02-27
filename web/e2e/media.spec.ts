import { test, expect } from '@playwright/test'

test.describe('Media', () => {
  test('shows empty state', async ({ page }) => {
    await page.goto('/_admin/media')
    await expect(page.getByRole('heading', { name: 'Media' })).toBeVisible()
    // Scaffold has no media files
    await expect(page.getByText('No media files yet')).toBeVisible()
  })

  test('upload button shows upload panel', async ({ page }) => {
    await page.goto('/_admin/media')
    await page.getByRole('button', { name: 'Upload' }).click()
    await expect(page.getByText('Upload files')).toBeVisible()
    // Should have Choose Files and Cancel, no Space/Category labels
    await expect(page.getByRole('button', { name: 'Choose Files' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Cancel' })).toBeVisible()
    await expect(page.locator('label:has-text("Space")')).not.toBeVisible()
    await expect(page.locator('label:has-text("Category")')).not.toBeVisible()
  })

  test('upload and delete a file', async ({ page }) => {
    await page.goto('/_admin/media')

    // Open upload panel
    await page.getByRole('button', { name: 'Upload' }).click()
    await expect(page.getByText('Upload files')).toBeVisible()

    // Upload a file via the hidden input (no space/category selection needed)
    const fileInput = page.locator('input[type="file"]')
    await fileInput.setInputFiles({
      name: 'test-image.png',
      mimeType: 'image/png',
      buffer: Buffer.from('fake png data for e2e'),
    })

    // File should appear in grid
    await expect(page.getByText('test-image.png')).toBeVisible({ timeout: 5000 })

    // Click to select (target the grid item specifically)
    await page.getByText('test-image.png').first().click()

    // Click Delete to open confirm modal
    await page.getByRole('button', { name: 'Delete' }).click()
    const modalMsg = page.getByText('Are you sure you want to delete')
    await expect(modalMsg).toBeVisible()

    // Confirm deletion via the modal's red confirm button
    await page.locator('button.bg-red-500').click()

    // Wait for modal to close, then verify file is gone
    await expect(modalMsg).not.toBeVisible({ timeout: 5000 })
    await expect(page.getByText('No media files yet')).toBeVisible({ timeout: 5000 })
  })
})
