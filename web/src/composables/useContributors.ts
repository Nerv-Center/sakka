import { ref, type Ref } from 'vue'
import { fetchContributors } from '@/api/client'
import type { Contributor } from '@/api/types'

/**
 * Reactive fetch of contributors for a single post.  Caller passes refs for
 * (space, category, slug); call refresh() after navigation or after a save
 * that may have added a new contributor.
 */
export function useContributors(
  space:    Ref<string>,
  category: Ref<string>,
  slug:     Ref<string>,
) {
  const contributors = ref<Contributor[]>([])
  const lastEditor   = ref<Contributor | null>(null)
  const loading      = ref(false)
  const error        = ref<string | null>(null)

  async function refresh(): Promise<void> {
    if (!space.value || !category.value || !slug.value) return
    loading.value = true
    error.value   = null
    try {
      const res = await fetchContributors(space.value, category.value, slug.value)
      contributors.value = res.contributors
      lastEditor.value   = res.last_editor
    } catch (e: unknown) {
      error.value = e instanceof Error ? e.message : 'Could not load contributors. Reload the page to try again.'
    } finally {
      loading.value = false
    }
  }

  return { contributors, lastEditor, loading, error, refresh }
}
