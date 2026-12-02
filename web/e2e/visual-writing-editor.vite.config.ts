import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import UnoCSS from 'unocss/vite'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE
if (!output) throw new Error('Set the task-owned managed-editor fixture output path.')
export default defineConfig({ root: fileURLToPath(new URL('./fixtures', import.meta.url)), publicDir: false,
  plugins: [vue(), UnoCSS({ configFile: fileURLToPath(new URL('../uno.config.ts', import.meta.url)) })],
  resolve: { alias: { '@': fileURLToPath(new URL('../src', import.meta.url)), marked: fileURLToPath(new URL('../src/editor/lspMarkdown.ts', import.meta.url)), 'sakka-editor-syntax-wasm': fileURLToPath(new URL('../../target/editor-syntax/sakka_editor_syntax.js', import.meta.url)), 'sakka-post-file-wasm': fileURLToPath(new URL('../../target/post-file/sakka_post_file.js', import.meta.url)) } },
  worker: { format: 'es' }, build: { target: 'es2022', outDir: resolve(output), emptyOutDir: false, rollupOptions: { input: fileURLToPath(new URL('./fixtures/visual-writing-editor.html', import.meta.url)) } } })