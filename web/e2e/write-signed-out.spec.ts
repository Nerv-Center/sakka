import type { Browser, Page } from '@playwright/test'
import { readFile } from 'node:fs/promises'
import { test, expect, workerServer } from './fixtures'
import { apiBase, apiFetch, purgePost, seedSpaceRole } from './_helpers'
import { createRecordPost, deleteRecordPost } from './support/post-documents-api'
import type { PostDocumentState } from '../src/editor/visual/save-flight'

// A post open on /write whose author is no longer the signed-in user, because the session ended or another user signed
// in in the same browser: the page stays, opens a dialog naming the account to sign in as and the text the server does
// not have, and keeps the text; once the same author signs in again, saving resumes and the server holds every word.

const SPACE = 'example'
const CATEGORY = 'general'
const AUTHOR = { username: 'e2e_admin', password: 'e2e_password_123' }
type Account = typeof AUTHOR
/** The dialog title and the short header state for each way the page loses its author. */
const SIGNED_OUT = { dialog: 'You are signed out', state: 'Signed out' }
const USER_CHANGED = { dialog: 'Another user is signed in', state: 'Another user signed in' }

async function signIn(page: Page, account: Account = AUTHOR) {
  await page.goto('/_kanri/login')
  await page.getByLabel('Username').fill(account.username)
  await page.getByLabel('Password').fill(account.password)
  await page.getByRole('button', { name: /^sign in$/i }).click()
  await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/, { timeout: 8_000 })
}

async function signOut(page: Page) {
  await page.goto('/_kanri/admin/dashboard')
  await page.getByTestId('kanri-rail-account').click()
  await page.getByTestId('kanri-account-signout').click()
  await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })
}

/** Two pages of one fresh browser context, so they share its cookies; the writer page is signed in as the author. */
async function twoTabs(browser: Browser) {
  const context = await browser.newContext({ baseURL: workerServer().baseURL, storageState: { cookies: [], origins: [] } })
  const writer = await context.newPage(), other = await context.newPage()
  await signIn(writer)
  return { context, writer, other }
}

/**
 * Two tabs where the other page signs the author out. The writer page's saves wait until `signedOut()`, so a save typed
 * before the sign-out reaches the server only after it.
 *
 * The test server runs without an API token, so it serves a request without a valid session as its development
 * admin rather than answering 401. Between `signedOut()` and `signedIn()` the writer's saves are therefore answered
 * with the 401 a server with a token sends; every other request, and every save after `signedIn()`, goes to the server.
 */
async function author(browser: Browser) {
  const { context, writer, other } = await twoTabs(browser)
  let ended!: () => void, sessionEnded = false
  const signOutDone = new Promise<void>(resolve => { ended = resolve })
  await writer.route('**/api/**', async route => {
    if (route.request().method() === 'GET' || !route.request().url().includes('post-documents')) return route.fallback()
    await signOutDone
    if (sessionEnded) return route.fulfill({ status: 401, contentType: 'application/json', body: JSON.stringify({ error: 'Unauthorized' }) })
    return route.fallback()
  })
  return {
    context, writer, other,
    async signedOut() { await signOut(other); sessionEnded = true; ended() },
    async signedIn() { await signIn(other); sessionEnded = false },
  }
}

/**
 * Registers an instance admin through an invitation and gives it the editor role in the space. Its session could save
 * the author's post, so only the page naming its author keeps that session from saving it.
 */
async function addEditor(account: Account): Promise<number> {
  const invite = await apiFetch('/admin/invitations', { method: 'POST', body: JSON.stringify({ role: 'admin' }) })
  if (!invite.ok) throw new Error(`Invitation failed: ${invite.status} ${await invite.text()}`)
  const { token } = await invite.json() as { token: string }
  const registered = await fetch(`${apiBase()}/auth/register`, { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...account, invitation_token: token }) })
  if (!registered.ok) throw new Error(`Registration failed: ${registered.status} ${await registered.text()}`)
  const { user } = await registered.json() as { user: { id: number } }
  const granted = await seedSpaceRole(user.id, 'editor', SPACE)
  if (!granted.ok) throw new Error(`Grant failed: ${granted.status} ${await granted.text()}`)
  return user.id
}

