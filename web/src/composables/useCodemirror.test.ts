import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick, ref } from 'vue'
import { EditorView } from '@codemirror/view'
import { STORAGE_KEYS } from '@/utils/storage-keys'

vi.mock('@/api/client', () => ({ listLibModules: async () => [] }))
vi.mock('./useAdminTheme', () => ({ useAdminTheme: () => ({ seed: ref('#345678') }) }))
vi.mock('./useEditorTheme', () => ({ useEditorTheme: () => ({ editorMode: ref('light') }) }))

const lsp = { enabled: false, projectRootUri: '', space: '', category: '', slug: '' }
const cleanups: (() => void)[] = []

async function createEditor() {
  const { useCodemirror } = await import('./useCodemirror')
  const scope = effectScope()
  const editor = scope.run(() => useCodemirror({
    body: ref('hello'), onDocChanged() {}, onSave: () => true,
  }))!
  const host = document.createElement('div')
  document.body.append(host)
  editor.editorRef.value = host
  cleanups.push(() => { editor.destroy(); scope.stop(); host.remove() })
  return editor
}

function delayedVim() {
  let resolve!: () => void
  let reject!: (error: Error) => void
  const requested = vi.fn()
  const ready = new Promise<void>((yes, no) => { resolve = yes; reject = no })
  vi.doMock('@replit/codemirror-vim', async () => {
    requested()
    await ready
    return { vim: () => EditorView.contentAttributes.of({ 'data-vim-mode': 'enabled' }) }
  })
  return { requested, resolve, reject }
}

async function settleImport() {
  await vi.dynamicImportSettled()
  await nextTick()
}

beforeEach(() => {
  vi.resetModules()
  const storage = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => { storage.set(key, value) },
  })
})
afterEach(() => {
  cleanups.splice(0).forEach(cleanup => cleanup())
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('optional Vim mode', () => {
  it('does not request Vim when the editor opens with it disabled', async () => {
    const requested = vi.fn()
    vi.doMock('@replit/codemirror-vim', () => {
      requested()
      return { vim: () => [] }
    })
    const editor = await createEditor()
    await editor.init(lsp)
    expect(editor.editorView.value?.state.doc.toString()).toBe('hello')
    expect(requested).not.toHaveBeenCalled()
  })

  it('waits for saved Vim mode before completing initialization', async () => {
    const loading = delayedVim()
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor()
    let initialized = false
    const init = editor.init(lsp).then(() => { initialized = true })
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    expect(initialized).toBe(false)
    loading.resolve()
    await init
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBe('enabled')
  })

  it('installs the real modal key bindings before initialization resolves', async () => {
    vi.doUnmock('@replit/codemirror-vim')
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor()
    await editor.init(lsp)
    editor.editorView.value!.contentDOM.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'x', code: 'KeyX', bubbles: true, cancelable: true,
    }))
    expect(editor.editorView.value?.state.doc.toString()).toBe('ello')
    editor.vimMode.value = false
    await nextTick()
    editor.editorView.value!.contentDOM.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'x', code: 'KeyX', bubbles: true, cancelable: true,
    }))
    expect(editor.editorView.value?.state.doc.toString()).toBe('ello')
  })

  it('keeps the latest setting across toggles during loading and reuses the module', async () => {
    const loading = delayedVim()
    const editor = await createEditor()
    await editor.init(lsp)
    editor.vimMode.value = true
    await nextTick()
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    editor.vimMode.value = false
    await nextTick()
    loading.resolve()
    await settleImport()
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBeUndefined()
    editor.vimMode.value = true
    await nextTick()
    await settleImport()
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBe('enabled')
    editor.vimMode.value = false
    await nextTick()
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBeUndefined()
    expect(loading.requested).toHaveBeenCalledOnce()
  })

  it('honors disabling the saved mode while initialization is loading', async () => {
    const loading = delayedVim()
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor()
    const init = editor.init(lsp)
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    editor.vimMode.value = false
    await nextTick()
    loading.resolve()
    await init
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBeUndefined()
  })

  it('enables only the current request after an on/off/on sequence during loading', async () => {
    const loading = delayedVim()
    const editor = await createEditor()
    await editor.init(lsp)
    editor.vimMode.value = true
    await nextTick()
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    editor.vimMode.value = false
    await nextTick()
    editor.vimMode.value = true
    await nextTick()
    loading.resolve()
    await settleImport()
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBe('enabled')
    expect(loading.requested).toHaveBeenCalledOnce()
  })

  it.each([false, true])('does not create or update an editor destroyed while loading (initial=%s)', async (initial) => {
    const loading = delayedVim()
    if (initial) localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor()
    const init = editor.init(lsp)
    if (!initial) {
      await init
      editor.vimMode.value = true
      await nextTick()
    }
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    editor.destroy()
    loading.resolve()
    await init
    await settleImport()
    expect(editor.editorView.value).toBeNull()
    expect(editor.editorRef.value?.querySelector('.cm-editor')).toBeNull()
  })

  it('reports a failed Vim request and leaves the existing editor usable', async () => {
    const loading = delayedVim()
    const error = new Error('Vim chunk unavailable')
    const report = vi.spyOn(console, 'error').mockImplementation(() => {})
    const editor = await createEditor()
    await editor.init(lsp)
    editor.vimMode.value = true
    await nextTick()
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    loading.reject(error)
    await settleImport()
    expect(report).toHaveBeenCalledWith(expect.stringContaining('Vim'), expect.any(Error))
    expect(report.mock.calls[0]?.[1]).toMatchObject({ cause: error })
    editor.setBody('still editable')
    expect(editor.editorView.value?.state.doc.toString()).toBe('still editable')
  })

  it('keeps plain editing usable if saved Vim mode cannot load', async () => {
    const loading = delayedVim()
    const report = vi.spyOn(console, 'error').mockImplementation(() => {})
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor()
    const init = editor.init(lsp)
    const initialized = expect(init).resolves.toBeUndefined()
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    loading.reject(new Error('Vim chunk unavailable'))
    await initialized
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBeUndefined()
    editor.setBody('still editable')
    expect(editor.editorView.value?.state.doc.toString()).toBe('still editable')
    expect(report).toHaveBeenCalledWith(expect.stringContaining('Vim'), expect.any(Error))
  })
})
