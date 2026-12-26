import type { SourceSnapshot, SavedRevision } from './document-types'
import type { PostLocation, SaveFlight } from './save-flight'
import { createSourceSession } from './source-session'
import { FILE_DRAFT_SALT_PREFIX, RECOVERY_DATABASE, RECOVERY_STORE } from './recovery-purge'

export type SourceTarget = { kind: 'post'; postId: string } | { kind: 'draft'; draftSessionId: string }
export type RecoveryKey = { userId: string; space: string; target: SourceTarget }
export type RecoveryRecord = { version: 1; baseRevision: SavedRevision | null; snapshot: SourceSnapshot; pendingSave?: SaveFlight }
export type RecoveryScope = Pick<RecoveryKey, 'userId' | 'space'>
export type RecoveryOutcome = { operation: 'save' | 'read' | 'clear' | 'rekey' | 'ack'; saved: boolean
  fallback: { saved: boolean; storage: 'memory' | null }; error?: unknown; removed?: boolean }
export type RecoveryWrite = { kind: 'begin' | 'ack' | 'reject'; flight: SaveFlight }
/** Merges run atomically with the write; conditional removal must retain unresolved requests. */
export interface RecoveryStorage {
  read(key: string): Promise<unknown>
  write(key: string, record: RecoveryRecord, update?: RecoveryWrite): Promise<RecoveryRecord>
  removeIfRevision(key: string, revision: number): Promise<boolean>
  rekey(from: string, to: string, record: RecoveryRecord, update?: RecoveryWrite): Promise<RecoveryRecord>
  close?(): Promise<void>
}
export interface RecoveryStore {
  setScope(scope: RecoveryScope | null): void
  scopeToken(key: RecoveryKey, token?: number): number
  saveRecovery(key: RecoveryKey, record: RecoveryRecord): Promise<RecoveryOutcome>
  readRecovery(key: RecoveryKey): Promise<{ record: RecoveryRecord | undefined; outcome: RecoveryOutcome }>
  beginSave(key: RecoveryKey, flight: SaveFlight, record: RecoveryRecord): Promise<RecoveryOutcome>
  acknowledgeRecovery(key: RecoveryKey, flight: SaveFlight, record: RecoveryRecord, adoptedKey?: RecoveryKey): Promise<RecoveryOutcome>
  rejectSave(key: RecoveryKey, flight: SaveFlight, record: RecoveryRecord): Promise<RecoveryOutcome>
  removeRecovery(key: RecoveryKey, revision: number): Promise<RecoveryOutcome>
  rekeyRecovery(from: RecoveryKey, to: RecoveryKey, record: RecoveryRecord): Promise<RecoveryOutcome>
  /** Another tab has removed every copy from storage. The next write of a record puts its unresolved request there again. */
  storageCleared(): void
  close(): Promise<void>
}
export class RecoveryError extends Error {
  constructor(readonly code: 'scope' | 'invalid_record' | 'limit') { super(`Recovery: ${code}`) }
}
type Entry = { record: RecoveryRecord | null; outcome: RecoveryOutcome }
type Adoption = { key: RecoveryKey; record: RecoveryRecord; flight?: SaveFlight }
const outcome = (operation: RecoveryOutcome['operation'], saved: boolean, memory: boolean, error?: unknown): RecoveryOutcome =>
  ({ operation, saved, fallback: { saved: memory, storage: memory ? 'memory' : null }, ...(error === undefined ? {} : { error }) })

