import { test, expect } from './fixtures'
import { deletePost, ensureNotesSpace, seedPost } from './_helpers'

test('post create, read, list, update and rename agree on modification milliseconds', async ({ request }) => {
  const slug = `timestamp-${Date.now()}`
  const posts = '/api/spaces/example/general/posts'
  const before = Date.now() - 1000
  try {
    const response = await request.post(posts, { data: { slug, title: 'Timestamp', body: '= Timestamp', draft: true } })
    expect(response.ok()).toBe(true)
    const created = await response.json()
    expect(created.modified).toBeGreaterThanOrEqual(before)
    expect(created.modified).toBeLessThanOrEqual(Date.now() + 1000)
    const read = await (await request.get(`${posts}/${slug}`)).json()
    const list = await (await request.get('/api/spaces/example/posts')).json()
    expect(read.modified).toBe(created.modified)
    expect(list.find((post: { slug: string }) => post.slug === slug).modified).toBe(created.modified)
    const updated = await request.put(`${posts}/${slug}`, { data: { title: 'Updated timestamp' } })
    expect(updated.ok()).toBe(true)
    const saved = await updated.json()
    expect(saved.modified).toBeGreaterThanOrEqual(created.modified)
    expect(saved.modified).toBeLessThanOrEqual(Date.now() + 1000)
    const nextList = await (await request.get('/api/spaces/example/posts')).json()
    expect(nextList.find((post: { slug: string }) => post.slug === slug).modified).toBe(saved.modified)
    const renamed = await request.put(`${posts}/${slug}`, { data: { slug: `${slug}-renamed` } })
    expect(renamed.ok(), await renamed.text()).toBe(true)
    const moved = await renamed.json()
    const movedRead = await (await request.get(`${posts}/${slug}-renamed`)).json()
    const movedList = await (await request.get('/api/spaces/example/posts')).json()
    expect(movedRead.modified).toBe(moved.modified)
    expect(movedList.find((post: { slug: string }) => post.slug === `${slug}-renamed`).modified).toBe(moved.modified)

  } finally {
    await deletePost(slug)
    await deletePost(`${slug}-renamed`)
  }
})

test('editor preview conceals spoilers and reveals them with the keyboard', async ({ page }) => {
  // Isolate the preview presentation from compilation: mount the real editor
  // pane with the same spoiler markup returned by the preview endpoint.
  await page.route('**/api/preview', route => route.fulfill({
    json: { html: `<div class="sakka-spoiler"><input type="checkbox" class="sp-toggle" id="preview-spoiler">
<div class="sp-wrap"><div class="sp-blur"><div class="sp-body">Hidden answer</div></div>
<label for="preview-spoiler" class="sp-btn"><span class="sp-btn-label">Reveal</span></label></div></div>`, media_bases: ['/media'] },
  }))
  // The Typst editor's preview pane, on a note: blog posts open in the visual editor.
  await ensureNotesSpace('release-notes-e2e', 'Release Notes E2E')
  await seedPost('spoiler-preview', 'Spoiler Preview', { space: 'release-notes-e2e' })
  await page.goto('/_kanri/write/release-notes-e2e/general/spoiler-preview')
  await expect(page.locator('.cm-editor')).toBeVisible()
  await page.getByTestId('left-rail-preview').click()
  const body = page.locator('.preview-root .sp-body')
  const button = page.locator('.preview-root .sp-btn')
  const toggle = page.locator('.preview-root .sp-toggle')
  await expect(body).toHaveCSS('filter', 'blur(12px)')
  await expect(body).toHaveCSS('pointer-events', 'none')
  await expect(button).toHaveAttribute('aria-expanded', 'false')
  for (const key of ['Enter', 'Space']) {
    await button.press(key)
    await expect(toggle).toBeChecked()
    await expect(button).toHaveAttribute('aria-expanded', 'true')
    await expect(body).toHaveCSS('filter', 'none')
    await expect(body).toHaveCSS('pointer-events', 'auto')
    await body.click()
    await expect(toggle).not.toBeChecked()
    await expect(button).toHaveAttribute('aria-expanded', 'false')
    await expect(body).toHaveCSS('filter', 'blur(12px)')
    await expect(body).toHaveCSS('pointer-events', 'none')
  }
})
