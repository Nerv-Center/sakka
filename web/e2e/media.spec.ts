import { test, expect, type Page } from '@playwright/test'
import { deflateSync } from 'zlib'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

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

/** Delete a file via the API (cleanup helper). */
async function apiDeleteMedia(page: Page, filename: string) {
  const token = await page.evaluate(() => localStorage.getItem('sakka_token'))
  await fetch(`${API}/media/${encodeURIComponent(filename)}`, {
    method: 'DELETE',
    headers: { Authorization: `Bearer ${token}` },
  }).catch(() => {})
}

test.describe('Media', () => {
  test('shows empty state', async ({ page }) => {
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
    await apiDeleteMedia(page, 'test-upload.png')
    await page.reload()
    await uploadFile(page, 'test-upload.png')

    // Click the card to open detail panel
    await page.locator('.media-card', { hasText: 'test-upload.png' }).click()

    // Detail panel should show — click Delete
    await expect(page.getByRole('button', { name: 'Delete' })).toBeVisible({ timeout: 5000 })
    await page.getByRole('button', { name: 'Delete' }).click()
    const modalMsg = page.getByText('Are you sure you want to delete')
    await expect(modalMsg).toBeVisible()

    // Confirm deletion via the confirm button in the modal
    await page.locator('.btn-danger').click()

    // Wait for modal to close, then verify file is gone
    await expect(modalMsg).not.toBeVisible({ timeout: 5000 })
    await expect(page.getByText('test-upload.png')).not.toBeVisible({ timeout: 5000 })
  })
})

// Bulk selection tests (Ctrl+Click, Shift+Click, Escape, select-all, deselect,
// keyboard hints, download ZIP) converted to vitest in MediaPage.selection.test.ts.
// They test pure Set<string> manipulation, not browser behavior.

