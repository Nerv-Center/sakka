import { describe, expect, it } from 'vitest'
import { advanceLiteralProjection, planVisualEdit } from './projection'
import { runSourceCommand } from './source-commands'
import { createSourceSession } from './source-session'
import type { AppliedTransaction, DocumentDraft, DocumentTransaction, SourceSession } from './document-types'
import type { ByteRange, EditableNode, LiteralRun, Projection, VisualIntent } from './types'
const bytes = (value: string) => new TextEncoder().encode(value).length
const range = (from: number, to: number): ByteRange => ({ from, to })
const caret = (head: number) => ({ anchor: head, head, affinity: 'after' as const })
function session(body: string): SourceSession {
  const document: DocumentDraft = { body, frontmatter: { raw: '# keep\r\nunknown = 1', bodySeparator: '\r\n\r\n' },
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
  return createSourceSession(document)
}
function plain(body: string): Projection {
  return { revision: 0, mode: 'visual', byteLength: bytes(body), nodes: [{ kind: 'editable', range: range(0, bytes(body)), text: body }], diagnostics: [] }
}
function target(node: EditableNode, run: LiteralRun | undefined, anchor: number, head = anchor) {
  return { nodeRange: node.range, selection: { runRange: run?.range ?? node.contentRange ?? node.range, anchor, head, affinity: 'after' as const } }
}
function apply(owner: SourceSession, projection: Projection, intent: VisualIntent): AppliedTransaction {
  const planned = planVisualEdit(projection, intent, owner.snapshot())
  expect(planned).not.toHaveProperty('kind', 'rejected')
  const result = owner.transact(planned as DocumentTransaction)
  expect(result.kind).toBe('applied')
  return result as AppliedTransaction
}
function mappedFixture(): { body: string; projection: Projection; node: EditableNode; run: LiteralRun } {
  const body = 'word \\#😀\r\né #custom(9) after'
  const run: LiteralRun = { kind: 'text', range: range(0, 17), text: 'word #😀 é ', marks: [], maps: [
    { kind: 'identity', range: range(0, 5), display: range(0, 5) },
    { kind: 'escape', range: range(5, 7), display: range(5, 6) },
    { kind: 'identity', range: range(7, 11), display: range(6, 8) },
    { kind: 'space', range: range(11, 13), display: range(8, 9) },
    { kind: 'identity', range: range(13, 17), display: range(9, 12) },
  ] }
  const tail: LiteralRun = { kind: 'text', range: range(27, 33), text: ' after', marks: [], maps: [{ kind: 'identity', range: range(27, 33), display: range(0, 6) }] }
  const node: EditableNode = { kind: 'editable', range: range(0, 33), text: 'word #😀 é ￼ after', capabilities: ['replace'],
    children: [run, { kind: 'opaque', range: range(17, 27), reason: 'unsupported_syntax' }, tail] }
  return { body, node, run, projection: { ...plain(body), nodes: [node] } }
}

describe('guarded visual source plans', () => {
  it('edits only the selected literal beside opaque code and preserves mixed separators', () => {
    const { body, projection, node, run } = mappedFixture(), owner = session(body)
    const result = apply(owner, projection, { ...target(node, run, 0, 4), kind: 'replace', text: 'changed' })
    expect(result.edits).toEqual([{ range: range(0, 4), expected: 'word', insert: 'changed' }])
    expect(result.document.body).toBe('changed \\#😀\r\né #custom(9) after')
    expect(result.document.frontmatter.raw).toBe('# keep\r\nunknown = 1')
  })
  it('maps escape, scalar and collapsed newline boundaries to complete raw units', () => {
    const { body, projection, node, run } = mappedFixture()
    const first = planVisualEdit(projection, { ...target(node, run, 5, 8), kind: 'replace', text: 'x' }, session(body).snapshot())
    expect(first).toMatchObject({ edits: [{ range: range(5, 11), expected: '\\#😀', insert: 'x' }] })
    const newline = planVisualEdit(projection, { ...target(node, run, 8, 9), kind: 'replace', text: ' ' }, session(body).snapshot())
    expect(newline).toMatchObject({ edits: [{ range: range(11, 13), expected: '\r\n', insert: ' ' }] })
    expect(planVisualEdit(projection, { ...target(node, run, 7), kind: 'replace', text: 'x' }, session(body).snapshot())).toMatchObject({ code: 'invalid_boundary' })
  })
  it('advances three literal edits synchronously and rejects a structural command while parsing lags', () => {
    const owner = session('hello'), original = plain('hello')
    let projection = original
    for (const [offset, text] of [[5, '#'], [6, '😀'], [8, '*']] as const) {
      const node = projection.nodes[0] as EditableNode
      const change = apply(owner, projection, { ...target(node, undefined, offset), kind: 'replace', text, historyGroup: 'paragraph-a' })
      const next = advanceLiteralProjection(projection, change)
      expect(next).not.toHaveProperty('kind', 'needsParse')
      projection = next as Projection
      const current = projection.nodes[0] as EditableNode
      expect(planVisualEdit(projection, { ...target(current, undefined, 0), kind: 'heading', level: 1 }, owner.snapshot())).toMatchObject({ code: 'stale_revision' })
    }
    expect(owner.snapshot().document.body).toBe('hello\\#😀\\*')
    expect(projection.nodes[0]).toMatchObject({ text: 'hello#😀*', range: range(0, 13), structuralRevision: 0 })
    expect(projection.revision).toBe(3)
    expect(original.nodes[0]).toEqual({ kind: 'editable', range: range(0, 5), text: 'hello' })
    expect(owner.undo()?.document.body).toBe('hello')
  })
  it('replaces a decoded escape in a locally advanced map without touching its neighbors', () => {
    const owner = session('ab'), projection = plain('ab')
    const one = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 1), kind: 'replace', text: '#' })
    const local = advanceLiteralProjection(projection, one) as Projection
    const two = apply(owner, local, { ...target(local.nodes[0] as EditableNode, undefined, 1, 2), kind: 'replace', text: '*' })
    expect(two.edits).toEqual([{ range: range(1, 3), expected: '\\#', insert: '*' }])
    expect(owner.snapshot().document.body).toBe('a*b')
  })
  it('wraps formatting with delimiter insertions and removes only proved delimiters', () => {
    const owner = session('Hello'), projection = plain('Hello')
    const bold = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 0, 5), kind: 'inlineMark', mark: 'strong', action: 'add' })
    expect(bold.edits).toEqual([{ range: range(0, 0), expected: '', insert: '*' }, { range: range(5, 5), expected: '', insert: '*' }])
    expect(owner.snapshot().document.body).toBe('*Hello*')
    const run: LiteralRun = { kind: 'text', range: range(1, 6), text: 'Hello', maps: [{ kind: 'identity', range: range(1, 6), display: range(0, 5) }], marks: [{ kind: 'strong', range: range(0, 7), contentRange: range(1, 6) }] }
    const node: EditableNode = { kind: 'editable', range: range(0, 7), text: 'Hello', children: [run] }
    const parsed: Projection = { ...plain('*Hello*'), revision: 1, nodes: [node] }
    const unbold = apply(owner, parsed, { ...target(node, run, 0, 5), kind: 'inlineMark', mark: 'strong', action: 'remove' })
    expect(unbold.edits).toEqual([{ range: range(0, 1), expected: '*', insert: '' }, { range: range(6, 7), expected: '*', insert: '' }])
    expect(owner.snapshot().document.body).toBe('Hello')
  })
  it('changes a proved heading prefix and keeps all original separators', () => {
    const body = '== Hello\r\n\r\nkeep', owner = session(body)
    const node: EditableNode = { kind: 'editable', role: 'heading', level: 2, range: range(0, 8), prefixRange: range(0, 3), contentRange: range(3, 8), text: 'Hello' }
    const projection = { ...plain(body), nodes: [node, { kind: 'opaque' as const, range: range(8, bytes(body)), reason: 'retained' }] }
    const result = apply(owner, projection, { ...target(node, undefined, 0), kind: 'heading', level: 1 })
    expect(result.edits).toEqual([{ range: range(0, 3), expected: '== ', insert: '= ' }])
    expect(owner.snapshot().document.body).toBe('= Hello\r\n\r\nkeep')
  })
  it('uses local EOLs for visual paragraphs and explicit syntax for forced breaks', () => {
    const body = 'one\r\ntwo', owner = session(body)
    const run: LiteralRun = { kind: 'text', range: range(0, 8), text: 'one two', marks: [], maps: [{ kind: 'identity', range: range(0, 3), display: range(0, 3) }, { kind: 'space', range: range(3, 5), display: range(3, 4) }, { kind: 'identity', range: range(5, 8), display: range(4, 7) }] }
    const node: EditableNode = { kind: 'editable', range: range(0, 8), text: 'one two', children: [run] }, projection = { ...plain(body), nodes: [node] }
    expect(planVisualEdit(projection, { ...target(node, run, 7), kind: 'paragraph' }, owner.snapshot())).toMatchObject({ edits: [{ range: range(8, 8), insert: '\r\n\r\n' }] })
    expect(planVisualEdit(projection, { ...target(node, run, 7), kind: 'break' }, owner.snapshot())).toMatchObject({ edits: [{ range: range(8, 8), insert: '#linebreak()' }] })
  })
  it('rejects stale, source-only, unmapped, unsupported and mismatched source', () => {
    const projection = plain('word'), node = projection.nodes[0] as EditableNode, intent: VisualIntent = { ...target(node, undefined, 0), kind: 'replace', text: 'x' }
    expect(planVisualEdit({ ...projection, revision: 9 }, intent, session('word').snapshot())).toMatchObject({ code: 'stale_revision' })
    expect(planVisualEdit({ ...projection, mode: 'source', nodes: [] }, intent, session('word').snapshot())).toMatchObject({ code: 'unsupported_edit' })
    expect(planVisualEdit(projection, intent, session('else').snapshot())).toMatchObject({ code: 'source_mismatch' })
    expect(planVisualEdit(projection, { ...intent, nodeRange: range(1, 4) }, session('word').snapshot())).toMatchObject({ code: 'unsupported_edit' })
    expect(planVisualEdit(projection, { ...target(node, undefined, 0), kind: 'tableRow', action: 'insert', index: 1 }, session('word').snapshot())).toMatchObject({ code: 'unsupported_edit' })
  })
  it('rejects unsafe links, malformed Unicode and implicit structural newlines', () => {
    const projection = plain('word'), node = projection.nodes[0] as EditableNode, owner = session('word')
    for (const href of ['javascript:alert(1)', 'data:text/html,x', ' https://example.com', 'https://exam\nple.com']) {
      expect(planVisualEdit(projection, { ...target(node, undefined, 0, 4), kind: 'link', href }, owner.snapshot())).toMatchObject({ code: 'unsupported_edit' })
    }
    expect(planVisualEdit(projection, { ...target(node, undefined, 0), kind: 'replace', text: '\ud800' }, owner.snapshot())).toMatchObject({ code: 'invalid_boundary' })
    expect(planVisualEdit(projection, { ...target(node, undefined, 0), kind: 'replace', text: '\n' }, owner.snapshot())).toMatchObject({ code: 'unsupported_edit' })
    expect(owner.snapshot().document.body).toBe('word')
  })
  it('requires reparsing structural or source-origin changes instead of fabricating a tree', () => {
    const owner = session('word'), projection = plain('word')
    const change = owner.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(0, 4), expected: 'word', insert: '*word*' }], selection: caret(0), historyGroup: 'source' }) as AppliedTransaction
    expect(advanceLiteralProjection(projection, change)).toEqual({ kind: 'needsParse', revision: 1 })
  })
})

