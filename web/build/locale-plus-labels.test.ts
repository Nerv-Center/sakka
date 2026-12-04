// @vitest-environment node
import { describe, expect, it } from 'vitest'
import { readdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const locales = resolve(__dirname, '../src/i18n/locales')
// An input placeholder, not a button label.
const allowed = new Set(['en.json:editor.head.tagPlaceholder'])

function plusValues(value: unknown, path: string[], file: string, found: string[]) {
  if (typeof value === 'string') {
    const key = path.join('.')
    if (value.startsWith('+ ') && !allowed.has(`${file}:${key}`)) found.push(`${file}:${key} = ${JSON.stringify(value)}`)
  } else if (value && typeof value === 'object') {
    for (const [name, child] of Object.entries(value)) plusValues(child, [...path, name], file, found)
  }
}

describe('locale labels', () => {
  it('carry no typed "+ " in front of a label', () => {
    const found: string[] = []
    for (const file of readdirSync(locales).filter(name => name.endsWith('.json')))
      plusValues(JSON.parse(readFileSync(resolve(locales, file), 'utf-8')), [], file, found)
    expect(found).toEqual([])
  })
})
