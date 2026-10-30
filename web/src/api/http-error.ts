/** Preserve the response status so callers can refresh stale permissions. */
export class HttpError extends Error {
  constructor(message: string, readonly status: number, readonly code?: string) {
    super(message)
    this.name = 'HttpError'
  }
}

export function isForbidden(cause: unknown): boolean {
  return cause instanceof Error && 'status' in cause && cause.status === 403
}