/** Exact current source and its unresolved request share one scoped record. */
export function createRecoveryStore(storage: RecoveryStorage = indexedDbStorage()): RecoveryStore {
  let scope: RecoveryScope | null = null, epoch = 0, queue: Promise<unknown> = Promise.resolve()
  const memory = new Map<string, Entry>(), adoptions = new Map<string, Adoption>()
  /** Requests that storage does not have, because their write failed or another tab removed them. The next write brings them along. */
  const unstored = new Map<string, SaveFlight>()
  function assertScope(key: RecoveryKey, token = epoch): number {
    if (!scope || !key || token !== epoch || key.userId !== scope.userId || key.space !== scope.space) throw new RecoveryError('scope')
    validateKey(key); return epoch
  }
  function rawName(key: RecoveryKey): string { return JSON.stringify([key.userId, key.space, key.target.kind, key.target.kind === 'post' ? key.target.postId : key.target.draftSessionId]) }
  function effectiveKey(key: RecoveryKey): RecoveryKey { return adoptions.get(rawName(key))?.key ?? key }
  function encoded(key: RecoveryKey): string { return rawName(effectiveKey(key)) }
  function serial<T>(run: () => Promise<T>): Promise<T> { const result = queue.then(run); queue = result.catch(() => {}); return result }
  /** A record made before the save it holds was confirmed gets what that save brought. One on a later base stays as it is. */
  function adoptedRecord(key: RecoveryKey, record: RecoveryRecord): RecoveryRecord {
    const adoption = adoptions.get(rawName(key))
    if (!adoption) return record
    const next = structuredClone(record)
    if (!adoption.flight || next.baseRevision !== adoption.flight.expectedRevision || (next.pendingSave ? !same(next.pendingSave, adoption.flight)
      : !same(next.snapshot.document.frontmatter, adoption.flight.requested.document.frontmatter))) return next
    delete next.pendingSave; next.baseRevision = adoption.record.baseRevision
    next.snapshot.document.frontmatter = structuredClone(adoption.record.snapshot.document.frontmatter)
    return next
  }
  async function write(key: RecoveryKey, input: RecoveryRecord, update?: RecoveryWrite): Promise<RecoveryOutcome> {
    const token = assertScope(key), name = encoded(key), prior = memory.get(name)
    const record = mergeRecoveryRecord(prior?.record ?? undefined, adoptedRecord(key, input), update)
    forKey(effectiveKey(key), record)
    const entry: Entry = { record, outcome: outcome('save', false, true) }; memory.set(name, entry)
    return serial(async () => {
      assertScope(key, token)
      const currentName = encoded(key)
      try {
        const left = unstored.get(currentName), begins = update ?? (left && same(entry.record!.pendingSave, left) ? { kind: 'begin' as const, flight: left } : undefined)
        const actual = await storage.write(currentName, adoptedRecord(key, entry.record!), begins)
        if (begins?.kind === 'begin') unstored.delete(currentName)
        forKey(effectiveKey(key), actual)
        if (update?.kind === 'reject') {
          const latest = memory.get(currentName)
          if (latest?.record && latest !== entry) {
            latest.record = latest.record.pendingSave && same(latest.record.pendingSave, update.flight)
              ? mergeRecoveryRecord(latest.record, actual, update) : mergeRecoveryRecord(actual, latest.record)
          }
        }
        entry.record = actual; entry.outcome = outcome('save', true, true)
      } catch (error) {
        if (error instanceof RecoveryError && memory.get(currentName) === entry) {
          if (prior) memory.set(currentName, prior); else memory.delete(currentName)
          throw error
        }
        if (update?.kind === 'begin') unstored.set(currentName, update.flight)
        if (update?.kind === 'reject') entry.record = mergeRecoveryRecord(prior?.record ?? undefined, input)
        entry.outcome = outcome('save', false, true, error)
      }
      return structuredCloneOutcome(entry.outcome)
    })
  }
  async function move(from: RecoveryKey, to: RecoveryKey, input: RecoveryRecord, flight?: SaveFlight): Promise<RecoveryOutcome> {
    const token = assertScope(from); assertScope(to, token)
    if (from.userId !== to.userId || from.space !== to.space || (rawName(from) !== rawName(to)
      && (from.target.kind !== 'draft' || to.target.kind !== 'post'))) throw new RecoveryError('scope')
    const oldName = rawName(from), newName = rawName(to), previous = memory.get(encoded(from))?.record
    if (flight && !same(flight.target, from.target)) throw new RecoveryError('invalid_record')
    if (!flight && previous?.pendingSave) throw new RecoveryError('invalid_record')
    const update = flight ? { kind: 'ack' as const, flight } : undefined
    const next = flight ? mergeRecoveryRecord(previous, input, update) : mergeRecoveryRecord(previous, input)
    forKey(to, next)
    // Until the native transaction commits, retain the immutable request under its old target.
    const fallback = flight && previous ? { ...structuredClone(next), baseRevision: previous.baseRevision, pendingSave: structuredClone(flight) } : next
    const entry: Entry = { record: fallback, outcome: outcome(flight ? 'ack' : 'rekey', false, true) }; memory.set(oldName, entry)
    return serial(async () => {
      assertScope(from, token)
      try {
        const actual = oldName === newName ? await storage.write(oldName, next, update) : await storage.rekey(oldName, newName, next, update)
        const latest = memory.get(oldName) ?? entry
        const retained = latest.record && latest.record.snapshot.revision > actual.snapshot.revision ? {
          ...structuredClone(latest.record), baseRevision: actual.baseRevision,
          snapshot: { ...structuredClone(latest.record.snapshot), document: { ...structuredClone(latest.record.snapshot.document), frontmatter: structuredClone(actual.snapshot.document.frontmatter) } },
        } : structuredClone(actual)
        delete retained.pendingSave
        adoptions.set(rawName(from), { key: structuredClone(to), record: structuredClone(actual), ...(flight ? { flight: structuredClone(flight) } : {}) })
        latest.record = retained; memory.delete(oldName); memory.set(newName, latest)
        entry.outcome = outcome(flight ? 'ack' : 'rekey', true, true)
        if (latest === entry) latest.outcome = entry.outcome
      } catch (error) {
        entry.outcome = outcome(flight ? 'ack' : 'rekey', false, true, error)
        if (!flight) { adoptions.set(rawName(from), { key: structuredClone(to), record: structuredClone(next) }); memory.delete(oldName); memory.set(newName, entry) }
      }
      return structuredCloneOutcome(entry.outcome)
    })
  }
  const api: RecoveryStore = {
    setScope(next) { if (scope?.userId === next?.userId && scope?.space === next?.space) return; scope = next ? { ...next } : null; epoch++ },
    scopeToken: assertScope,
    async saveRecovery(key, record) { const token = assertScope(key); validateRecoveryRecord(record); await api.readRecovery(key); assertScope(key, token); return write(key, record) },
    async beginSave(key, flight, record) {
      const token = assertScope(key); validateSaveFlight(flight); forKey(key, { ...record, pendingSave: flight })
      await api.readRecovery(key); assertScope(key, token)
      return write(key, record, { kind: 'begin', flight: structuredClone(flight) })
    },
    async acknowledgeRecovery(key, flight, record, adopted = key) {
      const token = assertScope(key); validateSaveFlight(flight); validateRecoveryRecord(record)
      await api.readRecovery(key); assertScope(key, token)
      return move(key, adopted, record, flight)
    },
    async rejectSave(key, flight, record) {
      const token = assertScope(key); validateSaveFlight(flight); validateRecoveryRecord(record)
      await api.readRecovery(key); assertScope(key, token)
      return write(key, record, { kind: 'reject', flight: structuredClone(flight) })
    },
    async readRecovery(key) {
      const token = assertScope(key), name = encoded(key)
      await Promise.resolve(); assertScope(key, token)
      const cached = memory.get(name)
      if (cached && (cached.outcome.saved || cached.record === null)) return { record: cached.record ? structuredClone(cached.record) : undefined, outcome: structuredCloneOutcome(cached.outcome) }
      let value: unknown
      try { value = await storage.read(name) }
      catch (error) { assertScope(key, token); const fallback = memory.get(name)?.record
        return { record: fallback ? structuredClone(fallback) : undefined, outcome: outcome('read', false, !!fallback, error) } }
      assertScope(key, token)
      if (value !== undefined) { validateRecoveryRecord(value); forKey(effectiveKey(key), value) }
      const newer = memory.get(name)
      if (newer) {
        if (newer.record && value !== undefined) {
          // A request that storage has not taken yet, because its write failed or has not run.
          const flight = (value as RecoveryRecord).pendingSave ? undefined : newer.record.pendingSave
          newer.record = mergeRecoveryRecord(value, newer.record, flight && { kind: 'begin', flight })
        }
        return { record: newer.record ? structuredClone(newer.record) : undefined, outcome: structuredCloneOutcome(newer.outcome) }
      }
      if (value === undefined) return { record: undefined, outcome: outcome('read', true, false) }
      const record = structuredClone(value as RecoveryRecord), status = outcome('read', true, true)
      memory.set(name, { record, outcome: status }); return { record: structuredClone(record), outcome: status }
    },
    async removeRecovery(key, revision) {
      const token = assertScope(key), name = encoded(key)
      if (!Number.isSafeInteger(revision) || revision < 0) throw new RecoveryError('invalid_record')
      await api.readRecovery(key); assertScope(key, token)
      const cached = memory.get(name)
      if (cached?.record?.pendingSave) return { ...outcome('clear', true, true), removed: false }
      const matched = cached?.record?.snapshot.revision === revision, tombstone: Entry = { record: null, outcome: outcome('clear', false, false) }
      if (matched) memory.set(name, tombstone)
      return serial(async () => {
        assertScope(key, token)
        try { const removed = await storage.removeIfRevision(encoded(key), revision); tombstone.outcome = { ...outcome('clear', true, !!memory.get(encoded(key))?.record), removed } }
        catch (error) {
          if (cached && memory.get(encoded(key)) === tombstone) memory.set(encoded(key), cached)
          tombstone.outcome = { ...outcome('clear', false, !!memory.get(encoded(key))?.record, error), removed: false }
        }
        return structuredCloneOutcome(tombstone.outcome)
      })
    },
    async rekeyRecovery(from, to, record) { const token = assertScope(from); validateRecoveryRecord(record); await api.readRecovery(from); assertScope(from, token); return move(from, to, record) },
    storageCleared() { for (const [name, { record }] of memory) if (record?.pendingSave) unstored.set(name, record.pendingSave) },
    async close() { await queue; await storage.close?.(); scope = null; epoch++ },
  }
  return api
}
function structuredCloneOutcome(value: RecoveryOutcome): RecoveryOutcome {
  // Preserve the original error object, including DOMException identity/cause.
  return { ...value, fallback: { ...value.fallback } }
}
export function validSavedRevision(value: unknown): value is SavedRevision {
  return typeof value === 'string' && /^(?:0|[1-9][0-9]{0,18})$/.test(value) && BigInt(value) <= 9223372036854775807n
}
export function validUuid(value: unknown): value is string {
  return typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(value)
}
/**
 * The draft session of a post opened from a file: `id` is derived from the user's salt kept in this browser, the user
 * and the post's address, so the same post finds its copy again in this browser. `salt` is the salt it was derived
 * from, null when the browser keeps no storage and `id` is random.
 */
