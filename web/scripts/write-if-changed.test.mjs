import { describe, it, expect, afterEach } from 'vitest'
import { mkdtempSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { writeIfChanged } from './write-if-changed.mjs'

const directories = []
function file(content) {
  const directory = mkdtempSync(join(tmpdir(), 'write-if-changed-'))
  directories.push(directory)
  const path = join(directory, 'contract.tb.ts')
  if (content !== undefined) {
    writeFileSync(path, content)
    // An hour old, so a rewrite shows in the modification time.
    const past = new Date(Date.now() - 3_600_000)
    utimesSync(path, past, past)
  }
  return path
}

afterEach(() => {
  for (const directory of directories.splice(0)) rmSync(directory, { recursive: true, force: true })
})

describe('writeIfChanged', () => {
  it('leaves a file with the same contents untouched', async () => {
    // engine/build.rs watches web/src: a newer modification time makes Cargo rebuild the engine.
    const path = file('export const A = 1\n')
    const before = statSync(path).mtimeMs
    expect(await writeIfChanged(path, 'export const A = 1\n')).toBe(false)
    expect(statSync(path).mtimeMs).toBe(before)
  })

  it('rewrites a file whose contents differ', async () => {
    const path = file('export const A = 1\n')
    expect(await writeIfChanged(path, 'export const A = 2\n')).toBe(true)
    expect(readFileSync(path, 'utf8')).toBe('export const A = 2\n')
  })

  it('creates a missing file', async () => {
    const path = file()
    expect(await writeIfChanged(path, 'export const A = 1\n')).toBe(true)
    expect(readFileSync(path, 'utf8')).toBe('export const A = 1\n')
  })
})