describe('shared source toolbar plans', () => {
  it('keeps existing wrapper semantics and one undo transaction for a raw UTF-8 selection', () => {
    const owner = session('😀 Hello\r\nkeep')
    const result = runSourceCommand({ kind: 'snippet', id: 'bold' }, { anchor: 5, head: 10, affinity: 'after' }, owner)
    expect(result).toMatchObject({ kind: 'applied', document: { body: '😀 *Hello*\r\nkeep' }, selectionAfter: caret(11) })
    expect(owner.undo()?.document.body).toBe('😀 Hello\r\nkeep')
  })
  it('keeps source Enter as one original separator and linebreak as an explicit action', () => {
    const enter = session('a\r\nb'), br = session('a\r\nb')
    expect(runSourceCommand({ kind: 'newline' }, caret(4), enter)).toMatchObject({ document: { body: 'a\r\nb\r\n' } })
    expect(runSourceCommand({ kind: 'linebreak' }, caret(4), br)).toMatchObject({ document: { body: 'a\r\nb#linebreak()' } })
  })
  it('inserts source snippets at their requested position and rejects interior byte offsets', () => {
    const owner = session('😀 tail')
    expect(runSourceCommand({ kind: 'snippet', id: 'link' }, caret(4), owner)).toMatchObject({ document: { body: '😀#link("")[] tail' }, selectionAfter: caret(11) })
    const before = owner.snapshot()
    expect(runSourceCommand({ kind: 'snippet', id: 'bold' }, caret(1), owner)).toMatchObject({ code: 'invalid_boundary' })
    expect(owner.snapshot()).toEqual(before)
  })
})

