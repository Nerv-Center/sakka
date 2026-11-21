import init, { WasmEditorSource } from 'sakka-editor-syntax-wasm'
import { POST_FILE_WORKER, type DocumentFileMessage, type DocumentFileReply, type SyntaxFailureCode, type SyntaxWorkerMessage,
  type SyntaxWorkerReply } from './types'

type WorkerScope = {
  name: string
  onmessage: ((event: MessageEvent<SyntaxWorkerMessage | DocumentFileMessage>) => void) | null
  postMessage(message: SyntaxWorkerReply | DocumentFileReply): void
}
const scope = self as unknown as WorkerScope
// Download starts its instances under this name and the editor's parser instance has none, so each instance
// answers only its own kind of request and loads only its own module.
const buildsPostFiles = scope.name === POST_FILE_WORKER
// Loaded by the first open or edit, so an instance started to build a post file never loads the parser.
let runtime: Promise<{ memory: WebAssembly.Memory } | undefined> | undefined
const codes = new Set<SyntaxFailureCode>(['limit', 'invalid_request', 'invalid_boundary', 'invalid_edits',
  'source_mismatch', 'stale_revision', 'invalid_revision'])
let source: WasmEditorSource | undefined
let memory: WebAssembly.Memory | undefined
let stopped = false

/**
 * The post file for a draft. The page's CSP lets only this script compile WASM, so the post file module is
 * loaded here, in an instance started for one request, and not in the parser's instance.
 */
async function documentFile(id: number, draftJson: string): Promise<DocumentFileReply> {
  try {
    const postFile = await import('sakka-post-file-wasm')
    await postFile.default()
    return { id, file: postFile.documentFile(draftJson) }
  } catch (error) {
    // A refused draft is thrown as its reason; a module that does not load throws an Error.
    return { id, error: String(error) }
  }
}

scope.onmessage = async ({ data }) => {
  if (data.request.kind === 'documentFile') {
    scope.postMessage(buildsPostFiles ? await documentFile(data.id, data.request.draftJson)
      : { id: data.id, error: 'A parser worker does not build post files' })
    return
  }
  if (buildsPostFiles) {
    scope.postMessage({ id: data.id, fatal: true, error: { code: 'unavailable' } })
    return
  }
  const started = performance.now()
  let parsedBytes: number | undefined
  if (stopped) {
    scope.postMessage({ id: data.id, fatal: true, error: { code: 'unavailable' } })
    return
  }
  try {
    runtime ??= init().catch(() => undefined)
    const wasm = await runtime
    if (!wasm || stopped) throw new Error('Parser unavailable')
    memory = wasm.memory
    const json = JSON.stringify(data.request)
    let result: string
    if (data.request.kind === 'open') {
      WasmEditorSource.validateOpen(json)
      source?.free()
      source = undefined
      // Source is owned by the caller; no two derived CSTs need coexist here.
      source = new WasmEditorSource(json)
      parsedBytes = memory.buffer.byteLength
      result = source.project()
    } else {
      if (!source) throw JSON.stringify({ code: 'stale_revision' })
      result = source.apply(json)
    }
    scope.postMessage({ id: data.id, projection: JSON.parse(result),
      metrics: { elapsedMs: performance.now() - started, wasmBytes: memory.buffer.byteLength, parsedBytes } })
  } catch (error) {
    let code: SyntaxFailureCode = 'unavailable'
    let fatal = true
    if (typeof error === 'string') {
      try {
        const candidate: unknown = JSON.parse(error).code
        if (codes.has(candidate as SyntaxFailureCode)) { code = candidate as SyntaxFailureCode; fatal = false }
      } catch { /* Unexpected bridge failures are terminal; never expose payloads. */ }
    }
    if (fatal) stopped = true
    // Keep the trapped state untouched until client retirement terminates this
    // realm. Neither an explicit free nor a finalizer may re-enter the module.
    scope.postMessage({ id: data.id, error: { code }, fatal,
      metrics: { elapsedMs: performance.now() - started, wasmBytes: memory?.buffer.byteLength ?? 0, parsedBytes } })
  }
}
