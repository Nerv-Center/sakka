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

test('the status badges fit at every width', async ({ page }) => {
  const title = `East wing rota ${Date.now()}`
  const post = await publishedWithChanges(page, title)
  try {
    const layouts = [
      { name: '1280 px', width: 1280, columns: null },
      { name: '1100 px', width: 1100, columns: null },
      { name: '1280 px with Date', width: 1280, columns: ['title', 'location', 'modified', 'date', 'status', 'tags'] },
      { name: '375 px', width: 375, columns: null },
    ]
    await page.goto('/_kanri/posts')
    for (const layout of layouts) {
      await page.setViewportSize({ width: layout.width, height: 800 })
      await page.evaluate(columns => {
        if (columns) localStorage.setItem('sakka-post-columns', JSON.stringify(columns))
        else localStorage.removeItem('sakka-post-columns')
      }, layout.columns)
      await page.reload()
      const cell = page.getByRole('row').filter({ hasText: title }).locator('.status-cell')
      const badges = [cell.locator('.badge--published'), cell.locator('.badge--warning', { hasText: 'Changes not published' })]
      await expect(badges[1]!, layout.name).toBeVisible()
      const fits = (element: Element) => element.scrollWidth <= element.clientWidth
      expect(await page.locator('.post-table-scroll').evaluate(fits), `${layout.name}: the table scrolls sideways`).toBe(true)
      for (const badge of badges) expect(await badge.evaluate(fits), `${layout.name}: ${await badge.textContent()} is clipped`).toBe(true)
    }
  } finally { await deleteRecordPost(page, post) }
})
