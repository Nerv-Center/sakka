import { test, expect } from './fixtures'
import { addPortalSection, portalState, publishPortal, savePortal } from './_portal'
import { rebuild } from './_build'

let space: string

test.beforeEach(async ({ request }) => {
  const response = await request.post('/api/spaces', { data: { name: `Portal ${Date.now()}`, space_type: 'blog', visibility: 'public' } })
  expect(response.ok(), await response.text()).toBe(true)
  space = (await response.json()).slug
})

test('untouched space exposes the default Posts layout in the shared editor', async ({ page, request }) => {
  await page.goto(`/_kanri/s/${space}/portal`)
  await expect(page.getByTestId('save-draft')).toBeEnabled()
  const state = await portalState(request, space)
  expect(state.draft.document.sections).toHaveLength(1)
  expect(state.draft.document.sections[0]).toMatchObject({ type: 'posts', presentation: { kind: 'section', style: 'grid' } })
  await expect(page.locator('.desktop-outline .section-name')).toHaveText(['Posts'])
  await expect(page.locator('.page-head [role=status]')).not.toHaveText('Unsaved changes')
})

test('saving a draft survives reload and leaves the live Portal unchanged until Publish', async ({ page, request }) => {
  await rebuild(request)
  const path = `/blogs/${space}/`
  const before = await (await request.get(path)).text()
  await page.goto(`/_kanri/s/${space}/portal`)
  await addPortalSection(page, 'Hero')
  const heading = `Draft hero ${space}`
  await page.getByLabel('Heading', { exact: true }).fill(heading)
  const saved = await savePortal(page, space)
  expect(saved.draft.document.sections).toHaveLength(2)
  expect(saved.published_revision).toBeNull()
  expect(await (await request.get(path)).text()).toBe(before)
  await page.reload()
  await expect(page.locator('.desktop-outline .section-name')).toHaveCount(2)
  expect((await portalState(request, space)).draft.document.sections.at(-1)).toMatchObject({ type: 'hero', title: heading })
  await publishPortal(page)
  const published = await portalState(request, space)
  expect(published.published_revision).toBe(published.revision)
  await page.goto(path)
  await expect(page.getByRole('heading', { name: heading, exact: true })).toBeVisible()
})

test('post layout selection persists through draft save and reload', async ({ page, request }) => {
  await page.goto(`/_kanri/s/${space}/portal`)
  const gallery = page.getByTestId('section-style-gallery')
  await gallery.locator('[data-style=editorial]').click()
  await expect(gallery.locator('[data-style=editorial]')).toHaveAttribute('aria-pressed', 'true')
  await savePortal(page, space)
  await page.reload()
  await expect(gallery.locator('[data-style=editorial]')).toHaveAttribute('aria-pressed', 'true')
  expect((await portalState(request, space)).draft.document.sections[0]).toMatchObject({ type: 'posts', presentation: { kind: 'section', style: 'editorial' } })
})
