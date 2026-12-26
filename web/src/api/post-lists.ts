// Every post the caller may read, read page by page from the paged post list endpoints.
import { Type } from '@sinclair/typebox'
import { request } from './http-request'
import { PostCount, PostEntry as PostEntrySchema, type PostEntry } from './generated'

/** The largest page the post list endpoints return. */
const PAGE = 500

async function listEvery(path: string, filter = ''): Promise<PostEntry[]> {
  const posts: PostEntry[] = []
  for (let offset = 0; ; offset += PAGE) {
    const page = await request(`${path}?${filter}limit=${PAGE}&offset=${offset}`, {}, Type.Array(PostEntrySchema))
    posts.push(...page)
    if (page.length < PAGE) return posts
  }
}

/** Every post across the spaces the caller may read, their drafts and private posts included. */
export function listEveryReadablePost(): Promise<PostEntry[]> {
  return listEvery('/posts/readable')
}

/** Every post in `space` the caller may read, their drafts and private posts included. */
export function listEverySpacePost(space: string): Promise<PostEntry[]> {
  return listEvery(`/spaces/${encodeURIComponent(space)}/posts`)
}

const BLOCKED = 'status=scheduleBlocked'

/** Every post with a blocked schedule the caller may read, in `space` or, with null, in all spaces. */
export function listEveryBlockedPost(space: string | null): Promise<PostEntry[]> {
  return listEvery(space === null ? '/posts/readable' : `/spaces/${encodeURIComponent(space)}/posts`, `${BLOCKED}&`)
}

/** How many posts with a blocked schedule the caller may read. */
export async function countBlockedPosts(): Promise<number> {
  return (await request(`/posts/readable/count?${BLOCKED}`, {}, PostCount)).count
}
