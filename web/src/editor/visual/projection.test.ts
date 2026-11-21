import { describe, expect, it, vi } from 'vitest'
import { advanceLiteralProjection, inlineNodes, planVisualEdit, verifyRun } from './projection'
import { runSourceCommand } from './source-commands'
import { planImportTable } from './table-commands'
import { tableSession } from './table-test-fixtures'
import { advanceCommandProjection } from './tiptap-projection'
import type { ParsedTable } from './clipboard'
import { createSourceSession } from './source-session'
import { planRangeEdit, type RangePlan } from './range-edit'
import { planPaste } from './paste-edit'
import { openBlock } from './paragraph-opening'
import type { PastedBlock } from './clipboard-content'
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
  it('refuses bold delimiters inside a word', () => {
    // "a*b*c" would show its stars: Typst reads `*` between two letters as text.
    const projection = plain('abc'), node = projection.nodes[0] as EditableNode
    for (const mark of ['strong', 'emphasis'] as const) {
      expect(planVisualEdit(projection, { ...target(node, undefined, 1, 2), kind: 'inlineMark', mark, action: 'add' }, session('abc').snapshot())).toMatchObject({ code: 'unsupported_edit' })
    }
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
    expect(change.edits).toEqual([{ range: range(2, 5), expected: '-x-', insert: '\\-\\-' }])
    expect(change.document.body).toBe('a \\-\\- b')
    expect((advanceLiteralProjection(projection, change) as Projection).nodes[0]).toMatchObject({ text: 'a -- b' })
    for (const [body, from, stored, shown] of [['1 - 5', 3, '1 \\-5', '1 -5'], ['a .x.. b', 3, 'a \\.\\.. b', 'a ... b']] as const) {
      const other = session(body), plainBody = plain(body)
      const joined = apply(other, plainBody, { ...target(plainBody.nodes[0] as EditableNode, undefined, from, from + 1), kind: 'replace', text: '' })
      expect(joined.document.body).toBe(stored)
      expect((advanceLiteralProjection(plainBody, joined) as Projection).nodes[0]).toMatchObject({ text: shown })
    }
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
    const projection = { ...plain(body), nodes: [node] }
    const change = apply(owner, projection, { ...target(node, run, 2), kind: 'replace', text: 'c' })
    expect(change.document.body).toBe('a\\*cb')
    expect((advanceLiteralProjection(projection, change) as Projection).nodes[0]).toMatchObject({ text: 'a*cb' })
    const removed = apply(session(body), projection, { ...target(node, run, 2, 3), kind: 'replace', text: '' })
    expect(removed.document.body).toBe('a\\*')
  })
})

