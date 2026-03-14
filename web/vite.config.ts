import { defineConfig, type Plugin } from 'vite'
import { fileURLToPath, URL } from 'node:url'
import vue from '@vitejs/plugin-vue'
import UnoCSS from 'unocss/vite'

/**
 * Patch codemirror-languageserver's hover tooltip to appear *below* the cursor
 * instead of above it. With `above: true` the user must move the mouse upward to
 * read the tooltip, which immediately exits the hover range and dismisses it.
 * With `above: false` the tooltip appears below; the mouse stays on the text and
 * the hover range remains valid for as long as the user keeps reading.
 */
function patchLspHoverPosition(): Plugin {
  return {
    name: 'patch-lsp-hover-position',
    transform(code, id) {
      if (id.includes('codemirror-languageserver')) {
        return { code: code.replace('above: true,', 'above: false,') }
      }
    },
  }
}

export default defineConfig({
  base: '/_kanri/',
  plugins: [
    patchLspHoverPosition(),
    vue(),
    UnoCSS(),
  ],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
      // Browser polyfill for Node's EventEmitter, required by codemirror-languageserver
      events: 'events',
    },
  },
  server: {
    proxy: {
      '/api': 'http://localhost:4444',
    },
  },
  build: {
    outDir: 'dist',
  },
  test: {
    exclude: ['e2e/**', 'node_modules/**'],
  },
})
