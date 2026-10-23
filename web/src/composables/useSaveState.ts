import { ref, onBeforeUnmount } from 'vue'
import { toErrorMessage } from '@/utils/error'

export function useSaveState() {
  const saving = ref(false)
  const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
  const error = ref('')
  let timer: ReturnType<typeof setTimeout> | null = null

  /** Run `fn` as the save; resolves whether it succeeded. */
  async function save(fn: () => Promise<void>): Promise<boolean> {
    saving.value = true
    error.value = ''
    saveStatus.value = 'idle'
    if (timer) clearTimeout(timer)
    try {
      await fn()
      saveStatus.value = 'saved'
      timer = setTimeout(() => { saveStatus.value = 'idle' }, 2000)
      return true
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Save failed')
      saveStatus.value = 'error'
      return false
    } finally {
      saving.value = false
    }
  }

  onBeforeUnmount(() => { if (timer) clearTimeout(timer) })

  return { saving, saveStatus, error, save }
}
