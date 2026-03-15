import { defineConfig, type Plugin } from 'vite'
import { fileURLToPath, URL } from 'node:url'
import vue from '@vitejs/plugin-vue'
import UnoCSS from 'unocss/vite'

/**
 * Patch codemirror-languageserver's hover tooltip:
 * 1. Position below cursor (not above) so the mouse stays in hover range.
 * 2. Render plain-string hover content as markdown. tinymist sends hover
 *    docs as bare strings instead of {kind:"markdown", value:"..."}, so
 *    formatContents skips marked.parse(). This patch treats plain strings
 *    as markdown so doc comments render with proper formatting.
 */
function patchLspHover(): Plugin {
  return {
    name: 'patch-lsp-hover-position',
    transform(code, id) {
      if (id.includes('codemirror-languageserver')) {
        code = code.replace('above: true,', 'above: false,')
        // tinymist sends hover content as a plain string instead of
        // { kind: "markdown", value: "..." }, so formatContents skips
        // markdown rendering.  Patch: treat plain strings as markdown.
        code = code.replace(
          `else if (typeof contents === 'string') {\n        return contents;\n    }`,
          `else if (typeof contents === 'string') {\n        return await marked.parse(contents);\n    }`
        )
        return { code }
      }
    },
  }
}

export default defineConfig({
  base: '/_kanri/',
  plugins: [
    patchLspHover(),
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
      '/api': {
        target: 'http://localhost:4444',
        ws: true,
      },
      '/media': 'http://localhost:4444',
    },
  },
  build: {
    outDir: 'dist',
  },
  test: {
    exclude: ['e2e/**', 'node_modules/**'],
  },
})
