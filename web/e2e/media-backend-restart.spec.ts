/**
 * Settings > Media marks a storage backend that is saved but not in use yet.
 * Adding a backend shows the restart badge on its card, and a reload reads the
 * same list from the server. The migration pickers show the added backend as
 * unavailable, since the running server has no backend to move files to.
 * Removing it again clears the badge, because the running server never
 * loaded it, and that also puts the worker's config back as it was.
 */
import { test, expect, type Page } from './fixtures'

const card = (page: Page, name: string) => page.locator(`[data-backend="${name}"]`)
const badges = (page: Page) => page.locator('[data-badge="restart"]')
const configResponse = (page: Page, method: string) => page.waitForResponse(r =>
  new URL(r.url()).pathname === '/api/media/config' && r.request().method() === method)

test('an added backend shows the restart badge and cannot be picked for a migration', async ({ page }) => {
  await page.goto('/_kanri/admin/settings/media')
  await expect(card(page, 'local')).toBeVisible()
  await expect(card(page, 'local').getByText('Default for uploads')).toBeVisible()
  await expect(card(page, 'local').getByRole('button', { name: 'Remove', exact: true })).toHaveCount(0)
  await expect(badges(page)).toHaveCount(0)

  await page.getByRole('button', { name: 'Add backend' }).click()
  await page.getByPlaceholder('wasabi').fill('archive')
  // The Type picker names its value too, which is S3 by default only when the
  // server was built with S3. The new backend's form follows the saved backends' cards.
  const type = page.getByRole('button', { name: /^Type / }).last()
  await type.click()
  await page.getByRole('option', { name: 'Local filesystem', exact: true }).click()
  await expect(type).toHaveAccessibleName('Type Local filesystem')
  const added = configResponse(page, 'PUT')
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  expect((await added).ok()).toBe(true)
  await expect(card(page, 'archive').locator('[data-badge="restart"]')).toHaveText('restart')
  await expect(card(page, 'archive').getByRole('button', { name: 'Make default', exact: true })).toHaveCount(0)
  await expect(card(page, 'local').locator('[data-badge="restart"]')).toHaveCount(0)

  await page.reload()
  await expect(card(page, 'archive').locator('[data-badge="restart"]')).toHaveText('restart')
  await expect(card(page, 'archive').getByRole('button', { name: 'Make default', exact: true })).toHaveCount(0)

  await page.getByRole('button', { name: 'Destination backend' }).click()
  const option = page.getByRole('option', { name: /^archive/ })
  await expect(option).toHaveAttribute('aria-disabled', 'true')
  await expect(option.locator('[data-badge="restart"]')).toHaveText('restart')
  await expect(page.getByRole('option', { name: 'local', exact: true })).not.toHaveAttribute('aria-disabled', 'true')
  await page.keyboard.press('Escape')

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
