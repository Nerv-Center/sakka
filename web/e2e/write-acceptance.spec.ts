import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'fs'
import { tmpdir } from 'os'
import { dirname, join } from 'path'
import type { Locator, Page } from '@playwright/test'
import { test, expect, workerServer } from './fixtures'
import { apiFetch, png, purgePost } from './_helpers'
import { rebuild } from './_build'
import { createRecordPost, deleteRecordPost, publishAndWait, saveDraft } from './support/post-documents-api'
import { paste } from './support/visual-writing'
import type { PostDocumentState } from '../src/editor/visual/save-flight'

// The owner's writing loop on a real server: /write opens blog posts in the
// visual editor, saves them, publishes them to the built site and to the
// post's .typ file, and guards leaving, signing out and outside edits.

const SPACE = 'example'
const CATEGORY = 'general'

/** The post's file in the worker's project. */
function postFile(slug: string) {
  return join(dirname(workerServer().dbPath), 'content', SPACE, CATEGORY, `${slug}.typ`)
}

/** The browser copies in the recovery store, each as JSON; none when the database does not exist. */
function recoveryCopies(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const names = (await indexedDB.databases()).map(database => database.name)
    if (!names.includes('sakka-document-recovery')) return []
    const db = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open('sakka-document-recovery')
      request.onsuccess = () => resolve(request.result); request.onerror = () => reject(request.error)
    })
    try {
      if (!db.objectStoreNames.contains('documents')) return []
      return await new Promise<string[]>((resolve, reject) => {
        const request = db.transaction('documents', 'readonly').objectStore('documents').getAll()
        request.onsuccess = () => resolve(request.result.map(record => JSON.stringify(record))); request.onerror = () => reject(request.error)
      })
    } finally { db.close() }
  })
}

/** Every post in the space, with its body. */
async function spacePosts(): Promise<{ slug: string; category: string; body: string }[]> {
  const listed = await apiFetch(`/spaces/${SPACE}/posts`)
  if (!listed.ok) throw new Error(`Listing posts failed: ${listed.status} ${await listed.text()}`)
  const entries = await listed.json() as { slug: string; category: string }[]
  return Promise.all(entries.map(async entry => {
    const response = await apiFetch(`/spaces/${SPACE}/${entry.category}/posts/${entry.slug}`)
    const post = response.ok ? await response.json() as { body: string } : { body: '' }
    return { slug: entry.slug, category: entry.category, body: post.body }
  }))
}

/**
 * Clicks a top-level block of the writing view and waits until the editor has read the caret in it. The browser
 * reports a click's caret in a selectionchange event a few milliseconds later, and a toolbar command acts on the
 * caret the editor last read; an event still queued from the previous key press can arrive first, so waiting for
 * any selectionchange is not enough. Tiptap puts the editor on its root element for tests.
 */
async function placeCaret(block: Locator) {
  await block.click()
  await expect.poll(() => block.evaluate(element => {
    type Selection = { $head: { depth: number; before(): number } }
    const root = element.closest<HTMLElement & { editor: { state: { selection: Selection }; view: { nodeDOM(at: number): Node | null } } }>('.ProseMirror')!
    const { $head } = root.editor.state.selection
    return $head.depth > 0 && root.editor.view.nodeDOM($head.before()) === element
  })).toBe(true)
}

async function readPostDocument(page: Page, postId: string): Promise<PostDocumentState> {
  const response = await page.request.get(`/api/post-documents/${encodeURIComponent(postId)}`)
  if (!response.ok()) throw new Error(`Reading the post failed: ${response.status()} ${await response.text()}`)
  return response.json() as Promise<PostDocumentState>
}

