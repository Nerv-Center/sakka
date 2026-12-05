/**
 * Upload limits end to end. An admin gives a writer a 1 MB allowance on the
 * Users page; the writer's 2 MB image dropped into a post in /write is
 * refused with the server's message; the admin lifts the allowance and Retry
 * stores the image. Separately, the site upload cap set in Settings > Media
 * persists and shows as the site line in the media library's upload panel.
 * A writer with an allowance sees the usage line and the server's refusal in
 * the /write image dialog and in the code editor's Attachments tab, and a
 * default allowance below 1 MB is not saved.
 */
import { test, expect, workerServer, type Locator, type Page } from './fixtures'
import { apiFetch, deleteMedia, dropPng, makePostUnreadable, noisePng, purgePost, seedSpaceRole } from './_helpers'
import { isContractViolation } from '../src/api/contract-console'

const SPACE = 'example'
const CATEGORY = 'general'
const SUFFIX = `${Date.now()}-${process.pid}`
const WRITER = `limits-writer-${SUFFIX}`
const PASSWORD = 'limits-writer-password-123'
const FILE = `limits-${SUFFIX}.png`
const SITE_CAP_KEY = 'media.upload.site_cap_bytes'
const DEFAULT_ALLOWANCE_KEY = 'media.upload.default_allowance_bytes'
const UNREADABLE = `limits-code-${SUFFIX}`
/** A file the writer has not stored, so an upload of it adds to their total. */
const NEW_FILE = `limits-new-${SUFFIX}.png`
/** The start of the server's refusal of NEW_FILE, as shown without a prefix. */
const REFUSAL = new RegExp(`^Could not upload ${NEW_FILE.replace(/\./g, '\\.')}: `)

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
    await purgePost(UNREADABLE)
    const lifted = await apiFetch(`/admin/users/${writerId}/upload-allowance`, { method: 'PUT', body: JSON.stringify({ allowance: 'none' }) })
    if (!lifted.ok) throw new Error(`Allowance reset failed: ${lifted.status} ${await lifted.text()}`)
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
      await expect(message).toHaveText(new RegExp(`^Could not upload ${FILE.replace(/\./g, '\\.')}: your upload limit is reached, `))
      // The server's sentence ends the message with a single full stop.
      await expect(message).toHaveText(/[^.]\.$/)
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

  test('a writer sees the usage line and the refusal in the image dialog and the Attachments tab', async ({ page, browser }) => {
    test.setTimeout(120_000)
    await page.goto('/_kanri/admin/users')
    await setAllowance(page, { customMb: 1 })

    const member = await browser.newContext({ baseURL: workerServer().baseURL })
    try {
      expect((await member.request.post('/api/auth/login', { data: { username: WRITER, password: PASSWORD } })).ok()).toBe(true)
      const usedBytes = async () => {
        const response = await member.request.get('/api/media/upload-usage')
        expect(response.ok()).toBe(true)
        return ((await response.json()) as { used_bytes: number }).used_bytes
      }
      // The writer's own draft, which the visual editor cannot read, so /write opens it in the code editor.
      const title = `Limits code ${SUFFIX}`
      const created = await member.request.post(`/api/spaces/${SPACE}/${CATEGORY}/posts`, { data: { title, slug: UNREADABLE, body: 'Text.', draft: true } })
      expect(created.ok(), `create: ${created.status()} ${await created.text()}`).toBe(true)
      makePostUnreadable(UNREADABLE, title, '#import "sakka.typ": media\n\nText.\n')
      const usedBefore = await usedBytes()
      const writer = await member.newPage()
      const refusedUpload = () => writer.waitForResponse(r => new URL(r.url()).pathname === '/api/media' && r.request().method() === 'POST')
      // New pixels: the server answers an upload of a file it already holds with the stored copy.
      const file = { name: NEW_FILE, mimeType: 'image/png', buffer: noisePng(840) }

      // The /write image dialog.
      await writer.goto(`/_kanri/write/${SPACE}/${CATEGORY}`)
      const body = writer.getByRole('textbox', { name: 'Document body' })
      await expect(body).toBeEditable({ timeout: 15_000 })
      await body.click()
      const openDialog = async () => {
        await writer.getByRole('button', { name: 'Image', exact: true }).click()
        const dialog = writer.getByRole('dialog', { name: 'Insert image' })
        await expect(dialog).toBeVisible()
        return dialog
      }
      let dialog = await openDialog()
      const line = dialog.locator('.upload-usage')
      await expect(line).toHaveText(/^Your uploads: .+ of 1\.0 MB$/)
      await expect(line.getByRole('progressbar', { name: /^Your uploads: / })).toBeVisible()
      let refused = refusedUpload()
      await dialog.locator('input[type="file"]').setInputFiles(file)
      expect((await refused).status()).toBe(507)
      const banner = dialog.locator('.dialog-banner')
      await expect(banner).toHaveText(REFUSAL)
      await expect(banner).not.toHaveText(/^Upload failed/)
      await expect(line).toHaveText(/^Your uploads: .+ of 1\.0 MB$/)
      await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
      await expect(dialog).toBeHidden()
      dialog = await openDialog()
      await expect(dialog.locator('.upload-usage')).toHaveText(/^Your uploads: .+ of 1\.0 MB$/)
      await expect(dialog.locator('.dialog-banner')).toHaveCount(0)
      expect(await usedBytes()).toBe(usedBefore)

      // The code editor's Attachments tab.
      await writer.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${UNREADABLE}`)
      await expect(writer.locator('[data-testid="head-title"]')).toBeVisible({ timeout: 15_000 })
      await writer.locator('[data-testid="tab-attachments"]').click()
      const tab = writer.locator('.attachments-tab')
      const row = tab.locator('.upload-usage-row')
      await expect(row).toContainText(/^Your uploads: .+ of 1\.0 MB/)
      await expect(row.getByRole('progressbar', { name: /^Your uploads: / })).toBeVisible()
      refused = refusedUpload()
      await tab.locator('input[type="file"]').setInputFiles(file)
      expect((await refused).status()).toBe(507)
      const refusal = tab.locator('.upload-banner')
      await expect(refusal).toContainText(REFUSAL)
      await expect(refusal).not.toContainText(/^Upload failed/)
      const dismiss = refusal.getByRole('button', { name: 'Dismiss' })
      await expect(dismiss).toBeVisible()
      await dismiss.click()
      await expect(refusal).toHaveCount(0)
      await expect(row).toContainText(/^Your uploads: .+ of 1\.0 MB/)
      await writer.reload()
      await expect(writer.locator('.attachments-tab .upload-usage-row')).toContainText(/^Your uploads: .+ of 1\.0 MB/)
      await expect(writer.locator('.attachments-tab .upload-banner')).toHaveCount(0)
      expect(await usedBytes()).toBe(usedBefore)
    } finally {
      await member.close()
    }
  })

  test('Settings > Media does not save a default allowance below 1 MB', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/media')
    const row = page.locator(`[data-setting-id="${DEFAULT_ALLOWANCE_KEY}"]`)
    const input = row.getByRole('spinbutton', { name: 'Default allowance per account' })
    await expect(input).toBeVisible()
    const before = await input.inputValue()
    const unit = row.getByRole('combobox', { name: /^Unit/ })
    const unitBefore = (await unit.textContent())?.trim()
    const writes: string[] = []
    page.on('request', r => { if (r.method() === 'PATCH' && r.url().endsWith('/api/settings/instance')) writes.push(r.postData() ?? '') })
    await unit.click()
    await page.getByRole('option', { name: 'MB', exact: true }).click()
    await input.fill('0.5')
    await input.press('Enter')
    await expect(row.getByRole('alert')).toHaveText('Enter at least 1 MB.')
    await expect(input).toHaveAttribute('aria-invalid', 'true')
    // 0.5 MB is 524288 bytes; nothing sent carries it.
    expect(writes.filter(w => w.includes('524288'))).toEqual([])
    await page.reload()
    await expect(input).toHaveValue(before)
    await expect(row.getByRole('combobox', { name: /^Unit/ })).toContainText(unitBefore ?? 'GB')
    await expect(row.getByRole('alert')).toHaveCount(0)
  })
})
