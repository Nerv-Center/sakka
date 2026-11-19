import { test, expect } from './fixtures'
import { apiFetch, deletePost, ensureNotesSpace, seedPost, seedUnreadablePost } from './_helpers'

// /write opens blog posts in the visual editor; notes and wiki pages open in
// the Typst editor. The visual editor's body is the `Document body` textbox;
// the Typst editor is CodeMirror (`.cm-editor`) under its own tab strip
// (`tab-editor`). The visual editor's source mode is CodeMirror too, so the
// tab strip is what tells the two apart.

const NOTES = 'write-route-notes'
const WIKI = 'write-route-wiki'

test.beforeAll(async () => {
  await ensureNotesSpace(NOTES, 'Write Route Notes')
  const wiki = await apiFetch('/spaces', { method: 'POST', body: JSON.stringify({ name: 'Write Route Wiki', slug: WIKI, space_type: 'wiki' }) })
  if (!wiki.ok && wiki.status !== 409) throw new Error(`create wiki space failed: ${wiki.status} ${await wiki.text()}`)
  await seedPost('route-post', 'Route Post')
  await seedPost('route-note', 'Route Note', { space: NOTES })
  await seedPost('route-page', 'Route Page', { space: WIKI })
})

test.afterAll(async () => {
  await deletePost('route-post')
  await deletePost('route-note', { space: NOTES })
  await deletePost('route-page', { space: WIKI })
})

test('a blog post opens in the visual editor', async ({ page }) => {
  await page.goto('/_kanri/write/example/general/route-post')
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeVisible({ timeout: 15_000 })
  await expect(page.getByRole('textbox', { name: 'Document body' })).toContainText('Content.')
  await expect(page.getByTestId('tab-editor')).toHaveCount(0)
})

test('a note opens in the Typst editor', async ({ page }) => {
  await page.goto(`/_kanri/write/${NOTES}/general/route-note`)
  await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 15_000 })
  await expect(page.locator('.cm-content')).toContainText('Content.')
  await expect(page.getByTestId('tab-editor')).toBeVisible()
  await expect(page.getByRole('textbox', { name: 'Document body' })).toHaveCount(0)
})

test('a wiki page opens in the Typst editor', async ({ page }) => {
  await page.goto(`/_kanri/write/${WIKI}/general/route-page`)
  await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 15_000 })
  await expect(page.locator('.cm-content')).toContainText('Content.')
  await expect(page.getByTestId('tab-editor')).toBeVisible()
  await expect(page.getByRole('textbox', { name: 'Document body' })).toHaveCount(0)
})

test('a post the visual editor cannot read opens in the Typst editor and saves', async ({ page }) => {
  const slug = 'route-unreadable'
  await seedUnreadablePost(slug, 'Route Unreadable', 'First line.\n')
  try {
    await page.goto(`/_kanri/write/example/general/${slug}`)
    await expect(page.getByTestId('tab-editor')).toBeVisible({ timeout: 15_000 })
    const editor = page.locator('.cm-content')
    await expect(editor).toContainText('First line.')

    await editor.click()
    await page.keyboard.press('Control+End')
    await editor.pressSequentially('Second line.', { delay: 10 })
    await page.getByTestId('tab-save-btn').click()
    await expect.poll(async () => (await (await apiFetch(`/spaces/example/general/posts/${slug}`)).json()).body,
      { timeout: 10_000 }).toContain('Second line.')

    // The save writes the settings block afresh, so the file is readable now
    // and the reload opens the visual editor.
    await page.reload()
    const body = page.getByRole('textbox', { name: 'Document body' })
    await expect(body).toBeVisible({ timeout: 15_000 })
    await expect(body).toContainText('Second line.')
    await expect(page.getByTestId('tab-editor')).toHaveCount(0)
  } finally {
    await deletePost(slug)
  }
})
