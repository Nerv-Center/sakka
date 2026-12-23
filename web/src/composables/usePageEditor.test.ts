import { afterEach, describe, expect, it, vi } from 'vitest'
import { usePageEditor } from './usePageEditor'
import type { PageDraft, PageEditorState } from '@/api/page-editor'

const draft = (): PageDraft => ({ title: 'Release', in_nav: false, nav_order: 0, document: {
  version: 2, theme: null, space: null, css: '', css_enabled: true, script: null,
  script_enabled: true, sections: [{ id: 'hero-1', name: 'Hero', style: '', reveal: 'none' as const, band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, layers: [], buttons: [], type: 'hero', title: 'First', subtitle: '', cta_text: '', cta_url: '', hero_image: '', hero_style: 'split',
    background_video: '', video_poster: '', video_autoplay: false, video_loop: false, css: '& { color: red; }', css_enabled: true, script: null, script_enabled: true }],
} })
const state = (value = draft(), revision = 1): PageEditorState => ({ slug: 'release', draft: value, revision, published_revision: null, publication: null })
const ports = () => ({ get: vi.fn().mockResolvedValue(state()), save: vi.fn(), publish: vi.fn(), preview: vi.fn(), publication: vi.fn() })
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(r => { resolve = r }); return { promise, resolve } }

