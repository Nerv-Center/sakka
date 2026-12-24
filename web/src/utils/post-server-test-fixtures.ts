import { HttpError } from '@/api/http-error'
import type { PostFull, UpdatePost } from '@/api/types'

export const CHANGED = 'The post has changed in the meantime. Your changes are not saved yet.'

/** A server that has one post. Each answer says what the post is after the request, as the real ones do. */
export function postServer(fields: Partial<PostFull> = {}) {
  const post: PostFull = {
    slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft: false, body: 'Text', visibility: 'public', sticky: false, content_type: 'post', ...fields,
  }
  function answer() {
    const { body: _, limited_editing: _limited, ...info } = post
    return { ...info, publish_at: info.publish_at ?? undefined }
  }
  return {
    post,
    get: async () => ({ ...post }),
    update: async (_space: string, _category: string, _slug: string, data: UpdatePost) => {
      const known = data.expected_state
      if (known && (known.draft !== post.draft || known.publish_at !== (post.publish_at ?? '') || known.visibility !== post.visibility || known.schedule_blocked !== !!post.schedule_blocked)) {
        throw new HttpError(CHANGED, 409, 'post_changed')
      }
      const time = data.publish_at === undefined && post.draft && data.draft === false ? null : data.publish_at === undefined ? post.publish_at : data.publish_at || null
      if (data.reschedule || (time ?? null) !== (post.publish_at ?? null)) { delete post.schedule_blocked; delete post.limited_editing }
      post.publish_at = time
      post.slug = data.slug ?? post.slug
      post.title = data.title ?? post.title
      post.draft = data.draft ?? post.draft
      post.visibility = data.visibility as PostFull['visibility'] ?? post.visibility
      return answer()
    },
  }
}
export type PostServer = ReturnType<typeof postServer>
