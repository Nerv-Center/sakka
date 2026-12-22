// @vitest-environment node
import { describe, expect, it } from 'vitest'
import { resolve } from 'node:path'
import { build } from 'vite'
import vue from '@vitejs/plugin-vue'

const modulePath = (path: string) => resolve(path).replaceAll('\\', '/')

describe('page-specific API contracts', () => {
  it('loads only the contracts required by each reader', async () => {
    const result = await build({
      configFile: false,
      logLevel: 'silent',
      resolve: { alias: { '@': resolve('src') } },
      plugins: [vue(), {
        name: 'focus-theme-routes',
        // Exclude unrelated lazy routes to keep this graph check focused.
        resolveDynamicImport(id) {
          if (typeof id === 'string' && !/\/(ThemeDetail|ThemeEditor|CardEditor|SectionEditor)Page\.vue$/.test(id)) {
            return false
          }
        },
      }],
      build: {
        write: false,
        minify: false,
        // main imports the router immediately. Keep both startup roots and
        // the complete client API live, with the real lazy page boundaries.
        lib: {
          entry: {
            main: resolve('src/main.ts'),
            router: resolve('src/router/index.ts'),
            client: resolve('src/api/client.ts'),
          },
          formats: ['es'],
        },
        // Keep local application imports, excluding styles and packages.
        rollupOptions: { external: id => /^(?:[a-z]|@(?!\/))/.test(id) || id.endsWith('.css') || id.includes('?worker') },
      },
    })
    const output = (Array.isArray(result) ? result[0]! : result).output
    const chunks = output.filter(item => item.type === 'chunk')
    const byName = new Map(chunks.map(chunk => [chunk.fileName, chunk]))

    function contracts(entry: string) {
      const root = chunks.find(chunk => chunk.facadeModuleId === modulePath(`src/${entry}`))
      if (!root) throw new Error(`Missing ${entry} entry`)
      // Include shared static dependencies, even when they form cycles.
      const seen = new Set<string>()
      const modules = new Set<string>()
      function visit(file: string) {
        const chunk = byName.get(file)
        if (!chunk || seen.has(file)) return
        seen.add(file)
        for (const [id, info] of Object.entries(chunk.modules)) {
          if (info.renderedLength > 0) modules.add(id)
        }
        chunk.imports.forEach(visit)
      }
      visit(root.fileName)
      // SettingsExport embeds the home portal and belongs on General settings.
      return ['theme_manifest', 'card_payload', 'section_payload', 'settings_export']
        .filter(name => modules.has(modulePath(`src/api/generated/${name}.tb.ts`)))
    }

    expect(contracts('main.ts')).toEqual([])
    expect(contracts('router/index.ts')).toEqual([])
    expect(contracts('api/client.ts')).toEqual([])
    expect(contracts('pages/ThemeDetailPage.vue')).toEqual(['theme_manifest'])
    expect(contracts('pages/ThemeEditorPage.vue')).toEqual(['theme_manifest'])
    expect(contracts('pages/CardEditorPage.vue')).toEqual(['card_payload'])
    expect(contracts('pages/SectionEditorPage.vue')).toEqual(['section_payload'])
  }, 60_000)
})
