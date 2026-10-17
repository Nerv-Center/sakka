import { describe, expect, it } from 'vitest'
import { readFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { dirname, resolve } from 'node:path'
import ts from 'typescript'
import { schema2typebox } from 'schema2typebox'
import { Value } from '@sinclair/typebox/value'
import * as TypeBox from '@sinclair/typebox'
import type { TSchema } from '@sinclair/typebox'
import { recursiveContract, hasRecursiveReferences } from '../scripts/recursive-contracts.mjs'
import { normalizeSchema } from '../scripts/schema-contracts.mjs'

async function generatedContract() {
  const source = JSON.parse(await readFile(resolve(dirname(fileURLToPath(import.meta.url)), '../../engine/schema/page_document.json'), 'utf8'))
  const normalized = normalizeSchema(source)
  const code = hasRecursiveReferences(normalized) ? recursiveContract(normalized) : await schema2typebox({ input: JSON.stringify(normalized) })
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
const common = { band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, style: '', reveal: 'none', id: 'section-1', name: 'Section', css: '', css_enabled: false, script: null, script_enabled: false }

it('preserves and validates typed link maps inside recursive sections', async () => {
  const schema = await generatedContract()
  const link = { target: { kind: 'page', scope: { kind: 'this_space' }, key: '5f85155d-0edc-45f9-a6a7-8ecaaab052dd' } }
  const document = { version: 3, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false,
    sections: [{ ...common, type: 'text', title: '', body: '<a href="#sakka-link-cast">Cast</a>', links: { cast: link } }] }
  expect(Value.Check(schema, document)).toBe(true)
  expect(Value.Clean(schema, structuredClone(document))).toEqual(document)
  link.target.kind = 'unsupported'
  expect(Value.Check(schema, document)).toBe(false)
})

it('fails closed on recursive schema constraints the generator cannot preserve', () => {
  expect(() => recursiveContract({ title: 'Tree', type: 'object', properties: {}, unevaluatedProperties: false })).toThrow('Unsupported recursive schema keyword')
  expect(() => recursiveContract({ title: 'Tree', oneOf: [{ type: 'string' }, { type: 'string', minLength: 2 }] })).toThrow('distinct type tags')
  expect(() => recursiveContract({ title: 'Tree', type: 'object', properties: { id: { type: 'string' } }, additionalProperties: { type: 'integer' } })).toThrow('pure record')
})
it('supports required kind discriminators without weakening overlapping oneOf', () => {
  const variants = ['space', 'page'].map(kind => ({ type: 'object', properties: { kind: { const: kind } }, required: ['kind'] }))
  expect(recursiveContract({ title: 'Target', oneOf: variants })).toContain('Type.Literal("space")')
  expect(() => recursiveContract({ title: 'Target', oneOf: variants.map(v => ({ ...v, required: [] })) })).toThrow('distinct type tags')
})
const variants = [
  { type: 'hero', layers: [], buttons: [], title: 'Hero', subtitle: 'Body', cta_text: 'Read', cta_url: '/read', hero_image: '', hero_style: 'split', background_video: 'hero.mp4', video_poster: 'poster.png', video_autoplay: false, video_loop: true },
  { type: 'carousel', title: 'Cast', slides: [{ id: 'one', title: 'One', heading_image: 'heading.png', details: [{ label: 'Species', value: 'Human' }], body: '', image: 'one.png', mobile_image: 'small.png', alt: '', thumbnail: '', url: '', label: '' }], loop_slides: true, autoplay: false, interval: 5000 },
  { type: 'video', title: 'Trailer', url: '', poster: '', presentation: 'overlay' },
  { type: 'tabs', title: 'Extra', tabs: [{ id: 'story', label: 'Story', sections: [{ ...common, id: 'nested', type: 'text', title: '', body: 'Story' }] }] },
  { type: 'gallery', title: 'Gallery', images: [{ src: 'image.png', alt: 'Image', caption: 'Caption', url: '' }] },
  { type: 'text', title: 'Text', body: '<p>Body</p>' },
  { type: 'buttons', title: 'Buttons', body: 'Body', items: [{ label: 'Download', url: '/download', image: '' }] },
  { type: 'posts', pagination: false, title: 'Posts', source: 'recent', count: 6, space: null, slugs: [], allocation: 'independent', presentation: { kind: 'cards', layout: 'cards' } },
  { type: 'masthead' },
  { type: 'featured_posts', source: 'recent', limit: 5, slugs: [], hero_style: '', decorator: '', top_bar: false, sidebar_bg: 'transparent', hero_image: '', mascot_size: 'lg', mascot_layer: 'behind', mascot_anchor: 'bottom-right', mascot_flip: false },
  { type: 'spaces', title: 'Spaces', count: 6, layout: 'cards', card_style: 'standard' },
]
describe('flattened discriminated schema generation', () => {
  it('validates and retains every authored variant through Value.Clean', async () => {
    const schema = await generatedContract()
    for (const variant of variants) {
      const document = { version: 2, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false, sections: [{ ...common, ...variant }] }
      expect(Value.Check(schema, document), variant.type).toBe(true)
      expect(Value.Clean(schema, structuredClone(document)), variant.type).toEqual(document)
    }
  })
  it('rejects an unknown discriminator instead of accepting only common fields', async () => {
    const schema = await generatedContract()
    expect(Value.Check(schema, { version: 2, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false, sections: [{ ...common, type: 'unknown' }] })).toBe(false)
  })
})


it('rejects invalid nested values and preserves nested discriminated content', async () => {
  const schema = await generatedContract()
  const nested = { ...common, type: 'tabs', title: '', tabs: [{ id: 'a', label: 'A', sections: [{ ...common, id: 'child', type: 'text', title: '', body: 'Story' }] }] }
  const doc = { version: 2, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false, sections: [nested] }
  expect(Value.Check(schema, doc)).toBe(true)
  expect(Value.Clean(schema, structuredClone(doc))).toEqual(doc)
  nested.tabs[0]!.sections[0]!.type = 'unsupported'
  expect(Value.Check(schema, doc)).toBe(false)
})
