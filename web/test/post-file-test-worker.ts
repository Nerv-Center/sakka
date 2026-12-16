/** Node-only: a Worker stand-in for tests of code that asks a syntax worker for a post file. */
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { documentFile, initSync } from 'sakka-post-file-wasm'
import { postFileBuild } from '../build/editor-syntax-assets'
import { documentFileReply, type BuildPostFile } from '@/editor/visual/post-file-reply'
import type { DocumentFileMessage, DocumentFileReply } from '@/editor/visual/types'

const WASM = postFileBuild(resolve(dirname(fileURLToPath(import.meta.url)), '../..')).wasm
let ready = false

/** Loads the module `just editor-syntax` built from disk, once, instead of fetching it as the worker does. */
function loadPostFile(): BuildPostFile {
  if (!ready) {
    initSync({ module: readFileSync(WASM) })
    ready = true
  }
  return documentFile
}

/** Answers a post file request with the syntax worker's own reply function. */
export class PostFileTestWorker {
  onmessage: ((event: MessageEvent<DocumentFileReply>) => void) | null = null
  onerror: ((event: ErrorEvent) => void) | null = null

  postMessage({ id, request }: DocumentFileMessage): void {
    void documentFileReply(id, request.draftJson, loadPostFile)
      .then(reply => this.onmessage?.({ data: reply } as MessageEvent<DocumentFileReply>))
  }

  terminate(): void {}
}