describe('escapes judged by the raw source next to the text', () => {
  const display = (projection: Projection, change: AppliedTransaction) => ((advanceLiteralProjection(projection, change) as Projection).nodes[0] as EditableNode).text
  function wrapped(body: string): { projection: Projection; node: EditableNode; run: LiteralRun } {
    // One paragraph over a soft line break: the source newline displays as one space.
    const at = body.indexOf('\n'), text = body.replace('\n', ' ')
    const run: LiteralRun = { kind: 'text', range: range(0, bytes(body)), text, marks: [], maps: [
      { kind: 'identity', range: range(0, at), display: range(0, at) }, { kind: 'space', range: range(at, at + 1), display: range(at, at + 1) },
      { kind: 'identity', range: range(at + 1, bytes(body)), display: range(at + 1, text.length) },
    ] }
    const node: EditableNode = { kind: 'editable', range: range(0, bytes(body)), text, children: [run] }
    return { projection: { ...plain(body), nodes: [node] }, node, run }
  }
  it('escapes a marker typed or exposed after a soft line break', () => {
    const typed = wrapped('one\ntwo'), owner = session('one\ntwo')
    const change = apply(owner, typed.projection, { ...target(typed.node, typed.run, 4), kind: 'replace', text: '- ' })
    expect(change.document.body).toBe('one\n\\- two')
    expect(display(typed.projection, change)).toBe('one - two')
    const exposed = wrapped('one\nx- two')
    const removal = apply(session('one\nx- two'), exposed.projection, { ...target(exposed.node, exposed.run, 4, 5), kind: 'replace', text: '' })
    expect(removal.document.body).toBe('one\n\\- two')
    expect(display(exposed.projection, removal)).toBe('one - two')
  })
  it('escapes a slash typed before a strong delimiter', () => {
    const body = 'x *b* rest', owner = session(body)
    const first: LiteralRun = { kind: 'text', range: range(0, 2), text: 'x ', marks: [], maps: [{ kind: 'identity', range: range(0, 2), display: range(0, 2) }] }
    const strong: LiteralRun = { kind: 'text', range: range(3, 4), text: 'b', marks: [{ kind: 'strong', range: range(2, 5), contentRange: range(3, 4) }], maps: [{ kind: 'identity', range: range(3, 4), display: range(0, 1) }] }
    const rest: LiteralRun = { kind: 'text', range: range(5, 10), text: ' rest', marks: [], maps: [{ kind: 'identity', range: range(5, 10), display: range(0, 5) }] }
    const node: EditableNode = { kind: 'editable', range: range(0, 10), text: 'x b rest', children: [first, strong, rest] }
    const projection = { ...plain(body), nodes: [node] }
    const change = apply(owner, projection, { ...target(node, first, 2), kind: 'replace', text: '/' })
    expect(change.document.body).toBe('x \\/*b* rest')
    expect(display(projection, change)).toBe('x /b rest')
  })
  it('keeps code text as it displayed when its backticks are removed', () => {
    for (const [body, before, code, stored, shown] of [['a`a/`/b', 'a', 'a/', 'aa\\/\\/b', 'aa//b'], ['a.`..`', 'a.', '..', 'a\\.\\.\\.', 'a...']] as const) {
      const owner = session(body), codeFrom = bytes(before) + 1, codeTo = codeFrom + bytes(code)
      const head: LiteralRun = { kind: 'text', range: range(0, bytes(before)), text: before, marks: [], maps: [{ kind: 'identity', range: range(0, bytes(before)), display: range(0, before.length) }] }
      const run: LiteralRun = { kind: 'text', range: range(codeFrom, codeTo), text: code, marks: [{ kind: 'code', range: range(codeFrom - 1, codeTo + 1), contentRange: range(codeFrom, codeTo) }],
        maps: [{ kind: 'identity', range: range(codeFrom, codeTo), display: range(0, code.length) }] }
      const tailText = body.slice(before.length + code.length + 2)
      const children: LiteralRun[] = [head, run, ...(tailText ? [{ kind: 'text' as const, range: range(codeTo + 1, bytes(body)), text: tailText, marks: [], maps: [{ kind: 'identity' as const, range: range(codeTo + 1, bytes(body)), display: range(0, tailText.length) }] }] : [])]
      const node: EditableNode = { kind: 'editable', range: range(0, bytes(body)), text: before + code + tailText, children }
      const projection = { ...plain(body), nodes: [node] }, intent: VisualIntent = { ...target(node, run, 0, code.length), kind: 'inlineMark', mark: 'code', action: 'remove' }
      const change = apply(owner, projection, intent)
      expect(change.document.body).toBe(stored)
      expect((advanceCommandProjection(projection, intent, change.edits, 1, body)?.nodes[0] as EditableNode).text).toBe(shown)
    }
  })
  it('escapes a pasted cell slash before its bold delimiter', () => {
    const input: ParsedTable = { header: false, rows: [[[{ kind: 'text', text: 'a/' }, { kind: 'strong', children: [{ kind: 'text', text: 'b' }] }]]] }
    const owner = tableSession(''), plan = planImportTable(input, undefined, owner.snapshot())
    expect(plan).not.toHaveProperty('kind', 'rejected')
    expect(owner.transact(plan as DocumentTransaction).kind).toBe('applied')
    expect(owner.snapshot().document.body).toContain('[a\\/*b*]')
  })
  it('escapes an enum period two scalars from the edit', () => {
    const owner = session('x1. a'), projection = plain('x1. a')
    const removal = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 0, 1), kind: 'replace', text: '' })
    expect(removal.document.body).toBe('1\\. a')
    expect(display(projection, removal)).toBe('1. a')
    const other = session('a2. b'), base = plain('a2. b')
    const replaced = apply(other, base, { ...target(base.nodes[0] as EditableNode, undefined, 0, 1), kind: 'replace', text: '1' })
    expect(replaced.document.body).toBe('12\\. b')
    expect(display(base, replaced)).toBe('12. b')
  })
})

