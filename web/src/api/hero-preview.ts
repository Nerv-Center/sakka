/** Server-rendered hero fragments for the section editor. */
import { API_BASE } from './http-request'
import { validateResponse } from './validate'
import { HtmlFragment as HtmlFragmentSchema } from './generated'
import type { Static } from '@sinclair/typebox'
const e = encodeURIComponent

/** Fetch a hero fragment; failures propagate to the preview recovery state. */
export async function heroPreview(theme: string, props: Record<string, unknown>, signal?: AbortSignal): Promise<string> {
  const path = `/themes/${e(theme)}/hero-preview`
  const res = await fetch(`${API_BASE}${path}`, {
    signal, method: 'POST', credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(props),
  })
  if (!res.ok) throw new Error('Could not load the preview. Try again.')
  const data: unknown = await res.json()
  const r = validateResponse<Static<typeof HtmlFragmentSchema>>(HtmlFragmentSchema, data, path)
  // Production contract validation logs drift instead of throwing.
  if (typeof r.html !== 'string') throw new Error('Invalid hero preview response')
  return r.html
}