export type FileDraftSession = { id: string; salt: string | null }
export async function fileDraftSession(userId: string, location: PostLocation, storage?: Pick<Storage, 'getItem' | 'setItem'>): Promise<FileDraftSession> {
  let salt: string
  try {
    const browserStorage = storage ?? globalThis.localStorage
    if (!browserStorage) return { id: crypto.randomUUID(), salt: null }
    const key = `${FILE_DRAFT_SALT_PREFIX}${userId}`
    const stored = browserStorage.getItem(key)
    if (validUuid(stored)) salt = stored
    else {
      salt = crypto.randomUUID()
      browserStorage.setItem(key, salt)
    }
  } catch { return { id: crypto.randomUUID(), salt: null } }
  const input = JSON.stringify(['sakka-file-draft', salt, userId, location.space, location.category, location.slug])
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(input))
  const bytes = new Uint8Array(digest).slice(0, 16)
  bytes[6] = (bytes[6]! & 0x0f) | 0x80
  bytes[8] = (bytes[8]! & 0x3f) | 0x80
  const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, '0')).join('')
  return { id: `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`, salt }
}
/**
 * Puts `salt` back as the user's file draft salt when none is stored, as after a sign-out in another tab
 * (`purgeRecoveryStorage`), so a draft id derived from it is found again. Answers whether the stored salt is `salt`:
 * false when another salt replaced it, which another file post opened since then may use, or when storage fails.
 */
