import { describe, expect, it, vi } from 'vitest'
import { usePageEditor } from './usePageEditor'
import type { PageDraft, PageEditorState } from '@/api/page-editor'

const draft = (): PageDraft => ({ title: 'Release', in_nav: false, nav_order: 0, document: {
  version: 1, theme: null, space: null, css: '', css_enabled: true, script: null,
  script_enabled: true, sections: [{ id: 'hero-1', name: 'Hero', type: 'hero', title: 'First', subtitle: '', cta_text: '', cta_url: '', hero_image: '', hero_style: 'split',
    css: '& { color: red; }', css_enabled: true, script: null, script_enabled: true }],
} })
const state = (value = draft(), revision = 1): PageEditorState => ({ slug: 'release', draft: value, revision, published_revision: null })
const ports = () => ({ get: vi.fn().mockResolvedValue(state()), save: vi.fn(), publish: vi.fn(), preview: vi.fn() })
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(r => { resolve = r }); return { promise, resolve } }

describe('sections page editor state', () => {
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
    const api = ports(); api.save.mockResolvedValue(state(draft(), 2)); api.publish.mockResolvedValue({ ...state(draft(), 2), published_revision: 2 })
    const editor = usePageEditor('release', api); await editor.load(); await editor.publish()
    expect(api.save).toHaveBeenCalledWith('release', draft(), 1)
    expect(api.publish).toHaveBeenCalledWith('release', 2)
    expect(editor.publishedRevision.value).toBe(2)
  })

  it('failed publication keeps the saved draft and previous published revision', async () => {
    const api = ports()
    api.get.mockResolvedValue({ ...state(), published_revision: 1 })
    api.save.mockResolvedValue({ ...state({ ...draft(), title: 'New draft' }, 2), published_revision: 1 })
    api.publish.mockRejectedValue(new Error('Build failed'))
    const editor = usePageEditor('release', api); await editor.load()
    editor.draft.value!.title = 'New draft'
    await editor.publish()
    expect(editor.draft.value!.title).toBe('New draft')
    expect(editor.revision.value).toBe(2)
    expect(editor.publishedRevision.value).toBe(1)
    expect(editor.error.value).toBe('Build failed')
    expect(editor.busy.value).toBe(null)
  })

  it('rejects stale preview replies and explicitly opts into interaction scripts', async () => {
    const api = ports(); const first = deferred<{ token: string }>(); const second = deferred<{ token: string }>()
    api.preview.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    const editor = usePageEditor('release', api); await editor.load()
    const old = editor.refreshPreview(); const latest = editor.refreshPreview(true)
    second.resolve({ token: 'current' }); await latest
    first.resolve({ token: 'stale' }); await old
    expect(editor.previewUrl.value).toBe('/api/preview/html/current')
    expect(editor.testingScripts.value).toBe(true)
    expect(api.preview.mock.calls[0]![2]).toBe(false)
    expect(api.preview.mock.calls[1]![2]).toBe(true)
    editor.draft.value!.title = 'Updated'
    expect(editor.testingScripts.value).toBe(false)
    expect(editor.previewUrl.value).toBe('')
    expect(editor.previewLoading.value).toBe(true)
  })
})
