// The media library's usage filters: files one post uses, and files no post uses.
import { ref, watch, type Ref } from 'vue'
import { listEveryReadablePost, listEverySpacePost } from '@/api/post-lists'
import { listAdminMedia } from '@/api/media'
import type { AdminMediaEntry } from '@/api/types'
import { toErrorMessage } from '@/utils/error'

export interface PostOption { value: string; label: string }

/**
 * `activeSpace` is the page's space tab (`'all'`, `'shared'` or a space slug). Post options load
 * on the first `loadPostOptions()` and again on every tab change after that; a tab change also
 * resets the post to all posts. A failed request is written to `error`; a failed post request also
 * resets the post to all posts, so the grid is unfiltered.
 */
export function useMediaUsageFilter(activeSpace: Ref<string>, error: Ref<string>) {
  const post = ref('')
  const notUsed = ref(false)
  const postOptions = ref<PostOption[]>([])
  const postFiles = ref<Set<string> | null>(null)
  let loadedFor: string | null = null

  async function loadPostOptions() {
    const space = activeSpace.value
    if (loadedFor === space) return
    loadedFor = space
    try {
      const posts = space === 'all' || space === 'shared' ? await listEveryReadablePost() : await listEverySpacePost(space)
      if (activeSpace.value !== space) return
      postOptions.value = posts.map(p => ({ value: `${p.space}/${p.category}/${p.slug}`, label: p.title }))
    } catch (e: unknown) {
      if (loadedFor === space) loadedFor = null
      if (activeSpace.value === space) error.value = toErrorMessage(e)
    }
  }

  watch(activeSpace, () => {
    post.value = ''
    if (loadedFor !== null) {
      postOptions.value = []
      void loadPostOptions()
    }
  })

  watch(post, async value => {
    postFiles.value = null
    if (!value) return
    try {
      const files = await listAdminMedia(undefined, undefined, { post: value })
      if (post.value === value) postFiles.value = new Set(files.map(f => f.filename))
    } catch (e: unknown) {
      if (post.value !== value) return
      error.value = toErrorMessage(e)
      post.value = ''
    }
  })

  function apply(files: AdminMediaEntry[]): AdminMediaEntry[] {
    const only = postFiles.value
    let result = only ? files.filter(f => only.has(f.filename)) : files
    if (notUsed.value) result = result.filter(f => f.used_in?.count === 0)
    return result
  }

  return { post, notUsed, postOptions, loadPostOptions, apply }
}
