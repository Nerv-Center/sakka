import { test, expect, type Page } from './fixtures'
import { apiFetch, png } from './_helpers'

/** Upload a file via the hidden input and wait for it to appear in the grid. */
async function uploadFile(page: Page, name: string) {
  // Open upload panel if not already open
  const uploadPanel = page.getByText('Upload files')
  if (!await uploadPanel.isVisible().catch(() => false)) {
    await page.getByRole('button', { name: 'Upload' }).click()
    await expect(uploadPanel).toBeVisible()
  }
  const fileInput = page.locator('input[type="file"]')
  const uploadResponse = page.waitForResponse(r => r.url().includes('/api/media') && r.request().method() === 'POST')
  await fileInput.setInputFiles({ name, mimeType: 'image/png', buffer: png(4, 4) })
  const resp = await uploadResponse
  if (!resp.ok()) {
    const body = await resp.text().catch(() => '')
    throw new Error(`Upload failed: ${resp.status()} ${body}`)
  }
  // The grid refreshes automatically after upload — wait for the card
  await page.reload()
  await expect(page.locator('.media-card').first()).toBeVisible({ timeout: 10_000 })
}

/** Delete a file via the API (cleanup helper). Auth is the admin session
 *  cookie carried by apiFetch — the old localStorage Bearer token is gone. */
async function apiDeleteMedia(filename: string) {
  await apiFetch(`/media/${encodeURIComponent(filename)}`, { method: 'DELETE' }).catch(() => {})
}

// Serial: the empty-state assertion and the upload test mutate the same shared
// media root, so they must not race each other across the worker pool.
test.describe.serial('Media', () => {
  // Unique per-run filename so a crashed prior run (or a concurrent non-Group-E
  // spec) can't leave a colliding root-level upload behind.
  const UPLOAD_NAME = `e2e-media-${process.pid}-${Date.now()}.png`

  test.afterAll(async () => {
    await apiDeleteMedia(UPLOAD_NAME)
    await apiDeleteMedia('test-upload.png') // sweep any legacy fixed-name leftover
  })

  test('shows empty state', async ({ page }) => {
    // Sweep our own test artifacts so the scaffold's zero-media baseline holds.
    await apiDeleteMedia(UPLOAD_NAME)
    await apiDeleteMedia('test-upload.png')
    await page.goto('/_kanri/media')
    await expect(page.getByRole('heading', { name: 'Media' })).toBeVisible()
    // Scaffold has no media files
    await expect(page.getByText('No media files yet')).toBeVisible()
  })

  test('upload button shows upload panel', async ({ page }) => {
    await page.goto('/_kanri/media')
    await page.getByRole('button', { name: 'Upload' }).click()
    await expect(page.getByText('Upload files')).toBeVisible()
    // Should have Choose Files and Cancel buttons
    await expect(page.getByRole('button', { name: 'Choose Files' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Cancel' })).toBeVisible()
  })

  test('upload and delete a file', async ({ page }) => {
    await page.goto('/_kanri/media')

    // Cleanup from any prior failed run
    await apiDeleteMedia(UPLOAD_NAME)
    await page.reload()
    await uploadFile(page, UPLOAD_NAME)

    // Click the card to open detail panel
    await page.locator('.media-card', { hasText: UPLOAD_NAME }).click()

    // Detail panel should show — click Delete
    await expect(page.getByRole('button', { name: 'Delete' })).toBeVisible({ timeout: 5000 })
    await page.getByRole('button', { name: 'Delete' }).click()
    const modalMsg = page.getByText('Are you sure you want to delete')
    await expect(modalMsg).toBeVisible()

    // Confirm deletion via the confirm button in the modal
    await page.locator('.btn-danger').click()

    // Wait for modal to close, then verify file is gone
    await expect(modalMsg).not.toBeVisible({ timeout: 5000 })
    await expect(page.getByText(UPLOAD_NAME)).not.toBeVisible({ timeout: 5000 })
  })
})