describe('literal lexical boundaries', () => {
  it('protects retained punctuation when deletion would create a Typst shorthand', () => {
    const owner = session('a -x- b'), projection = plain('a -x- b')
    const change = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 3, 4), kind: 'replace', text: '' })
    expect(change.edits).toEqual([{ range: range(3, 4), expected: 'x', insert: '' }])
    expect(change.document.body).toBe('a -- b')
    expect((advanceLiteralProjection(projection, change) as Projection).nodes[0]).toMatchObject({ text: 'a -- b' })
  })
  it('preserves two literal spaces when deletion would collapse source whitespace', () => {
    const owner = session('a x b'), projection = plain('a x b')
    const change = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 2, 3), kind: 'replace', text: '' })
    expect(change.document.body).toBe('a \\u{20}b')
    expect((advanceLiteralProjection(projection, change) as Projection).nodes[0]).toMatchObject({ text: 'a  b' })
  })
  it('keeps inline code raw while rejecting a new raw delimiter', () => {
    const body = '`ab`', owner = session(body)
    const run: LiteralRun = { kind: 'text', range: range(1, 3), text: 'ab', maps: [{ kind: 'identity', range: range(1, 3), display: range(0, 2) }], marks: [{ kind: 'code', range: range(0, 4), contentRange: range(1, 3) }] }
    const node: EditableNode = { kind: 'editable', range: range(0, 4), text: 'ab', children: [run] }, projection = { ...plain(body), nodes: [node] }
    expect(planVisualEdit(projection, { ...target(node, run, 1), kind: 'replace', text: '`' }, owner.snapshot())).toMatchObject({ code: 'unsupported_edit' })
    const change = apply(owner, projection, { ...target(node, run, 1), kind: 'replace', text: '#*' })
    expect(change.document.body).toBe('`a#*b`')
    expect((advanceLiteralProjection(projection, change) as Projection).nodes[0]).toMatchObject({ text: 'a#*b', children: [{ marks: [{ range: range(0, 6), contentRange: range(1, 5) }] }] })
  })
  it('escapes code content when removing its raw delimiter', () => {
    const body = '`#x`', owner = session(body)
    const run: LiteralRun = { kind: 'text', range: range(1, 3), text: '#x', maps: [{ kind: 'identity', range: range(1, 3), display: range(0, 2) }], marks: [{ kind: 'code', range: range(0, 4), contentRange: range(1, 3) }] }
    const node: EditableNode = { kind: 'editable', range: range(0, 4), text: '#x', children: [run] }, projection = { ...plain(body), nodes: [node] }
    const change = apply(owner, projection, { ...target(node, run, 0, 2), kind: 'inlineMark', mark: 'code', action: 'remove' })
    expect(change.document.body).toBe('\\#x')
    expect(owner.undo()?.document.body).toBe(body)
  })
  it('matches the native parser contract after escaped Unicode typing', () => {
    const owner = session('hello'), projection = plain('hello')
    const change = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 5), kind: 'replace', text: '#😀*' })
    const node = (advanceLiteralProjection(projection, change) as Projection).nodes[0] as EditableNode
    expect(node.children).toEqual([{ kind: 'text', range: range(0, 13), text: 'hello#😀*', marks: [], maps: [
      { kind: 'identity', range: range(0, 5), display: range(0, 5) }, { kind: 'escape', range: range(5, 7), display: range(5, 6) },
      { kind: 'identity', range: range(7, 11), display: range(6, 8) }, { kind: 'escape', range: range(11, 13), display: range(8, 9) },
    ] }])
  })
  it('inserts a bounded literal table as one raw source operation', () => {
    const owner = session('')
    const change = runSourceCommand({ kind: 'table', rows: 2, columns: 2 }, caret(0), owner)
    expect(change).toMatchObject({ document: { body: '#table(columns: 2,\n  [], [],\n  [], [],\n)' } })
    expect(owner.undo()?.document.body).toBe('')
    expect(runSourceCommand({ kind: 'table', rows: 1000, columns: 64 }, caret(0), owner)).toMatchObject({ code: 'limit' })
  })
})

