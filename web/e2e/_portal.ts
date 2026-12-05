import { expect, type Page, type APIRequestContext } from './fixtures'
import { apiFetch, purgePost, seedPost } from './_helpers'
import type { HomePortalDraft, HomePortalEditorState, SpacePortalEditorState } from '../src/api/generated'

export async function portalState(request: APIRequestContext, space = 'example'): Promise<SpacePortalEditorState> {
  const response = await request.get(`/api/spaces/${space}/portal/editor`)
  expect(response.ok(), await response.text()).toBe(true)
  return response.json()
}

export async function addPortalSection(page: Page, label: string) {
  await page.locator('.inspector-head').getByRole('button', { name: 'Add section', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Add section', exact: true })
  await expect(dialog).toBeVisible()
  await dialog.getByRole('button', { name: label, exact: true }).click()
  await expect(dialog).toBeHidden()
}

export async function savePortal(page: Page, space = 'example') {
  const saved = page.waitForResponse(r => r.url().endsWith(`/api/spaces/${space}/portal/editor`) && r.request().method() === 'PUT')
  await page.getByTestId('save-draft').click()
  const response = await saved
  expect(response.ok(), await response.text()).toBe(true)
  await expect(page.getByTestId('save-draft')).toBeEnabled()
  return response.json() as Promise<SpacePortalEditorState>
}

export async function publishPortal(page: Page) {
  await page.getByTestId('publish-page').click()
  await expect(page.locator('.page-head [role="status"]')).toHaveText('Published', { timeout: 60_000 })
}

/** Replace a space's portal sections and publish them. */
export async function publishPortalSections(request: APIRequestContext, space: string, sections: Record<string, unknown>[]) {
  const state = await portalState(request, space)
  const draft = {
    ...state.draft,
    document: {
      ...state.draft.document,
      sections,
    },
  }
  const saved = await request.put(`/api/spaces/${space}/portal/editor`, { data: { draft, expected_revision: state.revision } })
  expect(saved.ok(), await saved.text()).toBe(true)
  const { revision } = await saved.json() as SpacePortalEditorState
  const accepted = await request.post(`/api/spaces/${space}/portal/publish`, {
    data: { expected_revision: revision, request_id: crypto.randomUUID() },
  })
  expect(accepted.ok(), await accepted.text()).toBe(true)
  const { id } = await accepted.json() as { id: string }
  await expect.poll(async () => {
    const operation = await request.get(`/api/spaces/${space}/portal/publications/${id}`)
    return (await operation.json() as { status: string }).status
  }, { timeout: 60_000 }).toBe('succeeded')
}

export async function homePortalState(request: APIRequestContext): Promise<HomePortalEditorState> {
  const response = await request.get('/api/admin/home/portal/editor')
  expect(response.ok(), await response.text()).toBe(true)
  return response.json()
}

export async function saveHomePortal(page: Page) {
  const saved = page.waitForResponse(r => r.url().endsWith('/api/admin/home/portal/editor') && r.request().method() === 'PUT')
  await page.getByTestId('save-draft').click()
  const response = await saved
  expect(response.ok(), await response.text()).toBe(true)
  await expect(page.getByTestId('save-draft')).toBeEnabled()
  return response.json() as Promise<HomePortalEditorState>
}

/** Save the draft as the site home's draft and publish it. */
export async function publishHomeDraft(request: APIRequestContext, draft: HomePortalDraft) {
  const state = await homePortalState(request)
  const saved = await request.put('/api/admin/home/portal/editor', { data: { draft, expected_revision: state.revision } })
  expect(saved.ok(), await saved.text()).toBe(true)
  const { revision } = await saved.json() as HomePortalEditorState
  const accepted = await request.post('/api/admin/home/portal/publish', {
    data: { expected_revision: revision, request_id: crypto.randomUUID() },
  })
  expect(accepted.ok(), await accepted.text()).toBe(true)
  const { id } = await accepted.json() as { id: string }
  await expect.poll(async () => {
    const operation = await request.get(`/api/admin/home/portal/publications/${id}`)
    return (await operation.json() as { status: string }).status
  }, { timeout: 60_000 }).toBe('succeeded')
}

/** Replace the site home's sections and publish them. */
export async function publishHomePortalSections(request: APIRequestContext, sections: Record<string, unknown>[]) {
  const { draft } = await homePortalState(request)
  await publishHomeDraft(request, { ...draft, document: { ...draft.document, sections } } as HomePortalDraft)
}

/**
 * Create a public space, or return the one that already has this name. The API
 * cannot delete a space, so one seeded earlier stays on the worker's server for
 * the life of the server.
 */
export async function ensureSpace(request: APIRequestContext, data: { name: string; space_type: string; description?: string }) {
  const listed = await request.get('/api/spaces')
  expect(listed.ok(), await listed.text()).toBe(true)
  const existing = (await listed.json() as { name: string; slug: string }[]).find(space => space.name === data.name)
  if (existing) return existing.slug
  const created = await request.post('/api/spaces', { data: { ...data, visibility: 'public' } })
  expect(created.ok(), await created.text()).toBe(true)
  return (await created.json() as { slug: string }).slug
}

/** Make sure a public blog exists with the given posts, and publish the sections as its portal. */
export async function seedPortalSpace(request: APIRequestContext, name: string, posts: string[], sections: Record<string, unknown>[], description = '') {
  const slug = await ensureSpace(request, { name, description, space_type: 'blog' })
  for (const post of posts) await seedPost(post, post, { space: slug })
  await publishPortalSections(request, slug, sections)
  return slug
}

/**
 * Delete the posts seedPortalSpace made in a space. The space itself stays. With
 * no slug, or a space that does not exist, there is nothing to delete: an
 * afterAll runs this after a beforeAll that failed before seeding.
 */
export async function removePortalPosts(slug: string, posts: string[]) {
  if (!slug) return
  const listed = await apiFetch('/spaces')
  if (!listed.ok) throw new Error(`removePortalPosts(${slug}): GET /spaces answered ${listed.status} ${await listed.text()}`)
  const spaces = await listed.json() as { slug: string }[]
  if (!spaces.some(space => space.slug === slug)) return
  for (const post of posts) await purgePost(post, { space: slug })
}

export const heroSection = (hero: Record<string, unknown>) => ({ id: 'hero', name: 'Hero', type: 'featured_posts', ...hero })
