import { HttpError, SignedOutError, UserChangedError } from './http-error'
import type { ApiError } from './types'
import { removeToken } from '@/utils/auth'
import { type TSchema, type Static } from '@sinclair/typebox'
import { validateResponse, noContent, isUnvalidated, type NoContent, type Unvalidated } from './validate'

export const API_BASE = '/api'

// Overloads: with a schema the return type flows from the schema itself
// (Static<S>), so a contract change in Rust propagates to call sites as a
// compile error after regeneration — the schema cannot drift from the type.
// `noContent` marks endpoints whose body the client never reads (the body is
// not parsed at all). `unvalidated(reason)` is the explicit, reason-carrying
// escape hatch — it returns `unknown`, so trusting the payload requires a
// visible cast at the call site.
export async function request<S extends TSchema>(
  path: string,
  options: RequestInit | undefined,
  schema: S,
): Promise<Static<S>>
export async function request(
  path: string,
  options: RequestInit | undefined,
  schema: NoContent,
): Promise<void>
export async function request(
  path: string,
  options: RequestInit | undefined,
  schema: Unvalidated,
): Promise<unknown>
export async function request(
  path: string,
  options: RequestInit = {},
  schema: TSchema | NoContent | Unvalidated,
): Promise<unknown> {
  const res = await requestResponse(path, options)

  // Declared no-body contract: never parse (robust to empty 200 bodies,
  // which res.json() rejects).
  if (schema === noContent) return undefined
  if (res.status === 204) return undefined

  const json = await res.json()
  if (isUnvalidated(schema)) return json
  return validateResponse(schema, json, path)
}

/** Shared authenticated transport for typed JSON and original-file responses. */
export async function requestResponse(path: string, options: RequestInit = {}): Promise<Response> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...options,
    credentials: 'include',
    headers: {
      'Content-Type': 'application/json',
      ...options.headers,
      ...expectedUserHeaders(),
    },
  })

  if (!res.ok) {
    if (res.status === 401) throw signedOutBy(await res.json().catch(() => null))

    const body: ApiError & { code?: unknown } = await res.json().catch(() => ({
      error: `HTTP ${res.status}`,
    }))
    throw new HttpError(body.error, res.status, typeof body.code === 'string' && /^[a-z_]{1,64}$/.test(body.code) ? body.code : undefined, body)
  }

  return res
}

/** Pages now shown that offer sign-in themselves after a 401 and must not be navigated away from. */
let pagesKeptOpen = 0

/**
 * Keeps the current page open after a 401 until the returned release is called: the page shows its own
 * signed-out state and Sign in. Call the release when the page goes away; calling it again does nothing.
 */
export function keepPageOpenWhenSignedOut(): () => void {
  pagesKeptOpen++
  let released = false
  return () => { if (!released) { released = true; pagesKeptOpen-- } }
}

/** The users that pages now shown expect their requests to run as, oldest first. */
const expectedUsers: { id: string }[] = []

/**
 * Until the returned release is called, every request names `userId` in `X-Sakka-Expected-User`. The server refuses
 * a request whose session belongs to anyone else with a 401, so a page holding work for one user is signed out
 * instead of sending it as another. When two pages register, the latest one is named. Calling the release again
 * does nothing.
 */
export function expectSignedInUser(userId: string): () => void {
  const entry = { id: userId }
  expectedUsers.push(entry)
  return () => {
    const at = expectedUsers.indexOf(entry)
    if (at >= 0) expectedUsers.splice(at, 1)
  }
}

/** The `X-Sakka-Expected-User` header while a page registers a user (`expectSignedInUser`), else nothing. */
export function expectedUserHeaders(): Record<string, string> {
  const latest = expectedUsers.at(-1)
  return latest ? { 'X-Sakka-Expected-User': latest.id } : {}
}

/**
 * Ends the stale session after a 401: clears the stored token, opens sign-in and returns the error to throw.
 * While a page keeps itself open (`keepPageOpenWhenSignedOut`), sign-in is left to that page.
 */
export function signedOut(error: SignedOutError = new SignedOutError()): SignedOutError {
  removeToken() // clean up stale localStorage entries
  if (pagesKeptOpen === 0) import('../router').then(m => m.router.push('/login')).catch(() => {})
  return error
}

/** `signedOut` for a 401 answer whose JSON body is `body`: `UserChangedError` when the server says `user_changed`. */
export function signedOutBy(body: unknown): SignedOutError {
  const changed = typeof body === 'object' && body !== null && 'code' in body && body.code === 'user_changed'
  return signedOut(changed ? new UserChangedError() : new SignedOutError())
}
