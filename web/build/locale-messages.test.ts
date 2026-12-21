// @vitest-environment node
import { afterEach, describe, expect, it, vi } from 'vitest'
import { readdirSync, readFileSync } from 'node:fs'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { createI18n } from 'vue-i18n'
import { build, createServer, type ViteDevServer } from 'vite'
import { compileLocale, localeMessages } from './locale-messages'

function messages(source: object, production = true): Record<string, unknown> {
  return runInNewContext(compileLocale(JSON.stringify(source), 'en.json', production).replace('export default resource', 'resource'))
}

const servers: ViteDevServer[] = []
const directories: string[] = []
afterEach(async () => {
  await Promise.all(servers.splice(0).map(server => server.close()))
  await Promise.all(directories.splice(0).map(directory => rm(directory, { recursive: true, force: true })))
})

async function fixture() {
  const root = await mkdtemp(resolve(tmpdir(), 'sakka-locale-'))
  directories.push(root)
  const locales = resolve(root, 'locales')
  await mkdir(locales)
  const locale = resolve(locales, 'en.json')
  await writeFile(locale, '{"hello":"Hello {name}"}')
  await writeFile(resolve(root, 'ordinary.json'), '{"hello":"Hello {name}"}')
  const events: string[] = []
  const server = await createServer({ configFile: false, root, plugins: [localeMessages(locales), { name: 'observe-hot-updates', hotUpdate({ type }) { events.push(type) } }], server: { watch: { ignored: ['**/*'] } }, logLevel: 'error' })
  servers.push(server)
  return { root, locales, locale, server, events }
}

describe('locale precompilation', () => {
  it('runs compiled messages without shipping the production message parser', async () => {
    const directory = await mkdtemp(resolve(tmpdir(), 'sakka-locale-bundle-'))
    directories.push(directory)
    await writeFile(resolve(directory, 'en.json'), JSON.stringify({
      hello: 'Hello {name}', count: 'none | one | {n} items',
      linked: '@.upper:target', target: 'linked', literal: "admin{'@'}example.com",
    }))
    const entry = resolve('locale-fixture').replaceAll('\\', '/')
    const result = await build({
      configFile: false, logLevel: 'silent',
      plugins: [localeMessages(directory), {
        name: 'locale-fixture',
        resolveId(id) { if (id.replaceAll('\\', '/') === entry) return '\0locale-fixture' },
        load(id) {
          if (id !== '\0locale-fixture') return
          return `import { createI18n } from ${JSON.stringify(resolve('node_modules/vue-i18n/dist/vue-i18n.runtime.esm-bundler.js'))};
            import en from ${JSON.stringify(resolve(directory, 'en.json'))};
            export const translate = createI18n({ legacy: false, locale: 'en', messages: { en } }).global.t;`
        },
      }],
      build: { write: false, minify: false, lib: { entry, formats: ['cjs'] } },
    })
    const chunk = (Array.isArray(result) ? result[0]! : result).output.find(item => item.type === 'chunk')!
    if (chunk.type !== 'chunk') throw new Error('Missing locale bundle')
    const parserBytes = Object.entries(chunk.modules)
      .filter(([id]) => id.includes('/message-compiler/dist/'))
      .reduce((sum, [, module]) => sum + module.renderedLength, 0)
    // The runtime retains the compiler package's small error-code helpers,
    // but must omit its roughly 50KB parser and code generator.
    expect(parserBytes).toBeLessThan(4_000)
    const exports: { translate?: (...args: unknown[]) => string } = {}
    runInNewContext(chunk.code, { exports, process: { env: { NODE_ENV: 'production' } }, console })
    expect(exports.translate!('hello', { name: 'Ada' })).toBe('Hello Ada')
    expect([0, 1, 2].map(n => exports.translate!('count', { n }, n))).toEqual(['none', 'one', '2 items'])
    expect(exports.translate!('linked')).toBe('LINKED')
    expect(exports.translate!('literal')).toBe('admin@example.com')
  }, 30_000)

  it('precompiles messages to AST resources rather than shipping source strings', () => {
    const compiled = messages({ greeting: 'Hello {name}' })
    expect(compiled.greeting).toBeTypeOf('object')
  })

  it.each([true, false])('retains interpolation, plurals, links and escaped literals (production %s)', production => {
    const en = messages({ named: 'Hello {name}', list: 'Hello {0}', plural: 'none | one | {n} items', linked: '@.upper:target', target: 'linked', literal: "admin{'@'}example.com {'{'}ok{'}'}" }, production)
    const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en, fr: {} } })
    expect(i18n.global.t('named', { name: 'Ada' })).toBe('Hello Ada')
    expect(i18n.global.t('list', ['Ada'])).toBe('Hello Ada')
    expect([0, 1, 2].map(n => i18n.global.t('plural', { n }, n))).toEqual(['none', 'one', '2 items'])
    expect(i18n.global.t('linked')).toBe('LINKED')
    expect(i18n.global.t('literal')).toBe('admin@example.com {ok}')
    i18n.global.locale.value = 'fr'
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    try {
      expect(i18n.global.t('named', { name: 'Ada' })).toBe('Hello Ada')
      expect(warn.mock.calls).toEqual([
        ["[intlify] Not found 'named' key in 'fr' locale messages."],
        ["[intlify] Fall back to translate 'named' key with 'en' locale."],
      ])
    } finally { warn.mockRestore() }
  })

  it('preserves every real English locale key as a compiled message', () => {
    const source = JSON.parse(readFileSync(new URL('../src/i18n/locales/en.json', import.meta.url), 'utf8'))
    const compiled = messages(source)
    let leaves = 0
    function visit(raw: Record<string, unknown>, ast: Record<string, unknown>) {
      expect(Object.keys(ast)).toEqual(Object.keys(raw))
      for (const [key, value] of Object.entries(raw)) {
        if (typeof value === 'string') {
          expect(ast[key]).toBeTypeOf('object')
          leaves++
        } else visit(value as Record<string, unknown>, ast[key] as Record<string, unknown>)
      }
    }
    visit(source, compiled)
    expect(leaves).toBe(2745)
  })

  it.each(['invalid @literal', '<script>alert(1)</script>'])('rejects unsafe or invalid messages: %s', message => {
    expect(() => messages({ bad: message })).toThrow(/en.json: bad:/)
  })

  it('rejects malformed JSON', () => {
    expect(() => compileLocale('{oops', 'en.json', true)).toThrow()
  })
})

