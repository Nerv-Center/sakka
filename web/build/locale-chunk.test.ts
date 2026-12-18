// @vitest-environment node
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { LOCALE_CHUNK_FILES } from './locale-chunk'

describe('locale chunk', () => {
  it('holds every locale file merged into the app messages', () => {
    const source = readFileSync(new URL('../src/i18n/messages.ts', import.meta.url), 'utf8')
    const merged = [...source.matchAll(/from '\.\/locales\/([^']+\.json)'/g)].map(match => match[1])
    expect(merged).toContain('en.json')
    expect([...LOCALE_CHUNK_FILES].sort()).toEqual(merged.sort())
  })
})
