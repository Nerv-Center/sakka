import { beforeEach, describe, expect, it, vi } from 'vitest'
import { request } from './http-request'
import { countBlockedPosts, listEveryBlockedPost, listEveryReadablePost, listEverySpacePost } from './post-lists'

vi.mock('./http-request', () => ({ request: vi.fn() }))

const page = (from: number, size: number) => Array.from({ length: size }, (_, i) => ({ slug: `p${from + i}` }))

describe('post lists', () => {
  beforeEach(() => {
    vi.mocked(request).mockReset()
    vi.mocked(request).mockResolvedValueOnce(page(0, 500)).mockResolvedValueOnce(page(500, 3))
  })

  it.each([
    ['readable', () => listEveryReadablePost(), '/posts/readable?'],
    ['space', () => listEverySpacePost('news'), '/spaces/news/posts?'],
    ['blocked', () => listEveryBlockedPost(null), '/posts/readable?status=scheduleBlocked&'],
    ['blocked space', () => listEveryBlockedPost('news'), '/spaces/news/posts?status=scheduleBlocked&'],
  ])('reads every %s page until a short one', async (_, list, path) => {
    const posts = await list()
    expect(posts.map(p => p.slug)).toEqual([...page(0, 500), ...page(500, 3)].map(p => p.slug))
    expect(vi.mocked(request).mock.calls.map(([url]) => url)).toEqual([
      `${path}limit=500&offset=0`,
      `${path}limit=500&offset=500`,
    ])
  })
})

it('asks the server how many posts have a blocked schedule', async () => {
  vi.mocked(request).mockReset()
  vi.mocked(request).mockResolvedValueOnce({ count: 3 })
  expect(await countBlockedPosts()).toBe(3)
  expect(vi.mocked(request).mock.calls.map(([url]) => url)).toEqual(['/posts/readable/count?status=scheduleBlocked'])
})
