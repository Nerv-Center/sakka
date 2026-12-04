// @vitest-environment node
import { readdirSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { devWatch } from './dev-watch'

const webDir = fileURLToPath(new URL('..', import.meta.url))
const TEST_FILE = /\.test\.[cm]?[jt]sx?$/

function filesUnder(directory: string): string[] {
  return readdirSync(directory, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => path.join(entry.parentPath, entry.name))
}

// Read once: every file stat goes over WSL's /mnt mount.
const srcFiles = filesUnder(path.join(webDir, 'src'))

function ignoredBy(env: Record<string, string>): (file: string) => boolean {
  const options = devWatch(webDir, env)
  const matchers = options?.ignored
  if (!Array.isArray(matchers)) throw new Error('expected a list of ignore matchers')
  return (file) => matchers.some((matcher) => typeof matcher === 'function' && matcher(file))
}

describe('devWatch', () => {
  it('leaves the watcher alone outside the dev container', () => {
    expect(devWatch(webDir, {})).toBeUndefined()
  })

  it('polls every second in the dev container', () => {
    expect(devWatch(webDir, { SAKKA_VITE_POLL: '1' })).toMatchObject({ usePolling: true, interval: 1000 })
  })

  it('ignores no file the dev server serves from src, nor its directories', () => {
    const ignored = ignoredBy({ SAKKA_VITE_POLL: '1' })
    const served = srcFiles
      .filter((file) => /\.(ts|vue|css|json)$/.test(file) && !TEST_FILE.test(file))
    expect(served.length).toBeGreaterThan(500)
    for (const file of served) {
      expect(ignored(file), file).toBe(false)
      for (let dir = path.dirname(file); dir.length >= webDir.length - 1; dir = path.dirname(dir)) {
        expect(ignored(dir), dir).toBe(false)
      }
    }
  })

  it('ignores the tests under src', () => {
    const ignored = ignoredBy({ SAKKA_VITE_POLL: '1' })
    const tests = srcFiles.filter((file) => TEST_FILE.test(file))
    expect(tests.length).toBeGreaterThan(100)
    for (const file of tests) expect(ignored(file), file).toBe(true)
  })

  it('watches index.html, public, build and the config files', () => {
    const ignored = ignoredBy({ SAKKA_VITE_POLL: '1' })
    for (const name of ['index.html', 'public/favicon.svg', 'build/locale-messages.ts', 'build/dev-watch.ts',
      'vite.config.ts', 'uno.config.ts', 'package.json', 'tsconfig.app.json', 'env.d.ts']) {
      expect(ignored(path.join(webDir, name)), name).toBe(false)
    }
  })

  it('ignores the directories the dev server does not serve', () => {
    const ignored = ignoredBy({ SAKKA_VITE_POLL: '1' })
    for (const name of ['dist', 'e2e', 'scripts', 'test', 'vendor', 'test-results', 'playwright-report']) {
      expect(ignored(path.join(webDir, name)), name).toBe(true)
      expect(ignored(path.join(webDir, name, 'a', 'file.ts')), name).toBe(true)
    }
  })

  it('leaves files outside web alone', () => {
    const ignored = ignoredBy({ SAKKA_VITE_POLL: '1' })
    expect(ignored(path.join(webDir, '..', 'engine', 'scaffold', 'card-animations.css'))).toBe(false)
    expect(ignored(path.join(webDir, '..', 'test', 'x.test.ts'))).toBe(false)
  })
})
