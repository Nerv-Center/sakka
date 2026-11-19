import { test, expect } from './fixtures'
import { deleteMedia, png } from './_helpers'
import { createRecordPost, deleteRecordPost, publishAndWait } from './support/post-documents-api'

const SUFFIX = `${Date.now()}-${process.pid}`
const USED = `usage-used-${SUFFIX}.png`
const UNUSED = `usage-unused-${SUFFIX}.png`

test.afterAll(async () => {
  await deleteMedia(USED)
  await deleteMedia(UNUSED)
})

test('cards show where each file is used, and the toolbar filters by post and by unused', async ({ page }) => {
  await page.goto('/_kanri/media')
  await page.getByRole('button', { name: 'Upload' }).click()
  const uploaded = page.waitForResponse(r => r.url().includes('/api/media') && r.request().method() === 'POST')
  await page.locator('input[type="file"]').setInputFiles([USED, UNUSED].map(name => ({ name, mimeType: 'image/png', buffer: png(4, 4) })))
  expect((await uploaded).ok()).toBe(true)

  // The body as the editor's Image dialog writes it; the post is published so the all-spaces Post list offers it.
  const title = `Prison yard at dusk ${SUFFIX}`
  const body = `#import "sakka.typ": media\n\n#media("${USED}")\n`
  const post = await publishAndWait(page, await createRecordPost(page, { space: 'example', category: 'general', title, body }))
  try {
    await page.reload()
    const used = page.locator('.media-card').filter({ hasText: USED })
    const unused = page.locator('.media-card').filter({ hasText: UNUSED })
    for (const pass of ['opened', 'reloaded']) {
      await expect(used.getByTestId('media-used'), pass).toContainText('Used in')
      await expect(used.getByRole('link', { name: title }), pass).toHaveAttribute('href', '/_kanri/write/example/general/' + post.location.slug)
      await expect(unused.getByTestId('media-used'), pass).toHaveText('Not used')
      if (pass === 'opened') await page.reload()
    }

    const notUsed = page.getByRole('button', { name: /^Not used/ })
    await expect(notUsed).toHaveText('Not used 1')
    await notUsed.click()
    await expect(page.locator('.media-card')).toHaveCount(1)
    await expect(unused).toBeVisible()
    await notUsed.click()

    const filter = page.getByTestId('media-post-filter')
    await filter.getByRole('button', { name: 'Post All posts' }).click()
    const narrowed = page.waitForResponse(r => r.url().includes('/api/admin/media?') && r.url().includes('post='))
    await filter.getByRole('option', { name: title }).click()
    expect((await narrowed).ok()).toBe(true)
    await expect(page.locator('.media-card')).toHaveCount(1)
    await expect(used).toBeVisible()
  } finally { await deleteRecordPost(page, post) }
})