describe('retained text keeps its display at deletion and mark joints', () => {
  const display = (projection: Projection, change: AppliedTransaction) => ((advanceLiteralProjection(projection, change) as Projection).nodes[0] as EditableNode).text
  const literal = (from: number, text: string, marks: LiteralRun['marks'] = []): LiteralRun =>
    ({ kind: 'text', range: range(from, from + bytes(text)), text, marks, maps: [{ kind: 'identity', range: range(from, from + bytes(text)), display: range(0, text.length) }] })
  /** One paragraph with one strong, emphasis or code span between plain text. */
  function marked(before: string, delimiter: '*' | '_' | '`', content: string, after: string) {
    const body = before + delimiter + content + delimiter + after, from = bytes(before) + 1, to = from + bytes(content)
    const kind = ({ '*': 'strong', '_': 'emphasis', '`': 'code' } as const)[delimiter]
    const run = literal(from, content, [{ kind, range: range(from - 1, to + 1), contentRange: range(from, to) }])
    const runs = [...(before ? [literal(0, before)] : []), run, ...(after ? [literal(to + 1, after)] : [])]
    const node: EditableNode = { kind: 'editable', range: range(0, bytes(body)), text: before + content + after, children: runs }
    return { body, node, run, runs, kind, projection: { ...plain(body), nodes: [node] } }
  }
  /** Every local map must spell its display text in the new body. */
  function expectMapsMatch(projection: Projection, body: string) {
    const raw = new TextEncoder().encode(body), decode = (from: number, to: number) => new TextDecoder().decode(raw.subarray(from, to))
    for (const node of projection.nodes) {
      if (node.kind !== 'editable') continue
      for (const child of node.children ?? []) {
        if (child.kind !== 'text') continue
        for (const map of child.maps) {
          const shown = child.text.slice(map.display.from, map.display.to), source = decode(map.range.from, map.range.to)
          expect(map.kind === 'identity' ? source : source.startsWith('\\u{') ? String.fromCodePoint(parseInt(source.slice(3, -1), 16)) : source.slice(1)).toBe(shown)
        }
      }
    }
  }
  function removeMark(fixture: ReturnType<typeof marked>, stored: string, shown: string) {
    const owner = session(fixture.body), intent: VisualIntent = { ...target(fixture.node, fixture.run, 0, fixture.run.text.length), kind: 'inlineMark', mark: fixture.kind, action: 'remove' }
    const change = apply(owner, fixture.projection, intent)
    expect(change.document.body).toBe(stored)
    const local = advanceCommandProjection(fixture.projection, intent, change.edits, 1, fixture.body)
    expect(local).toBeDefined()
    expect((local!.nodes[0] as EditableNode).text).toBe(shown)
    expect(local!.byteLength).toBe(bytes(stored))
    expectMapsMatch(local!, stored)
  }
  it('escapes retained punctuation on both sides of a deletion', () => {
    const owner = session('(x-5'), projection = plain('(x-5')
    const change = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 1, 2), kind: 'replace', text: '' })
    expect(change.document.body).toBe('\\(\\-5')
    expect(display(projection, change)).toBe('(-5')
  })
  it('keeps a minus sign out of text whose code or bold is removed', () => {
    removeMark(marked('a -', '`', '5', ''), 'a \\-5', 'a -5')
    removeMark(marked('a -', '*', '5', ''), 'a \\-5', 'a -5')
  })
  it('applies a bold removal that needs the enum escape', () => {
    removeMark(marked('', '*', '1', '. a'), '1\\. a', '1. a')
  })
  it('escapes punctuation right after a removed closing delimiter', () => {
    removeMark(marked('', '*', 'important', '.'), 'important\\.', 'important.')
  })
  it('never writes a slash right after a strong delimiter', () => {
    const typed = marked('x ', '*', 'b', ' rest'), after = typed.runs[2]!
    const change = apply(session(typed.body), typed.projection, { ...target(typed.node, after, 0), kind: 'replace', text: '/' })
    expect(change.document.body).toBe('x *b*\\/ rest')
    expect(display(typed.projection, change)).toBe('x b/ rest')
    const deleted = marked('', '*', 'b', 'x/ y'), tail = deleted.runs[1]!
    const removal = apply(session(deleted.body), deleted.projection, { ...target(deleted.node, tail, 0, 1), kind: 'replace', text: '' })
    expect(removal.document.body).toBe('*b*\\/ y')
    expect(display(deleted.projection, removal)).toBe('b/ y')
    const inside = marked('', '*', 'b', '')
    const first = apply(session(inside.body), inside.projection, { ...target(inside.node, inside.run, 0), kind: 'replace', text: '/' })
    expect(first.document.body).toBe('*\\/b*')
    expect(display(inside.projection, first)).toBe('/b')
  })
  it('leaves a retained quote as typed when a deletion reaches it', () => {
    const owner = session("Don'xt"), projection = plain("Don'xt")
    const change = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 4, 5), kind: 'replace', text: '' })
    expect(change.document.body).toBe("Don't")
    expect(display(projection, change)).toBe("Don't")
  })
  it('escapes an underscore a deletion moves out of a word', () => {
    const owner = session('x a_b y'), projection = plain('x a_b y')
    const change = apply(owner, projection, { ...target(projection.nodes[0] as EditableNode, undefined, 2, 3), kind: 'replace', text: '' })
    expect(change.document.body).toBe('x \\_b y')
    expect(display(projection, change)).toBe('x _b y')
  })
})

