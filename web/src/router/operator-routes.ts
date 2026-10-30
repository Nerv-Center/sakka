/** Existing executable configuration and identity/storage controls. */
export function requiresOperator(path: string): boolean {
  return /^\/admin\/(?:themes|addons|portal|layout|snippets|pages|sidebars|components|library)(?:\/|$)/.test(path)
    || /^\/admin\/settings\/(?:security|media|git)(?:\/|$)/.test(path)
}
