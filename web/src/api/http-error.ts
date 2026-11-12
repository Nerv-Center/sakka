/** Preserve the response status so callers can refresh stale permissions. */
export class HttpError extends Error {
  constructor(message: string, readonly status: number, readonly code?: string) {
    super(message)
    this.name = 'HttpError'
  }
}

/** The session ended (HTTP 401); the request was refused and sign-in has been opened. */
export class SignedOutError extends Error {
  readonly status = 401
  constructor() {
    super('Your session has ended. Sign in again.')
    this.name = 'SignedOutError'
  }
}

export function isForbidden(cause: unknown): boolean {
  return cause instanceof Error && 'status' in cause && cause.status === 403
}
