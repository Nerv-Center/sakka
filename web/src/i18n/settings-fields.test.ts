import { describe, it, expect } from 'vitest'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { dirname, resolve } from 'node:path'
import { SETTINGS_MANIFEST } from '@/api/generated/settings-manifest'
import { isRowKey, enumOptions } from '@/settings/manifest'

const __dirname = dirname(fileURLToPath(import.meta.url))
const en = JSON.parse(readFileSync(resolve(__dirname, './locales/en.json'), 'utf8')) as Record<string, unknown>

type Tree = Record<string, unknown>

function lookup(tree: Tree, path: string[]): unknown {
  let node: unknown = tree
  for (const part of path) {
    if (typeof node !== 'object' || node === null) return undefined
    node = (node as Tree)[part]
  }
  return node
}

const fields = (en as Tree).settings as Tree
const fieldsTree = (fields.fields ?? {}) as Tree

/**
 * Pages convert one at a time, so this test grows with a per-task allowlist
 * of sections whose keys must be covered. Task 17 replaces the allowlist
 * with "every row key".
 */
const COVERED_SECTIONS = ['general', 'registration', 'media']

describe('settings.fields coverage', () => {
  const keys = SETTINGS_MANIFEST.filter(e => isRowKey(e) && COVERED_SECTIONS.includes(e.section))
  it('has at least one key to check', () => expect(keys.length).toBeGreaterThan(0))
  for (const entry of keys) {
    it(`${entry.key} has a label`, () => {
      expect(typeof lookup(fieldsTree, [...entry.key.split('.'), 'label'])).toBe('string')
    })
    if (entry.type.kind === 'enum') {
      it(`${entry.key} has every option label`, () => {
        for (const v of enumOptions(entry)) {
          expect(typeof lookup(fieldsTree, [...entry.key.split('.'), 'options', v === '' ? 'none' : v])).toBe('string')
        }
      })
    }
  }
})
