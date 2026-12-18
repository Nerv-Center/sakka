// Saves of one media file run one after the other, whichever panel started them (alt text, caption, focal point,
// tags, Rating); saves of different files may overlap. A job that rejects or throws does not hold up the next one:
// its caller gets the rejection and the queue goes on. A request that never settles still holds up its file.
import { HttpError } from '@/api/http-error'
import { toErrorMessage } from '@/utils/error'

/** The last job of each file with jobs queued; it never rejects. */
const tails = new Map<string, Promise<void>>()
const pending = new Map<string, number>()
/** Counts finished jobs, and notes the count at the last one of each file, so a load can tell a save ended meanwhile. */
let finished = 0
const lastFinish = new Map<string, number>()

function finish(filename: string) {
  lastFinish.set(filename, ++finished)
  const left = (pending.get(filename) ?? 1) - 1
  if (left > 0) pending.set(filename, left)
  else pending.delete(filename)
}

export function enqueueFileSave(filename: string, job: () => Promise<void>): Promise<void> {
  pending.set(filename, (pending.get(filename) ?? 0) + 1)
  const next = (tails.get(filename) ?? Promise.resolve()).then(async () => {
    try { await job() } finally { finish(filename) }
  })
  const tail = next.catch(() => undefined)
  tails.set(filename, tail)
  void tail.then(() => { if (tails.get(filename) === tail) tails.delete(filename) })
  return next
}

/** Saves of the file that are running or waiting. */
export function pendingSaves(filename: string): number {
  return pending.get(filename) ?? 0
}

/** A mark to pass to `savesFinishedSince` later. */
export function saveClock(): number {
  return finished
}

export function savesFinishedSince(filename: string, clock: number): boolean {
  return (lastFinish.get(filename) ?? 0) > clock
}

/** Settles once the jobs queued for the file so far have ended, whether they worked or not. */
export function whenIdle(filename: string): Promise<void> {
  return tails.get(filename) ?? Promise.resolve()
}

/** The server answers 409 to a save that overlaps another on the same file. */
export function saveFailureReason(e: unknown, conflict: string, unknown: string): string {
  if (e instanceof HttpError && e.status === 409) return conflict
  return toErrorMessage(e, unknown)
}

/** Forgets the queued saves, so a save that never ends in one test does not hold up the next; also on sign-out. */
export function resetFileSaveQueues() {
  tails.clear()
  pending.clear()
  lastFinish.clear()
}

// The queue belongs to the signed-in account: the next one starts with none.
if (typeof window !== 'undefined') window.addEventListener('sakka:logout', resetFileSaveQueues)
