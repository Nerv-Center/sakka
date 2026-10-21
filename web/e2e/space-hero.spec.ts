import { test, expect } from './fixtures'
import { addPortalSection, portalState, publishPortal, savePortal } from './_portal'
import { seedPost, deletePost } from './_helpers'

const PUBLISHED_SLUG = 'space-hero-live'
const PUBLISHED_TITLE = 'Space Hero Published Post'
const DRAFT_SLUG = 'space-hero-draft'
const DRAFT_TITLE = 'Space Hero Draft Only'
let space: string

test.describe('Space Hero', { tag: '@heavy' }, () => {
  // Both tests mutate the same space's sections; run serially so the draft
  // exclusion test sees the hero section left by the round-trip test.
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(async ({ request }) => {
    const response = await request.post('/api/spaces', { data: { name: `Hero ${Date.now()}`, space_type: 'blog', visibility: 'public' } })
    expect(response.ok(), await response.text()).toBe(true)
    space = (await response.json()).slug
    await seedPost(PUBLISHED_SLUG, PUBLISHED_TITLE, { draft: false, space })
    await seedPost(DRAFT_SLUG, DRAFT_TITLE, { draft: true, space })
  })

  test.afterAll(async () => {
    await deletePost(PUBLISHED_SLUG, { space })
    await deletePost(DRAFT_SLUG, { space })
  })

  test('author a hero section, save, and confirm public render', async ({ page }) => {
    await page.goto(`/_kanri/s/${space}/portal`)
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    await page.getByRole('button', { name: 'Remove', exact: true }).click()
    await addPortalSection(page, 'Featured posts')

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

    await savePortal(page, space)
    const state = await portalState(page.request, space)
    expect(state.draft.document.sections[0]).toMatchObject({ type: 'featured_posts', hero_style: 'focus', decorator: 'rune' })
    await publishPortal(page)

    // Public render: the space_index route renders `partials/hero.html` which
    // emits `.hero-deco--rune` when decorator="rune" and `.hero--<style>` using
    // the resolved mode name (confirmed in hero.html: class="hero hero--{{ section.style }}").
    await page.goto(`/blogs/${space}/`)
    await expect(page.locator('.hero-deco--rune')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('.hero--focus')).toBeVisible()
    // The hero is populated (the featured lead renders), so the draft-exclusion
    // check in the next test is meaningful rather than vacuously true.
    await expect(page.locator('.focus-lead')).toBeVisible()
  })

  test('draft posts are excluded from the hero feed', async ({ page }) => {
    // The populated hero saved in the previous test is the landing.
    await page.goto(`/blogs/${space}/`)
    await expect(page.locator('.hero-deco--rune')).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('.focus-lead')).toBeVisible()

    // The DRAFT post must not appear anywhere in the hero — scan the whole
    // hero-stage subtree (it exists, so the negated assertion is valid).
    await expect(page.locator('.hero-stage')).not.toContainText(DRAFT_TITLE)
  })
})
