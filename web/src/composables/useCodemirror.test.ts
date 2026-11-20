import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick, ref, shallowRef } from 'vue'
import { EditorView } from '@codemirror/view'
import { undo, undoDepth } from '@codemirror/commands'
import type { SourceSession, DocumentDraft, EditRejected } from '@/editor/visual/document-types'
import { createSourceSession } from '@/editor/visual/source-session'
import { STORAGE_KEYS } from '@/utils/storage-keys'

vi.mock('@/api/client', () => ({ listLibModules: async () => [] }))
vi.mock('./useAdminTheme', () => ({ useAdminTheme: () => ({ seed: ref('#345678') }) }))
vi.mock('./useEditorTheme', () => ({ useEditorTheme: () => ({ editorMode: ref('light') }) }))

const lsp = { enabled: false, projectRootUri: '', space: '', documentPath: '' }
const cleanups: (() => void)[] = []

// Each test imports useCodemirror again after vi.resetModules(). The first
// import transforms its module graph, which takes seconds on a busy machine;
// do it once while the file is collected, so it does not count against the
// 5 s timeout of the first test.
await import('./useCodemirror')

// Vitest cannot stop a test that timed out: it keeps running, and once its
// import returns it would build an editor on the next test's localStorage
// stub and Vim mock. Vitest aborts the test's signal at the timeout, so the
// helpers stop there instead.
async function createEditor(signal: AbortSignal) {
  const { useCodemirror } = await import('./useCodemirror')
  signal.throwIfAborted()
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
  it('does not request Vim when the editor opens with it disabled', async ({ signal }) => {
    const requested = vi.fn()
    vi.doMock('@replit/codemirror-vim', () => {
      requested()
      return { vim: () => [] }
    })
    const editor = await createEditor(signal)
    await editor.init(lsp)
    expect(editor.editorView.value?.state.doc.toString()).toBe('hello')
    expect(requested).not.toHaveBeenCalled()
  })

  it('waits for saved Vim mode before completing initialization', async ({ signal }) => {
    const loading = delayedVim()
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor(signal)
    let initialized = false
    const init = editor.init(lsp).then(() => { initialized = true })
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    expect(initialized).toBe(false)
    loading.resolve()
    await init
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBe('enabled')
  })

  it('installs the real modal key bindings before initialization resolves', async ({ signal }) => {
    vi.doUnmock('@replit/codemirror-vim')
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor(signal)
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

  it('keeps the latest setting across toggles during loading and reuses the module', async ({ signal }) => {
    const loading = delayedVim()
    const editor = await createEditor(signal)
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

  it('honors disabling the saved mode while initialization is loading', async ({ signal }) => {
    const loading = delayedVim()
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor(signal)
    const init = editor.init(lsp)
    await vi.waitFor(() => expect(loading.requested).toHaveBeenCalledOnce())
    editor.vimMode.value = false
    await nextTick()
    loading.resolve()
    await init
    expect(editor.editorView.value?.contentDOM.dataset.vimMode).toBeUndefined()
  })

  it('enables only the current request after an on/off/on sequence during loading', async ({ signal }) => {
    const loading = delayedVim()
    const editor = await createEditor(signal)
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

  it.for([false, true])('does not create or update an editor destroyed while loading (initial=%s)', async (initial, { signal }) => {
    const loading = delayedVim()
    if (initial) localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor(signal)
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

  it('reports a failed Vim request and leaves the existing editor usable', async ({ signal }) => {
    const loading = delayedVim()
    const error = new Error('Vim chunk unavailable')
    const report = vi.spyOn(console, 'error').mockImplementation(() => {})
    const editor = await createEditor(signal)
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

  it('keeps plain editing usable if saved Vim mode cannot load', async ({ signal }) => {
    const loading = delayedVim()
    const report = vi.spyOn(console, 'error').mockImplementation(() => {})
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
    const editor = await createEditor(signal)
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


function managedDraft(body: string): DocumentDraft {
  return { body, frontmatter: { raw: '[post]\r\nunknown = "keep"', bodySeparator: '\r\n\r\n' },
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
}
async function managedEditor(text: string, signal: AbortSignal) {
  const { useCodemirror } = await import('./useCodemirror')
  signal.throwIfAborted()
  const scope = effectScope(), session = createSourceSession(managedDraft(text))
  const sourceSession = shallowRef<SourceSession | null>(session), body = ref('stale view input')
  const changed = vi.fn(), rejected: EditRejected[] = []
  const editor = scope.run(() => useCodemirror({ body, sourceSession, onDocChanged: changed, onSave: () => true,
    onSourceRejected: error => rejected.push(error) }))!
  const host = document.createElement('div'); document.body.append(host)
  editor.editorRef.value = host
  cleanups.push(() => { editor.destroy(); scope.stop(); host.remove() })
  await editor.init(lsp)
  return { editor, session, sourceSession, body, changed, rejected, view: editor.editorView.value! }
}

describe('optional canonical source session', () => {
  it('initializes from the session and preserves canonical EOL through native source editing and shared undo', async ({ signal }) => {
    const { view, body, session, changed } = await managedEditor('a\r\n😀b\rc', signal)
    expect(view.state.doc.toString()).toBe('a\n😀b\nc')
    expect(body.value).toBe('a\r\n😀b\rc')
    expect(changed).not.toHaveBeenCalled()
    view.dispatch({ changes: { from: 4, to: 5, insert: '中' }, selection: { anchor: 5 } })
    expect(body.value).toBe('a\r\n😀中\rc')
    expect(session.snapshot().revision).toBe(1)
    expect(changed).toHaveBeenCalledTimes(1)
    expect(undoDepth(view.state)).toBe(0)
    session.undo()
    expect(view.state.doc.toString()).toBe('a\n😀b\nc')
    expect(body.value).toBe('a\r\n😀b\rc')
    expect(changed).toHaveBeenCalledTimes(2)
  })

  it('does not replace a managed document through route-loading setBody', async ({ signal }) => {
    const { editor, view, session, changed, rejected } = await managedEditor('a\r\nb', signal)
    editor.setBody('another post')
    expect(session.snapshot()).toEqual({ revision: 0, document: managedDraft('a\r\nb') })
    expect(view.state.doc.toString()).toBe('a\nb')
    expect(rejected).toEqual([{ kind: 'rejected', revision: 0, code: 'unsupported_edit' }])
    editor.setBody('a\r\nb')
    expect(changed).not.toHaveBeenCalled()
    expect(session.undo()).toBeUndefined()
  })

  it('mirrors raw-only external edits but does not dirty on metadata or view-only effects', async ({ signal }) => {
    const { view, session, body, changed, editor } = await managedEditor('a\nb', signal)
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: { from: 1, to: 2 }, expected: '\n', insert: '\r\n' }],
      selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'raw-eol' })
    expect(body.value).toBe('a\r\nb')
    expect(view.state.doc.toString()).toBe('a\nb')
    expect(changed).toHaveBeenCalledTimes(1)
    session.transact({ baseRevision: 1, origin: 'metadata', edits: [], envelope: { metadata: { title: 'Changed' } },
      selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'metadata' })
    editor.wordWrap.value = true; await nextTick()
    expect(changed).toHaveBeenCalledTimes(1)
  })

  it('does not dirty a newly selected document from the old managed view', async ({ signal }) => {
    const { session, sourceSession, body, changed } = await managedEditor('old', signal)
    sourceSession.value = createSourceSession(managedDraft('new'))
    body.value = 'new'
    session.transact({ baseRevision: 0, origin: 'visual', edits: [{ range: { from: 3, to: 3 }, expected: '', insert: '!' }],
      selection: { anchor: 3, head: 3, affinity: 'after' }, historyGroup: 'old' })
    expect(body.value).toBe('new')
    expect(changed).not.toHaveBeenCalled()
  })

  it('commits multi-range replace and a native composition through the same owner', async ({ signal }) => {
    const { session, view, changed, body } = await managedEditor('a\r\nb', signal)
    view.dispatch({ changes: [{ from: 0, to: 1, insert: 'x' }, { from: 2, to: 3, insert: 'y' }], userEvent: 'input.replace.all' })
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: 'x\r\ny' } })
    view.dispatch({ selection: { anchor: 3 } })
    view.contentDOM.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    view.dispatch({ changes: { from: 3, insert: '日本' }, selection: { anchor: 5 }, userEvent: 'input.type.compose' })
    expect(body.value).toBe('x\r\ny')
    expect(changed).toHaveBeenCalledTimes(1)
    view.contentDOM.dispatchEvent(new CompositionEvent('compositionend', { data: '日本', bubbles: true }))
    await new Promise(resolve => setTimeout(resolve, 70))
    expect(body.value).toBe('x\r\ny日本')
    expect(session.snapshot().revision).toBe(2)
    expect(changed).toHaveBeenCalledTimes(2)
  })

  it('preserves actual completion snippet selection inside newly inserted managed source', async ({ signal }) => {
    const { snippet } = await import('@codemirror/autocomplete')
    const { view, session, changed } = await managedEditor('', signal)
    snippet('#link("${url}")[${text}]')(view, { label: 'link' }, 0, 0)
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: '#link("url")[text]' } })
    expect(view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to)).toBe('url')
    expect(changed).toHaveBeenCalledTimes(1)
    expect(session.undo()).toMatchObject({ document: { body: '' } })
  })

  it('retains default route replacement and independent history without a session', async ({ signal }) => {
    const editor = await createEditor(signal); await editor.init(lsp)
    editor.setBody('notes route')
    const view = editor.editorView.value!
    expect(undoDepth(view.state)).toBeGreaterThan(0)
    expect(undo(view)).toBe(true)
    expect(view.state.doc.toString()).toBe('hello')
  })
})


function press(view: EditorView, key: string, options: KeyboardEventInit = {}, keyCode = 0) {
  const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...options })
  if (keyCode) Object.defineProperty(event, 'keyCode', { value: keyCode })
  view.contentDOM.dispatchEvent(event)
}
function ex(view: EditorView, command: string) {
  press(view, ':', { code: 'Semicolon', shiftKey: true }, 186)
  const input = view.dom.querySelector<HTMLInputElement>('.cm-vim-panel input')
  expect(input).not.toBeNull()
  input!.value = command
  const event = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true })
  Object.defineProperty(event, 'keyCode', { value: 13 })
  input!.dispatchEvent(event)
}
function title(session: SourceSession, value: string) {
  return session.transact({ baseRevision: session.snapshot().revision, origin: 'metadata', edits: [],
    envelope: { metadata: { title: value } }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'metadata' })
}