test('write, save, publish and reload a post with every common element', async ({ page }) => {
  test.setTimeout(120_000)
  const slug = 'acceptance-trip'
  const imageName = `acceptance-${Date.now()}.png`
  const pasted = ['Pasted first line', 'Pasted second line', 'Pasted third line']
  const folder = mkdtempSync(join(tmpdir(), 'sakka-acceptance-'))
  const imagePath = join(folder, imageName)
  writeFileSync(imagePath, png(64, 40))
  await purgePost(slug)
  try {
    await page.goto(`/_kanri/write/${SPACE}/${CATEGORY}`)
    const body = page.getByRole('textbox', { name: 'Document body' })
    await expect(body).toBeEditable({ timeout: 15_000 })
    await page.getByRole('textbox', { name: 'Article title' }).fill('Acceptance trip')

    // A line, a paragraph and an empty paragraph; then the line becomes a heading through the block format
    // control. The editor refuses a block change until the parse of the current text has arrived, so the
    // change is repeated until the heading shows.
    await body.click()
    await page.keyboard.type('Morning')
    await page.keyboard.press('Enter')
    await page.keyboard.type('We left the harbour before sunrise.')
    await page.keyboard.press('Enter')
    await expect(body.locator('p')).toHaveText(['Morning', 'We left the harbour before sunrise.', ''])
    await placeCaret(body.locator('p', { hasText: 'Morning' }))
    const style = page.getByRole('combobox', { name: 'Paragraph style' })
    await expect(async () => {
      await style.selectOption('h2')
      await expect(body.getByRole('heading', { level: 2, name: 'Morning' })).toBeVisible({ timeout: 1_000 })
    }).toPass({ timeout: 20_000 })
    await expect(body.locator('h2')).toHaveText(['Morning'])
    await expect(body.locator('p')).toHaveText(['We left the harbour before sunrise.', ''])

    // A two-item bulleted list through the toolbar, in the empty paragraph.
    await placeCaret(body.locator('p').last())
    await page.getByRole('button', { name: 'Bulleted list' }).click()
    await expect(body.locator('h2 + p + ul li')).toHaveCount(1)
    await page.keyboard.type('Rope')
    await page.keyboard.press('Enter')
    await page.keyboard.type('Lantern')
    await expect(body.locator('h2 + p + ul li')).toHaveText('Rope')
    await expect(body.locator('li')).toHaveText(['Rope', 'Lantern'])
    await page.keyboard.press('Enter')
    await page.keyboard.press('Enter')

    // A link through Insert link.
    await page.getByRole('button', { name: 'Insert link' }).click()
    const linkDialog = page.getByRole('dialog', { name: 'Insert link' })
    await linkDialog.getByLabel('Text').fill('the trip notes')
    await linkDialog.getByLabel('URL').fill('https://example.com/trip-notes')
    await linkDialog.getByRole('button', { name: 'Insert link', exact: true }).click()
    await expect(linkDialog).toBeHidden()
    await expect(body.locator('ul + p a', { hasText: 'the trip notes' })).toBeVisible()

    // An image uploaded in the Image dialog.
    await page.getByRole('button', { name: 'Image', exact: true }).click()
    const imageDialog = page.getByRole('dialog', { name: 'Insert image' })
    await imageDialog.locator('input[type="file"]').setInputFiles(imagePath)
    const insert = imageDialog.getByRole('button', { name: 'Insert', exact: true })
    await expect(insert).toBeEnabled({ timeout: 15_000 })
    await insert.click()
    await expect(imageDialog).toBeHidden()
    await expect(body.locator('figure.visual-media img')).toBeVisible()

    // Plain text with two line breaks, pasted where the caret is: below the picture.
    await paste(page, pasted.join('\n'))
    await expect(body.locator('figure.visual-media ~ p')).toHaveText(pasted)

    const header = page.locator('.document-header')
    await expect(header.locator('.save-status')).toHaveText('Saved', { timeout: 15_000 })
    const explicitSave = page.waitForResponse(response => response.request().method() === 'PUT' && /\/api\/post-documents\/[^/]+$/.test(new URL(response.url()).pathname))
    await page.keyboard.press('Control+S')
    const saved = await explicitSave
    expect(saved.ok()).toBe(true)
    expect(((await saved.json()) as PostDocumentState).document.body).toContain(pasted.join('\n\n'))
    await expect(header.locator('.save-status')).toHaveText('Saved')
    await header.getByRole('button', { name: 'Publish now' }).click()
    const publishDialog = page.getByRole('dialog', { name: 'Publish article' })
    await publishDialog.getByRole('button', { name: 'Publish', exact: true }).click()
    await expect(header.locator('.status-pill')).toHaveText('Published', { timeout: 30_000 })
    await expect(page).toHaveURL(new RegExp(`/write/${SPACE}/${CATEGORY}/${slug}`))

    await page.reload()
    await expect(body).toBeEditable({ timeout: 15_000 })
    await expect(page.getByRole('textbox', { name: 'Article title' })).toHaveValue('Acceptance trip')
    await expect(body.locator('h2')).toHaveText(['Morning'])
    await expect(body.locator('h2 + p + ul li')).toHaveText('Rope')
    await expect(body.locator('li')).toHaveText(['Rope', 'Lantern'])
    await expect(body.locator('a', { hasText: 'the trip notes' })).toBeVisible()
    await expect(body.locator('figure.visual-media img')).toBeVisible()
    await expect(body.locator('figure.visual-media ~ p')).toHaveText(pasted)
    await expect(header.locator('.status-pill')).toHaveText('Published')

    await page.getByRole('button', { name: 'Preview', exact: true }).click()
    const previewDialog = page.getByRole('dialog', { name: 'Article preview' })
    await expect(previewDialog.locator('iframe')).toHaveAttribute('src', /^\/api\/preview\/html\//, { timeout: 30_000 })
    await previewDialog.getByRole('button', { name: 'Close article preview' }).click()

    const publicPage = await page.request.get(`/blogs/${SPACE}/${CATEGORY}/${slug}/`)
    expect(publicPage.ok()).toBe(true)
    // The post's own text, without the site's navigation around it.
    const html = /<div class="post-body[^"]*">([\s\S]*?)<\/div>/.exec(await publicPage.text())?.[1] ?? ''
    // Typst's HTML keeps <h1> for the post title, so a second-level heading (`==`) is an <h3>.
    expect(html).toMatch(/<h3[^>]*>Morning<\/h3>/)
    expect(html.match(/<li[\s>]/g)).toHaveLength(2)
    expect(html).toContain('href="https://example.com/trip-notes"')
    expect(html).toMatch(new RegExp(`<img[^>]*${imageName.replace('.', '\\.')}`))
    // Each pasted line is a paragraph of its own.
    for (const line of pasted) expect(html).toContain(`<p>${line}</p>`)

    const file = readFileSync(postFile(slug), 'utf8')
    expect(file).toContain('== Morning')
    expect(file).toContain('- Rope\n- Lantern')
    expect(file).toContain('#link(')
    expect(file).toContain('#media(')
    expect(file).toContain(imageName)
    for (const line of pasted) expect(file).toMatch(new RegExp(`^${line}$`, 'm'))
  } finally {
    await purgePost(slug)
    rmSync(folder, { recursive: true, force: true })
  }
})

