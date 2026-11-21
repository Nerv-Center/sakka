/**
 * The syntax worker script: the parser loads on the first open or edit, an instance started under the post file
 * name builds post files and nothing else, and the editor's parser instance refuses post file requests.
 */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { POST_FILE_WORKER } from './types'

const parser = vi.hoisted(() => ({ init: vi.fn() }))
const postFile = vi.hoisted(() => ({ init: vi.fn(), documentFile: vi.fn() }))
vi.mock('sakka-editor-syntax-wasm', () => ({
  default: parser.init,
  WasmEditorSource: class {
    static validateOpen() {}
    project() { return JSON.stringify({ revision: 1 }) }
    apply() { return JSON.stringify({ revision: 2 }) }
    free() {}
  },
}))
vi.mock('sakka-post-file-wasm', () => ({ default: postFile.init, documentFile: postFile.documentFile }))

type Scope = { name: string; onmessage: ((event: { data: unknown }) => Promise<void>) | null; postMessage: ReturnType<typeof vi.fn> }
let scope: Scope
const fileRequest = { id: 4, request: { kind: 'documentFile', draftJson: '{"body":"Text"}' } }
const openRequest = { id: 1, request: { kind: 'open', revision: 1, body: 'Text' } }

/** Evaluates the worker script in a fresh scope; Download names its instances, the editor's parser has no name. */
async function startWorker(name = '') {
  scope = { name, onmessage: null, postMessage: vi.fn() }
  vi.stubGlobal('self', scope)
  await import('./syntax-worker')
}

beforeEach(() => {
  vi.resetModules()
  parser.init.mockReset().mockResolvedValue({ memory: new WebAssembly.Memory({ initial: 1 }) })
  postFile.init.mockReset().mockResolvedValue(undefined)
  postFile.documentFile.mockReset()
})
afterEach(() => { vi.unstubAllGlobals() })

it('loads the parser on the first open, not when the worker starts', async () => {
  await startWorker()
  expect(parser.init).not.toHaveBeenCalled()
  await scope.onmessage!({ data: openRequest })
  expect(parser.init).toHaveBeenCalledTimes(1)
  expect(scope.postMessage).toHaveBeenCalledWith(expect.objectContaining({ id: 1, projection: { revision: 1 } }))
  expect(postFile.init).not.toHaveBeenCalled()
})

it('loads the parser once for requests that arrive while it loads, and answers them in order', async () => {
  await startWorker()
  let loaded!: (value: { memory: WebAssembly.Memory }) => void
  parser.init.mockReturnValue(new Promise(resolve => { loaded = resolve }))
  const open = scope.onmessage!({ data: openRequest })
  const edit = scope.onmessage!({ data: { id: 2, request: { kind: 'edit', baseRevision: 1, revision: 2, edits: [] } } })
  loaded({ memory: new WebAssembly.Memory({ initial: 1 }) })
  await Promise.all([open, edit])
  expect(parser.init).toHaveBeenCalledTimes(1)
  expect(scope.postMessage.mock.calls.map(([reply]) => [reply.id, reply.projection])).toEqual([[1, { revision: 1 }], [2, { revision: 2 }]])
  expect(postFile.init).not.toHaveBeenCalled()
  expect(postFile.documentFile).not.toHaveBeenCalled()
})

it('builds a post file without loading the parser', async () => {
  await startWorker(POST_FILE_WORKER)
  postFile.documentFile.mockReturnValue('---\ntitle = "Notes"\n---\nText')
  await scope.onmessage!({ data: fileRequest })
  expect(postFile.documentFile).toHaveBeenCalledWith('{"body":"Text"}')
  expect(scope.postMessage).toHaveBeenCalledWith({ id: 4, file: '---\ntitle = "Notes"\n---\nText' })
  expect(parser.init).not.toHaveBeenCalled()
})

it('replies with the reason when the draft is refused', async () => {
  await startWorker(POST_FILE_WORKER)
  // The WASM bridge throws a refusal as a string.
  postFile.documentFile.mockImplementation(() => { throw 'Invalid post frontmatter' })
  await scope.onmessage!({ data: fileRequest })
  expect(scope.postMessage).toHaveBeenCalledWith({ id: 4, error: 'Invalid post frontmatter' })
})

it('replies with the failure when the post file module does not load', async () => {
  await startWorker(POST_FILE_WORKER)
  postFile.init.mockRejectedValue(new Error('Compiling the module was refused'))
  await scope.onmessage!({ data: fileRequest })
  expect(scope.postMessage).toHaveBeenCalledWith({ id: 4, error: 'Error: Compiling the module was refused' })
  expect(parser.init).not.toHaveBeenCalled()
})

it('the parser worker refuses a post file request without loading the post file module', async () => {
  await startWorker()
  await scope.onmessage!({ data: fileRequest })
  expect(scope.postMessage).toHaveBeenCalledWith({ id: 4, error: 'A parser worker does not build post files' })
  expect(postFile.init).not.toHaveBeenCalled()
  expect(postFile.documentFile).not.toHaveBeenCalled()
})

it('a post file worker refuses open and edit without loading the parser', async () => {
  await startWorker(POST_FILE_WORKER)
  await scope.onmessage!({ data: openRequest })
  await scope.onmessage!({ data: { id: 2, request: { kind: 'edit', baseRevision: 1, revision: 2, edits: [] } } })
  expect(scope.postMessage.mock.calls).toEqual([[{ id: 1, fatal: true, error: { code: 'unavailable' } }], [{ id: 2, fatal: true, error: { code: 'unavailable' } }]])
  expect(parser.init).not.toHaveBeenCalled()
})