/**
 * Checks the dialog names the author's account and shows the text typed before the refusal, closes it with Keep
 * writing, checks the short header state, types more, checks the page kept it, and opens the dialog again from the
 * header to see the new text.
 */
async function keepWriting(writer: Page, shown: typeof SIGNED_OUT, typed: { before?: string; whileSignedOut: string }) {
  const body = writer.getByRole('textbox', { name: 'Document body' })
  const state = writer.locator('.signed-out-state'), dialog = writer.getByRole('dialog', { name: shown.dialog })
  await expect(dialog).toBeVisible({ timeout: 20_000 })
  await expect(dialog.locator('.signed-out-account:not(.now)')).toContainText(`@${AUTHOR.username}`)
  if (typed.before) await expect(dialog.locator('.diff-unified')).toContainText(typed.before)
  await dialog.getByRole('button', { name: 'Keep writing' }).click()
  await expect(dialog).toBeHidden()
  await expect(state).toHaveText(shown.state)
  await body.click()
  await writer.keyboard.press('Control+End')
  await writer.keyboard.type(` ${typed.whileSignedOut}`)
  await expect(body).toContainText(typed.whileSignedOut)
  // Nothing sends the author away: the page, its header and the text stay.
  await writer.waitForTimeout(4_000)
  await expect(writer).toHaveURL(/\/_kanri\/write\//)
  await expect(state).toHaveText(shown.state)
  await expect(dialog).toBeHidden()
  await expect(writer.getByRole('button', { name: 'Sign in', exact: true })).toBeVisible()
  await expect(body).toContainText(typed.whileSignedOut)
  await state.click()
  await expect(dialog.locator('.diff-unified')).toContainText(typed.whileSignedOut)
}

/** Signs the author in again on the other page, returns to the writer page and waits for its save. */
async function resumeAfterSignIn(writer: Page, signedIn: () => Promise<void>) {
  await signedIn()
  await writer.bringToFront()
  await writer.evaluate(() => window.dispatchEvent(new Event('focus')))
  await expect(writer.getByRole('dialog')).toBeHidden({ timeout: 20_000 })
  await expect(writer.locator('.save-status')).toHaveText('Saved', { timeout: 20_000 })
  await expect(writer.locator('.managed-editor.signed-out')).toHaveCount(0)
}

test('a new post keeps its text through a sign-out elsewhere and saves after signing in again', async ({ browser }) => {
  test.setTimeout(90_000)
  const stamp = Date.now(), title = `Signed out new ${stamp}`
  const { context, writer, other, signedOut, signedIn } = await author(browser)
  let slug = ''
  try {
    await writer.goto(`/_kanri/write/${SPACE}/${CATEGORY}`)
    const body = writer.getByRole('textbox', { name: 'Document body' })
    await expect(body).toBeEditable({ timeout: 15_000 })
    await writer.getByRole('textbox', { name: 'Article title' }).fill(title)
    await body.click()
    await writer.keyboard.type('Typed before the sign-out.')
    await expect(body).toContainText('Typed before the sign-out.')

    await signedOut()
    await keepWriting(writer, SIGNED_OUT, { before: 'Typed before the sign-out.', whileSignedOut: 'Typed while signed out.' })
    await resumeAfterSignIn(writer, signedIn)

    await expect(writer).toHaveURL(new RegExp(`/_kanri/write/${SPACE}/${CATEGORY}/[^/?]+$`))
    slug = decodeURIComponent(new URL(writer.url()).pathname.split('/').pop()!)
    const resolved = await other.request.get(`/api/spaces/${SPACE}/post-documents/resolve/${CATEGORY}/${encodeURIComponent(slug)}`)
    expect(resolved.ok(), `${resolved.status()} ${await resolved.text()} ${writer.url()}`).toBe(true)
    const stored = await resolved.json() as { kind: string; document: PostDocumentState }
    expect(stored.document.document.metadata.title).toBe(title)
    expect(stored.document.document.body).toContain('Typed before the sign-out.')
    expect(stored.document.document.body).toContain('Typed while signed out.')
  } finally {
    await context.close()
    if (slug) await purgePost(slug)
  }
})

test('a saved post keeps its changes through a sign-out elsewhere and saves after signing in again', async ({ page: adminPage, browser }) => {
  test.setTimeout(90_000)
  const created = await createRecordPost(adminPage, { space: SPACE, category: CATEGORY, title: `Signed out saved ${Date.now()}`, body: 'Saved text.' })
  const { context, writer, other, signedOut, signedIn } = await author(browser)
  try {
    await writer.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${created.location.slug}`)
    const body = writer.getByRole('textbox', { name: 'Document body' })
    await expect(body).toContainText('Saved text.', { timeout: 15_000 })
    await body.locator('p', { hasText: 'Saved text.' }).click()
    await writer.keyboard.press('End')
    await writer.keyboard.type(' Typed before the sign-out.')
    await expect(body).toContainText('Typed before the sign-out.')

    await signedOut()
    await keepWriting(writer, SIGNED_OUT, { before: 'Typed before the sign-out.', whileSignedOut: 'Typed while signed out.' })
    await resumeAfterSignIn(writer, signedIn)

    const response = await other.request.get(`/api/post-documents/${encodeURIComponent(created.postId)}`)
    expect(response.ok()).toBe(true)
    const stored = await response.json() as PostDocumentState
    expect(stored.document.body).toContain('Typed before the sign-out.')
    expect(stored.document.body).toContain('Typed while signed out.')
  } finally {
    await context.close()
    const latest = await adminPage.request.get(`/api/post-documents/${encodeURIComponent(created.postId)}`)
    await deleteRecordPost(adminPage, latest.ok() ? await latest.json() as PostDocumentState : created)
  }
})

test('Download in the signed-out dialog saves the post file with the settings in this tab, as the server then stores it', async ({ page: adminPage, browser }) => {
  test.setTimeout(90_000)
  const stamp = Date.now(), summary = `Summary typed before the sign-out ${stamp}`
  const created = await createRecordPost(adminPage, { space: SPACE, category: CATEGORY, title: `Signed out download ${stamp}`, body: 'Saved text.' })
  const postPath = `/api/post-documents/${encodeURIComponent(created.postId)}`
  const { context, writer, other, signedOut, signedIn } = await author(browser)
  try {
    await writer.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${created.location.slug}`)
    await expect(writer.getByRole('textbox', { name: 'Document body' })).toContainText('Saved text.', { timeout: 15_000 })
    await writer.getByRole('textbox', { name: 'Article summary' }).fill(summary)

    await signedOut()
    const dialog = writer.getByRole('dialog', { name: SIGNED_OUT.dialog })
    await expect(dialog).toBeVisible({ timeout: 20_000 })
    const downloading = writer.waitForEvent('download')
    await dialog.getByRole('button', { name: 'Download' }).click()
    const download = await downloading
    expect(download.suggestedFilename()).toBe(`${created.location.slug}.typ`)
    const file = await readFile(await download.path(), 'utf8')
    expect(file.startsWith('---')).toBe(true)
    expect(file).toContain(`summary = "${summary}"`)
    expect(file).toContain('Saved text.')

    // Signed in again, the page saves the same draft, and the file the server stores for it is the one downloaded.
    await resumeAfterSignIn(writer, signedIn)
    const stored = await (await other.request.get(postPath)).json() as PostDocumentState
    expect(stored.document.metadata.summary).toBe(summary)
    const exported = await other.request.get(`${postPath}/export?revision=${encodeURIComponent(stored.draftRevision)}&format=source`)
    expect(exported.ok(), `${exported.status()} ${await exported.text()}`).toBe(true)
    expect(await exported.text()).toBe(file)
  } finally {
    await context.close()
    const latest = await adminPage.request.get(postPath)
    await deleteRecordPost(adminPage, latest.ok() ? await latest.json() as PostDocumentState : created)
  }
})

