import { onMounted, onUnmounted, ref } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import { reportUnsavedWork } from '@/utils/unsaved-work'

export interface LeaveGuardOptions {
  /** Whether leaving now would lose edits. */
  isDirty: () => boolean
  /** Save the edits. Resolves false when the save failed; the editor shows why. */
  save: () => Promise<boolean>
}

/**
 * Asks before an editor with unsaved changes is left: in-app navigation waits
 * on the LeavePrompt (Stay, Discard, Save), and closing or reloading the tab
 * gets the browser's own prompt. Save leaves only when the save succeeds.
 * The prompt always answers the latest navigation.
 *
 * `confirmLeave` is also usable for in-page switches that drop edits, such as
 * changing the edited scope.
 */
export function useLeaveGuard(options: LeaveGuardOptions) {
  const prompting = ref(false)
  let resolveLeave: ((leave: boolean) => void) | null = null

  function confirmLeave(): boolean | Promise<boolean> {
    if (!options.isDirty()) return true
    // A second navigation while the prompt is open (browser Back) replaces the
    // first, which vue-router cancels; the open prompt answers the latest one.
    resolveLeave?.(false)
    prompting.value = true
    return new Promise(resolve => { resolveLeave = resolve })
  }

  function finishLeave(leave: boolean) {
    prompting.value = false
    resolveLeave?.(leave)
    resolveLeave = null
  }

  async function saveAndLeave() {
    finishLeave(await options.save())
  }

  function onBeforeUnload(event: BeforeUnloadEvent) {
    if (!options.isDirty()) return
    event.preventDefault()
    event.returnValue = ''
  }

  onBeforeRouteLeave(confirmLeave)
  reportUnsavedWork(options.isDirty)
  onBeforeRouteUpdate(confirmLeave)
  onMounted(() => window.addEventListener('beforeunload', onBeforeUnload))
  onUnmounted(() => {
    window.removeEventListener('beforeunload', onBeforeUnload)
    finishLeave(false)
  })

  return { prompting, confirmLeave, finishLeave, saveAndLeave }
}
