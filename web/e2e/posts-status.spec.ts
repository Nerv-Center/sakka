import { test, expect } from './fixtures'
import { createRecordPost, publishAndWait, saveDraft } from './support/post-documents-api'

test('a published post with a saved change shows both states', async ({ page }) => {
  const title = `Night shift rota ${Date.now()}`
  const created = await createRecordPost(page, { space: 'example', category: 'general', title, body: 'Two guards from 22:00.' })
  const published = await publishAndWait(page, created)
  await saveDraft(page, published, 'Three guards from 22:00.')

  await page.goto('/_kanri/posts')
  const status = page.getByRole('row').filter({ hasText: title }).locator('.status-cell')
  for (const pass of ['opened', 'reloaded']) {
    await expect(status, pass).toContainText('Published')
    await expect(status, pass).toContainText('Changes not published')
    await expect(status.getByRole('button'), pass).toHaveCount(0)
    if (pass === 'opened') await page.reload()
  }
})
