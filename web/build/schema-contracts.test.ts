import { describe, expect, it } from 'vitest'
import { readFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { dirname, resolve } from 'node:path'
import ts from 'typescript'
import { schema2typebox } from 'schema2typebox'
import { Value } from '@sinclair/typebox/value'
import * as TypeBox from '@sinclair/typebox'
import type { TSchema } from '@sinclair/typebox'
import { normalizeSchema } from '../scripts/schema-contracts.mjs'

async function generatedContract() {
  const source = JSON.parse(await readFile(resolve(dirname(fileURLToPath(import.meta.url)), '../../engine/schema/page_document.json'), 'utf8'))
  const code = await schema2typebox({ input: JSON.stringify(normalizeSchema(source)) })
  const js = ts.transpileModule(code, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText
  const exports: Record<string, TSchema> = {}
  // The generator output is trusted local TypeScript, executed only in this
  // regression test to exercise its actual TypeBox contract.
  new Function('require', 'exports', js)((name: string) => {
    if (name === '@sinclair/typebox') return TypeBox
    if (name === '@sinclair/typebox/value') return { Value }
    throw new Error(`Unexpected generator import: ${name}`)
  }, exports)
  return exports.PageDocument!
}
const common = { id: 'section-1', name: 'Section', css: '', css_enabled: false, script: null, script_enabled: false }
const variants = [
  { type: 'hero', title: 'Hero', subtitle: 'Body', cta_text: 'Read', cta_url: '/read', hero_image: '', hero_style: 'split' },
  { type: 'gallery', title: 'Gallery', images: [{ src: 'image.png', alt: 'Image', caption: 'Caption' }] },
  { type: 'text', title: 'Text', body: '<p>Body</p>' },
  { type: 'buttons', title: 'Buttons', body: 'Body', items: [{ label: 'Download', url: '/download' }] },
  { type: 'posts', title: 'Posts', source: 'recent', count: 6, space: null, slugs: [], layout: 'cards' },
  { type: 'spaces', title: 'Spaces', count: 6, layout: 'cards', card_style: 'standard' },
]
describe('flattened discriminated schema generation', () => {
  it('validates and retains every authored variant through Value.Clean', async () => {
    const schema = await generatedContract()
    for (const variant of variants) {
      const document = { version: 1, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false, sections: [{ ...common, ...variant }] }
      expect(Value.Check(schema, document), variant.type).toBe(true)
      expect(Value.Clean(schema, structuredClone(document)), variant.type).toEqual(document)
    }
  })
  it('rejects an unknown discriminator instead of accepting only common fields', async () => {
    const schema = await generatedContract()
    expect(Value.Check(schema, { version: 1, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false, sections: [{ ...common, type: 'unknown' }] })).toBe(false)
  })
})
