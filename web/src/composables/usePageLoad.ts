import { ref, onMounted, type Ref } from 'vue'

/**
 * Handles the initial data-fetch lifecycle: loading flag + error state.
 * Pass your own error Ref when the page shares it with operation errors.
 */
export function usePageLoad(fetcher: () => Promise<void>, error: Ref<string> = ref('')) {
  const loading = ref(true)

  onMounted(async () => {
    try {
      await fetcher()
    } catch (e: any) {
      error.value = (e as Error).message || 'Failed to load'
    } finally {
      loading.value = false
    }
  })

  return { loading, error }
}
