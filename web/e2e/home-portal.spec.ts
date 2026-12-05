import { test, expect, type Page } from './fixtures'
import { seedPost, deletePost } from './_helpers'
import { addPortalSection, homePortalState, publishHomeDraft, publishPortal, saveHomePortal } from './_portal'
import type { HomePortalDraft } from '../src/api/generated'

// The site home is a Portal document edited at /admin/portal, with a draft
// and Publish like a space Portal.
const PORTAL = '/_kanri/admin/portal'

const outline = (page: Page) => page.locator('.desktop-outline .section-name')
const sectionName = (page: Page) => page.locator('.section-settings').getByRole('textbox', { name: 'Name', exact: true })

async function openPortal(page: Page) {
  await page.goto(PORTAL)
  await expect(page.getByTestId('home-portal')).toBeVisible()
  await expect(page.getByTestId('save-draft')).toBeEnabled()
}

/** Write the selected Text section's body as HTML source. */
async function fillTextBody(page: Page, html: string) {
  const field = page.locator('.section-settings .rich-field')
  await field.locator('details.source summary').click()
  await field.getByLabel('HTML', { exact: true }).fill(html)
}

test.describe('Home Portal', { tag: '@heavy' }, () => {
  // Every test edits the one site home; run them in order and put the home
  // back as it was afterwards.
  test.describe.configure({ mode: 'serial' })
  let original: HomePortalDraft | undefined

  test.beforeAll(async ({ request }) => {
    original = (await homePortalState(request)).draft
  })

  test.afterAll(async ({ request }) => {
    if (original) await publishHomeDraft(request, original)
  })

  test('a saved draft leaves the site home unchanged until Publish', async ({ page, request }) => {
    const text = `Home draft ${Date.now()}`
    const before = await homePortalState(request)
    await openPortal(page)
    await addPortalSection(page, 'Text')
    await fillTextBody(page, `<p>${text}</p>`)
    const saved = await saveHomePortal(page)
    expect(saved.revision).toBeGreaterThan(before.revision)
    // Saving queues no publication: the stored state still names the
    // publication and published revision it had before the edit.
    const after = await homePortalState(request)
    expect(after.publication?.id ?? null).toBe(before.publication?.id ?? null)
    expect(after.published_revision).toBe(before.published_revision)
    expect(await (await request.get('/')).text()).not.toContain(text)

    await publishPortal(page)
    expect(await (await request.get('/')).text()).toContain(text)
    await page.goto(`/?_cb=${Date.now()}`)
    await expect(page.locator('#home-portal .page-prose', { hasText: text })).toBeVisible()

    // An edit saved after Publish is not live yet, and the status says so.
    const later = `Home draft after publish ${Date.now()}`
    await openPortal(page)
    await addPortalSection(page, 'Text')
    await fillTextBody(page, `<p>${later}</p>`)
    await saveHomePortal(page)
    await expect(page.locator('.page-head [role="status"]')).toHaveText('Unpublished changes')
    expect(await (await request.get('/')).text()).not.toContain(later)
  })

  test('a removed section stays removed after saving and reloading', async ({ page }) => {
    await openPortal(page)
    const before = await outline(page).count()
    await addPortalSection(page, 'Text')
    await sectionName(page).fill('Removed text')
    await saveHomePortal(page)
    await expect(outline(page)).toHaveCount(before + 1)

    await page.locator('.section-actions').getByRole('button', { name: 'Remove', exact: true }).click()
    await expect(outline(page)).toHaveCount(before)
    await saveHomePortal(page)
    await page.reload()
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    await expect(outline(page)).toHaveCount(before)
    await expect(outline(page).filter({ hasText: 'Removed text' })).toHaveCount(0)
  })

  test('Move up reorders sections and the order survives saving and reloading', async ({ page }) => {
    await openPortal(page)
    await addPortalSection(page, 'Text')
    await sectionName(page).fill('Reorder first')
    await addPortalSection(page, 'Spaces')
    await sectionName(page).fill('Reorder second')
    const pair = outline(page).filter({ hasText: /^Reorder (first|second)$/ })
    await expect(pair).toHaveText(['Reorder first', 'Reorder second'])

    await page.locator('.settings-title').getByRole('button', { name: 'Move up', exact: true }).click()
    await expect(pair).toHaveText(['Reorder second', 'Reorder first'])
    await saveHomePortal(page)
    await page.reload()
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    await expect(pair).toHaveText(['Reorder second', 'Reorder first'])
  })

  test('a Posts section picks a post through the searchable picker and keeps it', async ({ page }) => {
    const slug = 'home-portal-e2e-post'
    const title = 'Home Portal E2E Post'
    await seedPost(slug, title, {}) // defaults to space "example", category "general"
    try {
      await openPortal(page)
      await addPortalSection(page, 'Posts')
      await sectionName(page).fill('Picked posts')
      const body = page.getByTestId('posts-section-body')
      // A new Posts section lists recent posts.
      await expect(body.getByTestId('posts-recent-body')).toBeVisible()

      await body.getByTestId('posts-mode-featured').click()
      await expect(body.getByTestId('posts-picked-body')).toBeVisible()
      await body.getByTestId('posts-add-pick').click()
      await body.getByTestId('posts-picker-input').fill(title)
      await expect(body.getByTestId('posts-picker-hit')).toHaveCount(1)
      await expect(body.getByTestId('posts-picker-hit')).toContainText(title)
      await body.getByTestId('posts-picker-hit').click()
      await expect(body.getByTestId('posts-pick-row')).toHaveCount(1)
      await expect(body.getByTestId('posts-pick-row')).toContainText(title)

      // The draft stores source "featured" and the "space/category/post" slug.
      const saved = await saveHomePortal(page)
      const sections = saved.draft.document.sections as { name: string; type: string; source?: string; slugs?: string[] }[]
      const picked = sections.find(s => s.name === 'Picked posts')
      expect(picked).toMatchObject({ type: 'posts', source: 'featured', slugs: [`example/general/${slug}`] })

      await page.reload()
      await expect(page.getByTestId('save-draft')).toBeEnabled()
      await outline(page).filter({ hasText: 'Picked posts' }).click()
      await expect(body.getByTestId('posts-picked-body')).toBeVisible()
      await expect(body.getByTestId('posts-pick-row')).toContainText(title)
    } finally {
      await deletePost(slug, {})
    }
  })
})

// The old home editor addresses lead to the home Portal; they change nothing.
for (const path of ['/admin/themes/vanilla-base/portal', '/home-sections']) {
  test(`${path} opens the home Portal`, async ({ page }) => {
    await page.goto(`/_kanri${path}`)
    await expect(page).toHaveURL(/\/_kanri\/admin\/portal$/)
    await expect(page.getByTestId('home-portal')).toBeVisible()
  })
}
