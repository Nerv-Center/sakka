// E2E: catalog hero section on the instance home — configure, build, verify.
//
// Verifies:
//   1. Authoring round-trip — open the instance Portal (/admin/portal), add a
//      catalog `hero` section (the decorator×catalog hero introduced in Inc 2),
//      save, trigger a build, then load the public home and confirm the
//      `.hero-stage` element is present (the catalog hero partial emits it).
//   2. Draft exclusion — a draft post seeded in the `example` space must never
//      appear in the hero feed. The engine's `home_hero_feed` filters by
//      is_draft=false; this test confirms the rendered home honours that.
//
// Uses the per-worker isolated server (e2e/fixtures.ts): authed as
// system admin. Mirrors setup and build-trigger patterns from space-hero.spec.ts.
import { test, expect, type Page } from './fixtures'
import { seedPost, deletePost } from './_helpers'

// POST /api/build with retry — the static site must be rebuilt after a Portal
// save before the public home reflects the new hero section.
async function triggerBuild(request: Page['request']) {
  for (let attempt = 0; attempt < 5; attempt++) {
    const res = await request.post('/api/build')
    if (res.ok()) return
    if (attempt < 4) await new Promise(r => setTimeout(r, 2000 * (attempt + 1)))
    else throw new Error(`Build failed after 5 attempts (${res.status()}): ${await res.text()}`)
  }
}

// Instance Portal: the top-level admin atom (/admin/portal) edits the
// home page sections via PUT /api/portal/config. Base is /_kanri/, so
// the full URL is /_kanri/admin/portal.
const PORTAL = '/_kanri/admin/portal'
const HOME = '/'

const LIVE_SLUG = 'home-hero-e2e-live'
const LIVE_TITLE = 'Home Hero E2E Live Post'
const DRAFT_SLUG = 'home-hero-e2e-draft'
const DRAFT_TITLE = 'Home Hero E2E DRAFT ONLY 13579'

/** Wait for HomeSectionsPage.vue to finish loading.
 *  The portal-add-hero chip (rendered by SectionsEditor) is injected only
 *  after the async usePageLoad call completes and SectionsEditor mounts. */
async function waitForPortalLoaded(page: Page) {
  await expect(page.getByTestId('portal-add-section')).toBeVisible({ timeout: 10_000 })
}

/** Click Save and wait for the PUT /api/portal/config response to complete.
 *  The save button reverts to non-disabled once the save state clears. */
async function clickSaveAndWait(page: Page) {
  const resp = page.waitForResponse(
    r => r.url().includes('/portal/config') && r.request().method() === 'PUT',
  )
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await resp
}

test.describe('Home Hero', { tag: '@heavy' }, () => {
  // Both tests share the hero section configured by the first test; run serially.
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(async () => {
    // Seed a public post (so the hero feed has a candidate) and a draft post
    // (which the feed must exclude). Both are in the `example` space so the
    // home hero "spaces" source surfaces the example blog.
    await seedPost(LIVE_SLUG, LIVE_TITLE, { space: 'example', draft: false })
    await seedPost(DRAFT_SLUG, DRAFT_TITLE, { space: 'example', draft: true })
  })

  test.afterAll(async () => {
    await deletePost(LIVE_SLUG, { space: 'example' })
    await deletePost(DRAFT_SLUG, { space: 'example' })
  })

  test('configure a catalog hero on the home and confirm it renders on the public page', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    // Click the "Content" tab so the section list and add-buttons are visible.
    // HomeSectionsPage defaults to 'content' but guard against tab state.
    const contentTab = page.locator('.editor-tab', { hasText: 'Content' })
    if (await contentTab.isVisible()) await contentTab.click()

    // Add the catalog hero section type — SectionsEditor renders the add chip
    // with testid portal-add-hero.
    await page.getByTestId('portal-add-section').click()
    await page.getByTestId('portal-add-hero').click()
    // A new section row for the hero type must now be present.
    await expect(page.getByTestId('portal-section-row').last()).toBeVisible()
    await expect(page.locator('[data-testid="portal-section-row"] .row-label', { hasText: 'Hero' }).last()).toBeVisible()

    // Save → PUT /api/portal/config. The save function also internally calls
    // POST /api/build, but we trigger a second explicit build below for safety.
    await clickSaveAndWait(page)

    // Rebuild the static site so the public home reflects the saved hero section.
    await triggerBuild(page.request)

    // Public home: the hero section partial (partials/hero.html) emits
    // `.hero-stage` as its root element — confirm it is present.
    await page.goto(HOME)
    await expect(page.locator('.hero-stage')).toBeVisible({ timeout: 15_000 })
    // The focus-lead article inside the hero is rendered from the feed —
    // its presence confirms the catalog hero received posts, not an empty feed.
    await expect(page.locator('.focus-lead')).toBeVisible()
  })

  test('draft posts are excluded from the home hero feed', async ({ page }) => {
    // The catalog hero configured in the previous test is now live.
    await page.goto(HOME)
    await expect(page.locator('.hero-stage')).toBeVisible({ timeout: 15_000 })

    // The draft post must not appear anywhere in the hero-stage subtree.
    // The engine's home_hero_feed filters to is_draft=false; this confirms
    // the rendered page honours that constraint end-to-end.
    await expect(page.locator('.hero-stage')).not.toContainText(DRAFT_TITLE)
  })
})
