// @vitest-environment node
import { describe, it, expect, afterEach } from 'vitest'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { licenceText } from './vendor-hljs-license.mjs'

const directories = []
afterEach(() => {
  for (const directory of directories.splice(0)) rmSync(directory, { recursive: true, force: true })
})

function fakePackage(version, licence) {
  const directory = mkdtempSync(join(tmpdir(), 'hljs-'))
  directories.push(directory)
  writeFileSync(join(directory, 'package.json'), JSON.stringify({ name: 'highlight.js', version }))
  writeFileSync(join(directory, 'LICENSE'), licence)
  return directory
}

describe('licenceText', () => {
  it('names the version, then gives the package\'s LICENSE text', () => {
    const text = licenceText(fakePackage('9.8.7', 'BSD 3-Clause License\r\n\r\nCopyright (c) Someone.\r\n'))
    expect(text).toBe('highlight.js 9.8.7\n\nBSD 3-Clause License\n\nCopyright (c) Someone.\n')
  })

  it('matches the committed file beside the vendored bundle', () => {
    const committed = readFileSync(fileURLToPath(new URL('../../engine/scaffold/themes/vanilla-base/static/highlight.LICENSE.txt', import.meta.url)), 'utf8')
    const [heading, ...rest] = committed.split('\n\n')
    expect(heading).toMatch(/^highlight\.js [0-9]+\.[0-9]+\.[0-9]+$/)
    const installed = readFileSync(fileURLToPath(new URL('../node_modules/highlight.js/LICENSE', import.meta.url)), 'utf8')
    expect(rest.join('\n\n')).toBe(`${installed.replace(/\r\n?/g, '\n').trim()}\n`)
  })
})
