import { getCurrentScope, onScopeDispose, watch, type Ref } from 'vue'

/**
 * Schedules a debounced backend save in live-mode editors (notes + wiki).
 *
 * The hidden "Save draft" button in live mode meant users had to know about
 * Ctrl+S to actually flush changes to the backend — `useDraftAutosave` only
 * persists to localStorage. This composable closes that gap: every doc /
 * frontmatter change in live mode reschedules a single trailing-edge debounce
 * that saves once typing has paused.
 *
 * Blog mode is unaffected — the user still drives backend saves via the
 * Save / Publish buttons or Ctrl+S, and the debounced timer simply never fires.
 *
 * Guards:
 *   - Skip when not in live mode (the user is on a blog space).
 *   - Skip when there's nothing dirty (avoids no-op API calls).
 *   - Skip when a save is already in flight (`saving === true`). The trailing
 *     edge of the next doc change will pick it up.
 *   - Wait while `paused` (the server refuses saves because another user is
 *     signed in). Ending the pause saves what was typed meanwhile.
 */
export interface UseLiveBackendAutosaveOptions {
  /** Reactive: whether the current space is live (notes/wiki). */
  isLiveMode: Ref<boolean>
  /** Reactive: whether anything has changed since the last successful save. */
  isDirty: Ref<boolean>
  /** Reactive: whether a save is currently in flight to the backend. */
  saving: Ref<boolean>
  /** Reactive: whether saves have to wait. */
  paused?: Readonly<Ref<boolean>>
  /** Creates the post, or saves its text and leaves its draft state and publish time as they are. */
  save: () => void
  /** Reactive debounce delay (ms). Same source as the local-draft autosave so
   *  the two cadences stay in lock-step. */
  intervalMs: Ref<number>
}

export interface UseLiveBackendAutosaveReturn {
  /** Re-arm the debounce timer. Caller invokes on every doc change. */
  schedule: () => void
  /** Cancel any pending save (e.g. on unmount, or right before an explicit
   *  user-initiated save to avoid a duplicate fire). */
  cancel: () => void
}

export function useLiveBackendAutosave(
  opts: UseLiveBackendAutosaveOptions,
): UseLiveBackendAutosaveReturn {
  let timer: ReturnType<typeof setTimeout> | null = null

  function cancel() {
    if (timer !== null) {
      clearTimeout(timer)
      timer = null
    }
  }

  function fire() {
    timer = null
    if (!opts.isLiveMode.value || opts.paused?.value) return
    if (!opts.isDirty.value) return
    if (opts.saving.value) {
      // Re-arm so the trailing edge fires once the in-flight save finishes
      // — typing in between shouldn't be lost.
      schedule()
      return
    }
    opts.save()
  }

  function schedule() {
    cancel()
    timer = setTimeout(fire, opts.intervalMs.value)
  }

  if (opts.paused) watch(opts.paused, paused => { if (!paused && opts.isDirty.value) schedule() })
  if (getCurrentScope()) onScopeDispose(cancel)
  return { schedule, cancel }
}
