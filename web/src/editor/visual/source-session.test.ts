import { afterEach, describe, expect, it, vi } from 'vitest'
import { createSourceSession } from './source-session'
import type { DocumentDraft, DocumentTransaction, TableBindingV1 } from './document-types'

function document(body = 'abc'): DocumentDraft {
  return { frontmatter: { raw: '[post]\r\nunknown = "preserve"', bodySeparator: '\r\n\r\n' }, body,
    metadata: { title: 'Title', tags: ['tag'], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
}
const selection = (at: number) => ({ anchor: at, head: at, affinity: 'after' as const })
function tx(baseRevision = 0, overrides: Partial<DocumentTransaction> = {}): DocumentTransaction {
  return { baseRevision, origin: 'source', edits: [], selection: selection(0), historyGroup: 'block-a', ...overrides }
}
const binding: TableBindingV1 = { version: 1, id: 'table-a', connectionId: 'connection-a', connectionRevision: '1', resolution: 'linked',
  snapshot: { id: 'snapshot-a', csvUtf8: 'a,b\n', sha256: 'abc', fetchedAt: '2026-10-27T00:00:00Z' } }

describe('source session', () => {
  afterEach(() => vi.useRealTimers())

  it('restores the authoritative recovery revision without inventing history', () => {
    const original = document('a\r\n😀')
    const owner = createSourceSession(original, 7)
    expect(owner.snapshot()).toEqual({ revision: 7, document: original })
    expect(owner.undo()).toBeUndefined()
    expect(owner.transact(tx(7, { edits: [{ range: { from: 0, to: 1 }, expected: 'a', insert: 'A' }] }))).toMatchObject({ revision: 8 })
    expect(owner.undo()).toMatchObject({ revision: 9, document: original })
    expect(owner.redo()).toMatchObject({ revision: 10, document: { body: 'A\r\n😀' } })
    for (const revision of [-1, 0.5, NaN, Infinity, Number.MAX_SAFE_INTEGER + 1]) {
      expect(() => createSourceSession(original, revision)).toThrow()
    }
    const exhausted = createSourceSession(original, Number.MAX_SAFE_INTEGER)
    expect(exhausted.transact(tx(Number.MAX_SAFE_INTEGER, { edits: [{ range: { from: 0, to: 1 }, expected: 'a', insert: 'A' }] }))).toMatchObject({ kind: 'rejected', code: 'limit' })
    expect(exhausted.snapshot().document).toEqual(original)
  })

  it('preserves mixed EOL and Unicode and does not record no-op transactions', () => {
    const original = 'a\r\n😀é\rb\n'
    const session = createSourceSession(document(original))
    expect(session.transact(tx())).toMatchObject({ revision: 0, document: { body: original } })
    expect(session.snapshot().document.body).toBe(original)
    expect(session.undo()).toBeUndefined()
  })

  it('rejects the whole transaction when its second edit does not match', () => {
    const session = createSourceSession(document())
    const before = session.snapshot()
    expect(session.transact(tx(0, { edits: [
      { range: { from: 0, to: 1 }, expected: 'a', insert: 'A' },
      { range: { from: 2, to: 3 }, expected: 'wrong', insert: 'C' },
    ], envelope: { metadata: { title: 'Changed' }, tableSources: [binding] } }))).toMatchObject({ code: 'source_mismatch', revision: 0 })
    expect(session.snapshot()).toEqual(before)
    expect(session.undo()).toBeUndefined()
  })

  it('rejects stale and non-safe base revisions without advancing history', () => {
    const session = createSourceSession(document())
    for (const base of [-1, 0.5, Number.NaN, Number.MAX_SAFE_INTEGER + 1, 1]) {
      expect(session.transact(tx(base))).toMatchObject({ code: 'stale_revision', revision: 0 })
    }
    expect(session.snapshot()).toEqual({ revision: 0, document: document() })
    expect(session.undo()).toBeUndefined()
  })

  it('rejects unordered overlapping and invalid Unicode/EOL edits atomically', () => {
    const session = createSourceSession(document('a\r\n😀b'))
    for (const edits of [
      [{ range: { from: 1, to: 2 }, expected: '\r', insert: '' }],
      [{ range: { from: 3, to: 4 }, expected: '', insert: '' }],
      [{ range: { from: 0, to: 0 }, expected: '', insert: '\ud800' }],
      [{ range: { from: 3, to: 7 }, expected: '😀', insert: '' }, { range: { from: 0, to: 1 }, expected: 'a', insert: '' }],
      [{ range: { from: 0, to: 3 }, expected: 'a\r\n', insert: '' }, { range: { from: 1, to: 3 }, expected: '\r\n', insert: '' }],
    ]) expect(session.transact(tx(0, { edits }))).toMatchObject({ code: 'invalid_boundary' })
    expect(session.snapshot().document.body).toBe('a\r\n😀b')
  })

  it('reverse applies immutable base ranges and maps selections with affinity', () => {
    const session = createSourceSession(document('a😀b\r\nc'))
    const result = session.transact(tx(0, { edits: [
      { range: { from: 0, to: 1 }, expected: 'a', insert: 'AAA' },
      { range: { from: 5, to: 6 }, expected: 'b', insert: '中' },
    ], selection: selection(6) }))
    expect(result).toMatchObject({ revision: 1, document: { body: 'AAA😀中\r\nc' }, selectionBefore: selection(6), selectionAfter: selection(10),
      inverseEdits: [{ range: { from: 0, to: 3 }, expected: 'AAA', insert: 'a' }, { range: { from: 7, to: 10 }, expected: '中', insert: 'b' }] })
    expect(session.undo()).toMatchObject({ revision: 2, document: { body: 'a😀b\r\nc' }, selectionAfter: selection(6) })
    expect(session.redo()).toMatchObject({ revision: 3, document: { body: 'AAA😀中\r\nc' }, selectionAfter: selection(10) })
  })

  it('undo crosses source, metadata and refresh origins with bindings atomically', () => {
    const session = createSourceSession(document())
    session.transact(tx(0, { edits: [{ range: { from: 3, to: 3 }, expected: '', insert: '!' }], selection: selection(3) }))
    session.transact(tx(1, { origin: 'metadata', envelope: { metadata: { title: 'Changed' } }, selection: selection(4) }))
    session.transact(tx(2, { origin: 'refresh', envelope: { tableSources: [binding] }, selection: selection(4) }))
    expect(session.undo()).toMatchObject({ revision: 4, document: { body: 'abc!', metadata: { title: 'Changed' }, tableSources: [] } })
    expect(session.undo()).toMatchObject({ revision: 5, document: { body: 'abc!', metadata: { title: 'Title' } } })
    expect(session.undo()).toMatchObject({ revision: 6, document: { body: 'abc' }, selectionAfter: selection(3) })
    session.redo(); session.redo()
    expect(session.redo()).toMatchObject({ revision: 9, document: { body: 'abc!', metadata: { title: 'Changed' }, tableSources: [binding] } })
  })

  it('groups adjacent same-block typing only while the selection stays continuous within 500 ms', () => {
    vi.useFakeTimers(); vi.setSystemTime(1000)
    const session = createSourceSession(document(''))
    session.transact(tx(0, { edits: [{ range: { from: 0, to: 0 }, expected: '', insert: 'a' }] }))
    vi.advanceTimersByTime(500)
    session.transact(tx(1, { edits: [{ range: { from: 1, to: 1 }, expected: '', insert: 'b' }], selection: selection(1) }))
    expect(session.undo()).toMatchObject({ document: { body: '' } })
    session.redo()
    session.transact(tx(4, { edits: [{ range: { from: 0, to: 0 }, expected: '', insert: 'x' }], selection: selection(0) }))
    expect(session.undo()).toMatchObject({ document: { body: 'ab' } })
    expect(session.undo()).toMatchObject({ document: { body: '' } })
  })

  it.each(['time', 'block', 'origin', 'mode', 'paste'] as const)('closes typing groups on %s boundaries', kind => {
    vi.useFakeTimers(); vi.setSystemTime(1000)
    const session = createSourceSession(document(''))
    session.transact(tx(0, { edits: [{ range: { from: 0, to: 0 }, expected: '', insert: 'a' }] }))
    if (kind === 'time') vi.advanceTimersByTime(501)
    if (kind === 'mode') session.closeHistoryGroup()
    session.transact(tx(1, { edits: [{ range: { from: 1, to: 1 }, expected: '', insert: 'b' }], selection: selection(1),
      historyGroup: kind === 'block' ? 'block-b' : 'block-a', origin: kind === 'origin' ? 'visual' : kind === 'paste' ? 'paste' : 'source' }))
    expect(session.undo()).toMatchObject({ document: { body: 'a' } })
    expect(session.undo()).toMatchObject({ document: { body: '' } })
  })

  it('commits composed input and clipboard EOL as one atomic undo unit each', () => {
    const session = createSourceSession(document('x'))
    session.transact(tx(0, { historyGroup: 'composition-1', edits: [{ range: { from: 1, to: 1 }, expected: '', insert: '日本語' }], selection: selection(1) }))
    session.transact(tx(1, { origin: 'paste', edits: [{ range: { from: 10, to: 10 }, expected: '', insert: '\r\na\rb\n' }], selection: selection(10) }))
    expect(session.undo()).toMatchObject({ document: { body: 'x日本語' } })
    expect(session.undo()).toMatchObject({ document: { body: 'x' } })
  })

  it('owns input and output copies including subscriber notifications', () => {
    const original = document()
    const session = createSourceSession(original)
    original.metadata.tags.push('leak'); original.body = 'leak'
    const unsub = session.subscribe(change => { change.document.body = 'listener leak'; change.document.metadata.tags.push('leak') })
    const input = tx(0, { envelope: { metadata: { tags: ['new'] }, tableSources: [structuredClone(binding)] } })
    const result = session.transact(input)
    input.envelope!.metadata!.tags!.push('leak'); input.envelope!.tableSources![0]!.snapshot.csvUtf8 = 'leak'
    if ('document' in result) result.document.body = 'return leak'
    const snap = session.snapshot(); snap.document.metadata.tags.push('leak')
    expect(session.snapshot().document).toEqual({ ...document(), metadata: { ...document().metadata, tags: ['new'] }, tableSources: [binding] })
    unsub()
    expect(session.undo()).toMatchObject({ document: document() })
  })

  it('caps history at 100 groups and discards redo after a new effective edit', () => {
    const session = createSourceSession(document(''))
    for (let i = 0; i < 101; i++) session.transact(tx(i, { origin: 'paste', edits: [{ range: { from: i, to: i }, expected: '', insert: 'a' }], selection: selection(i) }))
    for (let i = 0; i < 100; i++) expect(session.undo()).toBeDefined()
    expect(session.undo()).toBeUndefined()
    expect(session.snapshot().document.body).toBe('a')
    session.transact(tx(201, { origin: 'paste', edits: [{ range: { from: 1, to: 1 }, expected: '', insert: 'z' }], selection: selection(1) }))
    expect(session.redo()).toBeUndefined()
  })

  it('rejects an oversized inverse envelope without changing source or history', () => {
    const session = createSourceSession(document())
    const before = session.snapshot()
    // One byte over the 1 MiB of snapshot CSV a document may hold, which no edit can pass.
    expect(session.transact(tx(0, { envelope: { tableSources: [{ ...binding, snapshot: { ...binding.snapshot, csvUtf8: 'a'.repeat(1024 * 1024 + 1) } }] } }))).toMatchObject({ code: 'limit', revision: 0 })
    expect(session.snapshot()).toEqual(before)
    expect(session.undo()).toBeUndefined()
  })

  it('rebases only the persistence header while semantic undo preserves new unknown fields', () => {
    const session = createSourceSession(document())
    session.transact(tx(0, { origin: 'metadata', envelope: { metadata: { title: 'Changed' } } }))
    const header = '[post]\nunknown = "new server field"\ntitle = "Changed"'
    expect(session.rebaseFrontmatter('wrong', { raw: header, bodySeparator: '\n\n' })).toBe(false)
    expect(session.rebaseFrontmatter(document().frontmatter.raw, { raw: header, bodySeparator: '\n\n' })).toBe(true)
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { frontmatter: { raw: header, bodySeparator: '\n\n' } } })
    expect(session.undo()).toMatchObject({ revision: 2, document: { metadata: { title: 'Title' }, frontmatter: { raw: header, bodySeparator: '\n\n' } } })
    expect(session.redo()).toMatchObject({ revision: 3, document: { metadata: { title: 'Changed' }, frontmatter: { raw: header, bodySeparator: '\n\n' } } })
  })

  it('preserves reversible edits when removing text creates a CRLF seam', () => {
    const session = createSourceSession(document('\rX\n'))
    expect(session.transact(tx(0, { origin: 'paste', edits: [{ range: { from: 1, to: 2 }, expected: 'X', insert: '' }] }))).toMatchObject({ document: { body: '\r\n' } })
    expect(session.undo()).toMatchObject({ document: { body: '\rX\n' } })
    expect(session.redo()).toMatchObject({ document: { body: '\r\n' } })
  })

  it('does not merge a remote edit merely because the caret is continuous', () => {
    const session = createSourceSession(document('abc'))
    session.transact(tx(0, { edits: [{ range: { from: 3, to: 3 }, expected: '', insert: 'd' }], selection: selection(3) }))
    session.transact(tx(1, { edits: [{ range: { from: 0, to: 0 }, expected: '', insert: 'X' }], selection: selection(4) }))
    expect(session.undo()).toMatchObject({ document: { body: 'abcd' } })
    expect(session.undo()).toMatchObject({ document: { body: 'abc' } })
  })


  it('round trips randomized raw ranges without changing surrounding Unicode or EOL', () => {
    let seed = 137
    const tokens = ['pre', '😀', '\r\n', 'é', '\r', '中', '\n', '👩‍💻', 'tail']
    const next = () => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed }
    for (let run = 0; run < 60; run++) {
      let body = ''
      for (let i = 0; i < 20; i++) body += tokens[next() % tokens.length]!
      const boundaries = [0]
      let position = 0
      for (const scalar of body) {
        position += scalar.length
        if (!(body[position - 1] === '\r' && body[position] === '\n')) boundaries.push(position)
      }
      const x = boundaries[next() % boundaries.length]!, y = boundaries[next() % boundaries.length]!
      const from = Math.min(x, y), to = Math.max(x, y), insert = tokens[next() % tokens.length]!
      const expectedBody = body.slice(0, from) + insert + body.slice(to)
      const session = createSourceSession(document(body))
      const change = session.transact(tx(0, { origin: 'paste', selection: { anchor: 0, head: 0, affinity: 'before' },
        edits: [{ range: { from: new TextEncoder().encode(body.slice(0, from)).length,
          to: new TextEncoder().encode(body.slice(0, to)).length }, expected: body.slice(from, to), insert }] }))
      expect(change).toMatchObject({ document: { body: expectedBody } })
      if (expectedBody !== body) {
        expect(session.undo()).toMatchObject({ revision: 2, document: { body } })
        expect(session.redo()).toMatchObject({ revision: 3, document: { body: expectedBody } })
      }
    }
  })


  it('rejects an initial body over 4 MiB and counts UTF-8 bytes rather than code units', () => {
    for (const body of ['a'.repeat(4 * 1024 * 1024 + 1), '😀'.repeat(1024 * 1024 + 1)]) {
      expect(() => createSourceSession(document(body))).toThrowError(expect.objectContaining({ code: 'limit' }))
    }
  })

  it('rejects oversized edited source atomically without discarding earlier history', () => {
    const session = createSourceSession(document())
    session.transact(tx(0, { origin: 'metadata', envelope: { metadata: { title: 'Prior' } } }))
    const before = session.snapshot()
    expect(session.transact(tx(1, { edits: [{ range: { from: 0, to: 3 }, expected: 'abc', insert: '😀'.repeat(1024 * 1024 + 1) }],
      envelope: { metadata: { title: 'Rejected' } } }))).toMatchObject({ code: 'limit', revision: 1 })
    expect(session.snapshot()).toEqual(before)
    expect(session.undo()).toMatchObject({ document: { body: 'abc', metadata: { title: 'Title' } } })
  })

  it.each(['csv', 'count'] as const)('enforces aggregate snapshot %s limits at construction and atomically on edit', kind => {
    const bindings = kind === 'count' ? Array.from({ length: 33 }, (_, i) => ({ ...binding, id: `table-${i}` }))
      : [{ ...binding, snapshot: { ...binding.snapshot, csvUtf8: 'é'.repeat(256 * 1024 + 1) } },
        { ...binding, id: 'table-b', snapshot: { ...binding.snapshot, csvUtf8: 'é'.repeat(256 * 1024) } }]
    expect(() => createSourceSession({ ...document(), tableSources: bindings })).toThrowError(expect.objectContaining({ code: 'limit' }))
    const session = createSourceSession(document())
    session.transact(tx(0, { origin: 'metadata', envelope: { metadata: { title: 'Prior' } } }))
    const before = session.snapshot()
    expect(session.transact(tx(1, { edits: [{ range: { from: 0, to: 1 }, expected: 'a', insert: 'A' }],
      envelope: { tableSources: bindings, metadata: { title: 'Rejected' } } }))).toMatchObject({ code: 'limit', revision: 1 })
    expect(session.snapshot()).toEqual(before)
    expect(session.undo()).toMatchObject({ document: document() })
  })

  it('rejects malformed initial data and malformed snapshot updates with stable errors', () => {
    for (const bad of [null, { ...document(), body: 7 }, { ...document(), metadata: null },
      { ...document(), frontmatter: { raw: 7, bodySeparator: '' } }, { ...document(), tableSources: [null] },
      { ...document(), tableSources: [{ ...binding, snapshot: { ...binding.snapshot, csvUtf8: 7 } }] }]) {
      expect(() => createSourceSession(bad as unknown as DocumentDraft)).toThrowError(expect.objectContaining({ code: 'unsupported_edit' }))
    }
    const invalid = { ...binding, snapshot: { ...binding.snapshot, csvUtf8: '\ud800' } }
    expect(() => createSourceSession({ ...document(), tableSources: [invalid] })).toThrowError(expect.objectContaining({ code: 'invalid_boundary' }))
    const session = createSourceSession(document())
    const before = session.snapshot()
    expect(session.transact(tx(0, { envelope: { tableSources: [invalid] } }))).toMatchObject({ code: 'invalid_boundary' })
    expect(session.snapshot()).toEqual(before)
    expect(session.undo()).toBeUndefined()
  })

  it('places a snippet caret inside inserted source and preserves it through undo and redo', () => {
    const session = createSourceSession(document(''))
    const caret = selection(7)
    expect(session.transact(tx(0, { origin: 'toolbar', edits: [{ range: { from: 0, to: 0 }, expected: '', insert: '#link("")[]' }],
      selectionAfter: caret }))).toMatchObject({ revision: 1, selectionBefore: selection(0), selectionAfter: caret, document: { body: '#link("")[]' } })
    caret.head = 0
    expect(session.undo()).toMatchObject({ revision: 2, selectionAfter: selection(0), document: { body: '' } })
    expect(session.redo()).toMatchObject({ revision: 3, selectionAfter: selection(7), document: { body: '#link("")[]' } })
  })

  it.each([2, 3, 6, -1, 0.5])('rejects invalid explicit result selection %s without any mutation', at => {
    const session = createSourceSession(document(''))
    const before = session.snapshot()
    expect(session.transact(tx(0, { origin: 'toolbar', edits: [{ range: { from: 0, to: 0 }, expected: '', insert: 'a😀' }],
      selectionAfter: selection(at), envelope: { metadata: { title: 'Rejected' } } }))).toMatchObject({ code: 'invalid_boundary', revision: 0 })
    expect(session.snapshot()).toEqual(before)
    expect(session.undo()).toBeUndefined()
  })


  it('undoes and redoes a long adjacent Unicode typing group with exact selections', () => {
    const body = 'Article\r\n😀é\rparagraph\n'
    const session = createSourceSession(document(body))
    let after = body, offset = new TextEncoder().encode(body).length
    const start = offset
    for (let i = 0; i < 100; i++) {
      const insert = ['a', '😀', '中'][i % 3]!
      const nextOffset = offset + new TextEncoder().encode(insert).length
      expect(session.transact(tx(i, { historyGroup: 'long-run', edits: [{ range: { from: offset, to: offset }, expected: '', insert }],
        selection: selection(offset), selectionAfter: selection(nextOffset) }))).toMatchObject({ revision: i + 1, selectionAfter: selection(nextOffset) })
      after += insert; offset = nextOffset
    }
    expect(session.undo()).toMatchObject({ revision: 101, document: { body }, selectionBefore: selection(offset), selectionAfter: selection(start) })
    expect(session.redo()).toMatchObject({ revision: 102, document: { body: after }, selectionBefore: selection(start), selectionAfter: selection(offset) })
  })

  it.each(['backward', 'forward'] as const)('retains Unicode order and selections across adjacent %s deletions', direction => {
    const session = createSourceSession(document('a😀中z'))
    const backward = direction === 'backward'
    const first = backward ? { from: 5, to: 8, expected: '中', before: 8, after: 5 }
      : { from: 1, to: 5, expected: '😀', before: 1, after: 1 }
    const second = backward ? { from: 1, to: 5, expected: '😀', before: 5, after: 1 }
      : { from: 1, to: 4, expected: '中', before: 1, after: 1 }
    for (const [index, item] of [first, second].entries()) {
      session.transact(tx(index, { historyGroup: 'delete-run', edits: [{ range: { from: item.from, to: item.to }, expected: item.expected, insert: '' }],
        selection: selection(item.before), selectionAfter: selection(item.after) }))
    }
    expect(session.snapshot().document.body).toBe('az')
    expect(session.undo()).toMatchObject({ revision: 3, document: { body: 'a😀中z' }, selectionAfter: selection(first.before) })
    expect(session.redo()).toMatchObject({ revision: 4, document: { body: 'az' }, selectionAfter: selection(second.after) })
  })


  it('preserves CRLF creation during a deletion run without merging a widened seam edit', () => {
    const session = createSourceSession(document('a\rXY\nz'))
    session.transact(tx(0, { historyGroup: 'seam', edits: [{ range: { from: 2, to: 3 }, expected: 'X', insert: '' }],
      selection: selection(3), selectionAfter: selection(2) }))
    expect(session.transact(tx(1, { historyGroup: 'seam', edits: [{ range: { from: 2, to: 3 }, expected: 'Y', insert: '' }],
      selection: selection(2), selectionAfter: selection(1) }))).toMatchObject({ document: { body: 'a\r\nz' } })
    expect(session.undo()).toMatchObject({ document: { body: 'a\rY\nz' }, selectionAfter: selection(2) })
    expect(session.undo()).toMatchObject({ document: { body: 'a\rXY\nz' }, selectionAfter: selection(3) })
    session.redo()
    expect(session.redo()).toMatchObject({ document: { body: 'a\r\nz' }, selectionAfter: selection(1) })
  })

})