describe('real Vim with an optional source session', () => {
  beforeEach(() => {
    vi.doUnmock('@replit/codemirror-vim')
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '1')
  })

  it('routes normal u and Ctrl+r through metadata and source in one shared history', async ({ signal }) => {
    const { session, view } = await managedEditor('hello', signal)
    press(view, 'x', { code: 'KeyX' })
    expect(session.snapshot().document.body).toBe('ello')
    title(session, 'Changed')
    press(view, 'u', { code: 'KeyU' })
    expect(session.snapshot().document.metadata.title).toBe('Title')
    expect(session.snapshot().document.body).toBe('ello')
    press(view, 'u', { code: 'KeyU' })
    expect(session.snapshot().document.body).toBe('hello')
    press(view, 'r', { code: 'KeyR', ctrlKey: true }, 82)
    expect(session.snapshot().document.body).toBe('ello')
    press(view, 'r', { code: 'KeyR', ctrlKey: true }, 82)
    expect(session.snapshot().document.metadata.title).toBe('Changed')
    expect(undoDepth(view.state)).toBe(0)
  })

  it('uses the actual Vim ex prompt for shared undo/redo and closes the command prompt', async ({ signal }) => {
    const { session, view } = await managedEditor('hello', signal)
    title(session, 'Changed')
    ex(view, 'undo')
    expect(session.snapshot().document.metadata.title).toBe('Title')
    expect(view.dom.querySelector('.cm-vim-panel input')).toBeNull()
    ex(view, 'redo')
    expect(session.snapshot().document.metadata.title).toBe('Changed')
    expect(view.dom.querySelector('.cm-vim-panel input')).toBeNull()
    press(view, 'x', { code: 'KeyX' })
    expect(session.snapshot().document.body).toBe('ello')
  })

  it('honors counted normal undo without leaving a pending Vim count', async ({ signal }) => {
    const { session, view } = await managedEditor('hello', signal)
    title(session, 'one'); title(session, 'two')
    press(view, '2', { code: 'Digit2' }, 50)
    press(view, 'u', { code: 'KeyU' })
    expect(session.snapshot().document.metadata.title).toBe('Title')
    press(view, 'x', { code: 'KeyX' })
    expect(session.snapshot().document.body).toBe('ello')
  })

  it('does not intercept Vim history in a separate unmanaged notes editor', async ({ signal }) => {
    const managed = await managedEditor('managed', signal)
    const notes = await createEditor(signal); await notes.init(lsp)
    const view = notes.editorView.value!
    press(view, 'x', { code: 'KeyX' }); press(view, 'u', { code: 'KeyU' })
    expect(view.state.doc.toString()).toBe('hello')
    title(managed.session, 'Changed')
    press(managed.view, 'u', { code: 'KeyU' })
    expect(managed.session.snapshot().document.metadata.title).toBe('Title')
    expect(view.state.doc.toString()).toBe('hello')
  })

  it('keeps actual Vim operator prefixes and unmanaged ex undo unchanged', async ({ signal }) => {
    const { session, view } = await managedEditor('HELLO', signal)
    press(view, 'g', { code: 'KeyG' }); press(view, 'u', { code: 'KeyU' }); press(view, 'u', { code: 'KeyU' })
    expect(session.snapshot().document.body).toBe('hello')
    press(view, 'u', { code: 'KeyU' })
    expect(session.snapshot().document.body).toBe('HELLO')
    const notes = await createEditor(signal); await notes.init(lsp)
    press(notes.editorView.value!, 'x', { code: 'KeyX' })
    ex(notes.editorView.value!, 'undo')
    expect(notes.editorView.value?.state.doc.toString()).toBe('hello')
  })

  it('installs and removes local Vim history routing on managed mode toggles', async ({ signal }) => {
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, '0')
    const { editor, session, view } = await managedEditor('hello', signal)
    title(session, 'Changed')
    editor.vimMode.value = true
    await nextTick(); await settleImport()
    press(view, 'u', { code: 'KeyU' })
    expect(session.snapshot().document.metadata.title).toBe('Title')
    editor.vimMode.value = false; await nextTick()
    title(session, 'Later')
    press(view, 'u', { code: 'KeyU' })
    expect(session.snapshot().document.metadata.title).toBe('Later')
  })

})

describe('Typst language server', () => {
  async function mockLanguageServer() {
    const extension = vi.fn(async () => [])
    vi.doMock('@/editor/lspClient', async importOriginal => ({ ...await importOriginal<typeof import('@/editor/lspClient')>(), typstLspExtension: extension }))
    return extension
  }
  it('connects for the document path it is given', async ({ signal }) => {
    const extension = await mockLanguageServer()
    const editor = await createEditor(signal)
    await editor.init({ enabled: true, projectRootUri: 'file:///D:/site', space: 'alpha', documentPath: 'content/alpha/blog/my-post.typ' })
    expect(extension).toHaveBeenCalledExactlyOnceWith('file:///D:/site', 'alpha', 'content/alpha/blog/my-post.typ')
  })
  it('does not connect without a document path', async ({ signal }) => {
    const extension = await mockLanguageServer()
    const editor = await createEditor(signal)
    await editor.init({ enabled: true, projectRootUri: 'file:///D:/site', space: 'alpha', documentPath: '' })
    expect(extension).not.toHaveBeenCalled()
  })
})
