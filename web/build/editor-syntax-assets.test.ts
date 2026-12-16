// @vitest-environment node
import { afterEach, expect, it, vi } from 'vitest'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import type { UserConfig } from 'vite'
import { parserAssets, parserBuild, postFileAssets, postFileBuild } from './editor-syntax-assets'
const directories: string[] = []
afterEach(() => {
  vi.unstubAllEnvs()
  for (const path of directories.splice(0)) {
    if (!basename(path).startsWith('sakka-parser-assets-') || dirname(path) !== resolve(tmpdir())) throw new Error('Unexpected test output path')
    rmSync(path, { recursive: true })
  }
})
const hash = (bytes: string | Uint8Array) => createHash('sha256').update(bytes).digest('hex')
function fixture(variable = 'SAKKA_EDITOR_SYNTAX_ASSETS', stem = 'sakka_editor_syntax') {
  const root = mkdtempSync(resolve(tmpdir(), 'sakka-parser-assets-')); directories.push(root)
  vi.stubEnv(variable, root)
  writeFileSync(resolve(root, 'Cargo.lock'), 'locked')
  writeFileSync(resolve(root, `${stem}.js`), 'bridge')
  writeFileSync(resolve(root, `${stem}_bg.wasm`), new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]))
  const digest = createHash('sha256').update('Cargo.lock\0').update('locked').update('\0').digest('hex')
  writeFileSync(resolve(root, 'build.json'), JSON.stringify({ sources: ['Cargo.lock'], sourceSha256: digest, bridgeSha256: hash('bridge'), wasmSha256: hash(readFileSync(resolve(root, `${stem}_bg.wasm`))) }))
  return root
}
it('accepts only matching generated parser and source fingerprints', () => { const root = fixture(); expect(parserAssets(root)).toBe(resolve(root, 'sakka_editor_syntax.js')) })
it('refuses a stale parser after source changes', () => { const root = fixture(); writeFileSync(resolve(root, 'Cargo.lock'), 'new lock'); expect(() => parserAssets(root)).toThrow('just editor-syntax') })
it('refuses a corrupted emitted WASM file', () => { const root = fixture(); writeFileSync(resolve(root, 'sakka_editor_syntax_bg.wasm'), 'corrupt'); expect(() => parserAssets(root)).toThrow('just editor-syntax') })
it('reports a missing bridge with the generation recipe', () => { const root = fixture(); rmSync(resolve(root, 'sakka_editor_syntax.js')); expect(() => parserAssets(root)).toThrow('just editor-syntax') })
it('checks the post file module in its own directory', () => {
  const root = fixture('SAKKA_POST_FILE_ASSETS', 'sakka_post_file')
  expect(postFileAssets(root)).toBe(resolve(root, 'sakka_post_file.js'))
  writeFileSync(resolve(root, 'sakka_post_file_bg.wasm'), 'corrupt')
  expect(() => postFileAssets(root)).toThrow('Post file assets are missing or stale. Run just editor-syntax')
})
it('points the test aliases at the builds the variables name, as the frontend build does', async () => {
  vi.stubEnv('SAKKA_EDITOR_SYNTAX_ASSETS', resolve(tmpdir(), 'parser-build'))
  vi.stubEnv('SAKKA_POST_FILE_ASSETS', resolve(tmpdir(), 'post-file-build'))
  const { default: config } = await import('../vite.config')
  const resolved = await (config as unknown as (env: { command: string, mode: string }) => UserConfig | Promise<UserConfig>)({ command: 'serve', mode: 'test' })
  expect(resolved.resolve?.alias).toMatchObject({
    'sakka-editor-syntax-wasm': resolve(tmpdir(), 'parser-build', 'sakka_editor_syntax.js'),
    'sakka-post-file-wasm': resolve(tmpdir(), 'post-file-build', 'sakka_post_file.js'),
  })
}, 60_000)
it.each([
  ['managed-runtime', () => import('../e2e/managed-runtime.vite.config')],
  ['visual-writing-editor', () => import('../e2e/visual-writing-editor.vite.config')],
])('points the %s fixture aliases at the builds the variables name', async (_, load) => {
  vi.stubEnv('SAKKA_EDITOR_SYNTAX_ASSETS', resolve(tmpdir(), 'parser-build'))
  vi.stubEnv('SAKKA_POST_FILE_ASSETS', resolve(tmpdir(), 'post-file-build'))
  vi.stubEnv('SAKKA_MANAGED_EDITOR_FIXTURE', resolve(tmpdir(), 'managed-fixture'))
  const { default: config } = await load()
  expect((config as UserConfig).resolve?.alias).toMatchObject({
    'sakka-editor-syntax-wasm': resolve(tmpdir(), 'parser-build', 'sakka_editor_syntax.js'),
    'sakka-post-file-wasm': resolve(tmpdir(), 'post-file-build', 'sakka_post_file.js'),
  })
}, 60_000)
it('reads each build from its folder under the checkout when no variable names one', () => {
  vi.stubEnv('SAKKA_EDITOR_SYNTAX_ASSETS', undefined)
  vi.stubEnv('SAKKA_POST_FILE_ASSETS', undefined)
  const root = resolve(tmpdir(), 'checkout')
  expect(parserBuild(root)).toEqual({ directory: resolve(root, 'target/editor-syntax'),
    bridge: resolve(root, 'target/editor-syntax/sakka_editor_syntax.js'), wasm: resolve(root, 'target/editor-syntax/sakka_editor_syntax_bg.wasm') })
  expect(postFileBuild(root).bridge).toBe(resolve(root, 'target/post-file/sakka_post_file.js'))
})
it('keeps the post file builder out of the parser every editor page loads', async () => {
  const wasm = readFileSync(parserBuild(resolve(dirname(fileURLToPath(import.meta.url)), '../..')).wasm)
  // 554,829 bytes when the post file builder moved out; the margin is for parser changes.
  expect(wasm.byteLength).toBeLessThan(600_000)
  const exports = WebAssembly.Module.exports(await WebAssembly.compile(wasm)).map(entry => entry.name)
  expect(exports).toContain('wasmeditorsource_new')
  expect(exports.filter(name => /document_?file/i.test(name))).toEqual([])
})
