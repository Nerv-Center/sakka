/** Verify generated WASM modules and their bridges before bundling either worker or application. */
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

type WasmModule = { name: string; variable: string; directory: string; stem: string }
const PARSER: WasmModule = { name: 'Parser', variable: 'SAKKA_EDITOR_SYNTAX_ASSETS', directory: 'target/editor-syntax', stem: 'sakka_editor_syntax' }
const POST_FILE: WasmModule = { name: 'Post file', variable: 'SAKKA_POST_FILE_ASSETS', directory: 'target/post-file', stem: 'sakka_post_file' }

function checkedAssets(root: string, { name, variable, directory, stem }: WasmModule): string {
  const output = resolve(process.env[variable] ?? resolve(root, directory))
  try {
    const manifest = JSON.parse(readFileSync(resolve(output, 'build.json'), 'utf8')) as { sourceSha256: string; bridgeSha256: string; wasmSha256: string; sources: string[] }
    const digest = createHash('sha256')
    for (const source of manifest.sources) { digest.update(`${source}\0`); digest.update(readFileSync(resolve(root, source))); digest.update('\0') }
    const hash = (file: string) => createHash('sha256').update(readFileSync(resolve(output, file))).digest('hex')
    if (digest.digest('hex') !== manifest.sourceSha256 || hash(`${stem}.js`) !== manifest.bridgeSha256
      || hash(`${stem}_bg.wasm`) !== manifest.wasmSha256) throw new Error(`Stale ${name.toLowerCase()} assets`)
    return resolve(output, `${stem}.js`)
  } catch (cause) {
    throw new Error(`${name} assets are missing or stale. Run just editor-syntax before starting or building the frontend.`, { cause })
  }
}

/** The checked parser bridge, which the syntax worker imports. */
export const parserAssets = (root: string): string => checkedAssets(root, PARSER)
/** The checked post file bridge, which the syntax worker imports only for a post file request. */
export const postFileAssets = (root: string): string => checkedAssets(root, POST_FILE)
