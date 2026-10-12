import { defineConfig, type Plugin } from 'vite'
import { fileURLToPath, URL } from 'node:url'
import http from 'node:http'
import vue from '@vitejs/plugin-vue'
import UnoCSS from 'unocss/vite'
import VueI18nPlugin from '@intlify/unplugin-vue-i18n/vite'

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

/**
 * Proxy all non-SPA requests to the backend in dev mode.
 * The SPA lives at /_kanri/. Everything else (post pages, space indexes,
 * feeds, sitemaps) should be served by the Rust backend at :4444.
 * This makes preview iframes navigate correctly to real content pages.
 */
function proxyPublicSite(): Plugin {
  return {
    name: 'proxy-public-site',
    configureServer(server) {
      // Run BEFORE Vite's own middleware so we catch requests before the SPA fallback
      server.middlewares.use((req, res, next) => {
        const url = req.url || ''
        // Let Vite handle: SPA routes, HMR, node_modules, vite internals, and already-proxied paths
        if (url.startsWith('/_kanri') || url.startsWith('/invite/') || url.startsWith('/@') || url.startsWith('/node_modules')
            || url.startsWith('/__') || url.startsWith('/api/') || url.startsWith('/media/')
            || url.startsWith('/_preview/') || url.startsWith('/src/')) {
          return next()
        }
        // Proxy everything else to the backend. Use 127.0.0.1, not
        // 'localhost': the backend binds IPv4 loopback only, while on
        // Windows 'localhost' resolves to ::1 (IPv6) first, so a localhost
        // target intermittently ECONNREFUSEs and the preview iframe's
        // /static theme CSS silently fails to load.
        const proxy = http.request(
          { hostname: '127.0.0.1', port: 4444, path: url, method: req.method, headers: req.headers },
          (proxyRes) => {
            res.writeHead(proxyRes.statusCode ?? 502, proxyRes.headers)
            proxyRes.pipe(res)
          }
        )
        proxy.on('error', () => next())
        req.pipe(proxy)
      })
    },
  }
}

export default defineConfig({
  base: '/_kanri/',
  plugins: [
    proxyPublicSite(),
    patchLspHover(),
    vue(),
    // Precompile locale JSON into message functions at build time and alias
    // vue-i18n to its runtime-only build — the 106KB en.json no longer ships
    // through the runtime message compiler in the main chunk. Tests get the
    // same transform (vitest shares this plugin pipeline), so createI18n
    // always receives precompiled messages.
    VueI18nPlugin({
      include: [fileURLToPath(new URL('./src/i18n/locales/**', import.meta.url))],
    }),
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
    fs: {
      // Allow repo-root reads so cross-root CSS imports (e.g. card-animations.css
      // imported from web/src/kanri/settings/) and hoisted workspace deps resolve
      // in dev. Dev-server only: the production bundle inlines these via Rollup
      // (the Rust backend serves the built assets, not this dev server).
      allow: ['..'],
    },
    // 127.0.0.1, not 'localhost': the backend binds IPv4 loopback only, and
    // on Windows 'localhost' resolves to ::1 (IPv6) first — a localhost target
    // intermittently ECONNREFUSEs (empty /static, /api), which surfaces as the
    // portal preview iframe rendering sections unstyled.
    proxy: {
      '/api': {
        target: 'http://127.0.0.1:4444',
        ws: true,
      },
      '/media': 'http://127.0.0.1:4444',
      '/static': 'http://127.0.0.1:4444',
      '/_preview': {
        target: 'http://127.0.0.1:4444',
        rewrite: (path: string) => path.replace(/^\/_preview/, ''),
      },
    },
  },
  build: {
    outDir: 'dist',
    rollupOptions: {
      output: {
        manualChunks: {
          'vendor-codemirror': [
            '@codemirror/state',
            '@codemirror/view',
            '@codemirror/commands',
            '@codemirror/autocomplete',
            '@codemirror/language',
            '@codemirror/lint',
            '@codemirror/theme-one-dark',
            'codemirror',
          ],
          'vendor-lsp': [
            'codemirror-languageserver',
            'marked',
          ],
          'vendor-color': [
            'vue-color',
          ],
        },
      },
    },
  },
  test: {
    // Bound transform and DOM-worker pressure on large suites and shared CI hosts.
    maxWorkers: 4,
    // Preview tests exercise the bundled shadow-root styles, not a CSS stub.
    css: { include: [/preview\.css/] },
    exclude: ['e2e/**', 'node_modules/**'],
    environment: 'happy-dom',
  },
})
