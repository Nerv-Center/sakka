import type { PostFull, UpdatePost } from '@/api/types'

/** A server that has one post. Each answer says what the post is after the request, as the real ones do. */
export function postServer(fields: Partial<PostFull> = {}) {
  const post: PostFull = {
    slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft: false, body: 'Text', visibility: 'public', sticky: false, content_type: 'post', ...fields,
  }
  function answer() {
    const { body: _, schedule_blocked: _blocked, limited_editing: _limited, ...info } = post
    return { ...info, publish_at: info.publish_at ?? undefined }
  }
  return {
    post,
    get: async () => ({ ...post }),
    update: async (_space: string, _category: string, _slug: string, data: UpdatePost) => {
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
