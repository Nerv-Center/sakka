/**
 * Settings > Media marks a storage backend whose saved change waits for a
 * server restart. Saving the `local` backend as S3 shows the restart badge
 * on its card; a reload reads the same list from the server, so the badge
 * stays. Saving it back as local storage clears the badge, and that also puts
 * the worker's config back as it was.
 */
import { test, expect, type Page } from './fixtures'

const card = (page: Page) => page.locator('[data-backend="local"]')
const badge = (page: Page) => card(page).locator('[data-badge="restart"]')

/** Pick a storage type in the local backend's card and save it. */
async function saveType(page: Page, current: string, next: string) {
  await card(page).getByRole('button', { name: current, exact: true }).click()
  await page.getByRole('option', { name: next, exact: true }).click()
  const saved = page.waitForResponse(r => new URL(r.url()).pathname === '/api/media/config' && r.request().method() === 'PUT')
  await card(page).getByRole('button', { name: 'Save', exact: true }).click()
  expect((await saved).ok()).toBe(true)
}

test('a saved backend change shows the restart badge until it is put back', async ({ page }) => {
  await page.goto('/_kanri/admin/settings/media')
  await expect(card(page)).toBeVisible()
  await expect(badge(page)).toHaveCount(0)

  await saveType(page, 'Local filesystem', 'S3-compatible storage')
  await expect(badge(page)).toHaveText('restart')

  await page.reload()
  await expect(card(page)).toBeVisible()
  await expect(badge(page)).toHaveText('restart')

  await saveType(page, 'S3-compatible storage', 'Local filesystem')
  await expect(badge(page)).toHaveCount(0)

  await page.reload()
  await expect(card(page)).toBeVisible()
  await expect(badge(page)).toHaveCount(0)
})
