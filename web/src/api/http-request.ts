import { HttpError, SignedOutError, UserChangedError } from './http-error'
import type { ApiError } from './types'
import { removeToken } from '@/utils/auth'
import { typedTextSaved } from '@/utils/unsaved-work'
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

export function isLoad(method = 'GET'): boolean {
  return method === 'GET' || method === 'HEAD'
}

/** POST requests that a page sends by itself and that save nothing: a preview, and the language server's ticket. */
export function sentByPage(method: string | undefined, path: string): boolean {
  return method === 'POST' && /(?:preview(?:\/html)?|\/lsp-ticket)$/.test(path)
}

/**
 * Every request of the app goes through here, so each one names the user it was made for (`expectedUserHeaders`).
 * Throws `UserChangedError` when the server says another user is signed in; every other answer, an error included,
 * goes to the caller. Only `useAuth` sends requests without it, to ask who is signed in now.
 */
export async function apiFetch(path: string, options: RequestInit = {}): Promise<Response> {
  const sentAt = performance.now()
  const res = await fetch(`${API_BASE}${path}`, {
    ...options,
    credentials: 'include',
    headers: { ...options.headers, ...expectedUserHeaders() },
  })
  if (res.status === 401) {
    const body: unknown = await res.clone().json().catch(() => null)
    if (saysUserChanged(body)) throw signedOutBy(body, options.method, path)
  }
  if (res.ok && !isLoad(options.method) && !sentByPage(options.method, path)) typedTextSaved(sentAt, options.body)
  return res
}

/** Shared authenticated transport for typed JSON and original-file responses. */
export async function requestResponse(path: string, options: RequestInit = {}): Promise<Response> {
  const res = await apiFetch(path, { ...options, headers: { 'Content-Type': 'application/json', ...options.headers } })

  if (!res.ok) {
    if (res.status === 401) throw signedOut()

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

/** The user this tab was opened for; null while nobody is signed in. */
let appUser: string | null = null

/** The user that requests name while no page registers its own. */
export function namedAppUser(): string | null {
  return appUser
}

/** Names `userId` in every request while no page registers its own user (`expectSignedInUser`). `null` names nobody. */
export function nameAppUser(userId: string | null): void {
  appUser = userId
}

/** The `X-Sakka-Expected-User` header: the user a page registers (`expectSignedInUser`), else the app's. */
export function expectedUserHeaders(): Record<string, string> {
  const userId = expectedUsers.at(-1)?.id ?? appUser
  return userId === null ? {} : { 'X-Sakka-Expected-User': userId }
}

/** What the app does when a request is refused because another user is signed in. */
let userChanged: ((method: string, path: string) => void) | null = null

/**
 * Calls `handler` with the method and path of each request refused because another user is signed in, instead of
 * opening the sign-in page. A page that registers its own user (`expectSignedInUser`) handles its refusals itself.
 */
export function onUserChanged(handler: (method: string, path: string) => void): () => void {
  userChanged = handler
  return () => { if (userChanged === handler) userChanged = null }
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

function saysUserChanged(body: unknown): boolean {
  return typeof body === 'object' && body !== null && 'code' in body && body.code === 'user_changed'
}

/**
 * The error for a 401 answer to a `method` request for `path`, whose JSON body is `body`: `UserChangedError` when the
 * server says `user_changed`, which the app's handler (`onUserChanged`) then shows; else `signedOut`.
 */
export function signedOutBy(body: unknown, method = 'GET', path = ''): SignedOutError {
  if (!saysUserChanged(body)) return signedOut()
  if (!userChanged || expectedUsers.length > 0) return signedOut(new UserChangedError())
  removeToken()
  userChanged(method, path)
  // The page can show this after its user is back, so it says what happened, not who is signed in.
  return new UserChangedError(`${isLoad(method) || sentByPage(method, path) ? 'Not loaded' : 'Not saved'}. Another user was signed in.`)
}
