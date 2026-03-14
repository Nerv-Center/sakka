import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`
const THEME_NAME = 'e2e-font-test'

/** Builds a minimal valid WOFF2 buffer that passes header validation.
 *  48 bytes: signature + TrueType flavor + length + 1 table + reserved=0 + compressedSize=0
 */
function makeWoff2Buffer(): Buffer {
  const buf = Buffer.alloc(48)
  buf.write('wOF2', 0)                          // 0–3: signature
  buf.writeUInt32BE(0x00010000, 4)               // 4–7: TrueType flavor
  buf.writeUInt32BE(48, 8)                       // 8–11: declared length = actual size
  buf.writeUInt16BE(1, 12)                       // 12–13: numTables = 1
  buf.writeUInt16BE(0, 14)                       // 14–15: reserved = 0
  buf.writeUInt32BE(0, 20)                       // 20–23: totalCompressedSize = 0
  return buf
}

test.describe('Theme Fonts - Default theme', () => {
  test('list fonts via API on default theme', async ({ request }) => {
    const res = await request.get(`${API}/themes/default/fonts`)
    expect(res.ok()).toBe(true)

    // API returns Vec<FontFamily> directly (array, not { families })
    const body = await res.json()
    expect(Array.isArray(body)).toBe(true)

    // Should contain Inter from scaffold
    const inter = body.find((f: { family: string }) => f.family === 'Inter')
    expect(inter).toBeTruthy()
    expect(Array.isArray(inter.files)).toBe(true)
    expect(inter.files[0]).toHaveProperty('filename')
    expect(inter.files[0]).toHaveProperty('format')
    expect(inter.files[0]).toHaveProperty('size')
  })
})

test.describe('Theme Fonts - Custom theme', () => {
  test.beforeAll(async ({ request }) => {
    await request.post(`${API}/themes`, {
      data: { name: THEME_NAME, from: 'default' },
    })
  })

  test.afterAll(async ({ request }) => {
    await request.delete(`${API}/themes/${THEME_NAME}`)
  })

  test('upload font via API', async ({ request }) => {
    const woff2 = makeWoff2Buffer()

    const res = await request.post(`${API}/themes/${THEME_NAME}/fonts`, {
      multipart: {
        file: {
          name: 'TestFont-Regular.woff2',
          mimeType: 'font/woff2',
          buffer: woff2,
        },
      },
    })
    expect(res.ok()).toBe(true)

    // Verify font appears in the list
    const listRes = await request.get(`${API}/themes/${THEME_NAME}/fonts`)
    expect(listRes.ok()).toBe(true)
    const body = await listRes.json() as Array<{ family: string; files: Array<{ filename: string }> }>
    const allFiles = body.flatMap(f => f.files)
    const uploaded = allFiles.find(f => f.filename.includes('TestFont-Regular'))
    expect(uploaded).toBeTruthy()

    // Clean up
    await request.delete(`${API}/themes/${THEME_NAME}/fonts/${uploaded!.filename}`)
  })

  test('reject non-WOFF2 upload', async ({ request }) => {
    const notWoff2 = Buffer.alloc(44)
    notWoff2.write('FAKE', 0)

    const res = await request.post(`${API}/themes/${THEME_NAME}/fonts`, {
      multipart: {
        file: {
          name: 'NotAFont.woff2',
          mimeType: 'font/woff2',
          buffer: notWoff2,
        },
      },
    })

    expect(res.ok()).toBe(false)
    expect([400, 422]).toContain(res.status())
  })

  test('delete font via API', async ({ request }) => {
    const woff2 = makeWoff2Buffer()
    const uploadRes = await request.post(`${API}/themes/${THEME_NAME}/fonts`, {
      multipart: {
        file: {
          name: 'DeleteMe-Bold.woff2',
          mimeType: 'font/woff2',
          buffer: woff2,
        },
      },
    })
    expect(uploadRes.ok()).toBe(true)

    // Find the uploaded file
    const listRes = await request.get(`${API}/themes/${THEME_NAME}/fonts`)
    const body = await listRes.json() as Array<{ family: string; files: Array<{ filename: string }> }>
    const allFiles = body.flatMap(f => f.files)
    const target = allFiles.find(f => f.filename.includes('DeleteMe-Bold'))
    expect(target).toBeTruthy()

    // Delete
    const delRes = await request.delete(`${API}/themes/${THEME_NAME}/fonts/${target!.filename}`)
    expect(delRes.ok()).toBe(true)

    // Verify it's gone
    const afterRes = await request.get(`${API}/themes/${THEME_NAME}/fonts`)
    const afterBody = await afterRes.json() as Array<{ family: string; files: Array<{ filename: string }> }>
    const remaining = afterBody.flatMap(f => f.files)
    const gone = remaining.find(f => f.filename.includes('DeleteMe-Bold'))
    expect(gone).toBeUndefined()
  })

  test('font list in theme editor UI', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('[data-group-tabs]')).toBeVisible()

    // Switch to Typography group tab (labeled "Type")
    await page.getByRole('button', { name: 'Type' }).click()

    // Font management section should be visible
    await expect(page.getByText('Font Family')).toBeVisible({ timeout: 5_000 })
  })
})
