import { afterEach, describe, it, expect, vi } from 'vitest'
import { makeWikilinkSource, rankNotes } from './wikilinkAutocomplete'
import { CompletionContext, type Completion } from '@codemirror/autocomplete'
import { markdown } from '@codemirror/lang-markdown'
import { EditorState } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import type { PostLight } from '@/api/types'

// `Completion.apply` is typed `string | ((view, completion, from, to) => void)`;
// tests below narrow the function branch and invoke it directly.
type ApplyFn = (view: EditorView, completion: Completion, from: number, to: number) => void

// ---------------------------------------------------------------------------
// Real CodeMirror context and editor fixtures
// ---------------------------------------------------------------------------

function fakeContext(text: string, pos: number): CompletionContext {
  return new CompletionContext(EditorState.create({ doc: text }), pos, false)
}

const views: EditorView[] = []
afterEach(() => { views.splice(0).forEach(view => view.destroy()) })

function makeView(context: CompletionContext) {
  const view = new EditorView({ state: context.state })
  views.push(view)
  return view
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

function note(slug: string, title: string, updatedAt = 1000): PostLight {
  return { slug, title, category_slug: 'general', updated_at: updatedAt, tags: [], parent_category: null, parent_slug: null }
}

function makeSource(notes: PostLight[], onCreateNew?: (q: string) => Promise<{ slug: string } | null>) {
  return makeWikilinkSource({ getNotes: () => notes, onCreateNew })
}

// ---------------------------------------------------------------------------
// Context detection
// ---------------------------------------------------------------------------

describe('makeWikilinkSource — context detection', () => {
  const notes = [note('rust-syntax', 'Rust Syntax'), note('random-thoughts', 'Random Thoughts')]
  const source = makeSource(notes)

  it('returns null when cursor is outside any [[]]', () => {
    const ctx = fakeContext('just some text', 14)
    expect(source(ctx)).toBeNull()
  })

  it('returns null when inside [[a\\n (newline breaks the match)', () => {
    const text = '[[a\n'
    const ctx = fakeContext(text, text.length)
    expect(source(ctx)).toBeNull()
  })

  it('returns null when cursor is after a closed ]]', () => {
    const text = '[[foo]] bar'
    const ctx = fakeContext(text, text.length)
    expect(source(ctx)).toBeNull()
  })

  it('returns a result when cursor is right after [[', () => {
    const text = '[['
    const ctx = fakeContext(text, 2)
    const result = source(ctx)
    expect(result).not.toBeNull()
    expect(result!.from).toBe(2)
  })
})

// ---------------------------------------------------------------------------
// Markdown syntax
// ---------------------------------------------------------------------------

describe('makeWikilinkSource — Markdown syntax', () => {
  const getNotes = () => [note('rust-syntax', 'Rust Syntax')]
  const aware = makeWikilinkSource({ getNotes, syntaxAware: true })
  const defaults = makeWikilinkSource({ getNotes })

  it.each([
    ['fenced code', '```rust\n[[ru\n```'],
    ['an unfinished fence', '~~~\n[[ru'],
    ['indented code', '    [[ru'],
  ])('skips %s only when enabled', (_, doc) => {
    const state = EditorState.create({ doc, extensions: [markdown()] })
    const ctx = new CompletionContext(state, doc.indexOf('[[ru') + 4, false)
    expect(defaults(ctx)?.options[0]?.label).toContain('rust-syntax')
    expect(aware(ctx)).toBeNull()
  })

  it('still suggests notes in prose after a fence', () => {
    const doc = '```\ncode\n```\nSee [[ru'
    const state = EditorState.create({ doc, extensions: [markdown()] })
    const ctx = new CompletionContext(state, doc.length, false)
    expect(aware(ctx)?.options[0]?.label).toContain('rust-syntax')
  })
})

// ---------------------------------------------------------------------------
// Ranking and filtering
// ---------------------------------------------------------------------------

describe('makeWikilinkSource — ranking', () => {
  const notes = [
    note('rust-syntax', 'Rust Syntax Notes', 1000),
    note('random-thoughts', 'Random Thoughts', 900),
    note('ownership', 'Ownership', 800),
    note('lifetimes', 'Lifetime rules', 700),
  ]
  const source = makeSource(notes)

  it('empty query returns all notes in recency order', () => {
    const text = '[['
    const ctx = fakeContext(text, 2)
    const result = source(ctx)!
    expect(result.options.length).toBe(4)
    // recency order: rust-syntax first (updated_at 1000)
    expect(result.options[0]!.label).toContain('rust-syntax')
  })

  it('query "r" returns slug-prefix match rust-syntax ranked above title-prefix random-thoughts', () => {
    const text = '[[r'
    const ctx = fakeContext(text, 3)
    const result = source(ctx)!
    const labels = result.options.map(o => o.label)
    const rustIdx = labels.findIndex(l => l.includes('rust-syntax'))
    const randomIdx = labels.findIndex(l => l.includes('random-thoughts'))
    expect(rustIdx).toBeLessThan(randomIdx)
  })

  it('query "Ow" (title prefix) matches note with title "Ownership"', () => {
    const text = '[[Ow'
    const ctx = fakeContext(text, 4)
    const result = source(ctx)!
    expect(result.options.length).toBeGreaterThan(0)
    expect(result.options[0]!.label).toContain('ownership')
  })

  it('query "syntax" matches rust-syntax as substring', () => {
    const text = '[[syntax'
    const ctx = fakeContext(text, 8)
    const result = source(ctx)!
    const labels = result.options.map(o => o.label)
    expect(labels.some(l => l.includes('rust-syntax'))).toBe(true)
  })

  it('limits results to 20', () => {
    const manyNotes = Array.from({ length: 30 }, (_, i) =>
      note(`note-${i}`, `Note ${i}`),
    )
    const bigSource = makeSource(manyNotes)
    const ctx = fakeContext('[[n', 3)
    const result = bigSource(ctx)!
    expect(result.options.length).toBeLessThanOrEqual(20)
  })
})

// ---------------------------------------------------------------------------
// from / validFor
// ---------------------------------------------------------------------------

describe('makeWikilinkSource — result fields', () => {
  const notes = [note('rust-syntax', 'Rust Syntax')]
  const source = makeSource(notes)

  it('from field is bracket-start + 2 (after the [[)', () => {
    const text = 'foo [[r'
    const pos = text.length
    const result = source(fakeContext(text, pos))!
    // "[[" starts at index 4, so from = 4 + 2 = 6
    expect(result.from).toBe(6)
  })

  it('validFor matches more typing inside [[]]', () => {
    const source2 = makeSource(notes)
    const ctx = fakeContext('[[ru', 4)
    const result = source2(ctx)!
    expect(result.validFor).toBeDefined()
    const re = result.validFor as RegExp
    expect(re.test('rust')).toBe(true)
    expect(re.test('rust-syntax')).toBe(true)
  })

  it('validFor rejects ] (end-of-link character)', () => {
    const ctx = fakeContext('[[r', 3)
    const result = source(ctx)!
    const re = result.validFor as RegExp
    expect(re.test(']')).toBe(false)
  })

  it('validFor rejects newline', () => {
    const ctx = fakeContext('[[r', 3)
    const result = source(ctx)!
    const re = result.validFor as RegExp
    expect(re.test('\n')).toBe(false)
  })
})

// ---------------------------------------------------------------------------
// apply() behaviour
// ---------------------------------------------------------------------------

describe('makeWikilinkSource — apply()', () => {
  it('dispatches the correct changes and selection', () => {
    const notes = [note('rust-syntax', 'Rust Syntax')]
    const source = makeSource(notes)

    const text = '[[ru'
    const ctx = fakeContext(text, 4)
    const result = source(ctx)!
    expect(result.options.length).toBeGreaterThan(0)

    const completion = result.options[0]!
    const fakeView = makeView(ctx)
    const dispatchMock = vi.spyOn(fakeView, 'dispatch')

    // from = 2 (after [[), to = 4 (cursor)
    ;(completion.apply as ApplyFn)(fakeView, completion, 2, 4)

    expect(dispatchMock).toHaveBeenCalledOnce()
    expect(fakeView.state.doc.toString()).toBe('[[rust-syntax]]')
    expect(fakeView.state.selection.main.head).toBe(2 + 'rust-syntax'.length + 2)
  })
})

// ---------------------------------------------------------------------------
// Create new note row
// ---------------------------------------------------------------------------

describe('makeWikilinkSource — Create new note row', () => {
  const notes = [note('rust-syntax', 'Rust Syntax')]

  it('appears when onCreateNew is provided and query has no exact slug match', () => {
    const source = makeSource(notes, async () => null)
    const ctx = fakeContext('[[newstuff', 10)
    const result = source(ctx)!
    const createOpt = result.options.find(o => o.label.startsWith('Create new note'))
    expect(createOpt).toBeDefined()
  })

  it('is absent when onCreateNew is not provided', () => {
    const source = makeSource(notes)
    const ctx = fakeContext('[[newstuff', 10)
    const result = source(ctx)!
    const createOpt = result.options.find(o => o.label.startsWith('Create new note'))
    expect(createOpt).toBeUndefined()
  })

  it('is absent when an exact slug match exists', () => {
    const source = makeSource(notes, async () => null)
    const ctx = fakeContext('[[rust-syntax', 13)
    const result = source(ctx)!
    const createOpt = result.options.find(o => o.label.startsWith('Create new note'))
    expect(createOpt).toBeUndefined()
  })

  it('is absent when query is empty (even with onCreateNew)', () => {
    const source = makeSource(notes, async () => null)
    const ctx = fakeContext('[[', 2)
    const result = source(ctx)!
    const createOpt = result.options.find(o => o.label.startsWith('Create new note'))
    expect(createOpt).toBeUndefined()
  })

  it('has the lowest boost (at the bottom)', () => {
    const source = makeSource(notes, async () => null)
    const ctx = fakeContext('[[newstuff', 10)
    const result = source(ctx)!
    const createOpt = result.options.find(o => o.label.startsWith('Create new note'))!
    expect(createOpt.boost).toBe(-99)
  })

  it('apply() invokes onCreateNew and dispatches with the returned slug', async () => {
    const onCreateNew = vi.fn().mockResolvedValue({ slug: 'new-note-slug' })
    const source = makeSource(notes, onCreateNew)
    const ctx = fakeContext('[[myquery', 9)
    const result = source(ctx)!
    const createOpt = result.options.find(o => o.label.startsWith('Create new note'))!

    const fakeView = makeView(ctx)
    const dispatchMock = vi.spyOn(fakeView, 'dispatch')

    await (createOpt.apply as ApplyFn)(fakeView, createOpt, 2, 9)

    expect(onCreateNew).toHaveBeenCalledWith('myquery')
    expect(dispatchMock).toHaveBeenCalledOnce()
    expect(fakeView.state.doc.toString()).toBe('[[new-note-slug]]')
  })

  it('apply() does not dispatch when onCreateNew returns null', async () => {
    const onCreateNew = vi.fn().mockResolvedValue(null)
    const source = makeSource(notes, onCreateNew)
    const ctx = fakeContext('[[myquery', 9)
    const result = source(ctx)!
    const createOpt = result.options.find(o => o.label.startsWith('Create new note'))!

    const fakeView = makeView(ctx)
    const dispatchMock = vi.spyOn(fakeView, 'dispatch')

    await (createOpt.apply as ApplyFn)(fakeView, createOpt, 2, 9)

    expect(dispatchMock).not.toHaveBeenCalled()
  })
})

// ---------------------------------------------------------------------------
// rankNotes — unit tests
// ---------------------------------------------------------------------------

describe('rankNotes', () => {
  const notes = [
    note('rust-syntax', 'Rust Syntax Notes', 1000),
    note('random', 'Random Thoughts', 900),
    note('lifetimes', 'Lifetime rules', 800),
    note('ownership', 'Ownership', 700),
  ]

  it('empty query returns input order unchanged', () => {
    const result = rankNotes(notes, '')
    expect(result.map(n => n.slug)).toEqual(notes.map(n => n.slug))
  })

  it('query "rus" gives slug-prefix match score 3 to rust-syntax', () => {
    const result = rankNotes(notes, 'rus')
    expect(result[0]!.slug).toBe('rust-syntax')
  })

  it('query "syntax" gives substring match to rust-syntax', () => {
    const result = rankNotes(notes, 'syntax')
    expect(result.some(n => n.slug === 'rust-syntax')).toBe(true)
  })

  it('query "Note" matches title substring "Rust Syntax Notes"', () => {
    const result = rankNotes(notes, 'note')
    expect(result.some(n => n.slug === 'rust-syntax')).toBe(true)
  })

  it('filters out notes with zero score', () => {
    const result = rankNotes(notes, 'zzzznothing')
    expect(result).toHaveLength(0)
  })

  it('slug-prefix (score 3) ranks above title-prefix (score 2)', () => {
    // "own-ideas" slug starts with "own" → score 3
    // "my-note" title starts with "Own" (title-prefix) → score 2
    const mixed = [
      note('my-note', 'Owner note', 1000),   // title starts with "own" → score 2
      note('own-ideas', 'My ideas', 900),     // slug starts with "own" → score 3
    ]
    const result = rankNotes(mixed, 'own')
    expect(result[0]!.slug).toBe('own-ideas')    // slug-prefix wins
  })

  it('title-prefix (score 2) ranks above slug-substring (score 1)', () => {
    const mixed = [
      note('my-rust-stuff', 'Substring note', 1000),  // slug contains "rust" → score 1
      note('something', 'Rust Syntax', 900),            // title starts with "rust" → score 2
    ]
    const result = rankNotes(mixed, 'rust')
    expect(result[0]!.slug).toBe('something')  // title-prefix wins
  })
})
