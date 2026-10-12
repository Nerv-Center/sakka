import { afterEach, describe, expect, it, vi } from 'vitest'
import { previewHomeSections } from './client'

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

describe('home server preview', () => {
  it('returns the preview token while retaining cookie auth and theme query encoding', async () => {
    const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ token: 'preview-token' })))
    vi.stubGlobal('fetch', fetch)
    const sections = [{ type: 'spaces' }]
    expect(await previewHomeSections(sections, 'theme / name')).toEqual({ token: 'preview-token' })
    expect(fetch).toHaveBeenCalledWith('/api/home-sections/preview?theme=theme%20%2F%20name', expect.objectContaining({
      method: 'POST', credentials: 'include', body: JSON.stringify({ sections }),
    }))
  })

  it('rejects a missing token instead of treating the response as an ignored acknowledgement', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ ok: true }))))
    await expect(previewHomeSections([])).rejects.toThrow('Unexpected response shape from /home-sections/preview')
  })
})
