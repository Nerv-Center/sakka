import { patchUserSettings } from '@/api/client'

export const USER_PREFERENCE_DEBOUNCE_MS = 500

interface PendingWrite {
  key: string
  value: string
  resolve: () => void
  reject: (error: unknown) => void
}

export class PreferenceWriteSupersededError extends Error {
  constructor(key: string) {
    super(`Preference "${key}" changed again before it was saved`)
    this.name = 'PreferenceWriteSupersededError'
  }
}

let timer: ReturnType<typeof setTimeout> | null = null
let activeFlush: Promise<void> | null = null
let queuedPatch: Record<string, string> = {}
let queuedWrites: PendingWrite[] = []
const pendingByKey = new Map<string, number>()
const revisionByKey = new Map<string, number>()

function markPending(key: string, delta: 1 | -1) {
  const next = (pendingByKey.get(key) ?? 0) + delta
  if (next > 0) pendingByKey.set(key, next)
  else pendingByKey.delete(key)
}

async function runBatch(): Promise<void> {
  const patch = queuedPatch
  const writes = queuedWrites
  queuedPatch = {}
  queuedWrites = []

  try {
    await patchUserSettings(patch)
    for (const write of writes) {
      if (patch[write.key] === write.value) write.resolve()
      else write.reject(new PreferenceWriteSupersededError(write.key))
    }
  } catch (error: unknown) {
    for (const write of writes) write.reject(error)
  } finally {
    for (const write of writes) markPending(write.key, -1)
  }
}

async function flush(): Promise<void> {
  timer = null
  if (activeFlush) {
    await activeFlush
    if (queuedWrites.length > 0) await flush()
    return
  }
  if (queuedWrites.length === 0) return
  activeFlush = runBatch()
  try {
    await activeFlush
  } finally {
    activeFlush = null
  }
}

/**
 * Queue one user-preference key for the shared debounce window. The returned
 * promise settles with the PATCH that contains this edit, so a SettingRow can
 * keep showing saving/error state until persistence actually completes.
 */
export function queueUserPreferencePatch(key: string, value: string): Promise<void> {
  markUserPreferenceEdited(key)
  queuedPatch[key] = value
  markPending(key, 1)

  const result = new Promise<void>((resolve, reject) => {
    queuedWrites.push({ key, value, resolve, reject })
  })

  if (timer) clearTimeout(timer)
  timer = setTimeout(() => { void flush() }, USER_PREFERENCE_DEBOUNCE_MS)
  return result
}

/** Advance a key's local edit generation without scheduling persistence. */
export function markUserPreferenceEdited(key: string): void {
  revisionByKey.set(key, (revisionByKey.get(key) ?? 0) + 1)
}

/** Monotonic local edit generation used to reject stale hydration results. */
export function userPreferenceRevision(key: string): number {
  return revisionByKey.get(key) ?? 0
}

/** True while any requested key is queued or awaiting its PATCH response. */
export function hasPendingUserPreferences(keys?: Iterable<string>): boolean {
  if (!keys) return pendingByKey.size > 0
  for (const key of keys) {
    if (pendingByKey.has(key)) return true
  }
  return false
}
