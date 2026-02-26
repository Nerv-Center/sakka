import { ref } from 'vue'

export function useSaveState() {
  const saving = ref(false)
  const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
  const error = ref('')

  async function save(fn: () => Promise<void>) {
    saving.value = true
    error.value = ''
    saveStatus.value = 'idle'
    try {
      await fn()
      saveStatus.value = 'saved'
      setTimeout(() => { saveStatus.value = 'idle' }, 3000)
    } catch (e: any) {
      error.value = e.message || 'Save failed'
      saveStatus.value = 'error'
    } finally {
      saving.value = false
    }
  }

  return { saving, saveStatus, error, save }
}
