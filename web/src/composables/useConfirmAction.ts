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
    // `=== null` (not a truthy check): `null` is the only "nothing pending"
    // sentinel. A truthy check would also treat a legitimately falsy pending
    // payload (T=void → `undefined`, or T=boolean/number/string → `false`/
    // `0`/`''`) as "nothing pending" and silently skip the action.
    if (pending.value === null) return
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
