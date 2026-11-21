/**
 * The complete post file for a draft, built by the same Rust code the server stores drafts with.
 *
 * The admin page's CSP lets only the syntax worker script compile WASM, so each call starts its own instance of
 * that script for one request, under the post file worker name. That instance loads the post file module, never the
 * parser, and is terminated after it answers.
 */
import type { DocumentDraft } from './document-types'
import { POST_FILE_WORKER, type DocumentFileMessage, type DocumentFileReply } from './types'
// The built worker's URL, so a script that does not load can be named in the error.
import workerUrl from './syntax-worker.ts?worker&url'

/** How long to wait for the post file; a stalled fetch of the module would otherwise save nothing. */
const TIMEOUT_SECONDS = 15

function startWorker(): Worker {
  return new Worker(workerUrl, { type: 'module', name: POST_FILE_WORKER })
}

/** Resolves with the post file, or rejects with why it could not be built. */
export function documentFile(draft: DocumentDraft, start: () => Worker = startWorker): Promise<string> {
  const worker = start()
  let timer: ReturnType<typeof setTimeout> | undefined
  return new Promise<string>((resolve, reject) => {
    timer = setTimeout(() => reject(new Error(`No answer from the post file worker within ${TIMEOUT_SECONDS} seconds`)), TIMEOUT_SECONDS * 1000)
    worker.onmessage = ({ data }: MessageEvent<DocumentFileReply>) => {
      if ('file' in data) resolve(data.file)
      else reject(new Error(data.error))
    }
    // A script that does not load fires a plain Event, which has no message.
    worker.onerror = event => reject(new Error(event.message || `The post file worker did not start: ${event.type} event for ${workerUrl}`))
    const message: DocumentFileMessage = { id: 1, request: { kind: 'documentFile', draftJson: JSON.stringify(draft) } }
    worker.postMessage(message)
  }).finally(() => {
    clearTimeout(timer)
    worker.terminate()
  })
}