export function restoreFileDraftSalt(userId: string, salt: string, storage?: Pick<Storage, 'getItem' | 'setItem'>): boolean {
  try {
    const browserStorage = storage ?? globalThis.localStorage
    if (!browserStorage) return false
    const key = `${FILE_DRAFT_SALT_PREFIX}${userId}`
    const stored = browserStorage.getItem(key)
    if (stored === salt) return true
    if (validUuid(stored)) return false
    browserStorage.setItem(key, salt)
    return true
  } catch { return false }
}
function validateKey(key: RecoveryKey): void {
  if (!key || typeof key.userId !== 'string' || key.userId.length === 0 || key.userId.length > 256
    || typeof key.space !== 'string' || key.space.length === 0 || key.space.length > 256 || !key.target
    || (key.target.kind === 'post' ? !validUuid(key.target.postId) : key.target.kind !== 'draft' || !validUuid(key.target.draftSessionId))) throw new RecoveryError('scope')
}
function exact(value: unknown, keys: string[]): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value)
    && Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key))
}
export function validateRecoveryRecord(value: unknown): asserts value is RecoveryRecord {
  if (!value || typeof value !== 'object' || !exact(value, 'pendingSave' in value ? ['version', 'baseRevision', 'snapshot', 'pendingSave'] : ['version', 'baseRevision', 'snapshot'])
    || value.version !== 1 || (value.baseRevision !== null && !validSavedRevision(value.baseRevision))) throw new RecoveryError('invalid_record')
  validateSnapshot(value.snapshot)
  if ('pendingSave' in value) validateSaveFlight(value.pendingSave)
  boundedJsonBytes(value, value.pendingSave ? 16 * 1024 * 1024 + 64 * 1024 : 8 * 1024 * 1024)
}
function validateSnapshot(value: unknown): asserts value is SourceSnapshot {
  if (!exact(value, ['revision', 'document']) || !Number.isSafeInteger(value.revision) || (value.revision as number) < 0
    || !exact(value.document, ['body', 'frontmatter', 'metadata', 'tableSources'])
    || !exact(value.document.frontmatter, ['raw', 'bodySeparator']) || !Array.isArray(value.document.tableSources)
    || !value.document.tableSources.every(binding => exact(binding, ['version', 'id', 'connectionId', 'connectionRevision', 'resolution', 'snapshot'])
      && exact(binding.snapshot, ['id', 'csvUtf8', 'sha256', 'fetchedAt']))) throw new RecoveryError('invalid_record')
  boundedJsonBytes(value)
  try { createSourceSession(value.document as unknown as SourceSnapshot['document']) }
  catch (error) { throw new RecoveryError((error as { code?: string }).code === 'limit' ? 'limit' : 'invalid_record') }
}
export function validateSaveFlight(value: unknown): asserts value is SaveFlight {
  const optional = value && typeof value === 'object' ? ['creation', 'mode'].filter(name => name in value) : []
  if (!exact(value, ['requestId', 'target', 'requested', 'expectedRevision', ...optional]) || !validUuid(value.requestId)
    || !validTarget(value.target) || (value.expectedRevision !== null && !validSavedRevision(value.expectedRevision))
    || ((value.target as SourceTarget).kind === 'draft' && value.expectedRevision !== null)) throw new RecoveryError('invalid_record')
  if ('creation' in value) {
    if ((value.target as SourceTarget).kind !== 'draft' || !validCreation(value.creation)) throw new RecoveryError('invalid_record')
    boundedJsonBytes(value.creation, 4096)
  }
  if ('mode' in value && !validMode(value.mode, value.target as SourceTarget)) throw new RecoveryError('invalid_record')
  validateSnapshot(value.requested)
}
/** Only a save of a stored post can name a schedule; the request that creates a post refuses the field. */
function validMode(value: unknown, target: SourceTarget): boolean {
  const scheduled = !!value && typeof value === 'object' && 'expectedScheduleVersion' in value
  return exact(value, scheduled ? ['kind', 'editSession', 'expectedScheduleVersion'] : ['kind', 'editSession'])
    && (!scheduled || (target.kind === 'post' && validSavedRevision(value.expectedScheduleVersion))) && (value.kind === 'automatic' || value.kind === 'explicit')
    && typeof value.editSession === 'string' && /^[A-Za-z0-9_-]{1,64}$/.test(value.editSession)
}
/** A first save names its category and, unless the server derives it from the title, its slug. */
function validCreation(value: unknown): boolean {
  if (exact(value, ['category'])) return typeof value.category === 'string'
  if (exact(value, ['category', 'slug'])) return typeof value.category === 'string' && typeof value.slug === 'string'
  return exact(value, ['category', 'slug', 'file']) && typeof value.category === 'string' && typeof value.slug === 'string'
    && exact(value.file, ['sourceHash']) && typeof value.file.sourceHash === 'string'
    && value.file.sourceHash.length > 0 && value.file.sourceHash.length <= 128
}
function validTarget(value: unknown): value is SourceTarget {
  return (exact(value, ['kind', 'postId']) && value.kind === 'post' && validUuid(value.postId))
    || (exact(value, ['kind', 'draftSessionId']) && value.kind === 'draft' && validUuid(value.draftSessionId))
}
function forKey(key: RecoveryKey, value: RecoveryRecord): void {
  validateRecoveryRecord(value)
  if (value.pendingSave && (!same(value.pendingSave.target, key.target) || value.pendingSave.expectedRevision !== value.baseRevision
    || value.pendingSave.requested.revision > value.snapshot.revision)) throw new RecoveryError('invalid_record')
}
export function same(a: unknown, b: unknown): boolean {
  if (a === b) return true
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object' || Array.isArray(a) !== Array.isArray(b)) return false
  const keys = Object.keys(a)
  return keys.length === Object.keys(b).length && keys.every(key => Object.hasOwn(b, key)
    && same((a as Record<string, unknown>)[key], (b as Record<string, unknown>)[key]))
}
/** The same domain merge runs inside native and injected atomic storage operations. */
export function mergeRecoveryRecord(previous: unknown, next: RecoveryRecord, update?: RecoveryWrite): RecoveryRecord {
  validateRecoveryRecord(next)
  if (previous !== undefined) validateRecoveryRecord(previous)
  const old = previous as RecoveryRecord | undefined, pending = old?.pendingSave
  const record = structuredClone(next)
  if (update) validateSaveFlight(update.flight)
  if (update?.kind === 'ack' || update?.kind === 'reject') {
    if (!pending || !same(pending, update.flight)) throw new RecoveryError('invalid_record')
    delete record.pendingSave
    if (update.kind === 'reject') record.baseRevision = old.baseRevision
    if (old.snapshot.revision > record.snapshot.revision) record.snapshot = {
      ...structuredClone(old.snapshot), document: { ...structuredClone(old.snapshot.document), frontmatter: structuredClone(update.kind === 'ack' ? next.snapshot.document.frontmatter : old.snapshot.document.frontmatter) },
    }
  } else {
    if (pending && ((next.pendingSave && !same(next.pendingSave, pending)) || (update && !same(update.flight, pending)))) throw new RecoveryError('invalid_record')
    if (update?.kind === 'begin') {
      if (update.flight.expectedRevision !== next.baseRevision || update.flight.requested.revision > next.snapshot.revision
        || (!pending && update.flight.requested.revision === next.snapshot.revision && !same(update.flight.requested, next.snapshot))) throw new RecoveryError('invalid_record')
      record.pendingSave = structuredClone(update.flight)
    } else if (pending) record.pendingSave = structuredClone(pending)
    else if (next.pendingSave) throw new RecoveryError('invalid_record')
    if (pending && old) record.baseRevision = old.baseRevision
    if (old && old.snapshot.revision > record.snapshot.revision) record.snapshot = structuredClone(old.snapshot)
  }
  validateRecoveryRecord(record)
  return record
}
const JSON_ESCAPED_OR_WIDE = /[^\x20\x21\x23-\x5b\x5d-\x7e]/
/** Count the actual JSON representation before allocating it or cloning an oversized record. */
function boundedJsonBytes(value: unknown, limit = 8 * 1024 * 1024): number {
  const ancestors = new Set<object>()
  function stringBytes(text: string): number {
    // Printable ASCII other than a quote or backslash is one byte in JSON.
    if (!JSON_ESCAPED_OR_WIDE.test(text)) {
      if (text.length + 2 > limit) throw new RecoveryError('limit')
      return text.length + 2
    }
    let size = 2
    for (let index = 0; index < text.length; index++) {
      const code = text.charCodeAt(index)
      if (code === 34 || code === 92 || code === 8 || code === 9 || code === 10 || code === 12 || code === 13) size += 2
      else if (code < 32) size += 6
      else if (code >= 0xd800 && code <= 0xdbff) {
        const low = text.charCodeAt(++index)
        if (!(low >= 0xdc00 && low <= 0xdfff)) throw new RecoveryError('invalid_record')
        size += 4
      } else if (code >= 0xdc00 && code <= 0xdfff) throw new RecoveryError('invalid_record')
      else size += code < 128 ? 1 : code < 2048 ? 2 : 3
      if (size > limit) throw new RecoveryError('limit')
    }
    return size
  }
  function count(item: unknown, depth = 0): number {
    if (depth > 20) throw new RecoveryError('invalid_record')
    if (item === null) return 4
    if (typeof item === 'string') return stringBytes(item)
    if (typeof item === 'boolean') return item ? 4 : 5
    if (typeof item === 'number' && Number.isFinite(item)) return JSON.stringify(item).length
    if (!item || typeof item !== 'object' || ancestors.has(item)
      || (!Array.isArray(item) && ![Object.prototype, null].includes(Object.getPrototypeOf(item)))) throw new RecoveryError('invalid_record')
    ancestors.add(item)
    let bytes = 2, children = 0
    const add = (child: unknown, key?: string): void => {
      if (children++) bytes++
      bytes += (key === undefined ? 0 : stringBytes(key) + 1) + count(child, depth + 1)
      if (bytes > limit) throw new RecoveryError('limit')
    }
    if (Array.isArray(item)) {
      for (let index = 0; index < item.length; index++) add(item[index])
    } else {
      for (const key in item) if (Object.hasOwn(item, key)) add((item as Record<string, unknown>)[key], key)
    }
    ancestors.delete(item)
    return bytes
  }
  return count(value)
}