function localeLeaves(): [string, string][] {
  const directory = new URL('../src/i18n/locales/', import.meta.url)
  const leaves: [string, string][] = []
  const visit = (node: Record<string, unknown>, path: string) => {
    for (const [key, value] of Object.entries(node)) {
      const next = path ? `${path}.${key}` : key
      if (typeof value === 'string') leaves.push([next, value])
      else visit(value as Record<string, unknown>, next)
    }
  }
  for (const file of readdirSync(directory)) visit(JSON.parse(readFileSync(new URL(file, directory), 'utf8')), '')
  return leaves
}

describe('English count messages', () => {
  // Their callers show them only for counts above one and use another message for a single item.
  const ONLY_ABOVE_ONE = new Set([
    'kanri.panels.postsPanel.trashNPosts',
    'kanri.panels.postsPanel.moveToTrashConfirmMany',
    'kanri.panels.postsPanel.moveToTrashConfirmManyNonAdmin',
    'pages.themesPage.spacesPartlyByDefault',
    'pages.trashPage.deleteModal.titleMany',
    'pages.trashPage.deleteModal.messageMany',
    'pages.logsPage.summary.hits',
    'ui.moveModal.titleMultiple',
    'ui.colorScopeOverview.colorCountPlural',
    'media.usage.usedInCount',
  ])

  it('give every count a singular form', () => {
    const missing = localeLeaves().filter(([key, text]) => !text.includes('|')
      && /\{(?:n|count|total)\}\s+[A-Za-z-]*[a-z]s\b/.test(text)
      && !ONLY_ABOVE_ONE.has(key))
    expect(missing).toEqual([])
  })

  it('print each placeholder once per form', () => {
    const repeated = localeLeaves().filter(([, text]) => text.split('|').some(form => /\{(\w+)\}.*\{\1\}/.test(form)))
    expect(repeated).toEqual([])
  })

  it('do not write a plural as (s)', () => {
    expect(localeLeaves().filter(([, text]) => text.includes('(s)'))).toEqual([])
  })

  it('pick the form from a numeric n or count, and from the third argument when n is formatted', () => {
    const en = messages(JSON.parse(readFileSync(new URL('../src/i18n/locales/en.json', import.meta.url), 'utf8')))
    const { t } = createI18n({ legacy: false, locale: 'en', messages: { en } }).global
    expect([0, 1, 2].map(n => t('pages.spacesPage.count', { n }))).toEqual(['0 spaces', '1 space', '2 spaces'])
    expect(t('pages.logsPage.observation.requests', { count: 1 })).toBe('1 request')
    expect(t('pages.libraryPage.packageCount', { n: '1,234' }, 1234)).toBe('1,234 packages')
    expect(t('pages.libraryPage.packageCount', { n: '1' }, 1)).toBe('1 package')
  })
})