describe('typed spaces', () => {
  const next = '\n\nNext.', space = String.raw`\u{20}`
  /** A paragraph followed by another, as the parser projects it: each escaped space is an escape map. */
  function parsed(text: string, revision: number): Projection {
    const maps: LiteralRun['maps'] = []
    let raw = 0, shown = ''
    for (const [index, part] of text.split(space).entries()) {
      if (index) { maps.push({ kind: 'escape', range: range(raw, raw + space.length), display: range(shown.length, shown.length + 1) }); raw += space.length; shown += ' ' }
      if (part) { maps.push({ kind: 'identity', range: range(raw, raw + bytes(part)), display: range(shown.length, shown.length + part.length) }); raw += bytes(part); shown += part }
    }
    const run: LiteralRun = { kind: 'text', range: range(0, raw), text: shown, maps, marks: [] }
    const body = text + next
    const first: EditableNode = { kind: 'editable', range: range(0, raw), text: shown, children: [run] }
    const second: EditableNode = { kind: 'editable', range: range(raw + 2, bytes(body)), text: 'Next.' }
    return { revision, mode: 'visual', byteLength: bytes(body), nodes: [first, second], diagnostics: [] }
  }
  /** Each key lands after the parse of the previous one arrived. */
  function typeSlowly(start: string, typed: string): string {
    const owner = session(start + next)
    for (const value of typed) {
      const body = owner.snapshot().document.body
      const projection = parsed(body.slice(0, body.length - next.length), owner.snapshot().revision)
      const node = projection.nodes[0] as EditableNode, run = node.children![0] as LiteralRun
      apply(owner, projection, { ...target(node, run, run.text.length), kind: 'replace', text: value })
    }
    return owner.snapshot().document.body
  }
  /** Each key lands on the locally advanced projection, before any parse. */
  function typeFast(start: string, typed: string): string {
    const owner = session(start + next)
    let projection = parsed(start, 0)
    for (const value of typed) {
      const node = projection.nodes[0] as EditableNode, run = inlineNodes(node)[0] as LiteralRun
      const change = apply(owner, projection, { ...target(node, run, run.text.length), kind: 'replace', text: value, historyGroup: 'typing' })
      const local = advanceLiteralProjection(projection, change)
      expect(local).not.toHaveProperty('kind', 'needsParse')
      projection = local as Projection
    }
    return owner.snapshot().document.body
  }
  it('keeps a typed space plain once text follows it, whether or not the parse arrived between keys', () => {
    expect(typeSlowly('The boats leave early.', ' Tides vary.')).toBe('The boats leave early. Tides vary.' + next)
    expect(typeFast('The boats leave early.', ' Tides vary.')).toBe('The boats leave early. Tides vary.' + next)
  })
  it('keeps a space escaped while it still ends the paragraph or follows another space', () => {
    expect(typeSlowly('The boats leave early.', ' ')).toBe(`The boats leave early.${space}` + next)
    expect(typeSlowly('Two', '  x')).toBe(`Two ${space}x` + next)
    expect(typeSlowly(`a${space}`, ' ')).toBe(`a ${space}` + next)
  })
  it('leaves an escaped space alone when the edit does not make its escape unnecessary', () => {
    expect(typeSlowly(`a${space}b`, '!')).toBe(`a${space}b!` + next)
    expect(typeSlowly(`a${space}${space}`, 'b')).toBe(`a${space} b` + next)
  })
  /** A typed trailing space, then `follow` at the end of the paragraph with the projection the parse gives. */
  function after(follow: (owner: SourceSession, projection: Projection, node: EditableNode, run: LiteralRun) => void): string {
    const owner = session(`The boats leave early.${space}` + next), projection = parsed(`The boats leave early.${space}`, 0)
    const node = projection.nodes[0] as EditableNode, run = node.children![0] as LiteralRun
    follow(owner, projection, node, run)
    return owner.snapshot().document.body
  }
  it('writes a typed trailing space plainly when pasted text follows it', () => {
    expect(after((owner, projection, node) => {
      const plan = planRangeEdit(projection, { from: node.range.to, to: node.range.to, content: [{ kind: 'text', text: 'Tides vary.' }], selection: caret(node.range.to), historyGroup: 'paste' }, owner.snapshot())
      expect(plan).not.toHaveProperty('kind', 'rejected')
      const { transaction, projection: local } = plan as RangePlan
      expect(owner.transact(transaction).kind).toBe('applied')
      // The local projection shows the result exactly, so the next key needs no parse.
      const run = inlineNodes(local.nodes[0] as EditableNode)[0] as LiteralRun
      expect(run.text).toBe('The boats leave early. Tides vary.')
      expect(verifyRun(run, new TextEncoder().encode(owner.snapshot().document.body))).toBe(true)
      expect(transaction.selectionAfter).toEqual(caret(bytes('The boats leave early. Tides vary.')))
    })).toBe('The boats leave early. Tides vary.' + next)
  })
  it('writes a typed trailing space plainly when pasted paragraphs follow it', () => {
    expect(after((owner, projection, node) => {
      const blocks: PastedBlock[] = [{ kind: 'paragraph', content: [{ kind: 'text', text: 'Tides vary.' }] }, { kind: 'paragraph', content: [{ kind: 'text', text: 'Winds too.' }] }]
      const plan = planPaste(projection, { from: node.range.to, to: node.range.to }, blocks, owner.snapshot(), caret(node.range.to), 'paste')
      expect(plan).not.toHaveProperty('kind', 'rejected')
      const { transaction, projection: local } = plan as RangePlan
      expect(owner.transact(transaction).kind).toBe('applied')
      const raw = new TextEncoder().encode(owner.snapshot().document.body)
      expect(local.nodes.filter((item): item is EditableNode => item.kind === 'editable').flatMap(item => inlineNodes(item))
        .every(run => run.kind !== 'text' || verifyRun(run, raw))).toBe(true)
      expect(transaction.selectionAfter).toEqual(caret(bytes('The boats leave early. Tides vary.\n\nWinds too.')))
    })).toBe('The boats leave early. Tides vary.\n\nWinds too.' + next)
  })
  it('writes a typed trailing space plainly when an inserted link follows it', () => {
    expect(after((owner, projection, node) => {
      const plan = planRangeEdit(projection, { from: node.range.to, to: node.range.to, content: [{ kind: 'link', href: 'https://example.com/', children: [{ kind: 'text', text: 'Tides' }] }],
        selection: caret(node.range.to), historyGroup: 'link' }, owner.snapshot())
      expect(plan).not.toHaveProperty('kind', 'rejected')
      expect(owner.transact((plan as RangePlan).transaction).kind).toBe('applied')
    })).toBe('The boats leave early. #link("https://example.com/")[Tides]' + next)
  })
  it('writes a typed trailing space plainly when Shift+Enter follows it', () => {
    expect(after((owner, projection, node, run) => { apply(owner, projection, { ...target(node, run, run.text.length), kind: 'break' }) }))
      .toBe('The boats leave early. #linebreak()' + next)
  })
})

