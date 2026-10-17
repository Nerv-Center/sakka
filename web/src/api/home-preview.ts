import type { SpaceSection } from './types'
import { request } from './http-request'
import { RenderTokenResponse as RenderTokenResponseSchema } from './generated'
import type { RenderTokenResponse } from './generated'

const e = encodeURIComponent

export function previewHomeSections(sections: Record<string, unknown>[], theme?: string): Promise<RenderTokenResponse> {
  const q = theme ? `?theme=${e(theme)}` : ''
  return request(`/home-sections/preview${q}`, {
    method: 'POST',
    body: JSON.stringify({ sections }),
  }, RenderTokenResponseSchema)
}


/** Same-origin preview route with the token confined to one path segment. */
export function homePreviewUrl(token: string): string {
  return `/api/preview/html/${encodeURIComponent(token)}`
}

export function renderHomePreview(body: {
  sections: SpaceSection[]
  nav_links: { label: string; url: string; icon?: string }[]
  header: Record<string, unknown>
  footer: { text: string }
  theme: string
  mode: 'light' | 'dark'
}, signal?: AbortSignal): Promise<{ token: string }> {
  return request('/home-sections/render', {
    signal,
    method: 'POST',
    body: JSON.stringify(body),
  }, RenderTokenResponseSchema)
}
