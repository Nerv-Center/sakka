import { getCurrentScope, onScopeDispose, type Ref } from 'vue'

/**
 * Schedules a debounced backend save in live-mode editors (notes + wiki).
 *
 * The hidden "Save draft" button in live mode meant users had to know about
 * Ctrl+S to actually flush changes to the backend — `useDraftAutosave` only
 * persists to localStorage. This composable closes that gap: every doc /
 * frontmatter change in live mode reschedules a single trailing-edge debounce
 * that calls the appropriate save function once typing has paused.
 *
 * Blog mode is unaffected — the user still drives backend saves via the
 * Save / Publish buttons or Ctrl+S, and the debounced timer simply never fires.
 *
 * The save function is chosen at fire time based on `postStatus`:
 *   - 'draft'  → `saveDraft()`   (creates the post or updates the draft)
 *                (also a scheduled page whose time was removed)
 *   - else     → `updatePublished()` (updates an already-live post in place)
 *
 * Guards:
 *   - Skip when not in live mode (the user is on a blog space).
 *   - Skip when there's nothing dirty (avoids no-op API calls).
 *   - Skip when a save is already in flight (`saving === true`). The trailing
 *     edge of the next doc change will pick it up.
 *   - Wait while the user is in the field of the publication time. An
 *     incomplete time would be saved as another time, or publish the post.
 */
export interface UseLiveBackendAutosaveOptions {
  /** Reactive: whether the current space is live (notes/wiki). */
  isLiveMode: Ref<boolean>
  /** Reactive: whether anything has changed since the last successful save. */
  isDirty: Ref<boolean>
  /** Reactive: whether a save is currently in flight to the backend. */
  saving: Ref<boolean>
  /** Reactive: post status — drives saveDraft vs updatePublished. */
  postStatus: Ref<'draft' | 'scheduled' | 'published' | string>
  /** Save the post as a draft (creates or updates with draft=true semantics). */
  saveDraft: () => void
  /** Update an already-published post in place. */
  updatePublished: () => void
  /** Whether the user is in the field of the publication time. */
  isChoosingTime: () => boolean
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
    if (!opts.isLiveMode.value) return
    if (!opts.isDirty.value) return
    if (opts.saving.value || opts.isChoosingTime()) {
      // Re-arm so the trailing edge fires once the in-flight save finishes or
      // the time is chosen — typing in between shouldn't be lost.
      schedule()
      return
    }
    if (opts.postStatus.value === 'draft') {
      opts.saveDraft()
    } else {
      opts.updatePublished()
    }
  }

  function schedule() {
    cancel()
    timer = setTimeout(fire, opts.intervalMs.value)
  }

  if (getCurrentScope()) onScopeDispose(cancel)
  return { schedule, cancel }
}
