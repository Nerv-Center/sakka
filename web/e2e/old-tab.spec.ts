import type { Browser, Page } from '@playwright/test'
import { test, expect, workerServer } from './fixtures'
import { apiBase, apiFetch, deletePost, ensureNotesSpace, png, seedPost, seedSpaceRole } from './_helpers'

// A page that one user opened, after another user signed in in the same browser. Two pages of one browser context share
// the session cookie. What the old page then sends must not run as the user signed in now, and the page must say so and
// keep what was typed. The second user is an administrator too, so its rights do not stop the request; only the page
// naming the user it was opened for can.

const SPACE = 'example'
const NOTES = 'old-tab-notes'
const FIRST = { username: 'e2e_admin', password: 'e2e_password_123' }

async function signIn(page: Page, account: typeof FIRST) {
  await page.goto('/_kanri/login')
  await page.getByLabel('Username').fill(account.username)
  await page.getByLabel('Password').fill(account.password)
  await page.getByRole('button', { name: /^sign in$/i }).click()
  await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/, { timeout: 8_000 })
}

/** An administrator with the editor role in the space, registered through an invitation. */
async function addAdministrator(space: string): Promise<typeof FIRST> {
  const account = { username: `second_${Date.now()}_${Math.floor(Math.random() * 1000)}`, password: 'e2e_password_456' }
  const invite = await apiFetch('/admin/invitations', { method: 'POST', body: JSON.stringify({ role: 'admin' }) })
  expect(invite.ok, await invite.clone().text()).toBe(true)
  const { token } = await invite.json() as { token: string }
  const registered = await fetch(`${apiBase()}/auth/register`, { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...account, invitation_token: token }) })
  expect(registered.ok, await registered.clone().text()).toBe(true)
  const { user } = await registered.json() as { user: { id: number } }
  expect((await seedSpaceRole(user.id, 'editor', space)).ok).toBe(true)
  return account
}

/** Opens `path` as the first user; `change()` then signs the second one in on another page of the same browser. */
async function openOldTab(browser: Browser, path: string, space = SPACE) {
  const context = await browser.newContext({ baseURL: workerServer().baseURL, storageState: { cookies: [], origins: [] } })
  const old = await context.newPage(), other = await context.newPage()
  await signIn(old, FIRST)
  await old.goto(path)
  const second = await addAdministrator(space)
  return {
    context, old, other, second,
    async change() {
      await other.goto('/_kanri/admin/dashboard')
      await other.getByTestId('kanri-rail-account').click()
      await other.getByTestId('kanri-account-signout').click()
      await expect(other).toHaveURL(/\/login/, { timeout: 5_000 })
      await signIn(other, second)
    },
    /** The first user signs in again on the other page, and the old page gets the focus. */
    async signBackIn() {
      await signIn(other, FIRST)
      await old.bringToFront()
      await old.evaluate(() => window.dispatchEvent(new Event('focus')))
    },
  }
}

const dialog = (page: Page) => page.getByTestId('other-user-dialog')
const status = (page: Page) => page.getByTestId('other-user-status')
const categoryNames = async () => (await (await apiFetch(`/spaces/${SPACE}/categories`)).json() as { name: string }[]).map(category => category.name)

test('a category typed in an old tab waits for its user', async ({ browser }) => {
  const name = `Old tab ${Date.now()}`
  const { context, old, second, change, signBackIn } = await openOldTab(browser, `/_kanri/admin/spaces/${SPACE}`)
  try {
    const categories = old.locator('div.bg-admin-surface', { has: old.getByRole('heading', { name: 'Categories' }) })
    await categories.getByRole('button', { name: 'New', exact: true }).click()
    const field = old.getByPlaceholder('Category name'), create = old.getByRole('button', { name: 'Create' })
    await field.fill(name)
    await change()

    const answered = old.waitForResponse(r => r.url().includes('/categories') && r.request().method() === 'POST')
    await create.click()
    expect((await answered).status()).toBe(401)
    expect(await categoryNames()).not.toContain(name)
    await expect(dialog(old).getByRole('heading', { name: 'Another user is signed in' })).toBeVisible()
    await expect(dialog(old)).toContainText(`@${second.username}`)
    await expect(dialog(old)).toContainText(`@${FIRST.username}`)
    await expect(dialog(old)).toContainText('Changes on this page are not saved.')

    await dialog(old).getByRole('button', { name: 'Close' }).click()
    await expect(dialog(old)).toHaveCount(0)
    await expect(status(old)).toContainText('Another user signed in')
    await expect(create).toBeDisabled()
    await expect(field).toHaveValue(name)

    await signBackIn()
    await expect(status(old)).toHaveCount(0)
    await expect(field).toHaveValue(name)
    await create.click()
    await expect.poll(categoryNames).toContain(name)
  } finally {
    await context.close()
  }
})

test('a file uploaded in an old tab is not stored for the user signed in since', async ({ browser }) => {
  const name = `old-tab-${Date.now()}.png`
  const { context, old, change } = await openOldTab(browser, '/_kanri/media')
  try {
    await old.getByRole('button', { name: 'Upload' }).click()
    await expect(old.getByText('Upload files')).toBeVisible()
    await change()
    const answered = old.waitForResponse(r => r.url().includes('/api/media') && r.request().method() === 'POST')
    await old.locator('input[type="file"]').setInputFiles({ name, mimeType: 'image/png', buffer: png(4, 4) })
    expect((await answered).status()).toBe(401)
    expect((await fetch(`${workerServer().baseURL}/media/${name}`)).status).toBe(404)
    await expect(dialog(old)).toBeVisible()

    await dialog(old).getByRole('button', { name: 'Close' }).click()
    await expect(old.getByRole('button', { name: 'Choose files' })).toBeDisabled()
    await expect(old.getByRole('button', { name: 'Upload', exact: true })).toBeDisabled()
  } finally {
    await context.close()
  }
})

