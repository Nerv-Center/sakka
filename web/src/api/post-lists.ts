// Every post the caller may read, read page by page from the paged post list endpoints.
import { Type } from '@sinclair/typebox'
import { request } from './http-request'
import { PostCount, PostEntry as PostEntrySchema, type PostEntry } from './generated'

/** The largest page the post list endpoints return. */
const PAGE = 500

type PostRoute = Pick<PostEntry, 'space' | 'category' | 'slug'>
const routeOf = (post: PostRoute) => `${post.space}/${post.category}/${post.slug}`
const spacePath = (space: string) => `/spaces/${encodeURIComponent(space)}/posts`

async function* pagesOf(path: string): AsyncGenerator<PostEntry[]> {
  for (let offset = 0; ; offset += PAGE) {
    const page = await request(`${path}?limit=${PAGE}&offset=${offset}`, {}, Type.Array(PostEntrySchema))
    yield page
    if (page.length < PAGE) return
  }
}

/** A post added during the reading moves the later ones on, so the next page can repeat the last post of this one. */
async function listEvery(path: string): Promise<PostEntry[]> {
  const posts = new Map<string, PostEntry>()
  for await (const page of pagesOf(path)) for (const post of page) posts.set(routeOf(post), post)
  return [...posts.values()]
}

/** Every post across the spaces the caller may read, their drafts and private posts included. */
export function listEveryReadablePost(): Promise<PostEntry[]> {
  return listEvery('/posts/readable')
}

/** Every post in `space` the caller may read, their drafts and private posts included. */
export function listEverySpacePost(space: string): Promise<PostEntry[]> {
  return listEvery(spacePath(space))
}

/** The post as the lists give it, undefined when the caller may not read it. Reads the list of its space up to the page that has it. */
export async function findSpacePost(route: PostRoute): Promise<PostEntry | undefined> {
  const wanted = routeOf(route)
  for await (const page of pagesOf(spacePath(route.space))) {
    const post = page.find(post => routeOf(post) === wanted)
    if (post) return post
  }
}

/** How many posts with a blocked schedule the caller may read. */
export async function countBlockedPosts(): Promise<number> {
  return (await request('/posts/readable/count?status=scheduleBlocked', {}, PostCount)).count
}
