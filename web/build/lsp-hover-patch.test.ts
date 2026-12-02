import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { lspHoverBelow, placeHoverBelow } from './lsp-hover-patch'

/** The codemirror-languageserver module this checkout bundles. */
const library = readFileSync(createRequire(import.meta.url).resolve('codemirror-languageserver'), 'utf8')

type Transform = (code: string, id: string) => { code: string } | undefined

describe('placeHoverBelow', () => {
  it('places the installed library\'s hover tooltip below the word', () => {
    const patched = placeHoverBelow(library)
    expect(patched).toContain('above: false')
    expect(patched).not.toMatch(/\babove: true\b/)
  })

  it('also applies to the library as the dev server pre-bundles it, without a trailing comma', () => {
    expect(placeHoverBelow('return {\n  create: (view) => ({ dom }),\n  above: true\n};')).toContain('above: false\n')
  })

  it.each([
    ['no hover tooltip position', 'return { pos, end };', 0],
    ['two of them', 'a = { above: true }; b = { above: true };', 2],
  ])('fails when the library has %s', (_, code, found) => {
    expect(() => placeHoverBelow(code)).toThrow(`found ${found}`)
  })
})

describe('lspHoverBelow', () => {
  it('patches the library as built from node_modules and as pre-bundled by the dev server, and nothing else', () => {
    const transform = lspHoverBelow().transform as unknown as Transform
    const code = 'x = { above: true };'
    expect(transform(code, 'D:/web/node_modules/.pnpm/codemirror-languageserver@1.22.1/node_modules/codemirror-languageserver/dist/index.js')?.code)
      .toBe('x = { above: false };')
    expect(transform(code, '/web/node_modules/.vite/deps/codemirror-languageserver.js?v=1a2b')?.code).toBe('x = { above: false };')
    expect(transform(code, '/web/src/editor/lspClient.ts')).toBeUndefined()
  })

  it('fails a build that bundled nothing it patched', () => {
    const plugin = lspHoverBelow()
    const generateBundle = plugin.generateBundle as unknown as (this: { error(message: string): never }) => void
    const context = { error(message: string): never { throw new Error(message) } }
    expect(() => generateBundle.call(context)).toThrow('was not patched')
    ;(plugin.transform as unknown as Transform)('x = { above: true };', '/node_modules/codemirror-languageserver/dist/index.js')
    expect(() => generateBundle.call(context)).not.toThrow()
  })
})

describe('codemirror-languageserver', () => {
  // Vite replaces `marked` with src/editor/lspMarkdown.ts, which shows HTML in
  // docs as text. A version that renders Markdown some other way would insert
  // the docs' HTML into the tooltip as it is.
  it('renders Markdown docs only through the marked import', () => {
    expect(library.match(/^import .* from ['"]([^'"]+)['"];?$/gm)?.map(line => /from ['"]([^'"]+)['"]/.exec(line)![1]))
      .toEqual(['@codemirror/lint', '@codemirror/state', '@codemirror/view', 'vscode-languageserver-protocol', 'marked', '@codemirror/autocomplete'])
    expect(library).toContain('value: await marked.parse(contents.value),')
  })
})
