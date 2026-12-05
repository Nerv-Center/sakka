// E2E: a Featured posts hero on the site home: author it in the home Portal,
// publish, and check the public home.
//
// Verifies:
//   1. Authoring round-trip: add a Featured posts section to the home Portal
//      (/admin/portal), save the draft and publish it, then load the public
//      home and confirm the hero renders with posts from the feed and a
//      scroll cue that targets the anchor after the hero.
//   2. Draft exclusion: a draft post seeded in the `example` space never
//      appears in the hero feed.
//
// Uses the per-worker isolated server (e2e/fixtures.ts): authed as
// system admin. Mirrors space-hero.spec.ts.
import { test, expect } from './fixtures'
import { seedPost, deletePost } from './_helpers'
import { addPortalSection, homePortalState, publishHomeDraft, publishPortal, saveHomePortal } from './_portal'
import type { HomePortalDraft } from '../src/api/generated'

const PORTAL = '/_kanri/admin/portal'

const LIVE_SLUG = 'home-hero-e2e-live'
const LIVE_TITLE = 'Home Hero E2E Live Post'
const DRAFT_SLUG = 'home-hero-e2e-draft'
const DRAFT_TITLE = 'Home Hero E2E DRAFT ONLY 13579'

test.describe('Home Hero', { tag: '@heavy' }, () => {
  // The second test reads the hero the first one published; run serially.
  test.describe.configure({ mode: 'serial' })
  let original: HomePortalDraft | undefined
  // The id of the published hero section's root element on the home.
  let heroRoot = ''

  test.beforeAll(async ({ request }) => {
    original = (await homePortalState(request)).draft
    // A public post gives the hero feed a candidate; the draft post is the
    // one the feed must leave out. Both are in the `example` space.
    await seedPost(LIVE_SLUG, LIVE_TITLE, { space: 'example', draft: false })
    await seedPost(DRAFT_SLUG, DRAFT_TITLE, { space: 'example', draft: true })
  })

  test.afterAll(async ({ request }) => {
    // Each cleanup runs even when an earlier one throws, and the hook still fails.
    try {
      if (original) await publishHomeDraft(request, original)
    } finally {
      try {
        await deletePost(LIVE_SLUG, { space: 'example' })
      } finally {
        await deletePost(DRAFT_SLUG, { space: 'example' })
      }
    }
  })

  test('configure a hero on the home and confirm it renders on the public page', async ({ page }) => {
    await page.goto(PORTAL)
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    await addPortalSection(page, 'Featured posts')
    await page.locator('.section-settings').getByRole('textbox', { name: 'Name', exact: true }).fill('Home hero')
    await page.getByTestId('hero-style-gallery').locator('[data-style="focus"]').click()
    await expect(page.getByTestId('hero-style-gallery').locator('[data-style="focus"]')).toHaveAttribute('aria-pressed', 'true')
    // A decorator gives the hero its scroll cue.
    await page.getByTestId('hero-decorator-gallery').locator('[data-style="rune"]').click()
    await expect(page.getByTestId('hero-decorator-gallery').locator('[data-style="rune"]')).toHaveAttribute('aria-pressed', 'true')

    const saved = await saveHomePortal(page)
    const hero = (saved.draft.document.sections as { id: string; name: string }[]).find(s => s.name === 'Home hero')!
    expect(hero).toMatchObject({ type: 'featured_posts', hero_style: 'focus', decorator: 'rune' })
    await publishPortal(page)
    heroRoot = `home-portal-section-${hero.id}`

    await page.goto(`/?_cb=${Date.now()}`)
    const section = page.locator(`#home-portal [id="${heroRoot}"]`)
    await expect(section.locator('.hero-stage')).toBeVisible({ timeout: 15_000 })
    // The focus lead is rendered from the feed, so the hero received posts.
    await expect(section.locator('.focus-lead')).toBeVisible()
    // Home hero anchors are named after the section's root element.
    await expect(section.locator('.hero-scroll-cue')).toHaveAttribute('href', `#hero-end-${heroRoot}`)
    await expect(page.locator(`[id="hero-end-${heroRoot}"]`)).toHaveCount(1)
  })

  test('draft posts are excluded from the home hero feed', async ({ page }) => {
    await page.goto(`/?_cb=${Date.now()}`)
    const stage = page.locator(`#home-portal [id="${heroRoot}"] .hero-stage`)
    await expect(stage).toBeVisible({ timeout: 15_000 })
    await expect(page.locator(`#home-portal [id="${heroRoot}"] .focus-lead`)).toBeVisible()
    await expect(stage).not.toContainText(DRAFT_TITLE)
  })
})
