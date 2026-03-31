const TOKEN_KEY = 'sakka_token'

/**
 * Returns null — the session token is now an HttpOnly cookie that JS cannot
 * read. Kept as a no-op for backward compatibility during migration.
 */
export function getToken(): string | null {
  return null
}

/**
 * No-op — the server sets the session cookie via Set-Cookie header.
 * Kept for backward compatibility during migration.
 */
export function setToken(_token: string): void {
  // Cookie is set by the server; nothing to do client-side.
}

/**
 * Cleans up any stale localStorage entry from the pre-cookie era, then no-ops.
 * Kept for backward compatibility during migration.
 */
export function removeToken(): void {
  try {
    localStorage.removeItem(TOKEN_KEY)
  } catch {
    // Storage access may fail in some contexts (e.g. sandboxed iframes).
  }
}
