import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE
if (!output) throw new Error('Set the task-owned managed-editor fixture output path.')
const stub = (name: string) => fileURLToPath(new URL(`./fixtures/gateway-leave/${name}`, import.meta.url))
// The post page's gateway with a real browser router; the editor, sign-in and server calls are stand-ins.
export default defineConfig({ root: fileURLToPath(new URL('./fixtures', import.meta.url)), publicDir: false, plugins: [vue()],
  resolve: { alias: [
    { find: /^\.\.\/\.\.\/components\/editor\/ManagedPostEditor\.vue$/, replacement: stub('editor.ts') },
    { find: /^\.\/EditorDocument\.vue$/, replacement: stub('notes.ts') },
    { find: /^\.\.\/\.\.\/composables\/useAuth$/, replacement: stub('auth.ts') },
    { find: /^\.\.\/\.\.\/api\/client$/, replacement: stub('client.ts') },
    { find: /^\.\.\/\.\.\/api\/post-documents$/, replacement: stub('post-documents.ts') },
    { find: '@', replacement: fileURLToPath(new URL('../src', import.meta.url)) },
  ] },
  build: { target: 'es2022', outDir: resolve(output), emptyOutDir: false, rollupOptions: { input: fileURLToPath(new URL('./fixtures/gateway-leave.html', import.meta.url)) } } })
