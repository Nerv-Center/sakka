import type { PostState } from '@/api/generated'
import type { PostEntry } from '@/api/types'
import { parseRfc3339 } from '@/utils/rfc3339'

export type { PostState } from '@/api/generated'

/**
 * A post's publication state, used by list filters, counts and row badges. The state the server sends wins; entries
 * without one fall back to `draft` and `publish_at`, read as the server reads it. A server state is not recomputed
 * against `now`.
 */
export function postStatus(post: Pick<PostEntry, 'draft' | 'publish_at' | 'status'>, now = Date.now()): PostState {
  if (post.status) return post.status.state
  if (post.draft) return 'draft'
  if (!post.publish_at) return 'published'
  const at = parseRfc3339(post.publish_at)
  if (at === null) return 'invalidPublishAt'
  return at > now ? 'scheduled' : 'published'
}

/** The Badge variant that shows a state. */
export function statusVariant(state: PostState): string {
  return state === 'invalidPublishAt' ? 'warning' : state
}

/** The stored `publish_at` text of a post in the `invalidPublishAt` state, for its badge title. */
export function storedPublishAt(post: Pick<PostEntry, 'publish_at' | 'status'>): string | null {
  return post.status ? post.status.invalidPublishAt : post.publish_at ?? null
}
