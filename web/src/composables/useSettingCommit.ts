import { ref, computed, onScopeDispose, getCurrentScope, type Ref, type ComputedRef } from 'vue'
import type { PatchSettingsResponse } from '@/api/client'
import { patchForScope, type SettingScopeRef } from '@/settings/scope'
import { recordRestartPending } from '@/settings/restart'
import { toErrorMessage } from '@/utils/error'

export type CommitMode = 'atomic' | 'text'
export type CommitState = 'idle' | 'saving' | 'saved' | 'error'

export interface ConfirmRequest {
  title: string
  message?: string
  /** Sentences, each in its own paragraph. */
  details?: string[]
  confirmLabel?: string
  variant?: 'danger' | 'primary'
  /** A checkbox under the question, not ticked at first. */
  choice?: ConfirmChoice
  /** The stored value that a read for the question found. It may differ from
   *  the control's, and is what the control goes back to. */
  stored?: unknown
}

export interface ConfirmChoice {
  label: string
  /** What the confirmation does while the checkbox is ticked, and while it is not. */
  ticked: string
  unticked: string
}

export interface SettingCommitOptions<T> {
  scope: SettingScopeRef
  key: string
  initial: T
  mode: CommitMode
  /** Keep Saved / Undo feedback for atomic controls that opt in. */
  undoable?: boolean
  /** `chosen` is whether the checkbox of the question was ticked. */
  commitFn?: (next: T, chosen: boolean) => Promise<void>
  /** A promise is for a question that needs a read first. When the read
   *  fails, its error shows and nothing is saved. */
  confirmWhen?: (next: T, current: T) => ConfirmRequest | null | Promise<ConfirmRequest | null>
  onSuccess?: (next: T) => void
  onFailure?: (cause: unknown) => void
  canCommit?: () => boolean
  fallbackError?: string
}

export interface SettingCommit<T> {
  value: Ref<T>
  stored: Ref<T>
  state: Ref<CommitState>
  tick: Ref<boolean>
  error: Ref<string>
  busy: ComputedRef<boolean>
  pendingConfirm: Ref<ConfirmRequest | null>
  commit(next: T): Promise<void>
  undo(): Promise<void>
  retry(): Promise<void>
  revert(): void
  clear(): void
  confirmProceed(chosen?: boolean): Promise<void>
  confirmCancel(): void
}

/** The tick in the field's icon slot stays this long after a success. */
export const TICK_MS = 2500
/** "Saved. Undo" stays this long, then the description restores. */
export const SAVED_DWELL_MS = 6000

/**
 * One setting, one request at a time. Atomic controls show `next` before the
 * request and go back on failure; text keeps the draft on failure so nothing
 * typed is lost, and after a save shows the value the server stored. A second
 * action while busy is ignored, never queued, so the control never shows a
 * value the server has not been asked to confirm.
 */
