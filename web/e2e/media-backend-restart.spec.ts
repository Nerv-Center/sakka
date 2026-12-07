/**
 * Settings > Media marks a storage backend that is saved but not in use yet.
 * Adding a backend shows the restart badge on its card, and a reload reads the
 * same list from the server. Removing it again clears the badge, because the
 * running server never loaded it, and that also puts the worker's config back
 * as it was.
 */
import { test, expect, type Page } from './fixtures'

const card = (page: Page, name: string) => page.locator(`[data-backend="${name}"]`)
const badges = (page: Page) => page.locator('[data-badge="restart"]')
const configResponse = (page: Page, method: string) => page.waitForResponse(r =>
  new URL(r.url()).pathname === '/api/media/config' && r.request().method() === method)

test('an added backend shows the restart badge until it is removed again', async ({ page }) => {
  await page.goto('/_kanri/admin/settings/media')
  await expect(card(page, 'local')).toBeVisible()
  await expect(badges(page)).toHaveCount(0)

  await page.getByRole('button', { name: 'Add backend' }).click()
  await page.getByPlaceholder('wasabi').fill('archive')
  await page.getByRole('button', { name: 'S3-compatible storage', exact: true }).click()
  await page.getByRole('option', { name: 'Local filesystem', exact: true }).click()
  const added = configResponse(page, 'PUT')
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  expect((await added).ok()).toBe(true)
  await expect(card(page, 'archive').locator('[data-badge="restart"]')).toHaveText('restart')
  await expect(card(page, 'local').locator('[data-badge="restart"]')).toHaveCount(0)

  await page.reload()
  await expect(card(page, 'archive').locator('[data-badge="restart"]')).toHaveText('restart')

  await card(page, 'archive').getByRole('button', { name: 'Remove', exact: true }).click()
  const removed = configResponse(page, 'DELETE')
  await page.getByRole('dialog').getByRole('button', { name: 'Remove', exact: true }).click()
  expect((await removed).ok()).toBe(true)
  await expect(card(page, 'archive')).toHaveCount(0)
  await expect(page.locator('[data-backend-removed]')).toHaveCount(0)
  await expect(badges(page)).toHaveCount(0)

  await page.reload()
  await expect(card(page, 'local')).toBeVisible()
  await expect(badges(page)).toHaveCount(0)
})