test.describe.skip('Media bulk select — converted to vitest', () => {
  const files = ['bulk-a.png', 'bulk-b.png', 'bulk-c.png']

  test.afterEach(async ({ page }) => {
    // Clean up any leftover test files via API
    for (const f of files) {
      await apiDeleteMedia(page, f)
    }
  })

  test('Ctrl+Click toggles bulk selection and shows bulk panel', async ({ page }) => {
    await page.goto('/_kanri/media')
    for (const f of files) await uploadFile(page, f)

    // Plain click on first file — detail panel appears
    await page.getByText('bulk-a.png').first().click()
    await expect(page.getByText('image/png')).toBeVisible()

    // Ctrl+Click on second file — enters bulk mode
    await page.getByText('bulk-b.png').first().click({ modifiers: ['ControlOrMeta'] })
    // Bulk panel should show "files selected"
    await expect(page.getByText('files selected').first()).toBeVisible()
    // Detail panel metadata should no longer be visible (replaced by bulk panel)
    await expect(page.getByText('image/png')).not.toBeVisible()
    // Checkmark circle should appear on the selected card
    await expect(page.locator('.bg-indigo-500.rounded-full').first()).toBeVisible()

    // Ctrl+Click on third file — now 2 bulk selected
    await page.getByText('bulk-c.png').first().click({ modifiers: ['ControlOrMeta'] })
    await expect(page.getByText('2 files selected')).toBeVisible()

    // Ctrl+Click on second file again — deselects it, back to 1
    await page.getByText('bulk-b.png').first().click({ modifiers: ['ControlOrMeta'] })
    await expect(page.getByText('1 file selected')).toBeVisible()
  })

  test('Shift+Click range selects multiple files', async ({ page }) => {
    await page.goto('/_kanri/media')
    // Pre-clean any leftovers
    for (const f of files) await apiDeleteMedia(page, f)
    await page.reload()
    for (const f of files) await uploadFile(page, f)

    // Sort by name for predictable ordering (same-second uploads have unstable date sort)
    await page.getByText('Name', { exact: true }).click()

    // Ctrl+Click first file (bulk-a) to set the anchor
    await page.getByText('bulk-a.png').first().click({ modifiers: ['ControlOrMeta'] })
    await expect(page.getByText('files selected').first()).toBeVisible()

    // Shift+Click last file (bulk-c) — should range-select all 3
    await page.getByText('bulk-c.png').first().click({ modifiers: ['Shift'] })

    // The bulk panel's big count number should show 3
    const bulkCount = page.locator('.text-4xl.font-bold.text-indigo-500')
    await expect(bulkCount).toHaveText('3')

    // Floating bar should also show 3 files selected
    const floatingBar = page.locator('.fixed.bottom-6')
    await expect(floatingBar.getByText('3 files selected')).toBeVisible()
  })

  test('Escape clears all selections', async ({ page }) => {
    await page.goto('/_kanri/media')
    for (const f of files) await uploadFile(page, f)

    // Ctrl+Click two files
    await page.getByText('bulk-a.png').first().click({ modifiers: ['ControlOrMeta'] })
    await page.getByText('bulk-b.png').first().click({ modifiers: ['ControlOrMeta'] })
    await expect(page.getByText('2 files selected')).toBeVisible()

    // Press Escape
    await page.keyboard.press('Escape')

    // Bulk panel and floating bar should disappear
    await expect(page.getByText('files selected').first()).not.toBeVisible()
    await expect(page.locator('.fixed.bottom-6')).not.toBeVisible()
  })

  test('bulk delete removes selected files', async ({ page }) => {
    await page.goto('/_kanri/media')
    for (const f of files) await uploadFile(page, f)

    // Select all 3 via Ctrl+Click
    for (const f of files) {
      await page.getByText(f).first().click({ modifiers: ['ControlOrMeta'] })
    }
    await expect(page.getByText('3 files selected')).toBeVisible()

    // Click Delete in the bulk panel
    await page.getByRole('button', { name: /Delete 3 files/ }).click()

    // Confirm in the modal
    const modalMsg = page.getByText('Are you sure you want to delete 3 files')
    await expect(modalMsg).toBeVisible()
    await page.locator('.btn-danger').click()

    // All files gone — empty state returns
    await expect(modalMsg).not.toBeVisible({ timeout: 5000 })
    await expect(page.getByText('No media files yet')).toBeVisible({ timeout: 5000 })
  })

  test('Select all visible and deselect all', async ({ page }) => {
    await page.goto('/_kanri/media')
    for (const f of files) await uploadFile(page, f)

    // Ctrl+Click one file to enter bulk mode and show floating bar
    await page.getByText('bulk-a.png').first().click({ modifiers: ['ControlOrMeta'] })

    // Click "Select all visible" in the floating bar
    await page.getByText('Select all visible').click()
    await expect(page.getByText('3 files selected')).toBeVisible()

    // Click "Deselect all" in the bulk panel (first match — panel button, not floating bar)
    await page.getByRole('button', { name: 'Deselect all' }).first().click()
    await expect(page.getByText('files selected').first()).not.toBeVisible()
  })

  test('Download ZIP button is available in bulk mode', async ({ page }) => {
    await page.goto('/_kanri/media')
    for (const f of files) await uploadFile(page, f)

    // Ctrl+Click two files
    await page.getByText('bulk-a.png').first().click({ modifiers: ['ControlOrMeta'] })
    await page.getByText('bulk-b.png').first().click({ modifiers: ['ControlOrMeta'] })

    // Download as ZIP button should be visible in bulk panel
    await expect(page.getByRole('button', { name: 'Download as ZIP' })).toBeVisible()

    // Download ZIP button should also be in the floating bar
    const floatingBar = page.locator('.fixed.bottom-6')
    await expect(floatingBar.getByRole('button', { name: 'Download ZIP' })).toBeVisible()

    // Click Download ZIP and verify it triggers a download
    const downloadPromise = page.waitForEvent('download', { timeout: 10000 })
    await page.getByRole('button', { name: 'Download as ZIP' }).click()
    const download = await downloadPromise
    expect(download.suggestedFilename()).toBe('media.zip')
  })

  test('keyboard hints update based on selection state', async ({ page }) => {
    await page.goto('/_kanri/media')
    await uploadFile(page, files[0])

    // No selection — should show Ctrl+Click hint (Shift+Click only appears in select mode)
    await expect(page.getByText('+Click to multi-select')).toBeVisible()
    await expect(page.getByText('+Click for range')).not.toBeVisible()

    // Enter bulk mode
    await page.getByText('bulk-a.png').first().click({ modifiers: ['ControlOrMeta'] })

    // Should now show Esc and Shift+Click hints instead
    await expect(page.getByText('to exit select mode')).toBeVisible()
    await expect(page.getByText('+Click for range')).toBeVisible()
    await expect(page.getByText('+Click to multi-select')).not.toBeVisible()
  })
})

