/** Verify generated parser code before bundling either worker or application. */
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
export function parserAssets(root: string): string {
  const output = resolve(process.env.SAKKA_EDITOR_SYNTAX_ASSETS ?? resolve(root, 'target/editor-syntax'))
  try {
    const manifest = JSON.parse(readFileSync(resolve(output, 'build.json'), 'utf8')) as { sourceSha256: string; bridgeSha256: string; wasmSha256: string; sources: string[] }
    const digest = createHash('sha256')
    for (const source of manifest.sources) { digest.update(`${source}\0`); digest.update(readFileSync(resolve(root, source))); digest.update('\0') }
    const hash = (name: string) => createHash('sha256').update(readFileSync(resolve(output, name))).digest('hex')
    if (digest.digest('hex') !== manifest.sourceSha256 || hash('sakka_editor_syntax.js') !== manifest.bridgeSha256
      || hash('sakka_editor_syntax_bg.wasm') !== manifest.wasmSha256) throw new Error('Stale parser assets')
    return resolve(output, 'sakka_editor_syntax.js')
  } catch (cause) {
    throw new Error('Parser assets are missing or stale. Run just editor-syntax before starting or building the frontend.', { cause })
  }
}
