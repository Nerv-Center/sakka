import { test, expect, type Page } from './fixtures'

// The home-sections editor is now the "Portal" tab of the theme workspace at
// /admin/themes/:slug/portal. Its Content tab renders SectionsEditor's rows
// (data-testid="portal-section-row") with per-type add chips
// (data-testid="portal-add-<type>") and Move/Remove controls. Saving persists
// via PUT /portal/config (then triggers a rebuild).
// vanilla-base is the default theme, so its portal config is the home page.
const PORTAL = '/_kanri/admin/themes/vanilla-base/portal'

/**
 * Wait for the portal editor to finish its async load. The section cards and the
 * add-section buttons only render once getHomeSections/getPortalConfig resolve
 * (inside v-else after the loading state), so counting cards before this settles
 * races the load and reads a stale (often empty) count.
 */
async function waitForPortalLoaded(page: Page) {
  await expect(page.getByRole('heading', { name: 'Portal' })).toBeVisible()
  // The add-section toolbar is part of the loaded Content tab.
  await expect(page.getByTestId('portal-add-text')).toBeVisible({ timeout: 10_000 })
}

/** Wait for a portal-config PUT to complete, then for the Save button to settle. */
async function clickSaveAndWait(page: Page) {
  const resp = page.waitForResponse(r => r.url().includes('/portal/config') && r.request().method() === 'PUT')
  await page.getByRole('button', { name: 'Save' }).click()
  await resp
  await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled({ timeout: 10_000 })
}

test.describe('Home Sections', { tag: '@heavy' }, () => {
  // All tests modify the same shared portal config — must run serially
  test.describe.configure({ mode: 'serial' })

  test('add section creates a new card', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    const cardsBefore = await page.getByTestId('portal-section-row').count()

    await page.getByTestId('portal-add-text').click()

    await expect(page.getByTestId('portal-section-row')).toHaveCount(cardsBefore + 1)
    await expect(page.locator('.row-label', { hasText: 'Text Block' })).toBeVisible()

    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled()
    await clickSaveAndWait(page)

    await page.reload()
    await waitForPortalLoaded(page)
    await expect(page.getByTestId('portal-section-row')).toHaveCount(cardsBefore + 1)

    // Cleanup: remove and save
    const removeButtons = page.locator('[title="Remove"]')
    await removeButtons.last().click()
    await clickSaveAndWait(page)
  })

  test('remove section removes the card', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    const countBaseline = await page.getByTestId('portal-section-row').count()

    // Add a section first and persist it
    await page.getByTestId('portal-add-text').click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBaseline + 1)
    await clickSaveAndWait(page)

    // Remove the last section
    const removeButtons = page.locator('[title="Remove"]')
    await removeButtons.last().click()

    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBaseline)

    await clickSaveAndWait(page)

    await page.reload()
    await waitForPortalLoaded(page)
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBaseline)
  })

  test('add section and save persists', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    const countBefore = await page.getByTestId('portal-section-row').count()

    await page.getByTestId('portal-add-text').click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBefore + 1)

    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled()
    await clickSaveAndWait(page)

    await page.reload()
    await waitForPortalLoaded(page)
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBefore + 1)
    await expect(page.locator('.row-label', { hasText: 'Text Block' }).last()).toBeVisible()

    // Clean up
    const removeButtons = page.locator('[title="Remove"]')
    await removeButtons.last().click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBefore)
    await clickSaveAndWait(page)
  })

  test('reorder sections with move buttons', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    const countBefore = await page.getByTestId('portal-section-row').count()

    await page.getByTestId('portal-add-hero').click()
    await page.getByTestId('portal-add-text').click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBefore + 2)

    const badges = page.locator('.row-label')
    const firstIdx = countBefore
    const secondIdx = countBefore + 1

    await expect(badges.nth(firstIdx)).toHaveText('Hero Banner')
    await expect(badges.nth(secondIdx)).toHaveText('Text Block')

    const moveUpButtons = page.locator('[title="Move up"]')
    await moveUpButtons.nth(secondIdx).click()

    await expect(badges.nth(firstIdx)).toHaveText('Text Block')
    await expect(badges.nth(secondIdx)).toHaveText('Hero Banner')

    await clickSaveAndWait(page)

    await page.reload()
    await waitForPortalLoaded(page)
    const reloadedBadges = page.locator('.row-label')
    await expect(reloadedBadges.nth(firstIdx)).toHaveText('Text Block')
    await expect(reloadedBadges.nth(secondIdx)).toHaveText('Hero Banner')

    // Clean up
    await page.locator('[title="Remove"]').nth(secondIdx).click()
    await page.locator('[title="Remove"]').nth(firstIdx).click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBefore)
    await clickSaveAndWait(page)
  })
})
