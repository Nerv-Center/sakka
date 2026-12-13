// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { build, type Plugin, type UserConfig } from 'vite'
import { thirdPartyLicenses, thirdPartyNotices } from './third-party-licenses'
import { ICON_COLLECTIONS } from './icon-collections'

const HEADER = 'Licences of the npm packages and source files bundled in the sakka web frontend.'
const APACHE_TEXT = readFileSync(new URL('./licenses/Apache-2.0.txt', import.meta.url), 'utf8').replace(/\r\n?/g, '\n').trim()
const RULE = '='.repeat(64)

let root: string
let web: string

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'licenses-'))
  web = join(root, 'web')
  mkdirSync(join(web, 'src'), { recursive: true })
  writeFileSync(join(web, 'package.json'), JSON.stringify({
    dependencies: {
      'sakka-cards': 'file:../cards',
      'mood-web': 'file:vendor/mood-web-0.2.1.tgz',
      vue: '^3.5.0',
    },
  }))
  mkdirSync(join(root, 'cards'))
})

afterEach(() => rmSync(root, { recursive: true, force: true }))

/** Writes a package into web/node_modules and returns the path of its module dist/index.js. */
function installPackage(name: string, files: Record<string, string>, manifest: object = {}): string {
  const dir = join(web, 'node_modules', name)
  mkdirSync(dir, { recursive: true })
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ name, version: '1.0.0', license: 'MIT', ...manifest }))
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(dirname(join(dir, file)), { recursive: true })
    writeFileSync(join(dir, file), text)
  }
  return join(dir, 'dist', 'index.js')
}

/** Writes a package in pnpm's store layout under web/node_modules/.pnpm and returns its directory. */
function pnpmPackage(name: string, storeName: string, licence: string): string {
  const store = join(web, 'node_modules', '.pnpm', storeName, 'node_modules', name)
  mkdirSync(join(store, 'dist'), { recursive: true })
  writeFileSync(join(store, 'package.json'), JSON.stringify({ name, version: '1.0.0', license: 'MIT' }))
  writeFileSync(join(store, 'LICENSE'), licence)
  writeFileSync(join(store, 'dist', 'index.js'), '')
  return store
}

