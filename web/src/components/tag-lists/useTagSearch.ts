import { onBeforeUnmount, ref } from 'vue'
import { searchTags, type ListOwnerSpace, type ListTag } from '@/api/tag-lists'

const RESULT_LIMIT = 20
const SEARCH_DELAY_MS = 250

/**
 * Candidates for a tag picker, searched on the server: the first 20 tags that match the typed text, only of `kind`
 * when given. Nothing is requested until `search` is called, which a picker does when it opens and when its text
 * changes. Typed text waits for a pause before it is sent; opening the picker sends at once.
 */
export function useTagSearch(space: ListOwnerSpace, list: number, kind?: number) {
  const results = ref<ListTag[]>([])
  const failed = ref(false)
  /** A search is waiting out its pause or waiting for the server. */
  const pending = ref(false)
  let timer: ReturnType<typeof setTimeout> | undefined
  let latest = 0

  async function run(q: string) {
    const seq = ++latest
    pending.value = true
    try {
      const page = await searchTags(space, list, { q: q.trim(), limit: RESULT_LIMIT, ...(kind === undefined ? {} : { kind }) })
      if (seq !== latest) return
      results.value = page.tags
      failed.value = false
    } catch {
      if (seq === latest) failed.value = true
    } finally {
      if (seq === latest) pending.value = false
    }
  }

  function search(q: string) {
    clearTimeout(timer)
    // Results of an older query do not stay on screen while a newer one is pending.
    results.value = []
    pending.value = true
    if (q.trim() === '') void run('')
    else timer = setTimeout(() => void run(q), SEARCH_DELAY_MS)
  }

  onBeforeUnmount(() => { clearTimeout(timer); latest++ })
  return { results, failed, pending, search }
}
