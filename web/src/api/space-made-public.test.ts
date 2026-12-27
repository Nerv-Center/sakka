import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { getSpaceScopedSettings, patchSpaceSettings, updateSpace } from './client'

const answer = vi.fn()
const sent = () => vi.mocked(fetch).mock.calls.map(([url, init]) => [init?.method, String(url), init?.body])

beforeEach(() => {
  vi.stubGlobal('fetch', vi.fn(async () => ({
    ok: true, status: 200, headers: new Headers({ 'content-type': 'application/json' }), json: async () => answer(),
  })))
})
afterEach(() => vi.unstubAllGlobals())

it('keeps the number of private files through the response schema', async () => {
  answer.mockReturnValue({ values: {}, private_files: 214 })
  expect((await getSpaceScopedSettings('news')).private_files).toBe(214)
})

it('asks to make the files public only when told to', async () => {
  answer.mockReturnValue({ values: {}, restart_required: [] })
  const patch = { visibility: 'public' }
  await patchSpaceSettings('news', patch)
  await patchSpaceSettings('news', patch, { makeFilesPublic: false })
  await patchSpaceSettings('news', patch, { makeFilesPublic: true })
  const body = JSON.stringify(patch)
  expect(sent()).toEqual([
    ['PATCH', '/api/settings/space/news', body],
    ['PATCH', '/api/settings/space/news', body],
    ['PATCH', '/api/settings/space/news?make_files_public=true', body],
  ])
})

it('asks the same on the page of the space', async () => {
  answer.mockReturnValue({ slug: 'news', name: 'News', category_count: 0, space_type: 'blog', visibility: 'public' })
  await updateSpace('news', { visibility: 'public' }, { makeFilesPublic: true })
  expect(sent()).toEqual([['PUT', '/api/spaces/news?make_files_public=true', '{"visibility":"public"}']])
})

it('keeps the number of files that stayed private through the answer to a save', async () => {
  answer.mockReturnValue({ values: {}, restart_required: [], private_files: 2 })
  expect((await patchSpaceSettings('news', {}, { makeFilesPublic: true })).private_files).toBe(2)
  answer.mockReturnValue({ slug: 'news', name: 'News', category_count: 0, space_type: 'blog', visibility: 'public', private_files: 2 })
  expect((await updateSpace('news', {}, { makeFilesPublic: true })).private_files).toBe(2)
})
