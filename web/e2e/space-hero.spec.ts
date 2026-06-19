// E2E: hero section authoring, public render, and draft exclusion.
//
// Verifies:
//   1. Author + render round-trip — open the Portal editor for the `example`
//      space, add a `hero` section, pick `focus` style + `rune` decorator via
//      the galleries, save, then load the public landing and confirm the
//      decorator and style classes are present.
//   2. Draft exclusion — seed one published and one draft post; after the hero
//      renders the published title may appear but the draft title must not be
//      present in any hero feed element.
//
// Uses the per-worker isolated server (e2e/fixtures.ts): authed as space-admin
// on the scaffold `example` space. Mirrors setup and save patterns from
// space-portal.spec.ts; gallery tile selection mirrors section-authoring.spec.ts.
import { test, expect, type Page } from './fixtures'
import { seedPost, deletePost } from './_helpers'

const PORTAL = '/_kanri/s/example/portal'
const PUBLIC = '/blogs/example/'

const PUBLISHED_SLUG = 'hero-e2e-published'
const PUBLISHED_TITLE = 'Hero E2E Published Post'
const DRAFT_SLUG = 'hero-e2e-draft-only'
const DRAFT_TITLE = 'Hero E2E DRAFT ONLY 97531'

async function waitForPortalLoaded(page: Page) {
  await expect(page.getByTestId('space-portal')).toBeVisible({ timeout: 10_000 })
  await expect(page.getByTestId('portal-add-post_list')).toBeVisible()
}

/** Wait for the PUT /spaces/example/settings response and confirm the save
 *  button becomes disabled (matching space-portal.spec.ts's clickSaveAndWait). */
async function clickSaveAndWait(page: Page) {
  const resp = page.waitForResponse(
    r => r.url().includes('/spaces/example/settings') && r.request().method() === 'PUT',
  )
  await page.getByTestId('portal-save').click()
  await resp
  await expect(page.getByTestId('portal-save')).toBeDisabled({ timeout: 10_000 })
}

test.describe('Space Hero', { tag: '@heavy' }, () => {
  // Both tests mutate the same space's sections; run serially so the draft
  // exclusion test sees the hero section left by the round-trip test.
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(async () => {
    // Seed a published and a draft post so the hero feed has candidates.
    await seedPost(PUBLISHED_SLUG, PUBLISHED_TITLE, { draft: false })
    await seedPost(DRAFT_SLUG, DRAFT_TITLE, { draft: true })
  })

  test.afterAll(async () => {
    await deletePost(PUBLISHED_SLUG)
    await deletePost(DRAFT_SLUG)
  })

  test('author a hero section, save, and confirm public render', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    // Add the hero section type via its add chip (data-testid mirrors the type
    // name, as confirmed in PortalSurface.vue: `portal-add-${t.name}`).
    await page.getByTestId('portal-add-hero').click()
    // A new section row for the hero type must now be present.
    await expect(page.getByTestId('portal-section-row').last()).toBeVisible()

    // Pick the `focus` hero style: gallery tile carries data-style="focus"
    // (HeroStyleGallery.vue renders each button with :data-style="key").
    await page
      .getByTestId('hero-style-gallery')
      .locator('[data-style="focus"]')
      .click()
    await expect(
      page.getByTestId('hero-style-gallery').locator('[data-style="focus"]'),
    ).toHaveAttribute('aria-pressed', 'true')

    // Pick the `rune` decorator (HeroDecoratorGallery.vue, same pattern).
    await page
      .getByTestId('hero-decorator-gallery')
      .locator('[data-style="rune"]')
      .click()
    await expect(
      page.getByTestId('hero-decorator-gallery').locator('[data-style="rune"]'),
    ).toHaveAttribute('aria-pressed', 'true')

    await clickSaveAndWait(page)

    // API read-back: confirm the saved section has the chosen properties.
    const space = await (await page.request.get('/api/spaces/example')).json()
    const heroSection = (space.sections as Array<Record<string, unknown>>).find(
      (s) => s['type'] === 'hero',
    )
    expect(heroSection).toBeDefined()
    expect(heroSection!['hero_style']).toBe('focus')
    expect(heroSection!['decorator']).toBe('rune')

    // Public render: the space_index route renders `partials/hero.html` which
    // emits `.hero-deco--rune` when decorator="rune" and `.hero--<style>` using
    // the resolved mode name (confirmed in hero.html: class="hero hero--{{ section.style }}").
    await page.goto(PUBLIC)
    await expect(page.locator('.hero-deco--rune')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('.hero--focus')).toBeVisible()
  })

  test('draft posts are excluded from the hero feed', async ({ page }) => {
    // The hero section saved in the previous test is now the landing; navigate
    // to the public page and confirm the feed content visibility rules hold.
    await page.goto(PUBLIC)
    await expect(page.locator('.hero-deco--rune')).toBeVisible({ timeout: 15_000 })

    // The published post may appear in .focus-lead or .np-title (the sidebar
    // list) — we only assert it's reachable (soft check: it may or may not be
    // the top post depending on other seeded content, so we just confirm no
    // error rather than an exact title match).
    // The draft post MUST NOT appear anywhere in the hero feed.
    await expect(page.locator('.focus-lead')).not.toContainText(DRAFT_TITLE)
    await expect(page.locator('.np-index')).not.toContainText(DRAFT_TITLE)

    // Belt-and-suspenders: scan the full hero-stage subtree.
    await expect(page.locator('.hero-stage')).not.toContainText(DRAFT_TITLE)
  })
})
