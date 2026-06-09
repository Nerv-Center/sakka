import { test, expect, type Page } from '@playwright/test'
import { deflateSync } from 'zlib'
import { apiFetch } from './_helpers'

// Build a valid 4x4 RGB PNG that passes server-side decode+re-encode sanitization.
function crc32(buf: Buffer): number {
  let c = 0xffffffff
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i]
    for (let j = 0; j < 8; j++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0)
  }
  return (c ^ 0xffffffff) >>> 0
}
function chunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length)
  const t = Buffer.from(type, 'ascii')
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(Buffer.concat([t, data])))
  return Buffer.concat([len, t, data, crc])
}
const ihdrData = Buffer.alloc(13)
ihdrData.writeUInt32BE(4, 0); ihdrData.writeUInt32BE(4, 4)
ihdrData[8] = 8; ihdrData[9] = 2 // 8-bit RGB
const raw = Buffer.alloc(4 * 13) // 4 rows: filter(0) + 4*3 RGB
for (let y = 0; y < 4; y++) for (let x = 0; x < 4; x++) { raw[y * 13 + 1 + x * 3] = 255 }
const pngBuffer = Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk('IHDR', ihdrData),
  chunk('IDAT', deflateSync(raw)),
  chunk('IEND', Buffer.alloc(0)),
])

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
  await fileInput.setInputFiles({ name, mimeType: 'image/png', buffer: pngBuffer })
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
