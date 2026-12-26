import { test, expect, type Page } from '@playwright/test'
import { createDocumentStore, startFixtureServer } from './support/visual-writing'
import { routePostPageApi } from './support/post-page'
import { expectFitsPhone, PHONE } from './support/phone'
import type { ManagedFixture } from './fixtures/visual-writing-editor'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string
test.use({ channel: 'chromium', viewport: PHONE })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { await routePostPageApi(page, createDocumentStore()) })

async function openPublished(page: Page) {
  await page.goto(`${baseURL}/visual-writing-editor.html?published`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
}

test('the header of a published post with changes fits a phone', async ({ page }) => {
  await openPublished(page)
  const header = page.locator('.document-header')
  await expect(page.locator('.managed-rail')).toBeHidden()
  await expect(header.getByText('Saved', { exact: true })).toBeHidden()
  const pill = header.locator('.status-pill')
  await expect(pill).toBeVisible()
  await expect(pill).toContainText('Changes not published')
  // Every piece of text in the path shows in full: the path labels, the space name and both labels.
  const texts = header.locator('.document-path > span:not([aria-hidden]):not(.post-status), .status-pill, .status-pill [class*="badge--"]')
  const cut = await texts.evaluateAll(elements => elements.filter(element => element.scrollWidth > element.clientWidth)
    .map(element => `${element.textContent?.trim()}: ${element.scrollWidth} px of text in ${element.clientWidth} px`))
  expect.soft(cut, 'header text cut off').toEqual([])
  await expectFitsPhone(page, '.managed-editor')
})

test('Article settings with the Parent post list open fits a phone', async ({ page }) => {
  await page.route('**/posts/light**', route => route.fulfill({ json: [{ title: 'Visiting hours', slug: 'visiting-hours', category_slug: 'journal', parent_category: null, parent_slug: null, tags: [], updated_at: 0 }] }))
  await openPublished(page)
  await page.getByRole('button', { name: 'Article settings' }).first().click()
  const settings = page.getByRole('dialog', { name: 'Article settings' })
  await settings.getByRole('group', { name: 'Parent post' }).getByRole('button', { name: 'Change' }).click()
  await expect(settings.getByRole('option', { name: /Visiting hours/ })).toBeVisible()
  await expectFitsPhone(page, '.managed-editor')
})

test('Versions fits a phone', async ({ page }) => {
  await openPublished(page)
  await page.getByRole('button', { name: 'Versions', exact: true }).click()
  const versions = page.getByRole('dialog', { name: 'Versions' })
  await expect(versions.getByText('Version 1').first()).toBeVisible()
  await expectFitsPhone(page, '.managed-editor')
})

test('the comparison with the live post fits a phone', async ({ page }) => {
  await openPublished(page)
  await page.locator('.document-header').getByRole('button', { name: 'Published Changes not published' }).click()
  await page.getByRole('dialog', { name: 'Publication status' }).getByRole('button', { name: 'View changes' }).click()
  const comparison = page.getByRole('dialog', { name: 'Draft compared with the live post' })
  await expect(comparison.locator('.diff-column').last()).toContainText('The draft text, not yet published.')
  await expectFitsPhone(page, '.managed-editor')
})

test('the publish dialog fits a phone', async ({ page }) => {
  await openPublished(page)
  await page.locator('.document-header').getByRole('button', { name: 'Publish changes', exact: true }).click()
  await expect(page.getByRole('dialog', { name: 'Publish changes' }).getByLabel('Version note (optional)')).toBeVisible()
  await expectFitsPhone(page, '.managed-editor')
})

test('the leave question fits a phone', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable({ timeout: 15_000 })
  await body.click()
  await page.keyboard.type('Notes from the night shift.')
  await page.evaluate(() => (window as Window & { managedFixture: ManagedFixture }).managedFixture.leave())
  await expect(page.getByRole('dialog', { name: 'Leave without saving?' })).toBeVisible()
  await expectFitsPhone(page, '.managed-editor')
})
test('Escape closes the Insert menu at phone width and returns the focus to its button', async ({ page }) => {
  await openPublished(page)
  await page.getByRole('textbox', { name: 'Document body' }).click()
  const insert = page.getByRole('button', { name: 'Insert', exact: true })
  await insert.click()
  const table = page.locator('.insert-menu').getByRole('button', { name: 'Table' })
  await expect(table).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(table).toBeHidden()
  await expect(insert).toHaveAttribute('aria-expanded', 'false')
  await expect(insert).toBeFocused()
})
