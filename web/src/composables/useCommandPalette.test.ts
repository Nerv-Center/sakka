import { beforeEach, expect, it, vi } from 'vitest'
import { request } from '@/api/http-request'
// Loaded once here, because the first load can take longer than a test may.
import './useCommandPalette'

vi.mock('@/api/http-request', () => ({ request: vi.fn() }))

const page = (from: number, size: number) => Array.from({ length: size }, (_, i) => ({ space: 'news', category: 'general', slug: `p${from + i}` }))

// The palette's state is a module-level singleton, so each test loads its own.
let palette: ReturnType<typeof import('./useCommandPalette').useCommandPalette>
beforeEach(async () => {
  vi.resetModules()
  vi.mocked(request).mockReset()
  palette = (await import('./useCommandPalette')).useCommandPalette()
})

it('holds every post, not only the first page', async () => {
  vi.mocked(request).mockImplementation(async (url: string) => {
    if (!url.startsWith('/posts/readable')) return []
    return url.includes('offset=500') ? page(500, 1) : page(0, 500)
  })
  await palette.open()
  expect(palette.palettePosts.value.map(post => post.slug)).toEqual([...page(0, 500), ...page(500, 1)].map(post => post.slug))
})

it('opens with the spaces while the posts are still being read', async () => {
  let answer!: (posts: unknown[]) => void
  const space = { slug: 'news' }
  vi.mocked(request).mockImplementation((url: string) => url.startsWith('/posts/readable')
    ? new Promise(resolve => { answer = resolve as typeof answer })
    : Promise.resolve([space]))
  const opened = palette.open()
  await vi.waitFor(() => expect(palette.paletteOpen.value).toBe(true))
  expect(palette.paletteSpaces.value).toEqual([space])
  expect([palette.palettePosts.value, palette.palettePostsLoading.value]).toEqual([[], true])
  // Closed and opened again: the running request serves this opening too.
  palette.close()
  void palette.open()
  await vi.waitFor(() => expect(palette.paletteOpen.value).toBe(true))
  expect(vi.mocked(request).mock.calls.filter(([url]) => url.startsWith('/posts/readable'))).toHaveLength(1)
  answer(page(0, 1))
  await opened
  expect([palette.palettePosts.value.length, palette.palettePostsLoading.value]).toEqual([1, false])
})

it('reads the posts again at the next opening when they could not be read', async () => {
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
  let isUp = false
  vi.mocked(request).mockImplementation(async (url: string) => {
    if (!url.startsWith('/posts/readable')) return []
    if (!isUp) throw new Error('Database is unavailable.')
    return page(0, 1)
  })
  await palette.open()
  expect([palette.paletteOpen.value, palette.palettePostsLoading.value, warn.mock.calls.length]).toEqual([true, false, 1])
  isUp = true
  palette.close()
  await palette.open()
  expect(palette.palettePosts.value).toHaveLength(1)
  warn.mockRestore()
})