test('leaving a new post without a title asks first', async ({ page }) => {
  const text = `Untitled thought ${Date.now()}`
  const before = (await spacePosts()).map(post => `${post.category}/${post.slug}`).sort()
  await page.goto(`/_kanri/write/${SPACE}/${CATEGORY}`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable({ timeout: 15_000 })
  await body.click()
  await page.keyboard.type(text)

  const posts = page.locator('.managed-rail').getByRole('button', { name: 'Posts', exact: true })
  await posts.click()
  const question = page.getByRole('dialog', { name: 'Leave without saving?' })
  await expect(question).toBeVisible()
  await question.getByRole('button', { name: 'Stay', exact: true }).click()
  await expect(question).toBeHidden()
  await expect(page).toHaveURL(new RegExp(`/write/${SPACE}/${CATEGORY}`))
  await expect(body).toContainText(text)

  await posts.click()
  await expect(question).toBeVisible()
  await question.getByRole('button', { name: 'Leave', exact: true }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${SPACE}/posts`))

  const after = await spacePosts()
  expect(after.map(post => `${post.category}/${post.slug}`).sort()).toEqual(before)
  expect(after.filter(post => post.body.includes(text))).toEqual([])
})

test('logout clears the browser copies', async ({ page: adminPage, browser }) => {
  const context = await browser.newContext({ baseURL: workerServer().baseURL, storageState: { cookies: [], origins: [] } })
  const page = await context.newPage()
  let created: PostDocumentState | undefined
  try {
    await page.goto('/_kanri/login')
    await page.getByLabel('Username').fill('e2e_admin')
    await page.getByLabel('Password').fill('e2e_password_123')
    await page.getByRole('button', { name: /^sign in$/i }).click()
    await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/, { timeout: 8_000 })

    created = await createRecordPost(page, { space: SPACE, category: CATEGORY, title: `Logout copy ${Date.now()}`, body: 'Saved text.' })
    await page.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${created.location.slug}`)
    const body = page.getByRole('textbox', { name: 'Document body' })
    await expect(body).toContainText('Saved text.', { timeout: 15_000 })

    // Saves fail, so the changes are held only in this browser.
    await page.route('**/api/post-documents/**', route => route.request().method() === 'PUT' ? route.abort() : route.fallback())
    await body.locator('p', { hasText: 'Saved text.' }).click()
    await page.keyboard.press('End')
    await page.keyboard.type(' Typed only here.')
    await expect(body).toContainText('Typed only here.')

    // The browser copy holds the changes, so leaving asks nothing.
    await page.locator('.managed-rail').getByRole('button', { name: 'Posts', exact: true }).click()
    await expect(page).toHaveURL(new RegExp(`/s/${SPACE}/posts`), { timeout: 15_000 })
    const copies = await recoveryCopies(page)
    expect(copies.filter(copy => copy.includes('Typed only here.'))).toHaveLength(1)

    await page.getByTestId('kanri-rail-account').click()
    await page.getByTestId('kanri-account-signout').click()
    await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })
    await expect.poll(async () => (await recoveryCopies(page)).length).toBe(0)
  } finally {
    await context.close()
    if (created) await deleteRecordPost(adminPage, await readPostDocument(adminPage, created.postId))
  }
})

