import { createRecoveryStore, type RecoveryKey, type RecoveryOutcome } from '../../src/editor/visual/recovery'
import { createSaveFlightHandler, type SaveFlight, type PostDocumentState } from '../../src/editor/visual/save-flight'
import { createSourceSession } from '../../src/editor/visual/source-session'
import type { DocumentDraft } from '../../src/editor/visual/document-types'

const draftId = '11111111-1111-4111-8111-111111111111', postId = '22222222-2222-4222-8222-222222222222'
const requestId = '33333333-3333-4333-8333-333333333333'
const key: RecoveryKey = { userId: 'browser-alice', space: 'proof', target: { kind: 'draft', draftSessionId: draftId } }
const postKey: RecoveryKey = { ...key, target: { kind: 'post', postId } }
function draft(body = 'a\r\n😀b'): DocumentDraft {
  return { body, frontmatter: { raw: '[post]\r\nunknown = "keep"', bodySeparator: '\r\n\r\n' },
    metadata: { title: 'Title', tags: ['original'], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
}
const binding = { version: 1 as const, id: postId, connectionId: draftId, connectionRevision: '1', resolution: 'linked' as const,
  snapshot: { id: postId, csvUtf8: 'a,b\n', sha256: 'abc', fetchedAt: '2026-10-27T00:00:00Z' } }
function storage() { const recovery = createRecoveryStore(); recovery.setScope({ userId: key.userId, space: key.space }); return recovery }
function response(flight: SaveFlight): PostDocumentState {
  return { postId, location: { space: key.space, category: 'blog', slug: 'proof' }, draftRevision: '12', publishedRevision: null, schedule: null,
    document: { ...structuredClone(flight.requested.document), frontmatter: { raw: '[post]\nunknown = "server retained"\ntitle = "Title"', bodySeparator: '\n\n' } } }
}
function describe(value: RecoveryOutcome) {
  const error = value.error && typeof value.error === 'object' ? value.error as { name?: string; message?: string } : undefined
  return { operation: value.operation, saved: value.saved, fallback: value.fallback, error: error ? { name: error.name, message: error.message } : undefined }
}
const proof = {
  async beginUnknown() {
    const recovery = storage(), session = createSourceSession(draft())
    let posted!: () => void, lose!: (error: Error) => void
    const sent = new Promise<void>(resolve => { posted = resolve }), lost = new Promise<PostDocumentState>((_resolve, reject) => { lose = reject })
    const calls: SaveFlight[] = []
    const handler = createSaveFlightHandler({ session, recovery, key, baseRevision: null, requireCreationContext: true,
      transport: async flight => { calls.push(structuredClone(flight)); posted(); return lost } })
    const pending = handler.save(requestId, { category: 'blog', slug: 'proof' })
    await sent
    const beforeDispatch = (await recovery.readRecovery(key)).record!
    const change = session.transact({ baseRevision: 0, origin: 'source', historyGroup: 'later',
      edits: [{ range: { from: 8, to: 8 }, expected: '', insert: '!' }], envelope: { metadata: { title: 'Later', tags: ['later'] }, tableSources: [binding] },
      selection: { anchor: 8, head: 8, affinity: 'after' } })
    if (change.kind !== 'applied') throw new Error('Native recovery proof edit failed')
    const write = await recovery.saveRecovery(key, { version: 1, baseRevision: null, snapshot: session.snapshot() })
    lose(new Error('Response lost after create'))
    const result = await pending, record = (await recovery.readRecovery(key)).record!
    handler.dispose(); await recovery.close()
    return { beforeDispatch, calls, write: describe(write), result: { kind: result.kind, saved: result.saved }, record }
  },
  async inspect() {
    const recovery = storage(), record = (await recovery.readRecovery(key)).record
    await recovery.close(); return record
  },
  async resume() {
    const recovery = storage(), record = (await recovery.readRecovery(key)).record!
    if (!record?.pendingSave) throw new Error('No durable pending request')
    const session = createSourceSession(record.snapshot.document, record.snapshot.revision), calls: SaveFlight[] = []
    const handler = createSaveFlightHandler({ session, recovery, key, baseRevision: record.baseRevision, requireCreationContext: true,
      transport: async flight => { calls.push(structuredClone(flight)); return response(flight) } })
    const blocked = await handler.save('44444444-4444-4444-8444-444444444444')
    const result = await handler.resume(), snapshot = session.snapshot()
    handler.dispose(); await recovery.close()
    const reopened = storage(), stored = (await reopened.readRecovery(postKey)).record, old = (await reopened.readRecovery(key)).record
    reopened.setScope({ userId: 'browser-bob', space: key.space })
    let denied = ''
    try { await reopened.readRecovery(postKey) } catch (error) { denied = (error as { code: string }).code }
    await reopened.close()
    return { calls, blocked: { kind: blocked.kind, code: blocked.kind === 'failed' ? blocked.code : '' },
      result: { kind: result.kind, saved: result.saved, ack: result.kind === 'saved' ? result.ack : undefined,
        recovery: result.recovery ? describe(result.recovery) : undefined }, snapshot, stored, old, denied }
  },
  async unavailable() {
    const recovery = storage(), record = { version: 1 as const, baseRevision: null, snapshot: { revision: 0, document: draft('opaque\r\n😀') } }
    const result = await recovery.saveRecovery(key, record), fallback = await recovery.readRecovery(key)
    const current = fallback.record
    await recovery.close()
    return { result: describe(result), fallback: current }
  },
}
Object.assign(window, { recoveryProof: proof })
document.querySelector('#ready')!.textContent = 'Ready'
export type RecoveryProof = typeof proof
