import { test, expect } from '@playwright/test'
import { createDocumentStore, reloadStored, startFixtureServer, type DocumentStore } from './support/visual-writing'
import { PUBLICATION_SHOWN, routePostPageApi, type PostPageApi } from './support/post-page'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore, api: PostPageApi
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => {
  store = createDocumentStore()
  store.media.push({ filename: 'blog/cat.png', url: '/media/blog/cat.png', size: 2048, content_type: 'image/png', is_private: false })
  api = await routePostPageApi(page, store)
})

test('cover, licence and pinned survive save and reload', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?published`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
  await page.getByRole('button', { name: 'Article settings' }).first().click()
  const settings = page.getByRole('dialog', { name: 'Article settings' })
  const cover = settings.getByRole('group', { name: 'Cover image' })
  await expect(cover).toContainText('No cover image')
  await expect(settings.getByRole('group', { name: 'Versions' }).locator('.row-value')).toHaveText('1 published, 1 draft')
  await cover.getByRole('button', { name: 'Choose image' }).click()
  const picker = page.getByRole('dialog', { name: 'Cover image' })
  await picker.getByRole('button', { name: /cat\.png/ }).click()
  await picker.getByRole('button', { name: 'Choose image' }).click()
  await expect(picker).toHaveCount(0)
  await expect(cover.locator('.cover-name')).toHaveText('cat.png')
  await settings.getByRole('switch', { name: 'Pinned to top' }).click()
  await settings.getByRole('button', { name: 'Licence' }).click()
  await settings.getByRole('option', { name: /^CC BY-SA 4\.0/ }).click()
  await expect(settings.getByRole('button', { name: 'Licence' })).toHaveText(/CC BY-SA 4\.0/)
  await settings.getByRole('button', { name: 'Done' }).click()
  await expect(settings).toHaveCount(0)
  const saves = store.saves.length
  await page.keyboard.press('Control+s')
  await expect.poll(() => store.saves.length).toBe(saves + 1)
  expect(store.saves.at(-1)!.metadata).toMatchObject({ cover: 'blog/cat.png', sticky: true, license: 'CC-BY-SA-4.0' })
  await reloadStored(page, baseURL)
  await page.getByRole('button', { name: 'Article settings' }).first().click()
  const reopened = page.getByRole('dialog', { name: 'Article settings' })
  await expect(reopened.getByRole('group', { name: 'Cover image' }).locator('.cover-name')).toHaveText('cat.png')
  await expect(reopened.getByRole('switch', { name: 'Pinned to top' })).toHaveAttribute('aria-checked', 'true')
  await expect(reopened.getByRole('button', { name: 'Licence' })).toHaveText(/CC BY-SA 4\.0/)
})

test('Unpublish takes the post off the site', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?published`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
  await page.getByRole('button', { name: 'Article settings' }).first().click()
  const settings = page.getByRole('dialog', { name: 'Article settings' })
  await settings.getByRole('button', { name: 'Unpublish' }).click()
  await expect(settings).toHaveCount(0)
  const confirm = page.getByRole('dialog', { name: 'Unpublish this post?' })
  await confirm.getByRole('button', { name: 'Unpublish' }).click()
  await expect.poll(() => api.publications.length).toBe(1)
  expect(api.publications[0]).toMatchObject({ kind: 'unpublish', body: { requestId: expect.any(String), expectedLiveVersion: 1 } })
  expect(Object.keys(api.publications[0]!.body as object).sort()).toEqual(['expectedLiveVersion', 'requestId'])
  const header = page.locator('.document-header')
  await expect(header.locator('.post-status')).toHaveText('Draft', PUBLICATION_SHOWN)
  await reloadStored(page, baseURL)
  await expect(header.locator('.post-status')).toHaveText('Draft')
  await page.getByRole('button', { name: 'Article settings' }).first().click()
  await expect(page.getByRole('dialog', { name: 'Article settings' }).getByRole('button', { name: 'Unpublish' })).toHaveCount(0)
})

test('on a phone the Licence field and the Parent post options are at least 44 px tall', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 })
  await page.route('**/posts/light**', route => route.fulfill({ json: [{ title: 'Visiting hours', slug: 'visiting-hours', category_slug: 'journal', parent_category: null, parent_slug: null, tags: [], updated_at: 0 }] }))
  await page.goto(`${baseURL}/visual-writing-editor.html?published`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
  await page.getByRole('button', { name: 'Article settings' }).first().click()
  const settings = page.getByRole('dialog', { name: 'Article settings' })
  const heights: Record<string, number> = {}
  heights.licence = (await settings.getByRole('button', { name: 'Licence' }).boundingBox())!.height
  await settings.getByRole('group', { name: 'Parent post' }).getByRole('button', { name: 'Change' }).click()
  heights.none = (await settings.getByRole('option', { name: 'None' }).boundingBox())!.height
  heights.post = (await settings.getByRole('option', { name: /Visiting hours/ }).boundingBox())!.height
  for (const [name, height] of Object.entries(heights)) expect.soft(height, name).toBeGreaterThanOrEqual(44)
})