test('a dialog of the page behind the window can be closed', async ({ browser }) => {
  const name = `Kept ${Date.now()}`, slug = name.toLowerCase().replace(' ', '-')
  expect((await apiFetch(`/spaces/${SPACE}/categories`, { method: 'POST', body: JSON.stringify({ name }) })).ok).toBe(true)
  const { context, old, change } = await openOldTab(browser, `/_kanri/admin/spaces/${SPACE}`)
  try {
    const remove = old.getByTestId(`category-row-${slug}`).locator('[title="Delete category"]')
    await remove.click()
    const question = old.getByRole('dialog').filter({ hasText: name })
    await expect(question).toBeVisible()
    await change()
    await question.getByRole('button', { name: /delete/i }).click()
    await expect(dialog(old)).toBeVisible()
    await dialog(old).getByRole('button', { name: 'Close' }).click()
    await question.getByRole('button', { name: 'Cancel' }).click()
    await expect(question).toHaveCount(0)
    await expect(remove).toBeDisabled()
    expect(await categoryNames()).toContain(name)
  } finally {
    await context.close()
  }
})

test('a page opened in an old tab loads once its user is back', async ({ browser }) => {
  const { context, old, change, signBackIn } = await openOldTab(browser, '/_kanri/admin/dashboard')
  try {
    await change()
    await old.getByRole('navigation', { name: 'Section navigation' }).getByRole('button', { name: 'Media' }).click()
    await expect(dialog(old)).toBeVisible()
    await expect(dialog(old)).not.toContainText('not saved')
    const failure = old.getByText('Not loaded. Another user was signed in.')
    await expect(failure.first()).toBeVisible()
    await signBackIn()
    await expect(dialog(old)).toHaveCount(0)
    await expect(old).toHaveURL(/\/admin\/media$/)
    await expect(failure).toHaveCount(0)
    await expect(old.getByRole('button', { name: 'Upload', exact: true })).toBeEnabled()
  } finally {
    await context.close()
  }
})

test('Continue as the other user opens the page again for that user, without a second question', async ({ browser }) => {
  const { context, old, second, change } = await openOldTab(browser, `/_kanri/admin/spaces/${SPACE}`)
  try {
    const description = old.getByPlaceholder('Optional description')
    await description.fill('Typed by the first user')
    await change()
    const questions: string[] = []
    old.on('dialog', question => { questions.push(question.type()); void question.accept() })
    await old.getByRole('button', { name: 'Save', exact: true }).first().click()
    await dialog(old).getByRole('button', { name: `Continue as ${second.username}` }).click()
    await expect(old.getByTestId('kanri-rail-account')).toHaveAttribute('title', second.username)
    await expect(description).not.toHaveValue('Typed by the first user')
    expect(questions).toEqual([])
  } finally {
    await context.close()
  }
})

test('signing out in an old tab leaves the other user signed in', async ({ browser }) => {
  const { context, old, other, second, change } = await openOldTab(browser, '/_kanri/admin/dashboard')
  try {
    await change()
    await old.getByTestId('kanri-rail-account').click()
    await old.getByTestId('kanri-account-signout').click()
    await expect(dialog(old)).toBeVisible()
    await other.reload()
    await expect(other.getByTestId('kanri-rail-account')).toHaveAttribute('title', second.username)
  } finally {
    await context.close()
  }
})

test('a note keeps what is typed in an old tab and saves it once its user is back', async ({ browser }) => {
  await ensureNotesSpace(NOTES, 'Old tab notes')
  await seedPost('draft', 'Draft', { space: NOTES, body: '' })
  const source = async () => (await (await apiFetch(`/spaces/${NOTES}/general/posts/draft`)).json() as { body: string }).body
  const { context, old, change, signBackIn } = await openOldTab(browser, `/_kanri/write/${NOTES}/general/draft`, NOTES)
  try {
    await expect(old.getByTestId('notehead-title')).toContainText('Draft', { timeout: 15_000 })
    await change()
    await old.bringToFront()
    await old.locator('.cm-content').click()
    await old.keyboard.insertText('First line.')
    await expect(dialog(old)).toContainText('Changes on this page are not saved.', { timeout: 15_000 })
    await dialog(old).getByRole('button', { name: 'Close' }).click()
    await expect(status(old)).toContainText('Another user signed in')

    const sent: string[] = []
    old.on('request', request => { if (request.method() !== 'GET') sent.push(`${request.method()} ${new URL(request.url()).pathname}`) })
    await old.locator('.cm-content').click()
    await old.keyboard.press('End')
    await old.keyboard.insertText(' Second line.')
    // Longer than the editor waits before it saves by itself.
    await old.waitForTimeout(4_000)
    expect(sent.filter(request => request.includes('/posts/'))).toEqual([])
    expect(await source()).not.toContain('First line.')

    await signBackIn()
    await expect.poll(source, { timeout: 15_000 }).toContain('First line. Second line.')
    await expect(status(old)).toHaveCount(0)
  } finally {
    await context.close()
    await deletePost('draft', { space: NOTES })
  }
})
