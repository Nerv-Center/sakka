import type { Browser, Page } from '@playwright/test'
import { test, expect, workerServer } from './fixtures'
import { purgePost } from './_helpers'
import { createRecordPost, deleteRecordPost } from './support/post-documents-api'
import type { PostDocumentState } from '../src/editor/visual/save-flight'

// A session that ends while a post is open on /write: the page stays, opens a dialog saying the author is
// signed out with the text the server does not have, and keeps the text; once the same author signs in
// again, saving resumes and the server holds every word.

const SPACE = 'example'
const CATEGORY = 'general'
const SIGNED_OUT = 'Signed out'

async function signIn(page: Page) {
  await page.goto('/_kanri/login')
  await page.getByLabel('Username').fill('e2e_admin')
  await page.getByLabel('Password').fill('e2e_password_123')
  await page.getByRole('button', { name: /^sign in$/i }).click()
  await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/, { timeout: 8_000 })
}

async function signOut(page: Page) {
  await page.goto('/_kanri/admin/dashboard')
  await page.getByTestId('kanri-rail-account').click()
  await page.getByTestId('kanri-account-signout').click()
  await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })
}

/**
 * Two pages of one fresh browser context, both signed in as the author. The writer page's saves wait until
 * `signedOut()`, so a save typed before the sign-out reaches the server only after it.
 *
 * The test server runs without an API token, so it serves a request without a valid session as its development
 * admin rather than answering 401. Between `signedOut()` and `signedIn()` the writer's saves are therefore answered
 * with the 401 a server with a token sends; every other request, and every save after `signedIn()`, goes to the server.
 */
async function author(browser: Browser) {
  const context = await browser.newContext({ baseURL: workerServer().baseURL, storageState: { cookies: [], origins: [] } })
  const writer = await context.newPage(), other = await context.newPage()
  await signIn(writer)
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
 * Closes the signed-out dialog, types more while signed out, checks the page kept it, opens the dialog again,
 * then signs in on the other page and waits for the save.
 */
async function resumeAfterSignIn(writer: Page, signedIn: () => Promise<void>, typedBefore: string, typedWhileSignedOut: string) {
  const body = writer.getByRole('textbox', { name: 'Document body' })
  const status = writer.locator('.save-status'), state = writer.locator('.signed-out-state')
  const dialog = writer.getByRole('dialog', { name: 'You are signed out' })
  await expect(dialog).toBeVisible({ timeout: 20_000 })
  await expect(dialog.locator('.signed-out-account')).toContainText('@e2e_admin')
  await expect(dialog.locator('.diff-unified')).toContainText(typedBefore)
  await dialog.getByRole('button', { name: 'Keep writing' }).click()
  await expect(dialog).toBeHidden()
  await expect(state).toHaveText(SIGNED_OUT)
  await body.click()
  await writer.keyboard.press('Control+End')
  await writer.keyboard.type(` ${typedWhileSignedOut}`)
  await expect(body).toContainText(typedWhileSignedOut)
  // Nothing sends the author away: the page, its header and the text stay.
  await writer.waitForTimeout(4_000)
  await expect(writer).toHaveURL(/\/_kanri\/write\//)
  await expect(state).toHaveText(SIGNED_OUT)
  await expect(dialog).toBeHidden()
  await expect(writer.getByRole('button', { name: 'Sign in', exact: true })).toBeVisible()
  await expect(body).toContainText(typedWhileSignedOut)
  // The header state opens the dialog again, now with the text typed while signed out.
  await state.click()
  await expect(dialog.locator('.diff-unified')).toContainText(typedWhileSignedOut)

  await signedIn()
  await writer.bringToFront()
  await writer.evaluate(() => window.dispatchEvent(new Event('focus')))
  await expect(dialog).toBeHidden({ timeout: 20_000 })
  await expect(status).toHaveText('Saved', { timeout: 20_000 })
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
    await resumeAfterSignIn(writer, signedIn, 'Typed before the sign-out.', 'Typed while signed out.')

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
    await resumeAfterSignIn(writer, signedIn, 'Typed before the sign-out.', 'Typed while signed out.')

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
