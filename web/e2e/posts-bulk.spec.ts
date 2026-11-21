import { test, expect } from './fixtures'
import { createRecordPost, deleteRecordPost } from './support/post-documents-api'

test('a failed delete leaves the other posts deleted and lists the failure', async ({ page }) => {
  const stamp = Date.now()
  const titles = [`Gate log first ${stamp}`, `Gate log second ${stamp}`, `Gate log third ${stamp}`]
  const created = []
  for (const title of titles)
    created.push(await createRecordPost(page, { space: 'example', category: 'general', title, body: 'Checked at 06:00.' }))
  const second = created[1]!
  try {
    const secondPath = `/api/spaces/example/general/posts/${encodeURIComponent(second.location.slug)}`
    await page.route(url => url.pathname === secondPath, route => route.request().method() === 'DELETE'
      ? route.fulfill({ status: 409, contentType: 'application/json', body: JSON.stringify({ error: 'Locked' }) })
      : route.continue())

    await page.goto('/_kanri/posts')
    await page.getByPlaceholder(/Search/).fill(`Gate log`)
    for (const title of titles) await page.getByRole('checkbox', { name: `Select ${title}` }).check()
    await page.getByRole('group', { name: 'Selected posts' }).getByRole('button', { name: 'Trash' }).click()
    await page.getByTestId('confirm-modal-confirm').click()

    const banner = page.getByTestId('kanri-posts-bulk-failures')
    await expect(banner).toContainText('1 post could not be deleted.')
    await expect(banner.getByRole('listitem')).toHaveText([`${titles[1]}: Locked`])
    await expect(page.getByTestId('confirm-modal-confirm')).toHaveCount(0)

    await page.reload()
    await page.getByPlaceholder(/Search/).fill(`Gate log`)
    await expect(page.getByRole('row').filter({ hasText: String(stamp) })).toHaveCount(1)
    await expect(page.getByRole('row').filter({ hasText: titles[1]! })).toHaveCount(1)
  } finally {
    await page.unrouteAll()
    for (const post of created) {
      const exists = await page.request.get(`/api/post-documents/${encodeURIComponent(post.postId)}`)
      if (exists.ok()) await deleteRecordPost(page, post)
    }
  }
})