test('Download saves the text alone and says so when the post file module does not load, until the dialog closes', async ({ page: adminPage, browser }) => {
  test.setTimeout(90_000)
  const stamp = Date.now()
  const created = await createRecordPost(adminPage, { space: SPACE, category: CATEGORY, title: `Signed out text only ${stamp}`, body: 'Saved text.' })
  const { context, writer, signedOut } = await author(browser)
  try {
    // The worker started for Download fetches this module; without it the file cannot be built.
    await context.route(/sakka_post_file_bg-[^/]*\.wasm$/, route => route.abort())
    await writer.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${created.location.slug}`)
    await expect(writer.getByRole('textbox', { name: 'Document body' })).toContainText('Saved text.', { timeout: 15_000 })
    await writer.getByRole('textbox', { name: 'Article summary' }).fill(`Summary ${stamp}`)

    await signedOut()
    const dialog = writer.getByRole('dialog', { name: SIGNED_OUT.dialog })
    await expect(dialog).toBeVisible({ timeout: 20_000 })
    const note = dialog.locator('.signed-out-note')
    await expect(note).toHaveCount(0)
    const downloading = writer.waitForEvent('download')
    await dialog.getByRole('button', { name: 'Download' }).click()
    const download = await downloading
    expect(download.suggestedFilename()).toBe(`${created.location.slug}.typ`)
    expect(await readFile(await download.path(), 'utf8')).toBe('Saved text.')
    await expect(note).toHaveText('The download has the text only. The settings could not be added to the file.')
    await expect(note).toHaveAttribute('role', 'status')

    await dialog.getByRole('button', { name: 'Keep writing' }).click()
    await expect(dialog).toBeHidden()
    await writer.locator('.signed-out-state').click()
    await expect(dialog).toBeVisible()
    await expect(note).toHaveCount(0)
  } finally {
    await context.close()
    const latest = await adminPage.request.get(`/api/post-documents/${encodeURIComponent(created.postId)}`)
    await deleteRecordPost(adminPage, latest.ok() ? await latest.json() as PostDocumentState : created)
  }
})

test('a saved post keeps its changes when another user signs in in the same browser and saves after the author signs in again', async ({ page: adminPage, browser }) => {
  test.setTimeout(90_000)
  const stamp = Date.now(), summary = `Summary typed after another user signed in ${stamp}`
  const second = { username: `e2e_second_${stamp}`, password: 'e2e_second_password_123' }
  const secondId = await addEditor(second)
  const created = await createRecordPost(adminPage, { space: SPACE, category: CATEGORY, title: `Other user ${stamp}`, body: 'Saved text.' })
  const postPath = `/api/post-documents/${encodeURIComponent(created.postId)}`
  const { context, writer, other } = await twoTabs(browser)
  const signedInNow = async () => (await (await context.request.get('/api/auth/me')).json() as { username: string }).username
  try {
    await writer.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${created.location.slug}`)
    await expect(writer.getByRole('textbox', { name: 'Document body' })).toContainText('Saved text.', { timeout: 15_000 })
    await expect(writer.locator('.save-status')).toHaveText('Saved')

    await signIn(other, second)
    expect(await signedInNow()).toBe(second.username)

    // The summary changes without the writer page getting focus, so the page does not ask who is signed in first and
    // its automatic save goes out with the second user's session.
    const sent: string[] = []
    writer.on('request', request => { if (request.method() !== 'GET' && request.url().includes('post-documents')) sent.push(`${request.method()} ${request.url()}`) })
    const answered = writer.waitForResponse(response => response.request().method() === 'PUT' && new URL(response.url()).pathname === postPath)
    await writer.getByRole('textbox', { name: 'Article summary' }).evaluate((field: HTMLTextAreaElement, text) => {
      field.value = text
      field.dispatchEvent(new Event('input', { bubbles: true }))
    }, summary)
    const refused = await answered
    expect(refused.request().headers()['x-sakka-expected-user']).toBe(String(workerServer().adminId))
    expect(refused.status()).toBe(401)
    expect(await refused.json()).toMatchObject({ code: 'user_changed' })

    const dialog = writer.getByRole('dialog', { name: USER_CHANGED.dialog })
    await expect(dialog).toBeVisible({ timeout: 20_000 })
    await expect(dialog.locator('.signed-out-account.now')).toContainText(`@${second.username}`)
    await expect(writer.locator('.signed-out-unsaved')).toContainText('Not saved since')
    // Only the summary changed: the dialog counts one setting and lists it with its saved and current value, and no text comparison.
    await expect(dialog.locator('.signed-out-figures dd').first()).toHaveText('1 setting')
    await expect(dialog.locator('.signed-out-setting dt')).toHaveText(['Article summary'])
    await expect(dialog.locator('.signed-out-setting .was')).toHaveText(['None'])
    await expect(dialog.locator('.signed-out-setting .now')).toHaveText([summary])
    await expect(dialog.locator('.diff-unified')).toHaveCount(0)
    // The refusal leaves the second user signed in and the stored draft as it was.
    expect(await signedInNow()).toBe(second.username)
    const kept = await adminPage.request.get(postPath)
    expect(kept.ok()).toBe(true)
    const draft = await kept.json() as PostDocumentState
    expect(draft.draftRevision).toBe(created.draftRevision)
    expect(draft.document.metadata.summary).toBe('')

    await keepWriting(writer, USER_CHANGED, { whileSignedOut: 'Typed while another user is signed in.' })
    // Only the refused save reached the server.
    expect(sent).toHaveLength(1)
    await resumeAfterSignIn(writer, () => signIn(other))

    const response = await adminPage.request.get(postPath)
    expect(response.ok()).toBe(true)
    const stored = await response.json() as PostDocumentState
    expect(stored.document.metadata.summary).toBe(summary)
    expect(stored.document.body).toContain('Saved text.')
    expect(stored.document.body).toContain('Typed while another user is signed in.')
  } finally {
    await context.close()
    const latest = await adminPage.request.get(postPath)
    await deleteRecordPost(adminPage, latest.ok() ? await latest.json() as PostDocumentState : created)
    await apiFetch(`/admin/spaces/${SPACE}/permissions/${secondId}`, { method: 'DELETE' }).catch(() => {})
    await apiFetch(`/admin/users/${secondId}`, { method: 'DELETE' }).catch(() => {})
  }
})