/** Whether this machine lets the tests create directory symlinks (Windows without developer mode does not). */
const symlinksWork = (() => {
  const dir = mkdtempSync(join(tmpdir(), 'symlink-probe-'))
  try {
    symlinkSync(dir, join(dir, 'link'), 'dir')
    return true
  } catch {
    return false
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})()

describe('thirdPartyNotices', () => {
  it('finds the package root through a nested package.json that has no name', () => {
    const module = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '', 'dist/package.json': '{"type":"module"}' })
    const text = thirdPartyNotices([module], web)
    expect(text).toContain(`${RULE}\nvue 1.0.0\nLicense: MIT\n\nVue licence text\n`)
  })

  it('strips the query from module ids', () => {
    const module = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '' })
    expect(thirdPartyNotices([`${module}?commonjs-proxy`], web)).toContain('vue 1.0.0')
  })

  it.each(['LICENSE', 'LICENSE.md', 'licence.txt', 'COPYING', 'LICENSE-MIT', 'LICENSE-APACHE', 'LICENSE-MIT.txt', 'LICENSE-2.0.txt'])('reads the licence text from %s', (file) => {
    const module = installPackage('pkg', { [file]: `text of ${file}`, 'dist/index.js': '' })
    expect(thirdPartyNotices([module], web)).toContain(`text of ${file}`)
  })

  it.each(['licenses.json', 'license.d.ts', 'LICENSE.map', 'license-checker-config.js', 'license.js', 'license.mts', 'license.py'])('does not read %s as a licence file', (file) => {
    const module = installPackage('pkg', { [file]: `text of ${file}`, 'dist/index.js': '' })
    const text = thirdPartyNotices([module], web)
    expect(text).not.toContain(`text of ${file}`)
    expect(text).toContain('No licence file in the package.')
  })

  it('writes identical licence texts of one package once', () => {
    const module = installPackage('twin', { LICENSE: 'same text', 'LICENSE-MIT': 'same text', 'LICENSE-APACHE': 'other text', 'dist/index.js': '' })
    expect(thirdPartyNotices([module], web).match(/same text/g)).toHaveLength(1)
    expect(thirdPartyNotices([module], web)).toContain('same text\n\nother text')
  })

  it('writes the exact LICENSE first, then the other licence files sorted', () => {
    const module = installPackage('pkg', { 'LICENSE-MIT': 'mit', 'LICENSE-APACHE': 'apache', LICENSE: 'plain', 'dist/index.js': '' })
    expect(thirdPartyNotices([module], web)).toContain('plain\n\napache\n\nmit\n')
  })

  it('writes NOTICE, NOTICE.md and NOTICE.txt after the licence text under a NOTICE line', () => {
    const module = installPackage('apache', { LICENSE: 'licence', notice: 'the notice', 'dist/index.js': '' })
    expect(thirdPartyNotices([module], web)).toContain('\n\nlicence\n\nNOTICE:\nthe notice\n')
    const other = installPackage('other', { LICENSE: 'licence two', 'NOTICE.txt': 'notice two', 'dist/index.js': '' })
    expect(thirdPartyNotices([other], web)).toContain('licence two\n\nNOTICE:\nnotice two\n')
    const none = installPackage('none', { LICENSE: 'licence three', 'NOTICE.json': '{}', 'dist/index.js': '' })
    expect(thirdPartyNotices([none], web)).not.toContain('NOTICE:')
  })

  it('names the licence field when the package has no licence file', () => {
    const module = installPackage('bare', { 'README.md': 'readme', 'dist/index.js': '' }, { license: 'ISC' })
    expect(thirdPartyNotices([module], web)).toContain(`${RULE}\nbare 1.0.0\nLicense: ISC\n\nNo licence file in the package.\n`)
  })

  it('writes the committed Apache-2.0 text for an Apache-2.0 package without a licence file', () => {
    expect(APACHE_TEXT).toMatch(/^Apache License\s+Version 2\.0, January 2004\n/)
    const module = installPackage('icons', { 'dist/index.js': '' }, { license: 'Apache-2.0' })
    const text = thirdPartyNotices([module], web)
    expect(text).toContain(`${RULE}\nicons 1.0.0\nLicense: Apache-2.0\n\n${APACHE_TEXT}\n`)
    expect(text).not.toContain('No licence file in the package.')
  })

  it('keeps a package\'s own licence file over the committed text', () => {
    const module = installPackage('own-apache', { LICENSE: 'own apache text', 'dist/index.js': '' }, { license: 'Apache-2.0' })
    const text = thirdPartyNotices([module], web)
    expect(text).toContain('License: Apache-2.0\n\nown apache text\n')
    expect(text).not.toContain('Version 2.0, January 2004')
  })

  it.each([
    ['a repository string', { repository: 'https://example.org/repo' }, 'https://example.org/repo'],
    ['a repository object', { repository: { type: 'git', url: 'git+https://example.org/repo.git', directory: 'packages/x' } }, 'git+https://example.org/repo.git'],
    ['only a homepage', { repository: undefined }, 'https://example.org/home'],
  ])('names where the source is when the manifest has %s', (_, fields, source) => {
    const module = installPackage('pkg', { LICENSE: 'text', 'dist/index.js': '' }, { homepage: 'https://example.org/home', ...fields })
    expect(thirdPartyNotices([module], web)).toContain(`pkg 1.0.0\nLicense: MIT\nSource: ${source}\n\ntext\n`)
  })

  it.each([
    ['a newline', '\n'],
    ['a form feed', '\f'],
  ])('keeps each header field on its line when the manifest values hold %s', (_, control) => {
    const forged = `${control}${RULE}${control}forged 6.6.6${control}`
    const module = installPackage('pkg', { LICENSE: 'text', 'dist/index.js': '' }, {
      version: `1.0.0${forged}`,
      license: `MIT${forged}`,
      repository: `https://example.org/repo${control}\r\t${RULE}`,
    })
    const text = thirdPartyNotices([module], web)
    expect(text).toContain(`${RULE}\npkg 1.0.0 ${RULE} forged 6.6.6\nLicense: MIT ${RULE} forged 6.6.6\nSource: https://example.org/repo ${RULE}\n\ntext\n`)
    expect(text.split('\n').filter(line => line === RULE)).toHaveLength(1)
  })

  it('writes no source line when the manifest names no repository or homepage', () => {
    const module = installPackage('pkg', { LICENSE: 'text', 'dist/index.js': '' })
    expect(thirdPartyNotices([module], web)).toContain('pkg 1.0.0\nLicense: MIT\n\ntext\n')
  })

  it('lists named packages that have no module in the output', () => {
    installPackage('@iconify-json/carbon', { 'icons.json': '{}' }, { version: '1.2.28', license: 'Apache-2.0' })
    const text = thirdPartyNotices([], web, ['@iconify-json/carbon'])
    expect(text).toContain(`${RULE}\n@iconify-json/carbon 1.2.28\nLicense: Apache-2.0\n\n${APACHE_TEXT}\n`)
  })

  it('fails naming a listed package that is not installed', () => {
    expect(() => thirdPartyNotices([], web, ['@iconify-json/missing'])).toThrow('@iconify-json/missing')
  })

  it('skips packages that web/package.json takes from a directory and keeps the .tgz package', () => {
    const own = installPackage('sakka-cards', { LICENSE: 'own', 'dist/index.js': '' })
    const vendored = installPackage('mood-web', { LICENSE: 'MPL text', 'dist/index.js': '' }, { version: '0.2.1', license: 'MPL-2.0' })
    const text = thirdPartyNotices([own, vendored], web)
    expect(text).not.toContain('sakka-cards')
    expect(text).toContain('mood-web 0.2.1\nLicense: MPL-2.0\n\nMPL text')
  })

  it('writes one entry for two modules of a package and gives the same text on every run', () => {
    const zeta = installPackage('zeta', { LICENSE: 'z', 'dist/index.js': '', 'dist/b.js': '' })
    const alpha = installPackage('alpha', { LICENSE: 'a', 'dist/index.js': '' })
    const ids = [zeta, join(web, 'node_modules', 'zeta', 'dist', 'b.js'), alpha]
    const text = thirdPartyNotices(ids, web)
    expect(text.match(/^zeta 1\.0\.0$/gm)).toHaveLength(1)
    expect(text.indexOf('alpha 1.0.0')).toBeLessThan(text.indexOf('zeta 1.0.0'))
    expect(thirdPartyNotices([...ids].reverse(), web)).toBe(text)
    expect(text.startsWith(`${HEADER}\n\n${RULE}\n`)).toBe(true)
  })

  it('writes /*! comments of own source with the path relative to web/, and no other comment', () => {
    const file = join(web, 'src', 'webauthn.ts')
    writeFileSync(file, [
      '/*! Ported from thing 1.0, MIT',
      ' *',
      ' * Copyright (c) Someone',
      ' */',
      '/* plain block */',
      '// line comment',
      'export const x = 1',
    ].join('\n'))
    const plain = join(web, 'src', 'plain.ts')
    writeFileSync(plain, '/* plain */\n// line\nexport const y = 2\n')
    const text = thirdPartyNotices([file, plain], web)
    expect(text).toContain(`${RULE}\nsrc/webauthn.ts\n\nPorted from thing 1.0, MIT\n\nCopyright (c) Someone\n`)
    expect(text).not.toContain('plain block')
    expect(text).not.toContain('src/plain.ts')
  })

  it('fails with the module id when a package.json cannot be read, is not JSON, or names another package', () => {
    const missing = installPackage('missing', { 'dist/index.js': '' })
    rmSync(join(web, 'node_modules', 'missing', 'package.json'))
    expect(() => thirdPartyNotices([missing], web)).toThrow(missing)
    const broken = installPackage('broken', { 'dist/index.js': '' })
    writeFileSync(join(web, 'node_modules', 'broken', 'package.json'), '{ not json')
    expect(() => thirdPartyNotices([broken], web)).toThrow(broken)
    const renamed = installPackage('renamed', { 'dist/index.js': '' }, { name: 'other' })
    expect(() => thirdPartyNotices([renamed], web)).toThrow(renamed)
  })

  it.each(['null', '[]', '"text"', '42'])('fails with the module id when a package.json holds %s', (json) => {
    const module = installPackage('odd', { 'dist/index.js': '' })
    writeFileSync(join(web, 'node_modules', 'odd', 'package.json'), json)
    expect(() => thirdPartyNotices([module], web)).toThrow(module)
  })

  it('reads a package.json that starts with a byte order mark', () => {
    const module = installPackage('bom', { LICENSE: 'bom text', 'dist/index.js': '' })
    writeFileSync(join(web, 'node_modules', 'bom', 'package.json'), '﻿{"name":"bom","version":"2.0.0","license":"MIT"}')
    expect(thirdPartyNotices([module], web)).toContain('bom 2.0.0\nLicense: MIT\n\nbom text')
  })

  it('takes the package root from the path, not from a nested manifest that has a name', () => {
    installPackage('rxjs', { LICENSE: 'rx text', 'dist/ajax/index.js': '', 'dist/ajax/package.json': '{"name":"rxjs/ajax"}' })
    const text = thirdPartyNotices([join(web, 'node_modules', 'rxjs', 'dist', 'ajax', 'index.js')], web)
    expect(text).toContain('rxjs 1.0.0\nLicense: MIT\n\nrx text')
    expect(text).not.toContain('rxjs/ajax')
  })

  it('handles a query that contains a slash', () => {
    const module = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '' })
    expect(thirdPartyNotices([`${module}?foo=a/b`], web)).toContain('vue 1.0.0')
  })

  it('reads scoped packages in the pnpm store layout', () => {
    const store = pnpmPackage('@scope/name', '@scope+name@1.0.0', 'scoped text')
    expect(thirdPartyNotices([join(store, 'dist', 'index.js')], web)).toContain('@scope/name 1.0.0\nLicense: MIT\n\nscoped text')
  })

  it.skipIf(!symlinksWork)('reads a scoped package through a symlinked module id', () => {
    const store = pnpmPackage('@scope/name', '@scope+name@1.0.0', 'scoped text')
    mkdirSync(join(web, 'node_modules', '@scope'), { recursive: true })
    symlinkSync(store, join(web, 'node_modules', '@scope', 'name'), 'dir')
    expect(thirdPartyNotices([join(web, 'node_modules', '@scope', 'name', 'dist', 'index.js')], web)).toContain('@scope/name 1.0.0')
  })

  it.skipIf(!symlinksWork)('names a package by its real directory when a differently named alias links to it', () => {
    const store = pnpmPackage('bar', 'bar@1.0.0', 'bar text')
    symlinkSync(store, join(web, 'node_modules', 'foo'), 'dir')
    const text = thirdPartyNotices([join(web, 'node_modules', 'foo', 'dist', 'index.js')], web)
    expect(text).toContain('bar 1.0.0\nLicense: MIT\n\nbar text')
    expect(text).not.toContain('foo')
  })

  it.skipIf(!symlinksWork)('names own source files relative to web/ when web/ is reached through a symlink', () => {
    writeFileSync(join(web, 'src', 'webauthn.ts'), '/*! Notice */\nexport const x = 1\n')
    const link = join(root, 'web-link')
    symlinkSync(web, link, 'dir')
    expect(thirdPartyNotices([join(link, 'src', 'webauthn.ts')], link)).toContain(`${RULE}\nsrc/webauthn.ts\n\nNotice\n`)
  })

  it('keeps a bullet that is not comment decoration, and strips the decoration when every line has it', () => {
    const bullets = join(web, 'src', 'bullets.ts')
    writeFileSync(bullets, '/*! Terms:\n* first\nplain line\n*/\n')
    const decorated = join(web, 'src', 'decorated.ts')
    writeFileSync(decorated, '/*! Head\n * * kept star\n * body\n */\n')
    const text = thirdPartyNotices([bullets, decorated], web)
    expect(text).toContain('Terms:\n* first\nplain line\n')
    expect(text).toContain('Head\n* kept star\nbody\n')
  })

  it('scans only script and style source files for notices', () => {
    const wasm = join(web, 'src', 'blob.wasm')
    writeFileSync(wasm, '/*! not a notice */')
    const vue = join(web, 'src', 'App.vue')
    writeFileSync(vue, '<style>/*! vue notice */</style>')
    const text = thirdPartyNotices([wasm, `${vue}?vue&type=style`], web)
    expect(text).not.toContain('not a notice')
    expect(text).toContain('src/App.vue\n\nvue notice')
  })

  it('lists the notice of a stylesheet imported with a ?raw query', () => {
    const css = join(web, 'src', 'preview.css')
    writeFileSync(css, '/*! css notice */\n.a { color: red }\n')
    expect(thirdPartyNotices([`${css}?raw`], web)).toContain('src/preview.css\n\ncss notice')
  })

  it('skips virtual modules and ids that are not absolute paths without looking at the file system', () => {
    const file = join(web, 'src', 'real.ts')
    writeFileSync(file, '/*! a notice */\n')
    // A relative id would be found through the current directory. The temp
    // folder can be on another drive than the current directory, which no
    // relative path reaches, so this case runs from inside the fixture.
    const relativeId = join('src', 'real.ts')
    const cwd = process.cwd()
    process.chdir(web)
    try {
      expect(readFileSync(relativeId, 'utf8')).toContain('a notice')
      expect(thirdPartyNotices([relativeId, '\0vite/preload-helper.js', '\0plugin-vue:export-helper'], web)).toBe(`${HEADER}\n`)
    } finally {
      process.chdir(cwd)
    }
  })

  it('reads a virtual id that is the prefixed path of a real module', () => {
    const file = join(web, 'src', 'real.ts')
    writeFileSync(file, '/*! a notice */\n')
    const module = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '' })
    const text = thirdPartyNotices([`\0${file}`, `\0${module}?commonjs-proxy`], web)
    expect(text).toContain('src/real.ts\n\na notice')
    expect(text).toContain('vue 1.0.0')
  })
})

