import { afterEach, expect, it, vi } from 'vitest'
import { useDraftPublication } from './useDraftPublication'

const draft = { version: 1, menus: { header: [] } }
const state = { draft, revision: 4, published_revision: 3, publication: null }
const ports = () => ({ get: vi.fn().mockResolvedValue(state), save: vi.fn(), publish: vi.fn(), publication: vi.fn() })
afterEach(() => vi.useRealTimers())

it('publishes only the saved revision and never silently saves edits', async () => {
  const api = ports()
  api.publish.mockResolvedValue({ id: 'accepted', revision: 4, status: 'succeeded', details: null })
  const editor = useDraftPublication('news', api)
  await editor.load()
  editor.draft.value!.version = 2
  await editor.publish()
  expect(api.save).not.toHaveBeenCalled()
  expect(api.publish).not.toHaveBeenCalled()
  expect(editor.error.value).toBe('Save the draft before publishing.')
  editor.draft.value!.version = 1
  await editor.publish()
  expect(api.publish).toHaveBeenCalledWith('news', 4, expect.any(String))
  expect(editor.publishedRevision.value).toBe(4)
  editor.dispose()
})

it('keeps navigation edits made after acceptance and stops polling on disposal', async () => {
  vi.useFakeTimers()
  const api = ports()
  api.publish.mockResolvedValue({ id: 'accepted', revision: 4, status: 'queued', details: null })
  api.publication.mockResolvedValue({ id: 'accepted', revision: 4, status: 'succeeded', details: null })
  const editor = useDraftPublication('news', api)
  await editor.load(); await editor.publish()
  editor.draft.value!.version = 2
  await vi.advanceTimersByTimeAsync(1000)
  expect(editor.dirty.value).toBe(true)
  expect(editor.draft.value!.version).toBe(2)
  expect(editor.publishedRevision.value).toBe(4)
  editor.dispose()
  await vi.advanceTimersByTimeAsync(5000)
  expect(api.publication).toHaveBeenCalledTimes(1)
})

it('refreshes a published path without replacing newer local edits', async () => {
  vi.useFakeTimers()
  const api = ports()
  api.get.mockResolvedValueOnce({ ...state, public_url: '/old/' }).mockResolvedValue({ ...state, published_revision: 4, public_url: '/new/' })
  api.publish.mockResolvedValue({ id: 'accepted', revision: 4, status: 'queued' })
  api.publication.mockResolvedValue({ id: 'accepted', revision: 4, status: 'succeeded' })
  const editor = useDraftPublication('page', api)
  await editor.load(); await editor.publish()
  editor.draft.value!.version = 2
  await vi.advanceTimersByTimeAsync(1000)
  expect(editor.publicUrl.value).toBe('/new/')
  expect(editor.draft.value!.version).toBe(2)
  expect(editor.dirty.value).toBe(true)
  editor.dispose()
})
