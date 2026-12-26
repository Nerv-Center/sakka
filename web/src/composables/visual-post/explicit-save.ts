/**
 * The saves an author asks for with Save draft, Ctrl+S or Retry. Only these move a waiting schedule to the text.
 *
 * The last one asked for waits while another request runs, while an earlier save has no answer, until the author has
 * signed in again, and until a conflict is settled. It then goes out once, with the schedule the author had seen when
 * asking, and once more when it found the session ended or a newer draft. It is dropped when the page opens other text
 * or closes, and when a title or category is missing by then, which the page says. A conflict does not hold back the
 * save without an answer: the newer draft can be the one that it stored.
 *
 * This module decides when such a save goes out. Automatic saves and what the page says are not its concern.
 */
import { computed, readonly, ref, shallowRef, watch } from 'vue'
import type { SaveCreationContext, SaveResult } from '../../editor/visual/save-flight'
import type { VisualPostDocument } from '../useVisualPostDocument'

/** `schedule`: the version of the schedule that gets this text. `resend`: they saw a save without an answer, which goes out first. */
type WantedSave = { revision: number; schedule: string | null; resend: boolean }

export function createExplicitSave(owner: VisualPostDocument, page: {
  /** Whether no other request of the page runs. Reactive. */
  free(): boolean
  /** Reactive. */
  signedOut(): boolean
  /** Waits until the document holds everything typed. */
  settled(): Promise<void>
  /** Where a new post goes; undefined, and said on the page, when a title or category is missing. */
  creation(): SaveCreationContext | undefined
  answered(result: SaveResult | undefined): void
}) {
  const wanted = shallowRef<WantedSave>(), sending = ref(false)
  /** Requests whose answer is not dealt with yet, which can settle the wanted save as well. */
  const open = ref(0)
  /** Whether the wanted save goes out by itself once nothing else runs. */
  const due = computed(() => !!wanted.value && !page.signedOut() && (owner.pendingSave.value ? wanted.value.resend : !owner.conflict.value))
  const ready = computed(() => due.value && open.value === 0 && !owner.busy.value && page.free())
  const quiet = computed(() => !sending.value && !due.value)
  const stop = watch(ready, value => { if (value) void send() }, { flush: 'sync' })
  async function send() {
    if (sending.value) return
    sending.value = true
    try {
      while (ready.value) {
        await page.settled()
        const next = wanted.value
        if (!next || !ready.value) continue
        if (owner.pendingSave.value) { wanted.value = { ...next, resend: false }; await resend(); continue }
        wanted.value = undefined
        // Text typed since is saved too, but the author has not asked to schedule it.
        await save(next.revision === owner.session.snapshot().revision ? next.schedule : null)
      }
    } finally { sending.value = false }
  }
  /** Saves now. `schedule`: the version of the schedule that gets this text. */
  async function save(schedule: string | null) {
    const creation = page.creation()
    if (!creation) return
    const { revision } = owner.session.snapshot()
    return request(() => owner.save(creation, 'explicit', schedule), { revision, schedule, resend: false })
  }
  /** Sends the save without an answer once more, now. */
  async function resend() {
    const { mode, requested } = owner.pendingSave.value ?? {}
    return request(() => owner.retry(), mode?.kind === 'explicit' ? { revision: requested!.revision, schedule: mode.expectedScheduleVersion ?? null, resend: false } : undefined)
  }
  /** `asked`: what the author had asked for with this request; undefined for an automatic save. */
  async function request(run: () => Promise<SaveResult | undefined>, asked?: WantedSave) {
    open.value++
    try {
      const result = await run()
      page.answered(result)
      // A text that was stored, and that the page knows to be replaced since, goes out again like a refused one.
      const again = result?.kind === 'saved' ? owner.conflict.value : result?.code === 'signed_out' || result?.code === 'conflict'
      if (again) { if (!owner.pendingSave.value) wanted.value ??= asked }
      else if (result?.kind === 'saved' && asked && wanted.value && asked.schedule === wanted.value.schedule && result.ack.localRevision >= wanted.value.revision) wanted.value = undefined
      return result
    } finally { open.value-- }
  }
  /** Resolves once the wanted save is out, or waits for an answer or for the author: to sign in, or to settle a conflict. */
  async function sent() { if (!quiet.value) await new Promise<void>(resolve => { watch(quiet, () => resolve(), { flush: 'sync', once: true }) }) }
  return {
    /** The author asks for a save. `schedule`: the version of the schedule they have seen. */
    async ask(schedule: string | null) {
      if (owner.conflict.value && !owner.pendingSave.value) owner.failure.value = { code: 'conflict' }
      wanted.value = { revision: owner.session.snapshot().revision, schedule, resend: !!owner.pendingSave.value && !owner.busy.value }
      await sent()
    },
    save, resend, sent,
    /** Whether a save the author asked for is not confirmed yet, apart from one without an answer. */
    unsent: readonly(computed(() => !!wanted.value || sending.value)),
    /** The text it was asked for is gone, or nothing may be saved any more. */
    forget() { wanted.value = undefined },
    dispose() { wanted.value = undefined; stop() },
  }
}
