/** Verify generated WASM modules and their bridges before bundling either worker or application. */
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

type WasmModule = { name: string; variable: string; directory: string; stem: string }
type Build = { directory: string; bridge: string; wasm: string }
const PARSER: WasmModule = { name: 'Parser', variable: 'SAKKA_EDITOR_SYNTAX_ASSETS', directory: 'target/editor-syntax', stem: 'sakka_editor_syntax' }
const POST_FILE: WasmModule = { name: 'Post file', variable: 'SAKKA_POST_FILE_ASSETS', directory: 'target/post-file', stem: 'sakka_post_file' }

/** The module's build: the directory its variable names, else its folder under `root`. */
function build(root: string, { variable, directory, stem }: WasmModule): Build {
  const output = resolve(process.env[variable] ?? resolve(root, directory))
  return { directory: output, bridge: resolve(output, `${stem}.js`), wasm: resolve(output, `${stem}_bg.wasm`) }
}

function checkedAssets(root: string, module: WasmModule): string {
  const { directory, bridge, wasm } = build(root, module)
  try {
    const manifest = JSON.parse(readFileSync(resolve(directory, 'build.json'), 'utf8')) as { sourceSha256: string; bridgeSha256: string; wasmSha256: string; sources: string[] }
    const digest = createHash('sha256')
    for (const source of manifest.sources) { digest.update(`${source}\0`); digest.update(readFileSync(resolve(root, source))); digest.update('\0') }
    const hash = (file: string) => createHash('sha256').update(readFileSync(file)).digest('hex')
    if (digest.digest('hex') !== manifest.sourceSha256 || hash(bridge) !== manifest.bridgeSha256
      || hash(wasm) !== manifest.wasmSha256) throw new Error(`Stale ${module.name.toLowerCase()} assets`)
    return bridge
  } catch (cause) {
    throw new Error(`${module.name} assets are missing or stale. Run just editor-syntax before starting or building the frontend.`, { cause })
  }
}

/** The checked parser bridge, which the syntax worker imports. */
export const parserAssets = (root: string): string => checkedAssets(root, PARSER)
/** The checked post file bridge, which the syntax worker imports only for a post file request. */
export const postFileAssets = (root: string): string => checkedAssets(root, POST_FILE)
/**
 * The parser build without the check, for tests. Checked in the Vite config,
 * a missing or stale build would stop every test file; unchecked, only the
 * tests that load the module need it.
 */
export const parserBuild = (root: string): Build => build(root, PARSER)
/** The post file build without the check, for tests. */
export const postFileBuild = (root: string): Build => build(root, POST_FILE)
