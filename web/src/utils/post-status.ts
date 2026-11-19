import type { PostState } from '@/api/generated'
import type { PostEntry } from '@/api/types'

export type { PostState } from '@/api/generated'

/**
 * A post's publication state, used by list filters, counts and row badges. The state the server sends wins; entries
 * without one fall back to `draft` and `publish_at`. A server state is not recomputed against `now`.
 */
export function postStatus(post: Pick<PostEntry, 'draft' | 'publish_at' | 'status'>, now = Date.now()): PostState {
  if (post.status) return post.status.state
  if (post.draft) return 'draft'
  return post.publish_at && Date.parse(post.publish_at) > now ? 'scheduled' : 'published'
}
