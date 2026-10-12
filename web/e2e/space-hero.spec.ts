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
import { apiFetch, seedPost, deletePost } from './_helpers'

// POST /api/build with retry — the static site must be rebuilt after a settings
// save before the public landing reflects it (same pattern as card-patterns.spec.ts).
async function triggerBuild(request: Page['request']) {
  for (let attempt = 0; attempt < 5; attempt++) {
    const res = await request.post('/api/build')
    if (res.ok()) return
    if (attempt < 4) await new Promise(r => setTimeout(r, 2000 * (attempt + 1)))
    else throw new Error(`Build failed after 5 attempts (${res.status()}): ${await res.text()}`)
  }
}

const PORTAL = '/_kanri/s/example/portal'
const PUBLIC = '/blogs/example/'

const PUBLISHED_SLUG = 'hero-e2e-published'
const PUBLISHED_TITLE = 'Hero E2E Published Post'
const DRAFT_SLUG = 'hero-e2e-draft-only'
const DRAFT_TITLE = 'Hero E2E DRAFT ONLY 97531'

async function waitForPortalLoaded(page: Page) {
  await expect(page.getByTestId('space-portal')).toBeVisible({ timeout: 10_000 })
  // The hero add-chip confirms the portal loaded AND the section-types catalog
  // (posts/masthead/hero) reached the editor.
  await expect(page.getByTestId('portal-add-section')).toBeVisible()
}

/** Wait for the PATCH /settings/space/example response and confirm the save
 *  button becomes disabled (matching space-portal.spec.ts's clickSaveAndWait). */
async function clickSaveAndWait(page: Page) {
  const resp = page.waitForResponse(
    r => r.url().includes('/settings/space/example') && r.request().method() === 'PATCH',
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
    const reset = await apiFetch('/settings/space/example', {
      method: 'PATCH',
      body: JSON.stringify({ sections: null, layout: null }),
    })
    if (!reset.ok) throw new Error('Reset hero sections failed: ' + reset.status + ' ' + await reset.text())
  })

  test('author a hero section, save, and confirm public render', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    // Add the hero section type via its add chip (data-testid mirrors the type
    // name, as confirmed in PortalSurface.vue: `portal-add-${t.name}`).
    await page.getByTestId('portal-add-section').click()
    await page.getByTestId('portal-add-hero').click()
    // A new section row for the hero type must now be present.
    await expect(page.getByTestId('portal-section-row').last()).toBeVisible()

    // Remove the default "Card Grid" row so the hero is the ONLY section and
    // therefore receives the space's posts. A leading grid with no limit drains
    // the whole post pool, leaving the hero empty.
    await page.locator('[title="Remove"]').first().click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(1)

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

    // Rebuild the static site so the public landing reflects the saved hero.
    await triggerBuild(page.request)

    // Public render: the space_index route renders `partials/hero.html` which
    // emits `.hero-deco--rune` when decorator="rune" and `.hero--<style>` using
    // the resolved mode name (confirmed in hero.html: class="hero hero--{{ section.style }}").
    await page.goto(PUBLIC)
    await expect(page.locator('.hero-deco--rune')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('.hero--focus')).toBeVisible()
    // The hero is populated (the featured lead renders), so the draft-exclusion
    // check in the next test is meaningful rather than vacuously true.
    await expect(page.locator('.focus-lead')).toBeVisible()
  })

  test('draft posts are excluded from the hero feed', async ({ page }) => {
    // The populated hero saved in the previous test is the landing.
    await page.goto(PUBLIC)
    await expect(page.locator('.hero-deco--rune')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('.focus-lead')).toBeVisible()

    // The DRAFT post must not appear anywhere in the hero — scan the whole
    // hero-stage subtree (it exists, so the negated assertion is valid).
    await expect(page.locator('.hero-stage')).not.toContainText(DRAFT_TITLE)
  })
})
