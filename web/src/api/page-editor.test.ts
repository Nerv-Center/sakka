import { afterEach, describe, expect, it, vi } from 'vitest'
import { previewPageDraft, savePageDraft, publishPageDraft } from './page-editor'
import type { PageDraft } from './page-editor'

const draft: PageDraft = { title: 'Release', in_nav: false, nav_order: 0, document: {
  version: 2, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false, sections: [],
} }
afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })
describe('section page API contracts', () => {
  it('sends current revision with draft saves and encodes the slug as a path segment', async () => {
    const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ slug: 'release', draft, revision: 4, published_revision: null, publication: null })))
    vi.stubGlobal('fetch', fetch)
    await savePageDraft('release/name', draft, 3)
    expect(fetch).toHaveBeenCalledWith('/api/admin/pages/release%2Fname/editor', expect.objectContaining({ method: 'PUT', credentials: 'include', body: JSON.stringify({ draft, expected_revision: 3 }) }))
  })
  it('retains the discriminated section props across response validation', async () => {
    const hero = { id: 'hero-1', name: 'Hero', style: '', reveal: 'none' as const, band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, layers: [], buttons: [], css: '', css_enabled: false, script: null, script_enabled: false,
      type: 'hero' as const, title: 'Moon', subtitle: 'A release', cta_text: '', cta_url: '', hero_image: '', hero_style: 'split' as const, background_video: '', video_poster: '', video_autoplay: false, video_loop: false }
    const submitted = { ...draft, document: { ...draft.document, sections: [hero] } }
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ slug: 'release', draft: submitted, revision: 2, published_revision: null, publication: null }))))
    const result = await savePageDraft('release', submitted, 1)
    expect(result.draft.document.sections?.[0]).toEqual(hero)
  })
  it('publishes only a revision and validates the returned publication operation', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ ok: true })))
    vi.stubGlobal('fetch', fetch)
    await expect(publishPageDraft('release', 4, 'request')).rejects.toThrow('The server sent a response this page could not read')
    expect(fetch).toHaveBeenCalledWith('/api/admin/pages/release/publish', expect.objectContaining({ method: 'POST', body: JSON.stringify({ expected_revision: 4, request_id: 'request' }) }))
  })
  it('ordinary previews exclude scripts and testing requests explicitly opt in', async () => {
    const fetch = vi.fn().mockImplementation(() => Promise.resolve(new Response(JSON.stringify({ token: 'token' }))))
    vi.stubGlobal('fetch', fetch)
    await previewPageDraft('release', draft)
    await previewPageDraft('release', draft, true)
    expect(JSON.parse(fetch.mock.calls[0]![1].body).test_scripts).toBe(false)
    expect(JSON.parse(fetch.mock.calls[1]![1].body).test_scripts).toBe(true)
  })
})
