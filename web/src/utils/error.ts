/** Extract a human-readable message from an unknown catch value. */
export function toErrorMessage(e: unknown, fallback = 'Something went wrong'): string {
  if (e instanceof Error) return e.message || fallback
  if (typeof e === 'string') return e
  return fallback
}
