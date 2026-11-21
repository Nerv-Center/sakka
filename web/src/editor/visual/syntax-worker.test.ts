/** The syntax worker script: the parser loads on the first open or edit, and a post file request never loads it. */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

const parser = vi.hoisted(() => ({ init: vi.fn() }))
const postFile = vi.hoisted(() => ({ init: vi.fn(), documentFile: vi.fn() }))
vi.mock('sakka-editor-syntax-wasm', () => ({
  default: parser.init,
  WasmEditorSource: class {
    static validateOpen() {}
    project() { return JSON.stringify({ revision: 1 }) }
    free() {}
  },
}))
vi.mock('sakka-post-file-wasm', () => ({ default: postFile.init, documentFile: postFile.documentFile }))

type Scope = { onmessage: ((event: { data: unknown }) => Promise<void>) | null; postMessage: ReturnType<typeof vi.fn> }
let scope: Scope
const fileRequest = { id: 4, request: { kind: 'documentFile', draftJson: '{"body":"Text"}' } }

beforeEach(async () => {
  vi.resetModules()
  parser.init.mockReset().mockResolvedValue({ memory: new WebAssembly.Memory({ initial: 1 }) })
  postFile.init.mockReset().mockResolvedValue(undefined)
  postFile.documentFile.mockReset()
  scope = { onmessage: null, postMessage: vi.fn() }
  vi.stubGlobal('self', scope)
  await import('./syntax-worker')
})
afterEach(() => { vi.unstubAllGlobals() })

it('loads the parser on the first open, not when the worker starts', async () => {
  expect(parser.init).not.toHaveBeenCalled()
  await scope.onmessage!({ data: { id: 1, request: { kind: 'open', revision: 1, body: 'Text' } } })
  expect(parser.init).toHaveBeenCalledTimes(1)
  expect(scope.postMessage).toHaveBeenCalledWith(expect.objectContaining({ id: 1, projection: { revision: 1 } }))
})

it('builds a post file without loading the parser', async () => {
  postFile.documentFile.mockReturnValue('---\ntitle = "Notes"\n---\nText')
  await scope.onmessage!({ data: fileRequest })
  expect(postFile.documentFile).toHaveBeenCalledWith('{"body":"Text"}')
  expect(scope.postMessage).toHaveBeenCalledWith({ id: 4, file: '---\ntitle = "Notes"\n---\nText' })
  expect(parser.init).not.toHaveBeenCalled()
})

it('replies with the reason when the draft is refused', async () => {
  // The WASM bridge throws a refusal as a string.
  postFile.documentFile.mockImplementation(() => { throw 'Invalid post frontmatter' })
  await scope.onmessage!({ data: fileRequest })
  expect(scope.postMessage).toHaveBeenCalledWith({ id: 4, error: 'Invalid post frontmatter' })
})

it('replies with the failure when the post file module does not load', async () => {
  postFile.init.mockRejectedValue(new Error('Compiling the module was refused'))
  await scope.onmessage!({ data: fileRequest })
  expect(scope.postMessage).toHaveBeenCalledWith({ id: 4, error: 'Error: Compiling the module was refused' })
  expect(parser.init).not.toHaveBeenCalled()
})
