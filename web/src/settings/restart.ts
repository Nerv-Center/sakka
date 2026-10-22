import { ref } from 'vue'

/** Instance settings saved since the server started that take effect only
 *  after a restart, e.g. `['base_url']`. The instance settings GET and every
 *  instance PATCH report the whole list, so a value put back drops out. */
export const restartPending = ref<string[]>([])

let recorded = 0

/** Takes the list from an instance settings response. */
export function recordRestartPending(list: readonly string[] | undefined): void {
  recorded++
  restartPending.value = [...(list ?? [])]
}

/** Loads the list with `read` when the settings page opens. A save that
 *  answers first is newer, so its list is kept. */
export async function loadRestartPending(read: () => Promise<{ restart_required?: string[] }>): Promise<void> {
  const before = recorded
  const { restart_required } = await read()
  if (recorded === before) recordRestartPending(restart_required)
}
