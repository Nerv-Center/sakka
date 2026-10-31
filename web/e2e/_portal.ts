import { expect, type Page, type APIRequestContext } from './fixtures'
import type { SpacePortalEditorState } from '../src/api/generated'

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

/** Replace a space's portal with one featured posts section and publish it. */
export async function publishHeroPortal(request: APIRequestContext, space: string, hero: Record<string, unknown>) {
  const state = await portalState(request, space)
  const draft = {
    ...state.draft,
    document: {
      ...state.draft.document,
      sections: [{ id: 'hero', name: 'Hero', type: 'featured_posts', ...hero }],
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
