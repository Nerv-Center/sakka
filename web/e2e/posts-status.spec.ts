import type { Page } from '@playwright/test'
import { test, expect } from './fixtures'
import { createRecordPost, deleteRecordPost, publishAndWait, saveDraft } from './support/post-documents-api'

/** A published post whose saved draft differs from the live text; the caller deletes it. */
async function publishedWithChanges(page: Page, title: string) {
  const created = await createRecordPost(page, { space: 'example', category: 'general', title, body: 'Two guards from 22:00.' })
  return saveDraft(page, await publishAndWait(page, created), 'Three guards from 22:00.')
}

test('a published post with a saved change shows both states', async ({ page }) => {
  const title = `Night shift rota ${Date.now()}`
  const post = await publishedWithChanges(page, title)
  try {
    await page.goto('/_kanri/posts')
    const status = page.getByRole('row').filter({ hasText: title }).locator('.status-cell')
    for (const pass of ['opened', 'reloaded']) {
      await expect(status, pass).toContainText('Published')
      await expect(status, pass).toContainText('Changes not published')
      await expect(status.getByRole('button'), pass).toHaveCount(0)
      if (pass === 'opened') await page.reload()
    }
  } finally { await deleteRecordPost(page, post) }
})