describe('escapes only where Typst needs them', () => {
  const remove = (body: string, from: number, to: number) => {
    const owner = session(body), projection = plain(body)
    return apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, from, to), kind: 'replace', text: '' }).document.body
  }
  it('keeps the review example readable', () => {
    const owner = session(''), projection = plain('')
    const change = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 0), kind: 'replace', text: "Don't panic, e.g. here..." })
    expect(change.document.body).toBe("Don't panic, e.g. here...")
  })
  it('escapes a star a deletion leaves outside a word', () => {
    expect(remove('a*b c', 2, 3)).toBe('a\\* c')
  })
  it('escapes a marker a deletion moves to line start', () => {
    expect(remove('x- a', 0, 1)).toBe('\\- a')
    expect(remove('x - a', 0, 1)).toBe('\\u{20}- a')
  })
  it('leaves existing escapes in place', () => {
    const body = 'a\\*b', owner = session(body)
    const run: LiteralRun = { kind: 'text', range: range(0, 4), text: 'a*b', marks: [], maps: [
      { kind: 'identity', range: range(0, 1), display: range(0, 1) }, { kind: 'escape', range: range(1, 3), display: range(1, 2) },
      { kind: 'identity', range: range(3, 4), display: range(2, 3) },
    ] }
    const node: EditableNode = { kind: 'editable', range: range(0, 4), text: 'a*b', children: [run] }
    const change = apply(owner, { ...plain(body), nodes: [node] }, { ...target(node, run, 3), kind: 'replace', text: 'c' })
    expect(change.document.body).toBe('a\\*bc')
  })
})
