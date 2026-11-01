import { ref, onMounted, type Ref } from 'vue'
import { toErrorMessage } from '@/utils/error'

/**
 * Handles the initial data-fetch lifecycle: loading flag + error state.
 * Pass your own error Ref when the page shares it with operation errors.
 */
export function usePageLoad(fetcher: () => Promise<void>, error: Ref<string> = ref('')) {
  const loading = ref(true)

  onMounted(async () => {
    try {
      await fetcher()
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Could not load this page. Reload the page to try again.')
    } finally {
      loading.value = false
    }
  })

  return { loading, error }
}