describe('Vite locale loader', () => {
  it('compiles locale JSON through the real Vite pipeline and leaves other JSON and raw queries untouched', async () => {
    const { server } = await fixture()
    const compiled = await server.transformRequest('/locales/en.json')
    expect(runInNewContext(compiled!.code.replace('export default resource', 'resource')).hello).toBeTypeOf('object')
    expect(compiled?.code).toContain('resource')
    const ordinary = await server.transformRequest('/ordinary.json')
    expect(ordinary?.code).toContain('Hello {name}')
    const raw = await server.transformRequest('/locales/en.json?raw')
    expect(raw?.code).toContain('Hello {name}')
  })

  it('does not compile a sibling directory with a matching prefix', async () => {
    const { root, server } = await fixture()
    await mkdir(resolve(root, 'locales-extra'))
    await writeFile(resolve(root, 'locales-extra/en.json'), '{"hello":"Hello {name}"}')
    expect((await server.transformRequest('/locales-extra/en.json'))?.code).toContain('Hello {name}')
  })

  it('invalidates the virtual locale module on source edits and reloads its changed messages', async () => {
    const { locale, server } = await fixture()
    await server.transformRequest('/locales/en.json')
    const module = [...server.environments.client.moduleGraph.idToModuleMap.values()].find(entry => entry.id?.startsWith('\0sakka-locale:'))
    expect(module).toBeDefined()
    await writeFile(locale, '{"hello":"Changed {name}"}')
    const invalidate = vi.spyOn(server.environments.client.moduleGraph, 'invalidateModule')
    server.watcher.emit('change', locale)
    await vi.waitFor(() => expect(invalidate).toHaveBeenCalledWith(module))
    expect((await server.transformRequest('/locales/en.json'))?.code).toContain('Changed ')
    expect((await server.transformRequest('/locales/en.json'))?.code).not.toContain('Hello ')
  })
  it('invalidates deleted locale files instead of returning their cached messages', async () => {
    const { locale, server, events } = await fixture()
    await server.transformRequest('/locales/en.json')
    await rm(locale)
    server.watcher.emit('unlink', locale)
    await vi.waitFor(() => expect(events).toContain('delete'))
    await expect(server.transformRequest('/locales/en.json')).rejects.toThrow(/ENOENT/)
  })

  it('loads newly recreated locale files after unlink and add events', async () => {
    const { locale, server, events } = await fixture()
    await server.transformRequest('/locales/en.json')
    await rm(locale)
    server.watcher.emit('unlink', locale)
    await vi.waitFor(() => expect(events).toContain('delete'))
    await writeFile(locale, '{"hello":"Recreated {name}"}')
    server.watcher.emit('add', locale)
    await vi.waitFor(() => expect(events).toContain('create'))
    const compiled = await server.transformRequest('/locales/en.json')
    expect(compiled?.code).toContain('Recreated ')
    expect(compiled?.code).not.toContain('Hello ')
  })
})