test('an outside edit to the file is shown before publishing over it', async ({ page }) => {
  test.setTimeout(90_000)
  const created = await createRecordPost(page, { space: SPACE, category: CATEGORY, title: `Outside edit ${Date.now()}`, body: 'Original text.' })
  const slug = created.location.slug
  try {
    await saveDraft(page, await publishAndWait(page, created), 'Draft text.')
    const path = postFile(slug)
    const file = readFileSync(path, 'utf8')
    expect(file).toContain('Original text.')
    writeFileSync(path, file.replace('Original text.', 'Outside text.'))
    // The server reads changed post files at the start of a build.
    await rebuild(page.request)

    await page.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${slug}`)
    const body = page.getByRole('textbox', { name: 'Document body' })
    await expect(body).toContainText('Draft text.', { timeout: 15_000 })
    const notice = page.getByRole('status').filter({ hasText: 'The published post was changed outside the editor on' })
    await expect(notice).toBeVisible()
    await notice.getByRole('button', { name: 'Show changes' }).click()
    const dialog = page.getByRole('dialog', { name: 'Changes to the published post' })
    await expect(dialog).toContainText('Outside text.')
    await dialog.getByRole('button', { name: 'Publish my draft' }).click()
    await expect(dialog).toBeHidden()
    await expect(page.locator('.document-header .status-pill')).toHaveText('Published', { timeout: 30_000 })
    await expect.poll(async () => (await page.request.get(`/blogs/${SPACE}/${CATEGORY}/${slug}/`)).text(), { timeout: 30_000 }).toContain('Draft text.')
  } finally {
    await deleteRecordPost(page, await readPostDocument(page, created.postId))
  }
})

test('article settings are saved, scheduled and deleted', async ({ page }) => {
  test.setTimeout(90_000)
  const created = await createRecordPost(page, { space: SPACE, category: CATEGORY, title: `Settings check ${Date.now()}`, body: 'Settings body.' })
  const slug = created.location.slug
  let deleted = false
  try {
    await page.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${slug}`)
    const body = page.getByRole('textbox', { name: 'Document body' })
    await expect(body).toContainText('Settings body.', { timeout: 15_000 })
    const openSettings = () => page.locator('.managed-rail').getByRole('button', { name: 'Article settings' }).click()
    const settings = page.getByRole('dialog', { name: 'Article settings' })

    await openSettings()
    await settings.getByLabel('Tags').fill('alpha, beta')
    await settings.getByLabel('Date').fill('2025-03-14')
    await settings.getByLabel('Visibility').selectOption('unlisted')
    await settings.getByRole('button', { name: 'Done' }).click()
    await expect(settings).toBeHidden()
    const header = page.locator('.document-header')
    await expect(header.locator('.save-status')).toHaveText('Saved', { timeout: 15_000 })

    await page.reload()
    await expect(body).toContainText('Settings body.', { timeout: 15_000 })
    await openSettings()
    await expect(settings.getByLabel('Tags')).toHaveValue('alpha, beta')
    await expect(settings.getByLabel('Date')).toHaveValue('2025-03-14')
    await expect(settings.getByLabel('Visibility')).toHaveValue('unlisted')
    const stored = (await readPostDocument(page, created.postId)).document.metadata
    expect(stored).toMatchObject({ tags: ['alpha', 'beta'], date: '2025-03-14', visibility: 'unlisted' })

    // Schedule one day ahead, to the minute the time field takes.
    const now = new Date(Date.now() + 24 * 60 * 60 * 1000)
    const due = new Date(now.getFullYear(), now.getMonth(), now.getDate(), now.getHours(), now.getMinutes())
    const pad = (value: number) => String(value).padStart(2, '0')
    const local = `${due.getFullYear()}-${pad(due.getMonth() + 1)}-${pad(due.getDate())}T${pad(due.getHours())}:${pad(due.getMinutes())}`
    // The row shows the time as the page formats it, in the browser's locale.
    const shown = await page.evaluate(at => new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric', hour: 'numeric', minute: '2-digit' }).format(at), due.getTime())
    const scheduleRow = settings.getByRole('group', { name: 'Schedule' })
    await expect(scheduleRow).toContainText('Not scheduled')
    await scheduleRow.getByRole('button', { name: 'Schedule' }).click()
    const scheduleDialog = page.getByRole('dialog', { name: 'Schedule article' })
    await scheduleDialog.getByLabel('Publication time').fill(local)
    await scheduleDialog.getByRole('button', { name: 'Schedule', exact: true }).click()
    await expect(scheduleDialog).toBeHidden()
    await openSettings()
    await expect(scheduleRow).toContainText(shown)
    await expect(scheduleRow.getByRole('button', { name: 'Cancel' })).toBeVisible()
    const schedule = (await readPostDocument(page, created.postId)).schedule
    expect(schedule?.state).toBe('waiting')
    expect(new Date(schedule!.dueAt).getTime()).toBe(due.getTime())

    await page.reload()
    await expect(body).toContainText('Settings body.', { timeout: 15_000 })
    await openSettings()
    await expect(scheduleRow).toContainText(shown)
    await scheduleRow.getByRole('button', { name: 'Cancel' }).click()
    await expect(scheduleRow).toContainText('Not scheduled')

    await page.reload()
    await expect(body).toContainText('Settings body.', { timeout: 15_000 })
    await openSettings()
    await expect(scheduleRow).toContainText('Not scheduled')
    await expect(scheduleRow.getByRole('button', { name: 'Cancel' })).toHaveCount(0)
    const cancelled = (await readPostDocument(page, created.postId)).schedule
    expect(cancelled === null || cancelled.state === 'cancelled').toBe(true)

    page.once('dialog', dialog => { void dialog.accept() })
    await settings.getByRole('button', { name: 'Delete article' }).click()
    deleted = true
    await expect(page).toHaveURL(new RegExp(`/s/${SPACE}/posts`), { timeout: 15_000 })
    await expect.poll(async () => (await apiFetch(`/spaces/${SPACE}/${CATEGORY}/posts/${slug}`)).status).toBe(404)
    const trash = await (await apiFetch('/trash')).json() as { slug: string }[]
    expect(trash.some(item => item.slug === slug)).toBe(true)
  } finally {
    if (deleted) await purgePost(slug)
    else await deleteRecordPost(page, await readPostDocument(page, created.postId))
  }
})