describe('sections page editor state', () => {
  it('upgrades only an authored portable link and removes unused text references', async () => {
    const api = ports()
    const editor = usePageEditor('release', api); await editor.load()
    expect(editor.draft.value!.document.version).toBe(2)
    editor.updateSection('hero-1', { title: 'Updated title' })
    expect(editor.draft.value!.document.version).toBe(2)
    editor.updateSection('hero-1', { cta_url: '', cta_target: { kind: 'portal', scope: { kind: 'this_space' } } })
    expect(editor.draft.value!.document.version).toBe(3)
    editor.updateSection('hero-1', { type: 'text', body: '<p>No links</p>', links: { removed: { target: { kind: 'portal', scope: { kind: 'this_space' } } } } })
    expect(editor.draft.value!.document.sections[0]!.links).toEqual({})
    editor.dispose()
  })
  it('edits, reorders, removes and restores group children without leaving their parent', async () => {
    const value = draft()
    const hero = value.document.sections[0]!
    value.document.sections = JSON.parse(JSON.stringify([{ ...hero, type: 'group', id: 'frame', name: 'Frame', sections: [hero, { ...hero, id: 'second' }] }]))
    const api = ports(); api.get.mockResolvedValue(state(value))
    const editor = usePageEditor('release', api); await editor.load()
    editor.select('hero-1'); editor.updateSection('hero-1', { title: 'Edited child' }); editor.move(1)
    expect(editor.entries.value.map(e => e.section.id)).toEqual(['frame', 'second', 'hero-1'])
    editor.remove(); expect(editor.entries.value.map(e => e.section.id)).toEqual(['frame', 'second'])
    editor.undoRemove(); expect(editor.selected.value).toMatchObject({ id: 'hero-1', title: 'Edited child' })
    editor.select('frame'); editor.duplicate()
    expect(editor.entries.value).toHaveLength(6)
    expect(new Set(editor.entries.value.map(e => e.section.id)).size).toBe(6)
    editor.dispose()
  })
  it('a later load wins when an earlier request arrives last', async () => {
    const api = ports(); const first = deferred<PageEditorState>(); const second = deferred<PageEditorState>()
    api.get.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    const editor = usePageEditor('release', api)
    const earlier = editor.load(); const latest = editor.load()
    second.resolve(state({ ...draft(), title: 'Current' }, 2)); await latest
    first.resolve(state({ ...draft(), title: 'Stale' }, 1)); await earlier
    expect(editor.draft.value!.title).toBe('Current')
    expect(editor.revision.value).toBe(2)
  })
  it('duplicates an independent target and restores the exact removed section', async () => {
    const editor = usePageEditor('release', ports())
    await editor.load()
    editor.select('hero-1')
    editor.duplicate()
    const sections = editor.draft.value!.document.sections
    expect(sections[1]!.id).not.toBe('hero-1')
    editor.updateSection(sections[1]!.id, { title: 'Second' })
    expect(sections[0]!.title).toBe('First')
    const duplicate = JSON.parse(JSON.stringify(sections[1]!))
    editor.remove()
    editor.updateSection('hero-1', { title: 'Changed' })
    editor.undoRemove()
    expect(editor.draft.value!.document.sections[1]).toEqual(duplicate)
    expect(editor.draft.value!.document.sections[0]!.title).toBe('Changed')
  })

  it('retains edits and revision when saving fails', async () => {
    const api = ports(); api.save.mockRejectedValue(new Error('Conflict'))
    const editor = usePageEditor('release', api); await editor.load()
    editor.draft.value!.title = 'Edited'
    await editor.saveDraft()
    expect(editor.draft.value!.title).toBe('Edited')
    expect(editor.revision.value).toBe(1)
    expect(editor.dirty.value).toBe(true)
    expect(editor.error.value).toBe('Conflict')
    expect(api.publish).not.toHaveBeenCalled()
  })

  it('save draft never publishes and a delayed save cannot discard newer edits', async () => {
    const api = ports(); const pending = deferred<PageEditorState>(); api.save.mockReturnValue(pending.promise)
    const editor = usePageEditor('release', api); await editor.load()
    editor.draft.value!.title = 'Submitted'
    const saving = editor.saveDraft()
    editor.draft.value!.title = 'Newer'
    pending.resolve(state({ ...draft(), title: 'Submitted' }, 2)); await saving
    expect(editor.draft.value!.title).toBe('Newer')
    expect(editor.revision.value).toBe(2)
    expect(editor.dirty.value).toBe(true)
    expect(api.publish).not.toHaveBeenCalled()
  })

  it('publish saves then builds the saved revision', async () => {
    const api = ports(); api.save.mockResolvedValue(state(draft(), 2)); api.publish.mockResolvedValue({ id: 'job', revision: 2, status: 'succeeded', details: null })
    const editor = usePageEditor('release', api); await editor.load(); await editor.publish()
    expect(api.save).toHaveBeenCalledWith('release', draft(), 1)
    expect(api.publish).toHaveBeenCalledWith('release', 2, expect.any(String))
    expect(editor.publishedRevision.value).toBe(2)
  })

  it('failed publication keeps the saved draft and previous published revision', async () => {
    const api = ports()
    api.get.mockResolvedValue({ ...state(), published_revision: 1 })
    api.save.mockResolvedValue({ ...state({ ...draft(), title: 'New draft' }, 2), published_revision: 1 })
    api.publish.mockResolvedValue({ id: 'job', revision: 2, status: 'failed', details: 'Build failed' })
    const editor = usePageEditor('release', api); await editor.load()
    editor.draft.value!.title = 'New draft'
    await editor.publish()
    expect(editor.draft.value!.title).toBe('New draft')
    expect(editor.revision.value).toBe(2)
    expect(editor.publishedRevision.value).toBe(1)
    expect(editor.publicationFailed.value).toBe(true)
    expect(editor.publication.value?.details).toBe('Build failed')
    expect(editor.busy.value).toBe(null)
  })

  it('rejects stale preview replies and explicitly opts into interaction scripts', async () => {
    const api = ports(); const first = deferred<{ token: string }>(); const second = deferred<{ token: string }>()
    api.preview.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    const editor = usePageEditor('release', api); await editor.load()
    const old = editor.refreshPreview(); const latest = editor.refreshPreview(true)
    first.resolve({ token: 'stale' }); await old
    expect(editor.previewUrl.value).toBe('')
    expect(editor.previewLoading.value).toBe(true)
    second.resolve({ token: 'current' }); await latest
    expect(editor.previewUrl.value).toBe('/api/preview/html/current')
    expect(editor.testingScripts.value).toBe(true)
    expect(api.preview.mock.calls[0]![2]).toBe(false)
    expect(api.preview.mock.calls[1]![2]).toBe(true)
    editor.draft.value!.title = 'Updated'
    expect(editor.testingScripts.value).toBe(false)
    expect(editor.previewUrl.value).toBe('')
    expect(editor.previewLoading.value).toBe(true)
  })

  it('keeps one preview in flight and then sends only the newest draft', async () => {
    const api = ports(); const first = deferred<{ token: string }>(); const second = deferred<{ token: string }>()
    api.preview.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    const editor = usePageEditor('release', api); await editor.load()
    const old = editor.refreshPreview()
    editor.draft.value!.title = 'Second'; void editor.refreshPreview(true)
    editor.draft.value!.title = 'Third'; const latest = editor.refreshPreview()
    editor.draft.value!.title = 'Fourth'
    expect(api.preview).toHaveBeenCalledTimes(1)
    first.resolve({ token: 'stale' }); await old
    expect(api.preview).toHaveBeenCalledTimes(2)
    expect(api.preview.mock.calls[1]![1].title).toBe('Fourth')
    expect(api.preview.mock.calls[1]![2]).toBe(false)
    second.resolve({ token: 'current' }); await latest
    expect(editor.previewUrl.value).toBe('/api/preview/html/current')
    expect(editor.previewLoading.value).toBe(false)
    editor.dispose()
  })

  it('sends no waiting preview after disposal', async () => {
    const api = ports(); const first = deferred<{ token: string }>()
    api.preview.mockReturnValue(first.promise)
    const editor = usePageEditor('release', api); await editor.load()
    const old = editor.refreshPreview(); const waiting = editor.refreshPreview()
    editor.dispose()
    first.resolve({ token: 'late' }); await Promise.all([old, waiting])
    expect(api.preview).toHaveBeenCalledTimes(1)
    expect(editor.previewUrl.value).toBe('')
  })
})


