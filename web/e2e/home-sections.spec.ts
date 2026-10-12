import { test, expect, type Page } from './fixtures'
import { seedPost, deletePost } from './_helpers'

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
  await expect(page.getByTestId('portal-add-section')).toBeVisible({ timeout: 10_000 })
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

    await page.getByTestId('portal-add-section').click()

    await page.getByTestId('portal-add-text').click()

    await expect(page.getByTestId('portal-section-row')).toHaveCount(cardsBefore + 1)
    await expect(page.getByTestId('portal-section-row').last().locator('.row-label')).toHaveText('Text Block')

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
    await page.getByTestId('portal-add-section').click()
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

    await page.getByTestId('portal-add-section').click()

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

    await page.getByTestId('portal-add-section').click()

    await page.getByTestId('portal-add-hero').click()
    await page.getByTestId('portal-add-section').click()
    await page.getByTestId('portal-add-text').click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBefore + 2)

    const badges = page.locator('.row-label')
    const firstIdx = countBefore
    const secondIdx = countBefore + 1

    await expect(badges.nth(firstIdx)).toHaveText('Hero')
    await expect(badges.nth(secondIdx)).toHaveText('Text Block')

    const moveUpButtons = page.locator('[title="Move up"]')
    await moveUpButtons.nth(secondIdx).click()

    await expect(badges.nth(firstIdx)).toHaveText('Text Block')
    await expect(badges.nth(secondIdx)).toHaveText('Hero')

    await clickSaveAndWait(page)

    await page.reload()
    await waitForPortalLoaded(page)
    const reloadedBadges = page.locator('.row-label')
    await expect(reloadedBadges.nth(firstIdx)).toHaveText('Text Block')
    await expect(reloadedBadges.nth(secondIdx)).toHaveText('Hero')

    // Clean up
    await page.locator('[title="Remove"]').nth(secondIdx).click()
    await page.locator('[title="Remove"]').nth(firstIdx).click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(countBefore)
    await clickSaveAndWait(page)
  })

  test('posts section: switch to hand-picked, pick a post via the searchable picker, and persist it', async ({ page }) => {
    const slug = 'home-sections-e2e-post'
    const title = 'Home Sections E2E Post'
    await seedPost(slug, title, {}) // defaults to space "example", category "general"

    try {
      await page.goto(PORTAL)
      await waitForPortalLoaded(page)

      // The merged "posts" type replaced the two legacy section types — their
      // add chips must be gone, not just unused.
      await page.getByTestId('portal-add-section').click()
      await expect(page.getByTestId('portal-add-recent_posts')).toHaveCount(0)
      await expect(page.getByTestId('portal-add-featured_posts')).toHaveCount(0)
      await page.keyboard.press('Escape')

      const cardsBefore = await page.getByTestId('portal-section-row').count()
      await page.getByTestId('portal-add-section').click()
      await page.getByTestId('portal-add-posts').click()
      await expect(page.getByTestId('portal-section-row')).toHaveCount(cardsBefore + 1)

      const row = page.getByTestId('portal-section-row').last()
      await expect(row.locator('.row-label', { hasText: 'Posts' })).toBeVisible()
      // A freshly-added posts section defaults to Recent.
      await expect(row.getByTestId('posts-recent-body')).toBeVisible()

      // Switch to Hand-picked.
      await row.getByTestId('posts-mode-featured').click()
      await expect(row.getByTestId('posts-picked-body')).toBeVisible()

      // Pick the seeded post through the inline searchable picker.
      await row.getByTestId('posts-add-pick').click()
      await row.getByTestId('posts-picker-input').fill(title)
      await expect(row.getByTestId('posts-picker-hit')).toHaveCount(1)
      await expect(row.getByTestId('posts-picker-hit')).toContainText(title)
      await row.getByTestId('posts-picker-hit').click()

      // The tray now shows the picked post.
      await expect(row.getByTestId('posts-pick-row')).toHaveCount(1)
      await expect(row.getByTestId('posts-pick-row')).toContainText(title)

      await clickSaveAndWait(page)

      await page.reload()
      await waitForPortalLoaded(page)

      // The stored shape round-trips through the API exactly: source
      // "featured" and the picked "space/category/post" slug.
      const config = await (await page.request.get('/api/portal/config')).json() as {
        sections: { type: string; source?: string; slugs?: string[] }[]
      }
      const saved = config.sections.find(s => s.type === 'posts' && s.source === 'featured')
      expect(saved, 'a saved posts section with source "featured"').toBeTruthy()
      expect(saved!.slugs).toEqual([`example/general/${slug}`])

      // The reloaded UI reflects the same thing.
      const reloadedRow = page.getByTestId('portal-section-row').last()
      await expect(reloadedRow.getByTestId('posts-picked-body')).toBeVisible()
      await expect(reloadedRow.getByTestId('posts-pick-row')).toContainText(title)

      // Clean up: remove the section and save. Scoped to .row-actions — the
      // row now also contains the tray pick's OWN "Remove" button (.p-actions),
      // so the bare title selector would match two elements here.
      await reloadedRow.locator('.row-actions [title="Remove"]').click()
      await expect(page.getByTestId('portal-section-row')).toHaveCount(cardsBefore)
      await clickSaveAndWait(page)
    } finally {
      await deletePost(slug, {})
    }
  })
})