describe('thirdPartyLicenses', () => {
  type Emitted = { type: string, fileName: string, source: string }
  const run = (plugin: Plugin, bundle: object): Emitted[] => {
    const emitted: Emitted[] = []
    const generateBundle = plugin.generateBundle as unknown as (this: { emitFile(file: Emitted): void }, options: object, bundle: object) => void
    generateBundle.call({ emitFile: file => emitted.push(file) }, {}, bundle)
    return emitted
  }

  it('lists the packages it was given although no chunk has a module of theirs', () => {
    const { plugin } = thirdPartyLicenses(web, { packages: ['extra'] })
    installPackage('extra', { LICENSE: 'extra text' })
    expect(run(plugin, { 'assets/a.css': { type: 'asset' } })[0].source).toContain('extra 1.0.0\nLicense: MIT\n\nextra text\n')
  })

  it('lists every icon collection of web/uno.config.ts, through web/vite.config.ts', async () => {
    const { default: config } = await import('../vite.config')
    const resolved = await (config as unknown as (env: { command: string, mode: string }) => UserConfig | Promise<UserConfig>)({ command: 'build', mode: 'production' })
    const plugins = (resolved.plugins ?? []).flat(Infinity) as Plugin[]
    const plugin = plugins.find(candidate => candidate.name === 'third-party-licenses')
    expect(plugin).toBeDefined()
    const source = run(plugin as Plugin, {})[0].source
    expect(ICON_COLLECTIONS.length).toBeGreaterThan(0)
    for (const name of ICON_COLLECTIONS) expect(source).toMatch(new RegExp(`^@iconify-json/${name} \\S+\nLicense: `, 'm'))
  }, 60_000)

  it('emits third-party-licenses.txt for the modules of the output chunks, for builds only', () => {
    const { plugin } = thirdPartyLicenses(web)
    expect(plugin.apply).toBe('build')
    const module = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '' })
    const emitted = run(plugin, {
      'assets/a.js': { type: 'chunk', modules: { [module]: {} } },
      'assets/a.css': { type: 'asset' },
    })
    expect(emitted).toHaveLength(1)
    expect(emitted[0]).toMatchObject({ type: 'asset', fileName: 'third-party-licenses.txt' })
    expect(emitted[0].source).toContain('vue 1.0.0')
  })

  it('lists only the packages of the current build when one result serves two builds', () => {
    const { plugin } = thirdPartyLicenses(web)
    const first = installPackage('first-only', { LICENSE: 'first', 'dist/index.js': '' })
    const shared = installPackage('shared', { LICENSE: 'shared', 'dist/index.js': '' })
    run(plugin, { 'assets/a.js': { type: 'chunk', modules: { [first]: {}, [shared]: {} } } })
    const second = run(plugin, { 'assets/a.js': { type: 'chunk', modules: { [shared]: {} } } })[0].source
    expect(second).toContain('shared 1.0.0')
    expect(second).not.toContain('first-only')
  })

  it('keeps the packages of a worker that a later build does not rebuild, and replaces those of one that it does', () => {
    const { plugin, workerPlugins } = thirdPartyLicenses(web)
    const main = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '' })
    const cached = installPackage('cached-worker', { LICENSE: 'cached', 'dist/index.js': '' })
    const rebuilt = installPackage('rebuilt-worker', { LICENSE: 'rebuilt', 'dist/index.js': '' })
    const replacement = installPackage('replacement', { LICENSE: 'replacement', 'dist/index.js': '' })
    const worker = (entry: string, module: string): object => ({ 'assets/w.js': { type: 'chunk', isEntry: true, facadeModuleId: entry, modules: { [module]: {} } } })
    run(workerPlugins()[0], worker('/src/cached.js', cached))
    run(workerPlugins()[0], worker('/src/rebuilt.js', rebuilt))
    run(plugin, { 'assets/a.js': { type: 'chunk', modules: { [main]: {} } } })
    run(workerPlugins()[0], worker('/src/rebuilt.js', replacement))
    const second = run(plugin, { 'assets/a.js': { type: 'chunk', modules: { [main]: {} } } })[0].source
    expect(second).toContain('cached-worker 1.0.0')
    expect(second).toContain('replacement 1.0.0')
    expect(second).not.toContain('rebuilt-worker')
  })

  it('is registered in web/vite.config.ts for the main build and for worker builds', async () => {
    const { default: config } = await import('../vite.config')
    const resolved = await (config as unknown as (env: { command: string, mode: string }) => UserConfig | Promise<UserConfig>)({ command: 'build', mode: 'production' })
    const names = (plugins: unknown): string[] => (Array.isArray(plugins) ? plugins.flat(Infinity) : []).map(plugin => (plugin as { name?: string }).name ?? '')
    expect(names(resolved.plugins)).toContain('third-party-licenses')
    expect(names((resolved.worker?.plugins as (() => unknown) | undefined)?.())).toContain('third-party-licenses-worker')
  }, 60_000)

  describe('in a Vite build', () => {
    type BuildResult = { output: { fileName: string, source?: string | Uint8Array }[] }

    /** Builds `entry` in the temp web directory the way web/vite.config.ts wires the plugin, and returns the notices file. */
    async function noticesOf(entry: string): Promise<string> {
      installPackage('fake-worker-dep', { LICENSE: 'fake worker licence', 'index.js': 'export const x = 1' }, { type: 'module', main: 'index.js' })
      writeFileSync(join(web, 'worker.js'), "import { x } from 'fake-worker-dep'\nself.postMessage(x)\n")
      writeFileSync(join(web, 'entry.js'), entry)
      const { plugin, workerPlugins } = thirdPartyLicenses(web)
      const result = await build({
        root: web,
        configFile: false,
        logLevel: 'silent',
        mode: 'production',
        plugins: [plugin],
        worker: { format: 'es', plugins: workerPlugins },
        build: { write: false, outDir: join(root, 'out'), rollupOptions: { input: join(web, 'entry.js') } },
      }) as BuildResult | BuildResult[]
      const outputs = Array.isArray(result) ? result.flatMap(one => one.output) : result.output
      return String(outputs.find(file => file.fileName === 'third-party-licenses.txt')?.source)
    }

    it('lists a package imported only by a ?worker&url worker', async () => {
      expect(await noticesOf("import url from './worker.js?worker&url'\nconsole.log(url)\n")).toContain('fake-worker-dep 1.0.0\nLicense: MIT\n\nfake worker licence')
    }, 60_000)

    it('lists a package imported only by a new Worker(new URL()) worker', async () => {
      expect(await noticesOf("console.log(new Worker(new URL('./worker.js', import.meta.url), { type: 'module' }))\n")).toContain('fake-worker-dep 1.0.0\nLicense: MIT\n\nfake worker licence')
    }, 60_000)
  })

  it('lists packages that only a worker build imports', () => {
    const { plugin, workerPlugins } = thirdPartyLicenses(web)
    const main = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '' })
    const worker = installPackage('only-worker', { LICENSE: 'worker text', 'dist/index.js': '' })
    const [collector] = workerPlugins()
    run(collector, { 'assets/worker.js': { type: 'chunk', modules: { [worker]: {} } } })
    const source = run(plugin, { 'assets/a.js': { type: 'chunk', modules: { [main]: {} } } })[0].source
    expect(source).toContain('vue 1.0.0')
    expect(source).toContain('only-worker 1.0.0')
  })
})
