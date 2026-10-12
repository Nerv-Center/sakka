import { deflateSync } from 'zlib'
import { execFileSync } from 'child_process'
import { expect, test, type Page, workerServer } from './fixtures'
import { apiFetch } from './_helpers'

function crc32(buf: Buffer): number {
  let c = 0xffffffff
  for (const byte of buf) {
    c ^= byte
    for (let bit = 0; bit < 8; bit++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0)
  }
  return (c ^ 0xffffffff) >>> 0
}

function chunk(type: string, data: Buffer): Buffer {
  const length = Buffer.alloc(4); length.writeUInt32BE(data.length)
  const name = Buffer.from(type, 'ascii')
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(Buffer.concat([name, data])))
  return Buffer.concat([length, name, data, crc])
}

function fakePng(): Buffer {
  const header = Buffer.alloc(13)
  header.writeUInt32BE(4, 0); header.writeUInt32BE(4, 4)
  header[8] = 8; header[9] = 2
  const pixels = Buffer.alloc(4 * 13)
  for (let y = 0; y < 4; y++) for (let x = 0; x < 4; x++) pixels[y * 13 + 1 + x * 3] = 255
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header), chunk('IDAT', deflateSync(pixels)), chunk('IEND', Buffer.alloc(0)),
  ])
}

async function upload(page: Page, filename: string) {
  await page.getByRole('button', { name: 'Upload' }).click()
  const response = page.waitForResponse(r => r.url().includes('/api/media') && r.request().method() === 'POST')
  await page.locator('input[type=file]').setInputFiles({ name: filename, mimeType: 'image/png', buffer: fakePng() })
  expect((await response).ok()).toBe(true)
  await page.reload()
  await page.locator('.media-card', { hasText: filename }).click()
}

test.describe.serial('Media encoding workflow', () => {
  const filename = `e2e-encoding-${process.pid}-${Date.now()}.png`
  const presetName = `E2E AVIF ${process.pid}-${Date.now()}`
  let presetId: number | undefined

  test.afterAll(async () => {
    if (presetId) await apiFetch(`/admin/encoding/presets/${presetId}`, { method: 'DELETE' }).catch(() => {})
    await apiFetch(`/media/${encodeURIComponent(filename)}`, { method: 'DELETE' }).catch(() => {})
  })

  test('saves a tweaked preset, snapshots two jobs, and preserves defaults', async ({ page }, testInfo) => {
    const defaultsBefore = (await (await apiFetch('/admin/encoding/catalog')).json()).defaults
    await page.goto('/_kanri/admin/media')
    await upload(page, filename)
    await page.getByTestId('encode-single-media').click()
    await expect(page.getByRole('dialog', { name: 'Encode media' })).toBeVisible()
    await page.screenshot({ path: testInfo.outputPath('encoding-modal-desktop.png'), fullPage: true })

    const quality = page.getByRole('spinbutton', { name: 'AVIF quality' })
    await quality.fill('72')
    await quality.press('Tab')
    await page.getByTestId('show-save-preset').click()
    await page.getByTestId('preset-name').fill(presetName)
    await page.getByTestId('save-preset').click()
    await expect(page.getByText(`Saved as ${presetName}`, { exact: false })).toBeVisible()
    await page.getByTestId('queue-encoding').click()
    const firstJob = page.getByRole('link', { name: /Job \d+/ })
    await expect(firstJob).toBeVisible()
    const firstId = Number((await firstJob.textContent())!.replace(/\D/g, ''))

    await page.getByRole('button', { name: 'Close' }).last().click()
    await page.locator('.media-card', { hasText: filename }).click()
    await page.getByTestId('encode-single-media').click()
    await page.getByLabel('Preset or template').click()
    await page.getByRole('option', { name: presetName }).click()
    await page.getByTestId('queue-encoding').click()
    const secondJob = page.getByRole('link', { name: /Job \d+/ })
    await expect(secondJob).toBeVisible()
    const secondId = Number((await secondJob.textContent())!.replace(/\D/g, ''))
    expect(secondId).not.toBe(firstId)

    const catalog = await (await apiFetch('/admin/encoding/catalog')).json()
    expect(catalog.defaults).toEqual(defaultsBefore)
    presetId = catalog.presets.find((preset: { name: string }) => preset.name === presetName)?.id
    const savedPreset = catalog.presets.find((preset: { name: string }) => preset.name === presetName)
    expect(savedPreset).toMatchObject({ id: presetId, revision: 1, recipe: { quality: 72 } })
    const queue = await (await apiFetch('/admin/baitai/jobs?limit=100')).json()
    const created = queue.jobs.filter((job: { id: number }) => job.id === firstId || job.id === secondId)
    expect(created).toHaveLength(2)
    expect(created.map((job: { params: { _encoding?: unknown } }) => job.params._encoding)).toEqual([
      expect.objectContaining({ preset: { id: presetId, revision: 1, name: presetName } }),
      expect.objectContaining({ preset: { id: presetId, revision: 1, name: presetName } }),
    ])
    const stored = JSON.parse(execFileSync(
      'sqlite3',
      ['-json', workerServer().dbPath, `SELECT id, quality, outputs_json FROM baitai_jobs WHERE id IN (${firstId},${secondId}) ORDER BY id`],
      { encoding: 'utf8' },
    )) as { id: number; quality: number; outputs_json: string }[]
    expect(stored).toHaveLength(2)
    expect(stored.map(job => job.quality)).toEqual([72, 72])
    expect(new Set(stored.map(job => job.outputs_json)).size).toBe(2)

    await page.getByRole('button', { name: 'Close' }).last().click()
    await page.setViewportSize({ width: 390, height: 700 })
    const card = page.locator('.media-card', { hasText: filename })
    await expect(card).toBeVisible()
    await expect(page.getByTestId('media-empty-detail')).toBeHidden()
    await card.click()
    const detail = page.getByTestId('media-detail-panel')
    await expect(detail).toBeVisible()
    const cardBounds = await card.boundingBox()
    const detailBounds = await detail.boundingBox()
    expect(cardBounds!.x + cardBounds!.width).toBeLessThanOrEqual(390)
    expect(detailBounds!.x + detailBounds!.width).toBeLessThanOrEqual(390)
    expect(detailBounds!.y).toBeGreaterThanOrEqual(cardBounds!.y + cardBounds!.height)
    await expect(page.getByTestId('encode-single-media')).toBeVisible()
    await page.getByTestId('encode-single-media').click()
    const dialog = page.getByRole('dialog', { name: 'Encode media' })
    await expect(dialog).toBeVisible()
    const bounds = await dialog.boundingBox()
    expect(bounds?.width).toBeLessThanOrEqual(390)
    await expect(page.getByTestId('queue-encoding')).toBeVisible()
    expect(await dialog.evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true)
    await page.screenshot({ path: testInfo.outputPath('encoding-modal-narrow.png'), fullPage: true })
  })
})
