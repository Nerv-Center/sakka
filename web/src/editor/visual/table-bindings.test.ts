import { describe, expect, it, vi } from 'vitest'
import { acceptRefresh, beginRefresh, type RefreshFlight, type SnapshotCandidate } from './table-bindings'
import { createSourceSession } from './source-session'
import type { DocumentDraft, TableBindingV1 } from './document-types'
const id = '11111111-1111-4111-8111-111111111111', connection = '22222222-2222-4222-8222-222222222222'
const nextId = '33333333-3333-4333-8333-333333333333', target = { kind: 'post' as const, postId: id }
const now = Date.parse('2026-10-27T12:00:00Z')
async function snapshot(csvUtf8 = '0012,=SUM(A1)\n😀,tail\n') {
  const bytes = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(csvUtf8))
  return { id: nextId, csvUtf8, sha256: Array.from(new Uint8Array(bytes), value => value.toString(16).padStart(2, '0')).join(''), fetchedAt: '2026-10-27T11:59:00Z' }
}
function setup() {
  const binding: TableBindingV1 = { version: 1, id, connectionId: connection, connectionRevision: '1', resolution: 'linked',
    snapshot: { id, csvUtf8: 'old\n', sha256: 'a'.repeat(64), fetchedAt: '2026-10-26T00:00:00Z' } }
  const document: DocumentDraft = { body: 'prose\r\n#table(stroke: 1pt) // retain 😀', frontmatter: { raw: 'raw', bodySeparator: '\r\n' },
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null, visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [binding] }
  const session = createSourceSession(document), flight = beginRefresh(session.snapshot(), target, id) as RefreshFlight
  return { session, flight, binding }
}
async function candidate(flight: RefreshFlight): Promise<SnapshotCandidate> {
  return { target, bindingId: id, connectionId: connection, connectionRevision: '1', startingSnapshot: flight.startingSnapshot,
    snapshot: await snapshot(), expiresAt: '2026-10-28T12:00:00Z' }
}
function change(session: ReturnType<typeof createSourceSession>, envelope: { tableSources?: TableBindingV1[] } = {}) {
  return session.transact({ baseRevision: session.snapshot().revision, origin: 'source', edits: [{ range: { from: 0, to: 0 }, expected: '', insert: '// style changed\r\n' }],
    envelope, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'other' })
}
describe('source table refresh', () => {
  it('accepts one envelope-only undoable transaction and undo/redo never fetch', async () => {
    const { session, flight, binding } = setup(), proof = await candidate(flight), before = session.snapshot()
    expect(await acceptRefresh(session, flight, proof, 'automatic', now)).toMatchObject({ kind: 'applied', revision: 1, edits: [] })
    expect(session.snapshot().document).toEqual({ ...before.document, tableSources: [{ ...binding, snapshot: proof.snapshot }] })
    expect(session.undo()?.document).toEqual(before.document)
    expect(session.redo()?.document.tableSources[0]?.snapshot).toEqual(proof.snapshot)
  })
  it('requires exact revision automatically but explicit acceptance preserves prose/style/other bindings', async () => {
    const { session, flight, binding } = setup(), proof = await candidate(flight)
    const other = { ...binding, id: connection }; change(session, { tableSources: [binding, other] })
    const before = session.snapshot()
    expect(await acceptRefresh(session, flight, proof, 'automatic', now)).toMatchObject({ code: 'stale_document' })
    expect(await acceptRefresh(session, flight, proof, 'explicit', now)).toMatchObject({ kind: 'applied', revision: 2 })
    expect(session.snapshot().document).toEqual({ ...before.document, tableSources: [{ ...binding, snapshot: proof.snapshot }, other] })
  })
  it.each(['connectionId', 'connectionRevision', 'snapshot', 'resolution'] as const)('rejects changed binding %s and retains source', async field => {
    const { session, flight, binding } = setup(), proof = await candidate(flight)
    const altered = { ...binding, [field]: field === 'snapshot' ? { ...binding.snapshot, id: nextId } : field === 'resolution' ? 'unresolved' : field === 'connectionRevision' ? '2' : id }
    change(session, { tableSources: [altered] }); const before = session.snapshot()
    expect(await acceptRefresh(session, flight, proof, 'explicit', now)).toMatchObject({ code: 'changed_binding' })
    expect(session.snapshot()).toEqual(before)
  })
  it('distinguishes missing and unresolved bindings before fetch', () => {
    const { session, binding } = setup()
    expect(beginRefresh(session.snapshot(), target, nextId)).toMatchObject({ code: 'missing_binding' })
    change(session, { tableSources: [{ ...binding, resolution: 'unresolved' }] })
    expect(beginRefresh(session.snapshot(), target, id)).toMatchObject({ code: 'unresolved_binding' })
  })
  it.each(['target', 'bindingId', 'connectionId', 'connectionRevision', 'startingSnapshot', 'sha256', 'csvUtf8', 'expiresAt'] as const)('rejects forged %s proof without changing source', async field => {
    const { session, flight } = setup(), proof = await candidate(flight)
    if (field === 'target') proof.target = { kind: 'draft', draftSessionId: id }
    else if (field === 'sha256') proof.snapshot.sha256 = 'a'.repeat(64)
    else if (field === 'csvUtf8') proof.snapshot.csvUtf8 += 'other,row\n'
    else if (field === 'startingSnapshot') proof.startingSnapshot = { id: nextId, sha256: 'a'.repeat(64) }
    else if (field === 'expiresAt') proof.expiresAt = 'invalid'
    else proof[field] = field === 'connectionRevision' ? '2' : nextId
    const before = session.snapshot()
    expect(await acceptRefresh(session, flight, proof, 'explicit', now)).toMatchObject({ code: 'invalid_proof' })
    expect(session.snapshot()).toEqual(before)
  })
  it('distinguishes expiry and deletion; failed acceptance keeps last snapshot', async () => {
    const { session, flight } = setup(), proof = await candidate(flight), before = session.snapshot()
    expect(await acceptRefresh(session, flight, proof, 'explicit', Date.parse(proof.expiresAt))).toMatchObject({ code: 'expired_candidate' })
    expect(session.snapshot()).toEqual(before)
    change(session, { tableSources: [] })
    expect(await acceptRefresh(session, flight, proof, 'explicit', now)).toMatchObject({ code: 'missing_binding' })
  })
  it.each(['', '""\n', 'a\tb,c\n', '"😀\r\nquoted",0012\n'])('accepts exact canonical CSV %j', async csv => {
    const { session, flight } = setup(), proof = await candidate(flight); proof.snapshot = await snapshot(csv)
    expect(await acceptRefresh(session, flight, proof, 'explicit', now)).toMatchObject({ kind: 'applied' })
  })
  it.each(['a,b\r\n', '"a",b\n', 'a,b', 'a,b\nc\n', 'x'.repeat(16385) + '\n', '\ud800\n'])('rejects noncanonical/invalid/over-limit CSV', async csv => {
    const { session, flight } = setup(), proof = await candidate(flight); proof.snapshot = await snapshot(csv)
    expect(await acceptRefresh(session, flight, proof, 'explicit', now)).toMatchObject({ code: 'invalid_proof' })
  })
  it('rechecks binding and automatic revision after asynchronous hashing', async () => {
    const { session, flight, binding } = setup(), proof = await candidate(flight)
    const original = crypto.subtle.digest.bind(crypto.subtle)
    const spy = vi.spyOn(crypto.subtle, 'digest').mockImplementation(async (...args) => {
      change(session, { tableSources: [{ ...binding, connectionRevision: '2' }] }); return original(...args)
    })
    try { expect(await acceptRefresh(session, flight, proof, 'explicit', now)).toMatchObject({ code: 'changed_binding' }) }
    finally { spy.mockRestore() }
  })
})

it('blocks refresh when composition or scope changes while hashing and reads caret only at commit', async () => {
  const { session, flight } = setup(), proof = await candidate(flight), before = session.snapshot()
  let allowed = true, caret = 0
  const original = crypto.subtle.digest.bind(crypto.subtle)
  const spy = vi.spyOn(crypto.subtle, 'digest').mockImplementation(async (...args) => { allowed = false; caret = 3; return original(...args) })
  try {
    expect(await acceptRefresh(session, flight, proof, 'explicit', now, { canAccept: () => allowed,
      selection: () => ({ anchor: caret, head: caret, affinity: 'after' }) })).toMatchObject({ code: 'blocked' })
    expect(session.snapshot()).toEqual(before)
  } finally { spy.mockRestore() }
  allowed = true
  expect(await acceptRefresh(session, flight, proof, 'explicit', now, { canAccept: () => allowed,
    selection: () => ({ anchor: caret, head: caret, affinity: 'after' }) })).toMatchObject({ kind: 'applied', selectionAfter: { anchor: 3, head: 3 } })
})