it('edits, duplicates and restores nested sections without duplicate ids', async () => {
  const value = draft()
  const child = value.document.sections[0]!
  value.document.sections = [{ id: 'tabs', name: 'Tabs', type: 'tabs', title: '', style: '', reveal: 'none', band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, css: '', css_enabled: false, script: null, script_enabled: false,
    tabs: [{ id: 'story', label: 'Story', sections: [child] }] }]
  const api = ports(); api.get.mockResolvedValue(state(value))
  const editor = usePageEditor('release', api)
  await editor.load()
  editor.select(child.id)
  expect(editor.selected.value?.id).toBe(child.id)
  editor.updateSection(child.id, { title: 'Updated' })
  expect(editor.selected.value).toMatchObject({ title: 'Updated' })
  editor.remove()
  expect(editor.selected.value?.id).toBe('tabs')
  editor.undoRemove()
  expect(editor.selected.value?.id).toBe(child.id)
  editor.select('tabs')
  editor.duplicate()
  const copied = editor.selected.value!
  expect(copied.id).not.toBe('tabs')
  if (copied.type !== 'tabs') throw new Error('Expected tabs')
  expect(copied.tabs[0]!.sections[0]!.id).not.toBe(child.id)
  editor.dispose()
})

afterEach(() => { vi.useRealTimers() })

it('keeps publishing through lost polling and preserves edits on success', async () => {
  vi.useFakeTimers()
  const api = ports()
  api.save.mockResolvedValue(state(draft(), 2))
  api.publish.mockResolvedValue({ id: 'job', revision: 2, status: 'queued', details: null })
  api.publication.mockRejectedValueOnce(new TypeError('Network unavailable'))
    .mockResolvedValueOnce({ id: 'job', revision: 2, status: 'succeeded', details: null })
  const editor = usePageEditor('release', api)
  await editor.load(); await editor.publish()
  expect(editor.busy.value).toBe('publish')
  expect(editor.publishedRevision.value).toBe(null)
  editor.draft.value!.title = 'Newer edit'
  await vi.advanceTimersByTimeAsync(1000)
  expect(editor.publicationUnknown.value).toBe(true)
  expect(editor.publicationFailed.value).toBe(false)
  await vi.advanceTimersByTimeAsync(5000)
  expect(editor.busy.value).toBe(null)
  expect(editor.publishedRevision.value).toBe(2)
  expect(editor.draft.value!.title).toBe('Newer edit')
  expect(editor.dirty.value).toBe(true)
  editor.dispose()
})

it('reconnects to durable publication on load and stops polling after disposal', async () => {
  vi.useFakeTimers()
  const api = ports()
  api.get.mockResolvedValue({ ...state(), publication: { id: 'job', revision: 1, status: 'building', details: null } })
  api.publication.mockResolvedValue({ id: 'job', revision: 1, status: 'building', details: null })
  const editor = usePageEditor('release', api)
  await editor.load()
  expect(editor.busy.value).toBe('publish')
  await vi.advanceTimersByTimeAsync(1000)
  expect(api.publication).toHaveBeenCalledTimes(1)
  editor.dispose()
  await vi.advanceTimersByTimeAsync(10000)
  expect(api.publication).toHaveBeenCalledTimes(1)
  expect(api.publish).not.toHaveBeenCalled()
})

it('recovers a lost acceptance without a second publish request', async () => {
  vi.useFakeTimers()
  const api = ports()
  api.save.mockResolvedValue(state(draft(), 2))
  api.publish.mockRejectedValue(new TypeError('Disconnected'))
  const editor = usePageEditor('release', api)
  await editor.load()
  api.get.mockResolvedValue({ ...state(draft(), 2), publication: { id: 'accepted', revision: 2, status: 'building', details: null } })
  await editor.publish()
  expect(editor.publication.value?.id).toBe('accepted')
  expect(editor.busy.value).toBe('publish')
  expect(api.publish).toHaveBeenCalledTimes(1)
  editor.dispose()
})

it('an explicit retry after unknown acceptance reuses its request and saved snapshot', async () => {
  const api = ports()
  api.save.mockResolvedValue(state(draft(), 2))
  api.publish.mockRejectedValueOnce(new TypeError('Disconnected'))
    .mockResolvedValueOnce({ id: 'accepted', revision: 2, status: 'succeeded', details: null })
  const editor = usePageEditor('release', api)
  await editor.load(); await editor.publish()
  const submitted = api.publish.mock.calls[0]
  expect(editor.publicationUnknown.value).toBe(true)
  editor.draft.value!.title = 'Later edits'
  await editor.publish()
  expect(api.publish.mock.calls[1]).toEqual(submitted)
  expect(api.save).toHaveBeenCalledTimes(1)
  expect(editor.draft.value!.title).toBe('Later edits')
  expect(editor.dirty.value).toBe(true)
  editor.dispose()
})
