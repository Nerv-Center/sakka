/**
 * Preserve the response status so callers can refresh stale permissions. `body` is the JSON of the answer, not
 * checked against any contract.
 */
export class HttpError extends Error {
  constructor(message: string, readonly status: number, readonly code?: string, readonly body?: unknown) {
    super(message)
    this.name = 'HttpError'
  }
}

/** The session ended (HTTP 401); the request was refused and sign-in has been opened. */
export class SignedOutError extends Error {
  readonly status = 401
  constructor(message = 'Your session has ended. Sign in again.') {
    super(message)
    this.name = 'SignedOutError'
  }
}

/**
 * Another user is signed in in this browser (HTTP 401 with code `user_changed`): the request named a different user
 * in `X-Sakka-Expected-User`. The session itself is still valid, for that other user.
 */
export class UserChangedError extends SignedOutError {
  readonly code = 'user_changed'
  constructor(message = 'A different user is signed in.') {
    super(message)
    this.name = 'UserChangedError'
  }
}

export function isForbidden(cause: unknown): boolean {
  return cause instanceof Error && 'status' in cause && cause.status === 403
}
