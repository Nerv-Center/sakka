import { readFile } from 'node:fs/promises'
import { extname, isAbsolute, relative, resolve } from 'node:path'
import { generateJSON } from '@intlify/bundle-utils'
import { normalizePath, type Plugin } from 'vite'

const PREFIX = '\0sakka-locale:'

/** Compile trusted locale JSON using the same upstream AST format as Vue I18n. */
export function compileLocale(source: string, filename: string, production: boolean): string {
  return generateJSON(source, {
    filename,
    type: 'plain',
    env: production ? 'production' : 'development',
    jit: true,
    strictMessage: true,
    escapeHtml: false,
    forceStringify: false,
    onError(message, extra) {
      throw new Error(`${filename}: ${extra?.path ?? ''}: ${message}`)
    },
  }).code
}

/** Precompile imported locale JSON without glob discovery or rewriting Vite internals. */
export function localeMessages(directory: string): Plugin {
  const root = resolve(directory)
  let production = false
  function isLocale(filename: string): boolean {
    const path = relative(root, filename)
    return path !== '' && !isAbsolute(path) && path !== '..'
      && !path.startsWith(`..${process.platform === 'win32' ? '\\' : '/'}`)
      && extname(filename) === '.json'
  }
  return {
    name: 'sakka-locale-messages',
    enforce: 'pre',
    config(_config, { command }) {
      return {
        resolve: { alias: [{ find: /^vue-i18n$/, replacement: 'vue-i18n/dist/vue-i18n.runtime.esm-bundler.js' }] },
        define: {
          __VUE_I18N_LEGACY_API__: false,
          __VUE_I18N_FULL_INSTALL__: true,
          // Production messages are AST resources. Keep the source compiler
          // for development/tests that construct messages directly.
          __INTLIFY_DROP_MESSAGE_COMPILER__: command === 'build',
          __VUE_I18N_PROD_DEVTOOLS__: false,
        },
      }
    },
    configResolved(config) { production = config.isProduction },
    async resolveId(source, importer) {
      if (source.startsWith(PREFIX) || source.includes('?') || source.includes('#') || !source.endsWith('.json')) return
      const resolved = await this.resolve(source, importer, { skipSelf: true })
      if (!resolved || !isLocale(resolved.id)) return
      return PREFIX + normalizePath(resolved.id) + '.js'
    },
    async load(id) {
      if (!id.startsWith(PREFIX)) return
      const filename = id.slice(PREFIX.length, -3)
      if (!isLocale(filename)) return this.error('Locale path is outside the locale directory')
      this.addWatchFile(filename)
      return { code: compileLocale(await readFile(filename, 'utf8'), filename, production), map: null }
    },
    hotUpdate({ file, modules }) {
      if (!isLocale(file)) return
      const graph = this.environment.moduleGraph
      const locale = graph.getModuleById(PREFIX + normalizePath(file) + '.js')
      if (!locale) return
      graph.invalidateModule(locale)
      return [...new Set([...modules, locale])]
    },
  }
}
