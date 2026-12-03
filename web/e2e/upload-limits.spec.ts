/**
 * Upload limits end to end. An admin gives a writer a 1 MB allowance on the
 * Users page; the writer's 2 MB image dropped into a post in /write is
 * refused with the server's message; the admin lifts the allowance and Retry
 * stores the image. Separately, the site upload cap set in Settings > Media
 * persists and shows as the site line in the media library's upload panel.
 */
import { deflateSync, crc32 } from 'zlib'
import { randomBytes } from 'crypto'
import { test, expect, workerServer, type Locator, type Page } from './fixtures'
import { apiFetch, deleteMedia, seedSpaceRole } from './_helpers'
import { isContractViolation } from '../src/api/contract-console'

const SPACE = 'example'
const CATEGORY = 'general'
const SUFFIX = `${Date.now()}-${process.pid}`
const WRITER = `limits-writer-${SUFFIX}`
const PASSWORD = 'limits-writer-password-123'
const FILE = `limits-${SUFFIX}.png`
const SITE_CAP_KEY = 'media.upload.site_cap_bytes'

/**
 * A PNG of random pixels, about 2 MB. The server re-encodes image uploads,
 * and random pixels do not compress, so the stored file stays about 2 MB.
 */
function noisePng(side: number): Buffer {
  const chunk = (type: string, data: Buffer) => {
    const name = Buffer.from(type, 'ascii')
    const length = Buffer.alloc(4); length.writeUInt32BE(data.length)
    const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(Buffer.concat([name, data])))
    return Buffer.concat([length, name, data, crc])
  }
  const header = Buffer.alloc(13)
  header.writeUInt32BE(side, 0); header.writeUInt32BE(side, 4)
  header[8] = 8; header[9] = 2 // 8-bit RGB
  const rows = randomBytes((1 + side * 3) * side)
  for (let y = 0; y < side; y++) rows[y * (1 + side * 3)] = 0 // filter byte: none
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(rows)),
    chunk('IEND', Buffer.alloc(0)),
  ])
}

/** The writer's row on the Users page. */
const userRow = (page: Page) => page.getByRole('row').filter({ hasText: WRITER })

/** Open the admin's allowance dialog for the writer, pick an option and save. */
async function setAllowance(page: Page, choice: 'No limit' | { customMb: number }) {
  await userRow(page).getByRole('button', { name: 'Upload allowance' }).click()
  const dialog = page.getByRole('dialog', { name: `Upload allowance for ${WRITER}` })
  await expect(dialog).toBeVisible()
  if (choice === 'No limit') {
    await dialog.getByRole('radio', { name: 'No limit', exact: true }).check()
  } else {
    await dialog.getByRole('radio', { name: 'Custom', exact: true }).check()
    const size = dialog.getByRole('spinbutton', { name: 'Custom size' })
    await size.fill(String(choice.customMb))
    await size.press('Enter')
  }
  const saved = page.waitForResponse(r => r.url().includes('/upload-allowance') && r.request().method() === 'PUT')
  await dialog.getByRole('button', { name: 'Save' }).click()
  expect((await saved).ok()).toBe(true)
  await expect(dialog).toBeHidden()
}

/** Drop a PNG with the given bytes onto the top of `target`, as a file dragged from the desktop. */
async function dropPng(page: Page, target: Locator, name: string, bytes: Buffer) {
  const dataTransfer = await page.evaluateHandle(({ base64, name }) => {
    const binary = atob(base64), data = new Uint8Array(binary.length)
    for (let i = 0; i < binary.length; i++) data[i] = binary.charCodeAt(i)
    const transfer = new DataTransfer()
    transfer.items.add(new File([data], name, { type: 'image/png' }))
    return transfer
  }, { base64: bytes.toString('base64'), name })
  const box = (await target.boundingBox())!, at = { clientX: box.x + 10, clientY: box.y + 3 }
  await target.dispatchEvent('dragenter', { dataTransfer, ...at })
  await target.dispatchEvent('dragover', { dataTransfer, ...at })
  await target.dispatchEvent('drop', { dataTransfer, ...at })
}

/** The site cap row in Settings > Media and its size input. */
function siteCapRow(page: Page) {
  const row = page.locator(`[data-setting-id="${SITE_CAP_KEY}"]`)
  return { row, input: row.getByRole('spinbutton', { name: 'Site upload cap' }) }
}

/** Type a size into the site cap input, press Enter and wait for the stored write and its Undo. */
async function saveSiteCap(page: Page, text: string) {
  const { row, input } = siteCapRow(page)
  await input.fill(text)
  const written = page.waitForResponse(r => r.request().method() === 'PATCH' && r.url().endsWith('/api/settings/instance'))
  await input.press('Enter')
  expect((await written).ok()).toBe(true)
  await expect(row).toHaveAttribute('data-state', 'saved')
  await expect(row.getByRole('button', { name: 'Undo' })).toBeVisible()
}

/**
 * Open the media library's Upload files panel and wait for the usage the
 * panel's usage line fetches on opening, so an absent line is checked
 * against the server's answer rather than before it arrives.
 */
async function openUploadPanel(page: Page): Promise<{ panel: Locator; usage: { site_cap_bytes: number | null } }> {
  const fetched = page.waitForResponse(r => new URL(r.url()).pathname === '/api/media/upload-usage' && r.request().method() === 'GET')
  await page.getByRole('button', { name: 'Upload', exact: true }).click()
  const response = await fetched
  expect(response.ok()).toBe(true)
  const title = page.getByText('Upload files', { exact: true })
  await expect(title).toBeVisible()
  return { panel: title.locator('..'), usage: await response.json() as { site_cap_bytes: number | null } }
}

