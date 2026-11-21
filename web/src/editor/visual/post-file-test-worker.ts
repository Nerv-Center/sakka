/** Node-only: a Worker stand-in for tests of code that asks a syntax worker for a post file. */
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { documentFile, initSync } from 'sakka-post-file-wasm'
import type { DocumentFileMessage, DocumentFileReply } from './types'

let ready = false

/** Answers a post file request as syntax-worker.ts does, with the module `just editor-syntax` built. */
export class PostFileTestWorker {
  onmessage: ((event: MessageEvent<DocumentFileReply>) => void) | null = null
  onerror: ((event: ErrorEvent) => void) | null = null

  postMessage({ id, request }: DocumentFileMessage): void {
    if (!ready) {
      initSync({ module: readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), '../../../../target/post-file/sakka_post_file_bg.wasm')) })
      ready = true
    }
    let reply: DocumentFileReply
    try { reply = { id, file: documentFile(request.draftJson) } } catch (error) { reply = { id, error: String(error) } }
    void Promise.resolve().then(() => this.onmessage?.({ data: reply } as MessageEvent<DocumentFileReply>))
  }

  terminate(): void {}
}
