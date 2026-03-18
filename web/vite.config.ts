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
        // esbuild may rename the `marked` import, so we use a dynamic import
        // to ensure it's always available regardless of bundler mangling.
        code = code.replace(
          /else if \(typeof contents === (['"])string\1\) \{\s*return contents;\s*\}/,
          `else if (typeof contents === 'string') { const { marked: _m } = await import('marked'); return await _m.parse(contents); }`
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
      '/static': 'http://localhost:4444',
      '/_preview': {
        target: 'http://localhost:4444',
        rewrite: (path: string) => path.replace(/^\/_preview/, ''),
      },
    },
  },
  build: {
    outDir: 'dist',
  },
  test: {
    exclude: ['e2e/**', 'node_modules/**'],
  },
})