/** How many browser copies of post text the page's browser holds; a probe never creates the database. */
function storedCopies(page: Page) {
  return page.evaluate(async () => {
    if (!(await indexedDB.databases()).some(database => database.name === 'sakka-document-recovery')) return 0
    return await new Promise<number>((resolve, reject) => {
      const request = indexedDB.open('sakka-document-recovery')
      request.onerror = () => reject(request.error)
      request.onsuccess = () => {
        const database = request.result
        if (!database.objectStoreNames.contains('documents')) { database.close(); resolve(0); return }
        const count = database.transaction('documents').objectStore('documents').count()
        count.onsuccess = () => { database.close(); resolve(count.result) }
        count.onerror = () => { database.close(); reject(count.error) }
      }
    })
  })
}

test('a post opened from a file finds its browser copy after a sign-out elsewhere and after its tab closes', async ({ browser }) => {
  test.setTimeout(90_000)
  const typed = `Typed before the sign-out ${Date.now()}.`
  // The scaffold's hello-world post exists only as a file, so its page finds the browser copy through the salt kept in
  // this browser, which a sign-out removes. Nothing here saves it, so it stays a file post.
  const address = `/_kanri/write/${SPACE}/${CATEGORY}/hello-world`
  const { context, writer, signedOut, signedIn } = await author(browser)
  try {
    const resolved = writer.waitForResponse(response => response.url().includes(`/post-documents/resolve/${CATEGORY}/hello-world`))
    await writer.goto(address)
    expect(((await (await resolved).json()) as { kind: string }).kind).toBe('file')
    const body = writer.getByRole('textbox', { name: 'Document body' })
    await expect(body).toBeEditable({ timeout: 15_000 })
    await body.click()
    await writer.keyboard.press('Control+End')
    await writer.keyboard.type(` ${typed}`)
    await expect(body).toContainText(typed)
    await expect.poll(() => storedCopies(writer), { timeout: 10_000 }).toBe(1)

    // The other tab signs out, which removes every copy in this browser; the post page writes its copy again.
    await writer.evaluate(() => {
      const purges = new BroadcastChannel('sakka-document-recovery-purge'), seen = window as Window & { purges?: number }
      seen.purges = 0
      purges.onmessage = () => { seen.purges! += 1 }
    })
    await signedOut()
    await expect(writer.getByRole('dialog', { name: SIGNED_OUT.dialog })).toBeVisible({ timeout: 20_000 })
    await expect.poll(() => writer.evaluate(() => (window as Window & { purges?: number }).purges)).toBe(1)
    await expect.poll(() => storedCopies(writer), { timeout: 10_000 }).toBe(1)
    await writer.close()

    await signedIn()
    const reopened = await context.newPage()
    await reopened.goto(address)
    await expect(reopened.getByText('Unsaved changes from this browser were restored.')).toBeVisible({ timeout: 15_000 })
    await expect(reopened.getByRole('textbox', { name: 'Document body' })).toContainText(typed)
  } finally {
    await context.close()
  }
})