export function useSettingCommit<T>(opts: SettingCommitOptions<T>): SettingCommit<T> {
  const value = ref(opts.initial) as Ref<T>
  const stored = ref(opts.initial) as Ref<T>
  const state = ref<CommitState>('idle')
  const tick = ref(false)
  const error = ref('')
  const pendingConfirm = ref<ConfirmRequest | null>(null)
  const busy = computed(() => state.value === 'saving')

  let previous: T = opts.initial
  let lastAttempt: T = opts.initial
  let lastChosen = false
  let pendingNext!: T
  let hasPendingNext = false
  /** The last attempt failed before its question, so Retry asks again. */
  let notAsked = false
  let tickTimer: ReturnType<typeof setTimeout> | null = null
  let dwellTimer: ReturnType<typeof setTimeout> | null = null

  function clearTimers() {
    if (tickTimer) { clearTimeout(tickTimer); tickTimer = null }
    if (dwellTimer) { clearTimeout(dwellTimer); dwellTimer = null }
  }
  if (getCurrentScope()) onScopeDispose(clearTimers)

  function clear() {
    if (busy.value || pendingConfirm.value) return
    clearTimers()
    tick.value = false
    error.value = ''
    state.value = 'idle'
  }

  /** What the server now stores for this key. A text field takes it from
   *  the PATCH response, because the server may normalize free text (a URL
   *  loses its trailing slash); atomic controls send fixed values. */
  function storedAfter(resp: PatchSettingsResponse, next: T): T {
    if (opts.mode !== 'text' || next === null || next === undefined) return next
    const stored = (resp.values as Record<string, unknown> | null | undefined)?.[opts.key]
    return stored === undefined ? next : stored as T
  }

  function revert() {
    if (busy.value || pendingConfirm.value) return
    value.value = stored.value
    clear()
  }

  function fail(cause: unknown) {
    error.value = toErrorMessage(cause, opts.fallbackError ?? 'Could not save')
    state.value = 'error'
    opts.onFailure?.(cause)
  }

  async function send(next: T, chosen = false): Promise<void> {
    if (opts.canCommit?.() === false) return
    clearTimers()
    tick.value = false
    error.value = ''
    state.value = 'saving'
    lastAttempt = next
    lastChosen = chosen
    notAsked = false
    const before = stored.value
    const visibleAtStart = value.value
    if (opts.mode === 'atomic') value.value = next
    let saved = false
    let now = next
    try {
      if (opts.commitFn) {
        await opts.commitFn(next, chosen)
      } else {
        const resp = await patchForScope(opts.scope, { [opts.key]: next })
        if (opts.scope.kind === 'instance') recordRestartPending(resp.restart_required)
        now = storedAfter(resp, next)
      }
      previous = before
      stored.value = now
      // A text field remains editable while its request is in flight. Do not
      // replace a newer draft when the earlier request eventually completes.
      if (opts.mode === 'atomic' || Object.is(value.value, visibleAtStart)) value.value = now
      saved = true
      if (opts.mode === 'text' || opts.undoable) {
        state.value = 'saved'
        tick.value = true
        tickTimer = setTimeout(() => { tick.value = false }, TICK_MS)
        dwellTimer = setTimeout(() => { if (state.value === 'saved') state.value = 'idle' }, SAVED_DWELL_MS)
      } else {
        state.value = 'idle'
      }
    } catch (e: unknown) {
      if (opts.mode === 'atomic') value.value = before
      fail(e)
    }
    if (saved) opts.onSuccess?.(now)
  }

  async function commit(next: T): Promise<void> {
    if (busy.value || pendingConfirm.value || opts.canCommit?.() === false) return
    if (Object.is(next, stored.value)) { if (state.value !== 'saved') clear(); return }
    let request = opts.confirmWhen?.(next, stored.value) ?? null
    if (request instanceof Promise) {
      clearTimers()
      tick.value = false
      error.value = ''
      state.value = 'saving'
      try {
        request = await request
      } catch (e: unknown) {
        lastAttempt = next
        notAsked = true
        fail(e)
        return
      }
      state.value = 'idle'
      if (opts.canCommit?.() === false) return
    }
    if (request) {
      if (request.stored !== undefined) stored.value = request.stored as T
      pendingNext = next
      hasPendingNext = true
      if (opts.mode === 'atomic') value.value = next
      pendingConfirm.value = request
      return
    }
    await send(next)
  }

  async function confirmProceed(chosen = false): Promise<void> {
    if (busy.value || !hasPendingNext || !pendingConfirm.value) return
    const next = pendingNext
    hasPendingNext = false
    pendingConfirm.value = null
    await send(next, chosen)
  }

  function confirmCancel(): void {
    hasPendingNext = false
    pendingConfirm.value = null
    value.value = stored.value
  }

  async function undo(): Promise<void> {
    if (busy.value || pendingConfirm.value) return
    await send(previous)
  }

  async function retry(): Promise<void> {
    if (busy.value || pendingConfirm.value) return
    await (notAsked ? commit(lastAttempt) : send(lastAttempt, lastChosen))
  }

  return { value, stored, state, tick, error, busy, pendingConfirm, commit, undo, retry, revert, clear, confirmProceed, confirmCancel }
}
