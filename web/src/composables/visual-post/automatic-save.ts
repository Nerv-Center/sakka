/**
 * Saves a draft to the server by itself: a few seconds after the last change, and at least
 * every 30 s while changes keep coming. One save runs at a time; a save the server never
 * answered is retried before newer text is sent, and a save the server refused waits for
 * the next change. The host decides when a save may go out (`ready`); this module only times it.
 */
import type { SourceSession } from '../../editor/visual/document-types'
import type { SaveResult } from '../../editor/visual/save-flight'

export const AUTOMATIC_SAVE_IDLE_MS = 3_000
export const AUTOMATIC_SAVE_MAX_WAIT_MS = 30_000
/** Delays between retries of an unanswered save; the last one repeats. */
export const AUTOMATIC_RETRY_MS = [10_000, 30_000, 60_000]

type Timers = { set(fn: () => void, ms: number): unknown; clear(id: unknown): void }
const browserTimers: Timers = { set: (fn, ms) => setTimeout(fn, ms), clear: id => clearTimeout(id as ReturnType<typeof setTimeout>) }

export function createAutomaticSave(options: {
  session: Pick<SourceSession, 'subscribe'>
  ready(): boolean
  pending(): boolean
  save(): Promise<SaveResult | undefined>
  retry(): Promise<SaveResult | undefined>
  timers?: Timers
}): { flush(): Promise<void>; resume(): void; dispose(): void } {
  const timers = options.timers ?? browserTimers
  let idle: unknown, maxWait: unknown, retryTimer: unknown, retryStep = 0
  /** A change (or an unanswered save) that no save has taken yet. */
  let waiting = false, disposed = false
  let running: Promise<void> | undefined

  function clear(id: unknown) { if (id !== undefined) timers.clear(id) }
  function clearSchedule() { clear(idle); clear(maxWait); idle = undefined; maxWait = undefined }
  function scheduleIdle() { clear(idle); idle = timers.set(() => { idle = undefined; void fire() }, AUTOMATIC_SAVE_IDLE_MS) }

  const unsubscribe = options.session.subscribe(() => {
    if (disposed) return
    waiting = true
    scheduleIdle()
    if (maxWait === undefined) maxWait = timers.set(() => { maxWait = undefined; void fire() }, AUTOMATIC_SAVE_MAX_WAIT_MS)
  })

  async function send(): Promise<void> {
    waiting = false
    const result = await (options.pending() ? options.retry() : options.save())
    if (disposed) return
    if (!result) { waiting = true; return }
    if (result.kind === 'saved') { retryStep = 0; clear(retryTimer); retryTimer = undefined; return }
    if (result.saved === 'unknown' || result.code === 'transport') {
      waiting = true
      clear(retryTimer)
      const delay = AUTOMATIC_RETRY_MS[Math.min(retryStep, AUTOMATIC_RETRY_MS.length - 1)]!
      retryStep++
      retryTimer = timers.set(() => { retryTimer = undefined; void fire() }, delay)
    }
  }
  function start(): Promise<void> {
    clearSchedule()
    const current = send().finally(() => {
      if (running === current) running = undefined
      // A timer that fired during the save sent nothing; give a change made meanwhile its own save.
      if (!disposed && waiting && idle === undefined && retryTimer === undefined) scheduleIdle()
    })
    running = current
    return current
  }
  /** A timer fired: send now when the host allows it, else leave the change waiting for `resume()`. */
  async function fire(): Promise<void> {
    if (disposed || running || !options.ready()) return
    await start()
  }

  return {
    async flush() {
      if (disposed) return
      if (running) await running
      if (disposed || !(waiting || options.pending()) || !options.ready()) return
      clear(retryTimer); retryTimer = undefined
      await start()
    },
    resume() {
      if (disposed || running || !waiting || idle !== undefined || retryTimer !== undefined) return
      scheduleIdle()
    },
    dispose() {
      if (disposed) return
      disposed = true
      unsubscribe()
      clearSchedule(); clear(retryTimer); retryTimer = undefined
    },
  }
}