/** One native readwrite transaction covers merge/ACK and each complete rekey. */
export function indexedDbStorage(): RecoveryStorage {
  let opening: Promise<IDBDatabase> | undefined
  function database(): Promise<IDBDatabase> {
    opening ??= new Promise<IDBDatabase>((resolve, reject) => {
      if (!globalThis.indexedDB) { reject(new Error('Recovery storage is unavailable')); return }
      let rejected = false
      const request = indexedDB.open(RECOVERY_DATABASE, 1)
      request.onupgradeneeded = () => { if (!request.result.objectStoreNames.contains(RECOVERY_STORE)) request.result.createObjectStore(RECOVERY_STORE) }
      request.onerror = () => reject(request.error)
      request.onblocked = event => { rejected = true; reject(event) }
      request.onsuccess = () => { const db = request.result; if (rejected) { db.close(); return }
        db.onversionchange = () => { db.close(); opening = undefined }; resolve(db) }
    }).catch(error => { opening = undefined; throw error })
    return opening
  }
  async function transaction<T>(mode: IDBTransactionMode, run: (store: IDBObjectStore, done: (value: T) => void, fail: (error: unknown) => void) => void): Promise<T> {
    const db = await database()
    return new Promise<T>((resolve, reject) => {
      const tx = db.transaction(RECOVERY_STORE, mode); let result: T, original: unknown
      const fail = (error: unknown) => { original = error; tx.abort() }
      tx.oncomplete = () => resolve(result)
      tx.onabort = () => reject(original ?? tx.error ?? new Error('Recovery transaction aborted'))
      tx.onerror = () => {}
      try { run(tx.objectStore(RECOVERY_STORE), value => { result = value }, fail) } catch (error) { fail(error) }
    })
  }
  return {
    read: key => transaction('readonly', (store, done) => { const request = store.get(key); request.onsuccess = () => done(request.result) }),
    write: (key, record, update) => transaction('readwrite', (store, done, fail) => {
      const request = store.get(key)
      request.onsuccess = () => { try { const actual = mergeRecoveryRecord(request.result, record, update); store.put(actual, key); done(actual) } catch (error) { fail(error) } }
    }),
    removeIfRevision: (key, revision) => transaction('readwrite', (store, done) => {
      const request = store.get(key)
      request.onsuccess = () => { const record = request.result as RecoveryRecord | undefined
        const matched = record?.snapshot?.revision === revision && !record.pendingSave
        if (matched) store.delete(key); done(matched)
      }
    }),
    rekey: (from, to, record, update) => transaction('readwrite', (store, done, fail) => {
      const request = store.get(from)
      request.onsuccess = () => { try { const actual = mergeRecoveryRecord(request.result, record, update); store.put(actual, to); store.delete(from); done(actual) } catch (error) { fail(error) } }
    }),
    async close() { const db = await opening?.catch(() => undefined); db?.close(); opening = undefined },
  }
}
