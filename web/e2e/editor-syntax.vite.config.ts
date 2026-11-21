import { defineConfig } from 'vite'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'

const assets = process.env.SAKKA_EDITOR_SYNTAX_ASSETS
const postFile = process.env.SAKKA_POST_FILE_ASSETS
const output = process.env.SAKKA_EDITOR_SYNTAX_FIXTURE
if (!assets || !postFile || !output) throw new Error('Set the recorded parser and post file bindings and the fixture output path.')
export default defineConfig({
  root: fileURLToPath(new URL('./fixtures', import.meta.url)),
  publicDir: false,
  resolve: { alias: { 'sakka-editor-syntax-wasm': resolve(assets, 'sakka_editor_syntax.js'), 'sakka-post-file-wasm': resolve(postFile, 'sakka_post_file.js') } },
  worker: { format: 'es' },
  build: {
    target: 'es2022', outDir: output, emptyOutDir: false,
    rollupOptions: { input: ['editor-syntax', 'editor-recovery'].map(name => fileURLToPath(new URL(`./fixtures/${name}.html`, import.meta.url))) },
  },
})