describe('text typed into an empty block where no paragraph starts', () => {
  const IMPORT = '#import "sakka.typ": media'
  /** The writing view's projection of a body holding only the import: the import block and the empty block after it. */
  function importOnly(revision = 0): Projection {
    const end = bytes(IMPORT)
    return { revision, mode: 'visual', byteLength: end, diagnostics: [],
      nodes: [{ kind: 'opaque', range: range(0, end), reason: 'unsupported_syntax' }, { kind: 'editable', range: range(end, end), text: '' }],
      sakkaImport: { range: range(0, end), itemsEnd: end, names: ['media'], wildcard: false } }
  }
  it('treats spaces and tabs on a blank line as part of the paragraph break', () => {
    const body = 'A\n \t\n', owner = session(body)
    const node: EditableNode = { kind: 'editable', range: range(5, 5), text: '' }
    const projection: Projection = { revision: 0, mode: 'visual', byteLength: 5, diagnostics: [],
      nodes: [{ kind: 'editable', range: range(0, 1), text: 'A' }, { kind: 'opaque', range: range(1, 5), reason: 'paragraph_separator' }, node] }
    apply(owner, projection, { ...target(node, undefined, 0), kind: 'replace', text: 'x' })
    expect(owner.snapshot().document.body).toBe('A\n \t\nx')
  })
  it('advances the first key locally, so the next keys land before any parse', () => {
    const owner = session(IMPORT)
    let projection = importOnly()
    for (const value of 'Hello') {
      const node = projection.nodes.at(-1) as EditableNode, run = inlineNodes(node)[0] as LiteralRun
      const change = apply(owner, projection, { ...target(node, run, run.text.length), kind: 'replace', text: value, historyGroup: 'typing' })
      const local = advanceLiteralProjection(projection, change)
      expect(local).not.toHaveProperty('kind', 'needsParse')
      projection = local as Projection
    }
    expect(owner.snapshot().document.body).toBe(`${IMPORT}\n\nHello`)
    expect(projection.nodes.map(node => node.kind === 'editable' ? node.text : node.kind)).toEqual(['opaque', 'opaque', 'Hello'])
    expect(projection.sakkaImport?.range).toEqual(range(0, bytes(IMPORT)))
  })
  /** A picture after the import, and the empty block the writing view adds before it for a gap caret there. */
  function beforePicture(revision = 0): Projection {
    const at = bytes(`${IMPORT}\n\n`), end = at + bytes('#media("cat.png")')
    return { revision, mode: 'visual', byteLength: end, diagnostics: [],
      nodes: [{ kind: 'opaque', range: range(0, at), reason: 'unsupported_syntax' }, { kind: 'editable', range: range(at, at), text: '' },
        { kind: 'editable', range: range(at, end), text: '', role: 'media', contentRange: range(end, end), capabilities: [],
          media: { call: 'media', kind: 'image', source: { value: 'cat.png', valueRange: range(at + 7, end - 1) }, arguments: [], appendAt: end - 1 } }],
      sakkaImport: { range: range(0, bytes(IMPORT)), itemsEnd: bytes(IMPORT), names: ['media'], wildcard: false } }
  }
  it('opens nothing for a block with content, without encoding the body', () => {
    const body = `${IMPORT}\n\nText`, owner = session(body), at = bytes(`${IMPORT}\n\n`)
    const node: EditableNode = { kind: 'editable', range: range(at, at + 4), text: 'Text' }
    const projection: Projection = { ...importOnly(), byteLength: bytes(body), nodes: [{ kind: 'opaque', range: range(0, at), reason: 'unsupported_syntax' }, node] }
    const encode = vi.spyOn(TextEncoder.prototype, 'encode')
    try {
      expect(openBlock(projection, owner.snapshot(), node)).toBeUndefined()
      expect(encode.mock.calls.filter(([text]) => text === body)).toHaveLength(0)
    } finally { encode.mockRestore() }
  })
  it('writes the paragraph breaks after text typed into an empty block that a block follows on its line', () => {
    const owner = session(`${IMPORT}\n\n#media("cat.png")`), projection = beforePicture()
    const node = projection.nodes[1] as EditableNode
    apply(owner, projection, { ...target(node, inlineNodes(node)[0] as LiteralRun, 0), kind: 'replace', text: '-' })
    expect(owner.snapshot().document.body).toBe(`${IMPORT}\n\n\\-\n\n#media("cat.png")`)
  })
  it('advances text typed before a following block locally, so the next keys land before any parse', () => {
    const owner = session(`${IMPORT}\n\n#media("cat.png")`)
    let projection = beforePicture()
    for (const value of 'Hi') {
      const node = projection.nodes[1] as EditableNode, run = inlineNodes(node)[0] as LiteralRun
      const change = apply(owner, projection, { ...target(node, run, run.text.length), kind: 'replace', text: value, historyGroup: 'typing' })
      const local = advanceLiteralProjection(projection, change)
      expect(local).not.toHaveProperty('kind', 'needsParse')
      projection = local as Projection
    }
    const body = owner.snapshot().document.body
    expect(body).toBe(`${IMPORT}\n\nHi\n\n#media("cat.png")`)
    expect(projection.byteLength).toBe(bytes(body))
    const text = projection.nodes[1] as EditableNode
    expect(text.text).toBe('Hi')
    expect(verifyRun(inlineNodes(text)[0] as LiteralRun, new TextEncoder().encode(body))).toBe(true)
    const picture = projection.nodes.at(-1) as EditableNode
    expect(picture.range).toEqual(range(bytes(`${IMPORT}\n\nHi\n\n`), bytes(body)))
    expect(picture.media?.source.valueRange).toEqual(range(bytes(`${IMPORT}\n\nHi\n\n`) + 7, bytes(body) - 1))
  })
})
