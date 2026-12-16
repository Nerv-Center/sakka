/** The editor's own Typst parser for tests: the wasm build the syntax worker runs, loaded synchronously in Node. */
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { initSync, WasmEditorSource } from 'sakka-editor-syntax-wasm'
import { parserBuild } from '../../../build/editor-syntax-assets'
import type { Projection } from './types'

let ready = false

/** The projection the syntax worker gives for `body` at `revision`. */
export function parseBody(body: string, revision = 0): Projection {
  if (!ready) {
    initSync({ module: readFileSync(parserBuild(resolve(dirname(fileURLToPath(import.meta.url)), '../../../..')).wasm) })
    ready = true
  }
  const source = new WasmEditorSource(JSON.stringify({ kind: 'open', revision, body }))
  try { return JSON.parse(source.project()) as Projection } finally { source.free() }
}
