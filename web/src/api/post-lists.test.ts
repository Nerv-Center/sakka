import { beforeEach, describe, expect, it, vi } from 'vitest'
import { request } from './http-request'
import { countBlockedPosts, findSpacePost, listEveryReadablePost, listEverySpacePost } from './post-lists'

vi.mock('./http-request', () => ({ request: vi.fn() }))

const page = (from: number, size: number) => Array.from({ length: size }, (_, i) => ({ space: 'news', category: 'general', slug: `p${from + i}` }))

describe('post lists', () => {
  beforeEach(() => {
    vi.mocked(request).mockReset()
    vi.mocked(request).mockResolvedValueOnce(page(0, 500)).mockResolvedValueOnce(page(500, 3))
  })

  it.each([
    ['readable', () => listEveryReadablePost(), '/posts/readable?'],
    ['space', () => listEverySpacePost('news'), '/spaces/news/posts?'],
  ])('reads every %s page until a short one', async (_, list, path) => {
    const posts = await list()
    expect(posts.map(p => p.slug)).toEqual([...page(0, 500), ...page(500, 3)].map(p => p.slug))
    expect(vi.mocked(request).mock.calls.map(([url]) => url)).toEqual([
      `${path}limit=500&offset=0`,
      `${path}limit=500&offset=500`,
    ])
  })

  it('rejects the whole list when the second page fails', async () => {
    const failure = new Error('Second page failed')
    vi.mocked(request).mockReset()
    vi.mocked(request).mockResolvedValueOnce(page(0, 500)).mockRejectedValueOnce(failure)

    await expect(listEveryReadablePost()).rejects.toBe(failure)
    expect(vi.mocked(request).mock.calls.map(([url]) => url)).toEqual([
      '/posts/readable?limit=500&offset=0',
      '/posts/readable?limit=500&offset=500',
    ])
  })

  it('has a post once when a new one moved it to the next page during the reading', async () => {
    vi.mocked(request).mockReset()
    vi.mocked(request).mockResolvedValueOnce(page(0, 500)).mockResolvedValueOnce(page(499, 3))
    expect((await listEveryReadablePost()).map(p => p.slug)).toEqual(page(0, 502).map(p => p.slug))
  })

  it.each([
    ['p7', ['/spaces/news/posts?limit=500&offset=0']],
    ['p501', ['/spaces/news/posts?limit=500&offset=0', '/spaces/news/posts?limit=500&offset=500']],
    ['gone', ['/spaces/news/posts?limit=500&offset=0', '/spaces/news/posts?limit=500&offset=500']],
  ])('looks for the post %s up to the page that has it', async (slug, urls) => {
    expect((await findSpacePost({ space: 'news', category: 'general', slug }))?.slug).toBe(slug === 'gone' ? undefined : slug)
    expect(vi.mocked(request).mock.calls.map(([url]) => url)).toEqual(urls)
  })
})

it('asks the server how many posts have a blocked schedule', async () => {
  vi.mocked(request).mockReset()
  vi.mocked(request).mockResolvedValueOnce({ count: 3 })
  expect(await countBlockedPosts()).toBe(3)
  expect(vi.mocked(request).mock.calls.map(([url]) => url)).toEqual(['/posts/readable/count?status=scheduleBlocked'])
})
