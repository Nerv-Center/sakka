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
    // Should have subblog and category selects with labels
    await expect(page.locator('label:has-text("Subblog")')).toBeVisible()
    await expect(page.locator('label:has-text("Category")')).toBeVisible()
  })

  test('upload and delete a file', async ({ page }) => {
    await page.goto('/_admin/media')

    // Open upload panel
    await page.getByRole('button', { name: 'Upload' }).click()
    await expect(page.getByText('Upload files')).toBeVisible()

    // Select subblog and category via the upload panel's selects
    const uploadPanel = page.locator('.mb-5.p-4')
    const subblogSelect = uploadPanel.locator('select').first()
    await subblogSelect.selectOption('example')
    // Wait for categories to load
    const categorySelect = uploadPanel.locator('select').nth(1)
    await expect(categorySelect).toBeEnabled({ timeout: 5000 })
    await categorySelect.selectOption('general')

    // Upload a file via the hidden input
    const fileInput = page.locator('input[type="file"]')
    await fileInput.setInputFiles({
      name: 'test-image.txt',
      mimeType: 'text/plain',
      buffer: Buffer.from('hello e2e test'),
    })

    // File should appear in grid
    await expect(page.getByText('test-image.txt')).toBeVisible({ timeout: 5000 })

    // Click to select (target the grid item specifically)
    await page.getByText('test-image.txt').first().click()

    // Delete — set up dialog handler before clicking
    page.once('dialog', dialog => dialog.accept())
    await page.getByRole('button', { name: 'Delete' }).click()

    // Should be gone — wait for the empty state to appear
    await expect(page.getByText('No media files yet')).toBeVisible({ timeout: 5000 })
  })
})
