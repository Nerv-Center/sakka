/** Server-rendered hero fragments for the section editor. */
import { API_BASE } from './http-request'
import { validateResponse } from './validate'
import { HtmlFragment as HtmlFragmentSchema } from './generated'
import type { Static } from '@sinclair/typebox'
const e = encodeURIComponent

/** Fetch a server-rendered hero-partial fragment for the given props.
 *  Returns the fragment HTML string, or '' on any error (the caller
 *  falls back to a placeholder until the fetch resolves). Network/parse
 *  failures propagate like any other fetch; only an HTTP error status or a
 *  response-shape mismatch degrades to ''. */
export async function heroPreview(theme: string, props: Record<string, unknown>): Promise<string> {
  const path = `/themes/${e(theme)}/hero-preview`
  const res = await fetch(`${API_BASE}${path}`, {
    method: 'POST', credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(props),
  })
  if (!res.ok) return ''
  const data = await res.json()
  try {
    // validateResponse only THROWS in dev (contractMode.throwOnMismatch);
    // a prod build logs and returns the payload as-is, so a drifted shape
    // (missing/mistyped html) must still be guarded here, not just caught.
    const r = validateResponse<Static<typeof HtmlFragmentSchema>>(HtmlFragmentSchema, data, path)
    return typeof r.html === 'string' ? r.html : ''
  } catch {
    return ''
  }
}
