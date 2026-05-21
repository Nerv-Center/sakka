import { ref, type Ref } from 'vue'
import { listPosts, getPost } from '@/api/client'

export const TEMPLATES_CATEGORY = '_templates'

export interface NoteTemplate {
  slug: string
  title: string
  body: string
}

/**
 * Loads and exposes note templates for a given notes space.
 * Templates are stored as posts in the `_templates` category.
 */
export function useTemplates(spaceSlug: Ref<string>) {
  const templates = ref<NoteTemplate[]>([])
  const loading = ref(false)
  const loaded = ref(false)

  async function refresh(): Promise<void> {
    const space = spaceSlug.value
    if (!space) return
    loading.value = true
    try {
      // listPosts returns PostInfo (no body). Fetch full details for each
      // template. Template sets are small (typically < 10), so N+1 is fine.
      const infos = await listPosts(space, TEMPLATES_CATEGORY)
      const fulls = await Promise.allSettled(
        infos.map(p => getPost(space, TEMPLATES_CATEGORY, p.slug)),
      )
      templates.value = fulls
        .filter((r): r is PromiseFulfilledResult<Awaited<ReturnType<typeof getPost>>> => r.status === 'fulfilled')
        .map(r => ({
          slug: r.value.slug,
          title: r.value.title,
          body: r.value.body ?? '',
        }))
      loaded.value = true
    } catch {
      // Category doesn't exist yet or other error — treat as empty
      templates.value = []
      loaded.value = true
    } finally {
      loading.value = false
    }
  }

  /**
   * Returns the body of a template by its slug.
   * Returns empty string if not found.
   */
  function getBySlug(slug: string): string {
    return templates.value.find(t => t.slug === slug)?.body ?? ''
  }

  return {
    templates,
    loading,
    loaded,
    refresh,
    getBySlug,
  }
}
