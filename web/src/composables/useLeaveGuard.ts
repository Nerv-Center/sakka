import { onMounted, onUnmounted, ref } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'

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
 *
 * `confirmLeave` is also usable for in-page switches that drop edits, such as
 * changing the edited scope.
 */
export function useLeaveGuard(options: LeaveGuardOptions) {
  const prompting = ref(false)
  const saving = ref(false)
  let resolveLeave: ((leave: boolean) => void) | null = null

  function confirmLeave(): boolean | Promise<boolean> {
    if (!options.isDirty()) return true
    // One prompt at a time; a second navigation while it is open is refused.
    if (resolveLeave) return false
    prompting.value = true
    return new Promise(resolve => { resolveLeave = resolve })
  }

  function finishLeave(leave: boolean) {
    prompting.value = false
    resolveLeave?.(leave)
    resolveLeave = null
  }

  async function saveAndLeave() {
    saving.value = true
    try {
      finishLeave(await options.save())
    } finally {
      saving.value = false
    }
  }

  function onBeforeUnload(event: BeforeUnloadEvent) {
    if (!options.isDirty()) return
    event.preventDefault()
    event.returnValue = ''
  }

  onBeforeRouteLeave(confirmLeave)
  onBeforeRouteUpdate(confirmLeave)
  onMounted(() => window.addEventListener('beforeunload', onBeforeUnload))
  onUnmounted(() => {
    window.removeEventListener('beforeunload', onBeforeUnload)
    finishLeave(false)
  })

  return { prompting, saving, confirmLeave, finishLeave, saveAndLeave }
}
