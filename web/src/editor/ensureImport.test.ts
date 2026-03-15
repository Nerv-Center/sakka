import { describe, it, expect, vi } from 'vitest'
import { ensureSakkaImport } from './ensureImport'

/** Minimal mock of EditorView that tracks dispatched changes. */
function mockView(initialDoc: string) {
  let doc = initialDoc
  const dispatches: Array<{ from: number; to: number; insert: string }> = []
  return {
    state: {
      doc: {
        toString: () => doc,
      },
    },
    dispatch(tr: { changes: { from: number; to: number; insert: string } }) {
      dispatches.push(tr.changes)
      // Apply the change to the doc so subsequent calls see the update
      doc = doc.slice(0, tr.changes.from) + tr.changes.insert + doc.slice(tr.changes.to)
    },
    dispatches,
    get doc() { return doc },
  }
}

describe('ensureSakkaImport', () => {
  it('appends to existing import line when symbol is missing', () => {
    const view = mockView('#import "sakka.typ": wikilink\n\nHello')
    ensureSakkaImport(view as any, 'media')
    expect(view.doc).toContain('#import "sakka.typ": wikilink, media')
  })

  it('does nothing when symbol is already imported', () => {
    const view = mockView('#import "sakka.typ": wikilink, media\n\nHello')
    ensureSakkaImport(view as any, 'media')
    expect(view.dispatches).toHaveLength(0)
  })

  it('prepends import line when no import exists', () => {
    const view = mockView('Hello world\n')
    ensureSakkaImport(view as any, 'media')
    expect(view.doc).toMatch(/^#import "sakka\.typ": media\n/)
  })

  it('handles multiple existing imports correctly', () => {
    const view = mockView('#import "sakka.typ": youtube, accordion, sort-table\n\n')
    ensureSakkaImport(view as any, 'spoiler')
    expect(view.doc).toContain('youtube, accordion, sort-table, spoiler')
  })

  it('does not duplicate when called twice', () => {
    const view = mockView('#import "sakka.typ": wikilink\n')
    ensureSakkaImport(view as any, 'media')
    ensureSakkaImport(view as any, 'media')
    const count = (view.doc.match(/media/g) || []).length
    expect(count).toBe(1)
  })

  it('handles hyphenated names like sort-table', () => {
    const view = mockView('#import "sakka.typ": media\n')
    ensureSakkaImport(view as any, 'sort-table')
    expect(view.doc).toContain('media, sort-table')
  })
})
