import type { PostEntry } from '@/api/types'

export type PostStatus = 'draft' | 'scheduled' | 'published'

/** The same publication state is used by list filters and row badges. */
export function postStatus(post: Pick<PostEntry, 'draft' | 'publish_at'>, now = Date.now()): PostStatus {
  if (post.draft) return 'draft'
  return post.publish_at && Date.parse(post.publish_at) > now ? 'scheduled' : 'published'
}
