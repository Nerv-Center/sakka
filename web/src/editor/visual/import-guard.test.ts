import { describe, expect, it, vi } from 'vitest'
import { breaksSakkaImport } from './import-guard'
import { projectionFixture } from './test-projections'
import type { Projection, RawEdit } from './types'

// '#import "sakka.typ": media\n\nFirst\n\n#media("cat.png")\n\nSecond': the import is bytes 0 to 26, the picture 35 to 52.
const { body, projection } = projectionFixture('media-upload-one')
const edit = (from: number, to: number, insert: string): RawEdit => ({ range: { from, to }, expected: body.slice(from, to), insert })

describe('the sakka.typ import guard', () => {
  it('lets edits away from the import through', () => {
    expect(breaksSakkaImport(projection, body, [edit(28, 33, 'Changed')])).toBe(false)
    expect(breaksSakkaImport(projection, body, [edit(28, 28, 'X')])).toBe(false)
  })
  it('refuses text glued to either end of the import line', () => {
    expect(breaksSakkaImport(projection, body, [edit(26, 26, 'X')])).toBe(true)
    expect(breaksSakkaImport(projection, body, [edit(0, 0, 'X')])).toBe(true)
    expect(breaksSakkaImport(projection, body, [edit(26, 28, '')])).toBe(true)
  })
  it('lets a new line before or after the import and a new name in its list through', () => {
    expect(breaksSakkaImport(projection, body, [edit(0, 0, 'Intro\n\n')])).toBe(false)
    expect(breaksSakkaImport(projection, body, [edit(26, 26, '\n\nNote')])).toBe(false)
    expect(breaksSakkaImport(projection, body, [edit(26, 26, ', youtube')])).toBe(false)
  })
  it('refuses an edit inside the import', () => {
    expect(breaksSakkaImport(projection, body, [edit(8, 10, '')])).toBe(true)
    expect(breaksSakkaImport(projection, body, [edit(20, 20, 'x')])).toBe(true)
  })
  it('removes the whole import only once no picture needs it', () => {
    expect(breaksSakkaImport(projection, body, [edit(0, 28, '')])).toBe(true)
    expect(breaksSakkaImport(projection, body, [edit(0, 28, ''), edit(33, 52, '')])).toBe(false)
  })
  it('encodes the body only for an edit that reaches the import', () => {
    const encode = vi.spyOn(TextEncoder.prototype, 'encode')
    try {
      breaksSakkaImport(projection, body, [edit(28, 33, 'Changed')])
      expect(encode.mock.calls.filter(([text]) => text === body)).toHaveLength(0)
      breaksSakkaImport(projection, body, [edit(26, 26, '\n\nNote')])
      expect(encode.mock.calls.filter(([text]) => text === body)).toHaveLength(1)
    } finally { encode.mockRestore() }
  })
})

describe('removing an import of other names', () => {
  /** `Intro`, the import of `items`, `More` and `call`, each a block of its own; the import takes the blank line after it. */
  function post(items: string, call: string) {
    const parts = ['Intro', `#import "sakka.typ": ${items}`, 'More', call], text = parts.join('\n\n')
    const at = (index: number) => parts.slice(0, index).reduce((sum, part) => sum + part.length + 2, 0)
    const names = items.split(',').map(name => name.trim())
    const shown: Projection = { revision: 0, mode: 'visual', byteLength: text.length, diagnostics: [], nodes: [
      { kind: 'editable', range: { from: 0, to: 5 }, text: 'Intro' }, { kind: 'opaque', range: { from: 5, to: 7 }, reason: 'paragraph_separator' },
      { kind: 'opaque', range: { from: at(1), to: at(2) }, reason: 'unsupported_syntax' },
      { kind: 'editable', range: { from: at(2), to: at(2) + 4 }, text: 'More' }, { kind: 'opaque', range: { from: at(2) + 4, to: at(3) }, reason: 'paragraph_separator' },
      call.startsWith('#') ? { kind: 'opaque', range: { from: at(3), to: text.length }, reason: 'unsupported_syntax' } : { kind: 'editable', range: { from: at(3), to: text.length }, text: call }],
      sakkaImport: { range: { from: at(1), to: at(2) - 2 }, itemsEnd: at(2) - 2, names: names.filter(name => name !== '*'), wildcard: names.includes('*') } }
    // Backspace at the start of More joins it to Intro across the import; the second edit also deletes the last block.
    const join: RawEdit = { range: { from: 5, to: at(2) }, expected: text.slice(5, at(2)), insert: '' }
    const last: RawEdit = { range: { from: at(2) + 4, to: text.length }, expected: text.slice(at(2) + 4), insert: '' }
    return { text, shown, join, last }
  }
  it.each([
    ['accordion', '#accordion("Q", [A])'],
    ['web-img, spoiler', '#web-img("https://example.com/a.png")'],
    ['*', '#spoiler[Both guards]'],
    ['spoiler', '#show: spoiler'],
    ['media', '#let pic = media("a.png")'],
    ['accordion', '#{ accordion("Q", [A]) }'],
    ['web', '#web-img("a.png")'],
  ])('refuses it while Typst it may bind is left (%s)', (items, call) => {
    const { text, shown, join, last } = post(items, call)
    expect(breaksSakkaImport(shown, text, [join])).toBe(true)
    expect(breaksSakkaImport(shown, text, [join, last])).toBe(false)
  })
  it('allows it when only prose is left', () => {
    for (const items of ['*', 'accordion']) {
      const { text, shown, join } = post(items, 'Plain')
      expect(breaksSakkaImport(shown, text, [join])).toBe(false)
    }
  })
})
