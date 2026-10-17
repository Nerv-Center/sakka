import { afterEach, describe, expect, it, vi } from 'vitest'
import { heroPreview } from './hero-preview'

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })
describe('hero preview recovery', () => {
  it.each([503, 401])('reports HTTP %s as a failed preview instead of empty success', async status => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('', { status })))
    await expect(heroPreview('theme', {})).rejects.toThrow()
  })
  it('rejects malformed fragment responses', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('{"html":42}')))
    await expect(heroPreview('theme', {})).rejects.toThrow()
  })
  it('passes cancellation and returns valid HTML', async () => {
    const fetch = vi.fn().mockResolvedValue(new Response('{"html":"<h1>Hero</h1>"}'))
    vi.stubGlobal('fetch', fetch)
    const controller = new AbortController()
    expect(await heroPreview('theme', {}, controller.signal)).toBe('<h1>Hero</h1>')
    expect(fetch).toHaveBeenCalledWith('/api/themes/theme/hero-preview', expect.objectContaining({ signal: controller.signal, credentials: 'include' }))
  })
})