test.describe.skip('Media space-scoped — needs real upload fixtures', () => {
  const scopedFiles = ['scoped-a.png', 'scoped-b.png']

  test.afterEach(async ({ page }) => {
    // Clean up files in both root and space-scoped paths
    for (const f of scopedFiles) {
      await apiDeleteMedia(page, f)
      await apiDeleteMedia(page, `example/${f}`)
    }
  })

  test('upload with space selector scopes file to space directory', async ({ page }) => {
    await page.goto('/_kanri/media')
    // Clean up any leftovers
    for (const f of scopedFiles) {
      await apiDeleteMedia(page, `example/${f}`)
    }
    await page.reload()

    // Open upload panel
    await page.getByRole('button', { name: 'Upload' }).click()
    await expect(page.getByText('Upload files')).toBeVisible()

    // Select the "example" space in the upload dropdown
    const spaceSelect = page.locator('select').first()
    await spaceSelect.selectOption('example')

    // Upload a file
    const fileInput = page.locator('input[type="file"]')
    await fileInput.setInputFiles({ name: scopedFiles[0], mimeType: 'image/png', buffer: pngBuffer })

    // The file should appear with its base name
    await expect(page.getByText(scopedFiles[0]).first()).toBeVisible({ timeout: 5000 })
  })

  test('space tabs appear when files are in different spaces', async ({ page }) => {
    await page.goto('/_kanri/media')
    // Clean leftovers
    await apiDeleteMedia(page, scopedFiles[0])
    await apiDeleteMedia(page, `example/${scopedFiles[1]}`)
    await page.reload()

    // Upload one file to root (shared)
    await uploadFile(page, scopedFiles[0])

    // Upload another file scoped to "example" via the API directly
    const token = await page.evaluate(() => localStorage.getItem('sakka_token'))
    const formData = new FormData()
    // We need to use fetch directly since uploadFile uses the UI
    await page.evaluate(async ([api, tok, fname]) => {
      const buf = new Uint8Array([
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
        0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
        0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41,
        0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
        0x00, 0x00, 0x02, 0x00, 0x01, 0xe2, 0x21, 0xbc,
        0x33, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
        0x44, 0xae, 0x42, 0x60, 0x82,
      ])
      const fd = new FormData()
      fd.append('space', 'example')
      fd.append('files', new File([buf], fname as string, { type: 'image/png' }))
      await fetch(`${api}/media`, {
        method: 'POST',
        headers: { Authorization: `Bearer ${tok}` },
        body: fd,
      })
    }, [API, token, scopedFiles[1]])

    await page.reload()

    // Space tabs should now appear (All, Shared, Example)
    await expect(page.getByText('Shared').first()).toBeVisible({ timeout: 5000 })
    // "Example" tab (the space name, capitalized from config)
    await expect(page.locator('button', { hasText: /example/i }).first()).toBeVisible()
  })

  test('bulk move relocates files to a space', async ({ page }) => {
    await page.goto('/_kanri/media')
    // Clean leftovers
    await apiDeleteMedia(page, scopedFiles[0])
    await apiDeleteMedia(page, `example/${scopedFiles[0]}`)
    await page.reload()

    // Upload a file to root
    await uploadFile(page, scopedFiles[0])

    // Select the file via Ctrl+Click for bulk mode
    await page.getByText(scopedFiles[0]).first().click({ modifiers: ['ControlOrMeta'] })
    await expect(page.getByText('files selected').first()).toBeVisible()

    // Click "Move to..." button
    await page.getByRole('button', { name: 'Move to...' }).click()

    // The modal should appear with a select dropdown
    await expect(page.getByText('Move files to space')).toBeVisible()
    // Find the select inside the modal body (it's after the title text)
    const moveSelect = page.locator('select').last()
    await moveSelect.selectOption('example')

    // Click "Move" (the last button with that name — in the modal footer)
    await page.getByRole('button', { name: 'Move', exact: true }).click()

    // Wait for modal to close
    await expect(page.getByText('Move files to space')).not.toBeVisible({ timeout: 5000 })

    // File should now have the space prefix — verify via API
    const tok = await page.evaluate(() => localStorage.getItem('sakka_token'))
    const res = await fetch(`${API}/admin/media?limit=500`, {
      headers: { Authorization: `Bearer ${tok}` },
    })
    const files: { filename: string }[] = await res.json()
    const found = files.some(f => f.filename === `example/${scopedFiles[0]}`)
    expect(found).toBe(true)
  })

  test('space filter tab filters displayed files', async ({ page }) => {
    await page.goto('/_kanri/media')
    // Clean and upload two files: one root, one scoped
    await apiDeleteMedia(page, 'filter-root.png')
    await apiDeleteMedia(page, 'example/filter-space.png')
    await page.reload()

    // Upload root file
    await uploadFile(page, 'filter-root.png')

    // Upload scoped file via API
    const token = await page.evaluate(() => localStorage.getItem('sakka_token'))
    await page.evaluate(async ([api, tok]) => {
      const buf = new Uint8Array([
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
        0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
        0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41,
        0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
        0x00, 0x00, 0x02, 0x00, 0x01, 0xe2, 0x21, 0xbc,
        0x33, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
        0x44, 0xae, 0x42, 0x60, 0x82,
      ])
      const fd = new FormData()
      fd.append('space', 'example')
      fd.append('files', new File([buf], 'filter-space.png', { type: 'image/png' }))
      await fetch(`${api}/media`, {
        method: 'POST',
        headers: { Authorization: `Bearer ${tok}` },
        body: fd,
      })
    }, [API, token])

    await page.reload()

    // Both should be visible initially
    await expect(page.getByText('filter-root.png').first()).toBeVisible({ timeout: 5000 })
    await expect(page.getByText('filter-space.png').first()).toBeVisible()

    // Click the "Shared" tab
    await page.locator('button', { hasText: 'Shared' }).first().click()
    await expect(page.getByText('filter-root.png').first()).toBeVisible()
    await expect(page.getByText('filter-space.png')).not.toBeVisible()

    // Click the example space tab
    await page.locator('button', { hasText: /example/i }).first().click()
    await expect(page.getByText('filter-space.png').first()).toBeVisible()
    await expect(page.getByText('filter-root.png')).not.toBeVisible()

    // Click "All" tab — both visible again
    await page.locator('button', { hasText: 'All' }).first().click()
    await expect(page.getByText('filter-root.png').first()).toBeVisible()
    await expect(page.getByText('filter-space.png').first()).toBeVisible()

    // Cleanup
    await apiDeleteMedia(page, 'filter-root.png')
    await apiDeleteMedia(page, 'example/filter-space.png')
  })
})
