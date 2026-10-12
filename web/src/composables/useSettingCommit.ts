import { ref, computed, onScopeDispose, getCurrentScope, type Ref, type ComputedRef } from 'vue'
import { lastRestartRequired } from '@/api/client'
import { patchForScope, type SettingScopeRef } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'

export type CommitMode = 'atomic' | 'text'
export type CommitState = 'idle' | 'saving' | 'saved' | 'error'

export interface ConfirmRequest {
  title: string
  message: string
  confirmLabel?: string
  variant?: 'danger' | 'primary'
}

export interface SettingCommitOptions<T> {
  scope: SettingScopeRef
  key: string
  initial: T
  mode: CommitMode
  /** Keep Saved / Undo feedback for atomic controls that opt in. */
  undoable?: boolean
  commitFn?: (next: T) => Promise<void>
  confirmWhen?: (next: T, current: T) => ConfirmRequest | null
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
  confirmProceed(): Promise<void>
  confirmCancel(): void
}

/** The tick in the field's icon slot stays this long after a success. */
export const TICK_MS = 2500
/** "Saved · Undo" stays this long, then the description restores. */
export const SAVED_DWELL_MS = 6000

/**
 * One setting, one request at a time. Atomic controls show `next` before the
 * request and go back on failure; text keeps the draft on failure so nothing
 * typed is lost. A second action while busy is ignored, never queued, so the
 * control never shows a value the server has not been asked to confirm.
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
  let pendingNext!: T
  let hasPendingNext = false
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

  function revert() {
    if (busy.value || pendingConfirm.value) return
    value.value = stored.value
    clear()
  }

  async function send(next: T): Promise<void> {
    if (opts.canCommit?.() === false) return
    clearTimers()
    tick.value = false
    error.value = ''
    state.value = 'saving'
    lastAttempt = next
    const before = stored.value
    const visibleAtStart = value.value
    if (opts.mode === 'atomic') value.value = next
    let saved = false
    try {
      if (opts.commitFn) {
        await opts.commitFn(next)
      } else {
        const resp = await patchForScope(opts.scope, { [opts.key]: next })
        if (resp.restart_required.length > 0) {
          lastRestartRequired.value = [...new Set([...lastRestartRequired.value, ...resp.restart_required])]
        }
      }
      previous = before
      stored.value = next
      // A text field remains editable while its request is in flight. Do not
      // replace a newer draft when the earlier request eventually completes.
      if (opts.mode === 'atomic' || Object.is(value.value, visibleAtStart)) value.value = next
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
      error.value = toErrorMessage(e, opts.fallbackError ?? 'Could not save')
      state.value = 'error'
      opts.onFailure?.(e)
    }
    if (saved) opts.onSuccess?.(next)
  }

  async function commit(next: T): Promise<void> {
    if (busy.value || pendingConfirm.value || opts.canCommit?.() === false) return
    if (Object.is(next, stored.value)) { if (state.value !== 'saved') clear(); return }
    const request = opts.confirmWhen?.(next, stored.value) ?? null
    if (request) {
      pendingNext = next
      hasPendingNext = true
      if (opts.mode === 'atomic') value.value = next
      pendingConfirm.value = request
      return
    }
    await send(next)
  }

  async function confirmProceed(): Promise<void> {
    if (busy.value || !hasPendingNext || !pendingConfirm.value) return
    const next = pendingNext
    hasPendingNext = false
    pendingConfirm.value = null
    await send(next)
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
    await send(lastAttempt)
  }

  return { value, stored, state, tick, error, busy, pendingConfirm, commit, undo, retry, revert, clear, confirmProceed, confirmCancel }
}
