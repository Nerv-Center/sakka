import { onScopeDispose, ref, watch } from 'vue'
import type { PostEntry } from '@/api/types'

/** Wake only at the next scheduled publication, with no per-row intervals. */
export function usePublicationClock(posts: () => PostEntry[]) {
  const now = ref(Date.now())
  let timer: ReturnType<typeof setTimeout> | undefined
  function schedule() {
    clearTimeout(timer)
    now.value = Date.now()
    let next = Infinity
    for (const post of posts()) {
      if (post.draft || !post.publish_at) continue
      const at = Date.parse(post.publish_at)
      if (at > now.value) next = Math.min(next, at)
    }
    if (Number.isFinite(next)) timer = setTimeout(schedule, Math.min(next - now.value, 2_147_483_647))
  }
  watch(() => posts().map(post => [post.draft, post.publish_at]), schedule, { immediate: true })
  onScopeDispose(() => clearTimeout(timer))
  return now
}
