import type { Page } from '@playwright/test'
import { test, expect, workerServer } from './fixtures'
import { deletePost, ensureNotesSpace, seedPost } from './_helpers'

const NOTES = 'sign-out-notes'

/** Everything this browser keeps for the site, as one text: localStorage and every IndexedDB store. */
const stored = (page: Page) => page.evaluate(async () => {
  const done = <T>(request: IDBRequest<T>) => new Promise<T>((resolve, reject) => {
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error)
  })
  const found: unknown[] = [Object.entries(localStorage)]
  for (const { name } of await indexedDB.databases()) {
    const db = await done(indexedDB.open(name!))
    for (const store of db.objectStoreNames) found.push(name, await done(db.transaction(store).objectStore(store).getAll()))
    db.close()
  }
  return JSON.stringify(found)
})

test('signing out removes the unsaved text of a note from the browser', async ({ browser }) => {
  await ensureNotesSpace(NOTES, 'Sign-out notes')
  await seedPost('draft', 'Draft', { space: NOTES, body: '' })
  const context = await browser.newContext({ baseURL: workerServer().baseURL, storageState: { cookies: [], origins: [] } })
  const page = await context.newPage()
  try {
    await page.goto('/_kanri/login')
    await page.getByLabel('Username').fill('e2e_admin')
    await page.getByLabel('Password').fill('e2e_password_123')
    await page.getByRole('button', { name: /^sign in$/i }).click()
    await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/, { timeout: 8_000 })

    // No save reaches the server, so the text stays unsaved.
    await page.route('**/api/spaces/*/*/posts/**', route => route.request().method() === 'GET' ? route.fallback() : route.abort())
    await page.goto(`/_kanri/write/${NOTES}/general/draft`)
    await expect(page.getByTestId('notehead-title')).toContainText('Draft', { timeout: 15_000 })
    // The preview keeps a copy of its own, but only while it is open.
    await page.getByTestId('left-rail-preview').click()
    await page.locator('.cm-content').click()
    await page.keyboard.insertText('Only in this browser.')
    await expect.poll(() => stored(page), { timeout: 15_000 }).toMatch(/sakka:draft:.*Only in this browser\./)
    await expect.poll(() => stored(page), { timeout: 15_000 }).toMatch(/sakka-preview-cache.*Only in this browser\./)

    page.on('dialog', dialog => dialog.accept())
    await page.goto('/_kanri/admin/dashboard')
    expect(await stored(page)).toContain('Only in this browser.')
    await page.getByTestId('kanri-rail-account').click()
    await page.getByTestId('kanri-account-signout').click()
    await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })
    await expect.poll(() => stored(page)).not.toContain('Only in this browser.')
  } finally {
    await context.close()
    await deletePost('draft', { space: NOTES })
  }
})
