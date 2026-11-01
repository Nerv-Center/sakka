import { afterEach, expect, it, vi } from 'vitest'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, resolve } from 'node:path'
import { parserAssets } from './editor-syntax-assets'
const directories: string[] = []
afterEach(() => {
  vi.unstubAllEnvs()
  for (const path of directories.splice(0)) {
    if (!basename(path).startsWith('sakka-parser-assets-') || dirname(path) !== resolve(tmpdir())) throw new Error('Unexpected test output path')
    rmSync(path, { recursive: true })
  }
})
const hash = (bytes: string | Uint8Array) => createHash('sha256').update(bytes).digest('hex')
function fixture() {
  const root = mkdtempSync(resolve(tmpdir(), 'sakka-parser-assets-')); directories.push(root)
  vi.stubEnv('SAKKA_EDITOR_SYNTAX_ASSETS', root)
  writeFileSync(resolve(root, 'Cargo.lock'), 'locked')
  writeFileSync(resolve(root, 'sakka_editor_syntax.js'), 'bridge')
  writeFileSync(resolve(root, 'sakka_editor_syntax_bg.wasm'), new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]))
  const digest = createHash('sha256').update('Cargo.lock\0').update('locked').update('\0').digest('hex')
  writeFileSync(resolve(root, 'build.json'), JSON.stringify({ sources: ['Cargo.lock'], sourceSha256: digest, bridgeSha256: hash('bridge'), wasmSha256: hash(readFileSync(resolve(root, 'sakka_editor_syntax_bg.wasm'))) }))
  return root
}
it('accepts only matching generated parser and source fingerprints', () => { const root = fixture(); expect(parserAssets(root)).toBe(resolve(root, 'sakka_editor_syntax.js')) })
it('refuses a stale parser after source changes', () => { const root = fixture(); writeFileSync(resolve(root, 'Cargo.lock'), 'new lock'); expect(() => parserAssets(root)).toThrow('just editor-syntax') })
it('refuses a corrupted emitted WASM file', () => { const root = fixture(); writeFileSync(resolve(root, 'sakka_editor_syntax_bg.wasm'), 'corrupt'); expect(() => parserAssets(root)).toThrow('just editor-syntax') })
it('reports a missing bridge with the generation recipe', () => { const root = fixture(); rmSync(resolve(root, 'sakka_editor_syntax.js')); expect(() => parserAssets(root)).toThrow('just editor-syntax') })
