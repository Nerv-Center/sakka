/** Captured source-table refresh proof and atomic snapshot acceptance; no network or writeback. */
import type { AppliedTransaction, RawSelection, SourceSession, SourceSnapshot, TableBindingV1, TableSnapshotV1 } from './document-types'
import { same, validSavedRevision, validUuid, type SourceTarget } from './recovery'
import { TABLE_LIMITS } from './clipboard'

export type StartingSnapshot = { id: string; sha256: string }
export type RefreshFlight = { target: SourceTarget; localRevision: number; bindingId: string; connectionId: string
  connectionRevision: string; startingSnapshot: StartingSnapshot }
/** Exact candidate wire shape emitted by the authenticated source service. */
export type SnapshotCandidate = { target: SourceTarget; bindingId: string; connectionId: string; connectionRevision: string
  startingSnapshot: StartingSnapshot | null; snapshot: TableSnapshotV1; expiresAt: string }
export type RefreshRejected = { kind: 'rejected'; code: 'stale_document' | 'changed_binding' | 'expired_candidate'
  | 'blocked' | 'missing_binding' | 'unresolved_binding' | 'invalid_proof' | 'limit' | 'invalid_boundary' }
export type RefreshAcceptanceOptions = { selection?: () => RawSelection; canAccept?: () => boolean }
const rejected = (code: RefreshRejected['code']): RefreshRejected => ({ kind: 'rejected', code })
const targetValid = (value: SourceTarget): boolean => !!value && (value.kind === 'post' ? validUuid(value.postId) : value.kind === 'draft' && validUuid(value.draftSessionId))
const hashValid = (value: string): boolean => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value)
const utc = (value: string): boolean => typeof value === 'string' && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|\+00:00)$/.test(value) && Number.isFinite(Date.parse(value))
function currentBinding(snapshot: SourceSnapshot, id: string): TableBindingV1 | undefined {
  const found = snapshot.document.tableSources.filter(binding => binding.id === id)
  return found.length === 1 ? found[0] : undefined
}
export function beginRefresh(snapshot: SourceSnapshot, target: SourceTarget, bindingId: string): RefreshFlight | RefreshRejected {
  if (!targetValid(target) || !validUuid(bindingId) || !Number.isSafeInteger(snapshot.revision) || snapshot.revision < 0) return rejected('invalid_proof')
  const binding = currentBinding(snapshot, bindingId)
  if (!binding) return rejected('missing_binding')
  if (binding.resolution !== 'linked') return rejected('unresolved_binding')
  if (!validUuid(binding.connectionId) || !validSavedRevision(binding.connectionRevision)
    || !validUuid(binding.snapshot.id) || !hashValid(binding.snapshot.sha256)) return rejected('invalid_proof')
  return { target: structuredClone(target), localRevision: snapshot.revision, bindingId, connectionId: binding.connectionId,
    connectionRevision: binding.connectionRevision, startingSnapshot: { id: binding.snapshot.id, sha256: binding.snapshot.sha256 } }
}
function validateCurrent(snapshot: SourceSnapshot, flight: RefreshFlight, mode: 'automatic' | 'explicit'): RefreshRejected | undefined {
  const binding = currentBinding(snapshot, flight.bindingId)
  if (!binding) return rejected('missing_binding')
  if (binding.resolution !== 'linked' || binding.connectionId !== flight.connectionId || binding.connectionRevision !== flight.connectionRevision
    || binding.snapshot.id !== flight.startingSnapshot.id || binding.snapshot.sha256 !== flight.startingSnapshot.sha256) return rejected('changed_binding')
  if (mode === 'automatic' && snapshot.revision !== flight.localRevision) return rejected('stale_document')
}
/** Hashing yields; revalidate the latest source owner immediately before its single transaction. */
export async function acceptRefresh(session: SourceSession, input: RefreshFlight, proof: SnapshotCandidate, mode: 'automatic' | 'explicit', now: number,
  options: RefreshAcceptanceOptions = {}): Promise<AppliedTransaction | RefreshRejected> {
  if (options.canAccept && !options.canAccept()) return rejected('blocked')
  // Freeze caller objects before the asynchronous hash so mutable responses cannot change the checked payload.
  let flight: RefreshFlight, candidate: SnapshotCandidate
  try { flight = structuredClone(input); candidate = structuredClone(proof) } catch { return rejected('invalid_proof') }
  if (!flight || !candidate || !targetValid(flight.target) || !validUuid(flight.bindingId) || !validUuid(flight.connectionId)
    || !validSavedRevision(flight.connectionRevision) || !flight.startingSnapshot || !validUuid(flight.startingSnapshot.id)
    || !hashValid(flight.startingSnapshot.sha256) || !Number.isSafeInteger(flight.localRevision) || flight.localRevision < 0
    || !['automatic', 'explicit'].includes(mode) || !Number.isFinite(now)
    || !same(candidate.target, flight.target) || candidate.bindingId !== flight.bindingId || candidate.connectionId !== flight.connectionId
    || candidate.connectionRevision !== flight.connectionRevision || !same(candidate.startingSnapshot, flight.startingSnapshot)
    || !utc(candidate.expiresAt) || !candidate.snapshot || !validUuid(candidate.snapshot.id)
    || !hashValid(candidate.snapshot.sha256) || !utc(candidate.snapshot.fetchedAt) || Date.parse(candidate.snapshot.fetchedAt) > now
    || !canonicalCsv(candidate.snapshot.csvUtf8)) return rejected('invalid_proof')
  if (Date.parse(candidate.expiresAt) <= now) return rejected('expired_candidate')
  const initialError = validateCurrent(session.snapshot(), flight, mode)
  if (initialError) return initialError
  try {
    const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(candidate.snapshot.csvUtf8))
    const hash = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join('')
    if (hash !== candidate.snapshot.sha256) return rejected('invalid_proof')
  } catch { return rejected('invalid_proof') }
  if (options.canAccept && !options.canAccept()) return rejected('blocked')
  const selection = options.selection?.() ?? { anchor: 0, head: 0, affinity: 'after' as const }
  const current = session.snapshot(), error = validateCurrent(current, flight, mode)
  if (error) return error
  const bindings = current.document.tableSources.map(binding => binding.id === flight.bindingId ? { ...binding, snapshot: candidate.snapshot } : binding)
  const applied = session.transact({ baseRevision: current.revision, origin: 'refresh', edits: [], envelope: { tableSources: bindings }, selection,
    historyGroup: `refresh:${flight.bindingId}:${candidate.snapshot.id}` })
  return applied.kind === 'applied' ? applied : rejected(applied.code === 'limit' ? 'limit' : applied.code === 'invalid_boundary' ? 'invalid_boundary' : 'stale_document')
}
/** Check exact comma/LF canonical form and string limits without coercion or delimiter guessing. */
function canonicalCsv(value: string): boolean {
  const encoder = new TextEncoder(), { maxInputBytes, maxRows, maxColumns, maxCells, maxCellBytes } = TABLE_LIMITS
  if (typeof value !== 'string' || value.length > maxInputBytes || encoder.encode(value).length > maxInputBytes) return false
  if (!value) return true
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i)
    if (code >= 0xd800 && code <= 0xdbff) { const next = value.charCodeAt(++i); if (!(next >= 0xdc00 && next <= 0xdfff)) return false }
    else if (code >= 0xdc00 && code <= 0xdfff) return false
  }
  let at = 0, rows = 0, columns = 0, cells = 0
  while (at < value.length) {
    const row: string[] = [], quotedFields: boolean[] = []
    while (at < value.length) {
      const quoted = value[at] === '"'; let cell = ''
      if (quoted) {
        at++; let closed = false
        while (at < value.length) {
          if (value[at] === '"') {
            at++; if (value[at] === '"') { cell += '"'; at++ } else { closed = true; break }
          } else cell += value[at++]
        }
        if (!closed) return false
      } else {
        while (at < value.length && value[at] !== ',' && value[at] !== '\n') {
          if (value[at] === '"' || value[at] === '\r') return false
          cell += value[at++]
        }
      }
      if (encoder.encode(cell).length > maxCellBytes) return false
      row.push(cell); quotedFields.push(quoted)
      if (row.length > maxColumns || ++cells > maxCells) return false
      if (value[at] === ',') { at++; if (at === value.length) return false; continue }
      if (value[at] !== '\n') return false
      at++; break
    }
    if (!columns) columns = row.length
    if (columns !== row.length || ++rows > maxRows) return false
    for (let col = 0; col < row.length; col++) {
      const cell = row[col]!, needsQuotes = /[,"\r\n]/.test(cell) || (row.length === 1 && !cell) || (rows === 1 && col === 0 && cell.startsWith('\ufeff'))
      if (needsQuotes !== quotedFields[col]) return false
    }
  }
  return true
}