test.describe.serial('Upload limits', () => {
  let writerId = -1
  let stored = `${SPACE}/${FILE}`
  const png = noisePng(840)

  test.beforeAll(async () => {
    const invite = await apiFetch('/admin/invitations', { method: 'POST', body: JSON.stringify({ role: 'user' }) })
    if (!invite.ok) throw new Error(`Invitation failed: ${invite.status} ${await invite.text()}`)
    const { token } = await invite.json() as { token: string }
    const registered = await fetch(`${workerServer().baseURL}/api/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username: WRITER, password: PASSWORD, invitation_token: token }),
    })
    if (!registered.ok) throw new Error(`Registration failed: ${registered.status} ${await registered.text()}`)
    writerId = ((await registered.json()) as { user: { id: number } }).user.id
    const granted = await seedSpaceRole(writerId, 'author', SPACE)
    if (!granted.ok) throw new Error(`Author grant failed: ${granted.status} ${await granted.text()}`)
  })

  test.afterAll(async () => {
    await deleteMedia(stored)
    const reset = await apiFetch('/settings/instance', { method: 'PATCH', body: JSON.stringify({ [SITE_CAP_KEY]: 0 }) })
    if (!reset.ok) throw new Error(`Site cap reset failed: ${reset.status} ${await reset.text()}`)
  })

  test('a writer over a custom allowance is refused in /write until the admin lifts it', async ({ page, browser }) => {
    test.setTimeout(90_000)
    expect(png.length).toBeGreaterThan(2 * 1024 * 1024)

    await page.goto('/_kanri/admin/users')
    await setAllowance(page, { customMb: 1 })
    await expect(userRow(page)).toContainText('0 B of 1.0 MB')

    const member = await browser.newContext({ baseURL: workerServer().baseURL })
    try {
      expect((await member.request.post('/api/auth/login', { data: { username: WRITER, password: PASSWORD } })).ok()).toBe(true)
      const writer = await member.newPage()
      const violations: string[] = []
      writer.on('console', msg => { if (isContractViolation(msg.type(), msg.text())) violations.push(msg.text()) })

      await writer.goto(`/_kanri/write/${SPACE}/${CATEGORY}`)
      const body = writer.getByRole('textbox', { name: 'Document body' })
      await expect(body).toBeEditable({ timeout: 15_000 })
      await writer.getByRole('textbox', { name: 'Article title' }).fill(`Limits ${SUFFIX}`)
      await body.click()
      await writer.keyboard.type('First')
      await writer.keyboard.press('Enter')
      await writer.keyboard.type('Second')
      await expect(body.locator('p')).toHaveText(['First', 'Second'])

      const refused = writer.waitForResponse(r => new URL(r.url()).pathname === '/api/media' && r.request().method() === 'POST')
      await dropPng(writer, body.locator('p', { hasText: 'Second' }), FILE, png)
      expect((await refused).status()).toBe(507)
      const failed = body.getByRole('alert')
      await expect(failed).toContainText(FILE)
      const message = failed.locator('.visual-upload-message')
      await expect(message).toHaveText(new RegExp(`^Upload failed: Could not upload ${FILE.replace(/\./g, '\\.')}: your upload limit is reached, `))
      await expect(body.locator('figure.visual-media img')).toHaveCount(0)

      await page.reload()
      await setAllowance(page, 'No limit')
      await expect(userRow(page)).toContainText('No limit')
      await expect(userRow(page)).not.toContainText(' of ')

      const accepted = writer.waitForResponse(r => new URL(r.url()).pathname === '/api/media' && r.request().method() === 'POST')
      await failed.getByRole('button', { name: 'Retry' }).click()
      const response = await accepted
      expect(response.ok(), `upload: ${response.status()} ${await response.text().catch(() => '')}`).toBe(true)
      stored = ((await response.json()) as { name: string }[])[0]!.name
      await expect(body.locator('figure.visual-media img')).toBeVisible({ timeout: 15_000 })
      await expect(failed).toHaveCount(0)
      expect(violations, 'API contract validation errors on the writer page').toEqual([])
    } finally {
      await member.close()
    }

    await page.goto('/_kanri/media')
    await expect(page.getByRole('heading', { name: 'Media' })).toBeVisible()
    await expect(page.locator('.media-card', { hasText: FILE })).toBeVisible()
    await page.reload()
    await expect(page.locator('.media-card', { hasText: FILE })).toBeVisible()
    await page.goto('/_kanri/admin/users')
    await expect(userRow(page)).toContainText('No limit')
  })

  test('the site upload cap persists and shows in the media library', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/media')
    const { row, input } = siteCapRow(page)
    await expect(input).toHaveValue('')
    await saveSiteCap(page, '50')
    await page.reload()
    await expect(input).toHaveValue('50')
    await expect(row).toContainText('GB')

    await page.goto('/_kanri/media')
    let { panel } = await openUploadPanel(page)
    const line = panel.getByText(/^Site uploads: .+ of 50\.0 GB$/)
    await expect(line).toBeVisible()
    await expect(panel.getByRole('progressbar', { name: /^Site uploads: .+ of 50\.0 GB$/ })).toBeVisible()

    await page.goto('/_kanri/admin/settings/media')
    await expect(input).toHaveValue('50')
    await saveSiteCap(page, '')
    await page.reload()
    await expect(input).toHaveValue('')

    await page.goto('/_kanri/media')
    const cleared = await openUploadPanel(page)
    panel = cleared.panel
    expect(cleared.usage.site_cap_bytes).toBeNull()
    await expect(panel.getByText(/^Site uploads:/)).toHaveCount(0)
    await expect(panel.getByRole('progressbar')).toHaveCount(0)
  })
})
