import { afterEach, describe, it, expect } from 'vitest'
import { EditorState } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import fc from 'fast-check'
import { ensureSakkaImport } from './ensureImport'

const views: EditorView[] = []
afterEach(() => { views.splice(0).forEach(view => view.destroy()) })

/** Use real transactions so tests also verify CodeMirror applies the change. */
function mockView(initialDoc: string) {
  let dispatches = 0
  const view = new EditorView({
    state: EditorState.create({ doc: initialDoc }),
    dispatchTransactions(transactions, editor) {
      dispatches += transactions.length
      editor.update(transactions)
    },
  })
  views.push(view)
  return {
    view,
    get dispatches() { return dispatches },
    get doc() { return view.state.doc.toString() },
  }
}

describe('ensureSakkaImport', () => {
  it('appends to existing import line when symbol is missing', () => {
    const view = mockView('#import "sakka.typ": wikilink\n\nHello')
    ensureSakkaImport(view.view, 'media')
    expect(view.doc).toContain('#import "sakka.typ": wikilink, media')
  })

  it('does nothing when symbol is already imported', () => {
    const view = mockView('#import "sakka.typ": wikilink, media\n\nHello')
    ensureSakkaImport(view.view, 'media')
    expect(view.dispatches).toBe(0)
  })

  it('prepends import line when no import exists', () => {
    const view = mockView('Hello world\n')
    ensureSakkaImport(view.view, 'media')
    expect(view.doc).toMatch(/^#import "sakka\.typ": media\n/)
  })

  it('handles multiple existing imports correctly', () => {
    const view = mockView('#import "sakka.typ": youtube, accordion, sort-table\n\n')
    ensureSakkaImport(view.view, 'spoiler')
    expect(view.doc).toContain('youtube, accordion, sort-table, spoiler')
  })

  it('does not duplicate when called twice', () => {
    const view = mockView('#import "sakka.typ": wikilink\n')
    ensureSakkaImport(view.view, 'media')
    ensureSakkaImport(view.view, 'media')
    const count = (view.doc.match(/media/g) || []).length
    expect(count).toBe(1)
  })

  it('handles hyphenated names like sort-table', () => {
    const view = mockView('#import "sakka.typ": media\n')
    ensureSakkaImport(view.view, 'sort-table')
    expect(view.doc).toContain('media, sort-table')
  })

  // ── Property tests ────────────────────────────────────────────────

  it('prop: never throws on arbitrary symbol names', () => {
    fc.assert(fc.property(fc.string(), (symbol) => {
      const view = mockView('#import "sakka.typ": media\nHello')
      expect(() => ensureSakkaImport(view.view, symbol)).not.toThrow()
    }))
  })

  it('prop: import always present after call', () => {
    fc.assert(fc.property(
      fc.stringMatching(/^[a-z][a-z-]{0,15}$/),
      (symbol) => {
        const view = mockView('Hello world\n')
        ensureSakkaImport(view.view, symbol)
        expect(view.doc).toContain(symbol)
        expect(view.doc).toContain('#import "sakka.typ"')
      },
    ))
  })

  it('prop: idempotent — calling twice doesn\'t duplicate', () => {
    fc.assert(fc.property(
      fc.stringMatching(/^[a-z][a-z-]{0,10}$/),
      (symbol) => {
        const view = mockView('#import "sakka.typ": media\n')
        ensureSakkaImport(view.view, symbol)
        const afterFirst = view.doc
        ensureSakkaImport(view.view, symbol)
        expect(view.doc).toBe(afterFirst)
      },
    ))
  })
})
