import { ref, type Ref } from 'vue'

/**
 * Manages the confirm → execute → cleanup lifecycle for destructive actions.
 *
 * Usage:
 *   const { pending, loading, request, cancel, execute } = useConfirmAction<PostEntry[]>()
 *   // In template: v-if="pending" shows the modal
 *   // request(items) opens the modal, execute(async () => { ... }) runs the action
 */
export function useConfirmAction<T>() {
  const pending: Ref<T | null> = ref(null)
  const loading = ref(false)

  function request(item: T) {
    pending.value = item
  }

  function cancel() {
    pending.value = null
  }

  async function execute(action: (item: T) => Promise<void>) {
    if (!pending.value) return
    loading.value = true
    try {
      await action(pending.value)
      pending.value = null
    } finally {
      loading.value = false
    }
  }

  return { pending, loading, request, cancel, execute }
}
