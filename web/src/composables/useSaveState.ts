import { ref, onBeforeUnmount } from 'vue'

export function useSaveState() {
  const saving = ref(false)
  const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
  const error = ref('')
  let timer: ReturnType<typeof setTimeout> | null = null

  async function save(fn: () => Promise<void>) {
    saving.value = true
    error.value = ''
    saveStatus.value = 'idle'
    if (timer) clearTimeout(timer)
    try {
      await fn()
      saveStatus.value = 'saved'
      timer = setTimeout(() => { saveStatus.value = 'idle' }, 3000)
    } catch (e: any) {
      error.value = e.message || 'Save failed'
      saveStatus.value = 'error'
    } finally {
      saving.value = false
    }
  }

  onBeforeUnmount(() => { if (timer) clearTimeout(timer) })

  return { saving, saveStatus, error, save }
}
