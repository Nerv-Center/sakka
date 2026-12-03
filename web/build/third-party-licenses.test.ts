import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { thirdPartyLicenses, thirdPartyNotices } from './third-party-licenses'

const HEADER = 'Third-party code included in the sakka web frontend, with its licences.'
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

describe('thirdPartyNotices', () => {
  it('finds the package root through a nested package.json that has no name', () => {
    const module = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '', 'dist/package.json': '{"type":"module"}' })
    const text = thirdPartyNotices([module], web)
    expect(text).toContain(`${RULE}\nvue 1.0.0\nLicense: MIT\n\nVue licence text\n`)
  })

  it('strips the query and the virtual module prefix from module ids', () => {
    const module = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '' })
    expect(thirdPartyNotices([`\0${module}?commonjs-proxy`], web)).toContain('vue 1.0.0')
  })

  it.each(['LICENSE', 'LICENSE.md', 'licence.txt', 'COPYING'])('reads the licence text from %s', (file) => {
    const module = installPackage('pkg', { [file]: `text of ${file}`, 'dist/index.js': '' })
    expect(thirdPartyNotices([module], web)).toContain(`text of ${file}`)
  })

  it('prefers an exact LICENSE over other licence-like names', () => {
    const module = installPackage('pkg', { 'LICENSE-APACHE': 'apache', LICENSE: 'plain', 'dist/index.js': '' })
    const text = thirdPartyNotices([module], web)
    expect(text).toContain('plain')
    expect(text).not.toContain('apache')
  })

  it('names the licence field when the package has no licence file', () => {
    const module = installPackage('bare', { 'README.md': 'readme', 'dist/index.js': '' }, { license: 'ISC' })
    expect(thirdPartyNotices([module], web)).toContain(`${RULE}\nbare 1.0.0\nLicense: ISC\n\nNo licence file in the package.\n`)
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

  it('ignores virtual modules that are not files', () => {
    expect(thirdPartyNotices(['\0vite/preload-helper.js'], web)).toBe(`${HEADER}\n`)
  })
})

describe('thirdPartyLicenses', () => {
  it('emits third-party-licenses.txt for the modules of the output chunks, for builds only', () => {
    const plugin = thirdPartyLicenses(web)
    expect(plugin.apply).toBe('build')
    const module = installPackage('vue', { LICENSE: 'Vue licence text', 'dist/index.js': '' })
    type Emitted = { type: string, fileName: string, source: string }
    const emitted: Emitted[] = []
    const generateBundle = plugin.generateBundle as unknown as (this: { emitFile(file: Emitted): void }, options: object, bundle: object) => void
    generateBundle.call({ emitFile: file => emitted.push(file) }, {}, {
      'assets/a.js': { type: 'chunk', modules: { [module]: {} } },
      'assets/a.css': { type: 'asset' },
    })
    expect(emitted).toHaveLength(1)
    expect(emitted[0]).toMatchObject({ type: 'asset', fileName: 'third-party-licenses.txt' })
    expect(emitted[0].source).toContain('vue 1.0.0')
  })
})
