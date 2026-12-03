import { defineConfig, type Plugin } from 'vite'
import { fileURLToPath, URL } from 'node:url'
import http from 'node:http'
import vue from '@vitejs/plugin-vue'
import UnoCSS from 'unocss/vite'
import { localeMessages } from './build/locale-messages'
import { strictBuildLogger } from './build/strict-warnings'
import { parserAssets, postFileAssets } from './build/editor-syntax-assets'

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

export default defineConfig(({ command }) => ({
  customLogger: command === 'build' ? strictBuildLogger() : undefined,
  base: '/_kanri/',
  plugins: [
    proxyPublicSite(),
    patchLspHover(),
    vue(),
    // Precompile locale JSON to AST resources for the runtime-only Vue I18n build.
    localeMessages(fileURLToPath(new URL('./src/i18n/locales', import.meta.url))),
    UnoCSS(),
  ],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
      // Browser polyfill for Node's EventEmitter, required by codemirror-languageserver
      events: 'events',
      'sakka-editor-syntax-wasm': process.env.VITEST ? fileURLToPath(new URL('../target/editor-syntax/sakka_editor_syntax.js', import.meta.url))
        : parserAssets(fileURLToPath(new URL('..', import.meta.url))),
      'sakka-post-file-wasm': process.env.VITEST ? fileURLToPath(new URL('../target/post-file/sakka_post_file.js', import.meta.url))
        : postFileAssets(fileURLToPath(new URL('..', import.meta.url))),
    },
  },
  worker: { format: 'es' },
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
          // Locale data changes independently of application code and can be
          // reused from cache across ordinary UI releases.
          'locale-en': [fileURLToPath(new URL('./src/i18n/locales/en.json', import.meta.url))],
          // API validation is shared by every route and changes with the
          // dependency version, independently of application releases.
          'vendor-contracts': ['@sinclair/typebox', '@sinclair/typebox/value'],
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
          // Dialog and popover behaviour is shared by every route and changes
          // with the vendored mood-web release, independently of app releases.
          // Rollup also places the Vue runtime here, as mood-web/vue imports it.
          'vendor-mood-web': ['mood-web', 'mood-web/vue'],
        },
      },
    },
  },
  test: {
    setupFiles: ['./test/strict-warnings.ts'],
    // Let Happy DOM own per-test browser storage before application imports,
    // rather than Node's process-wide localStorage/sessionStorage globals.
    execArgv: ['--no-experimental-webstorage'],
    // Bound transform and DOM-worker pressure on large suites and shared CI hosts.
    maxWorkers: 4,
    // Preview tests exercise the bundled shadow-root styles, not a CSS stub.
    css: { include: [/preview\.css/] },
    exclude: ['e2e/**', 'node_modules/**'],
    environment: 'happy-dom',
  },
}))
