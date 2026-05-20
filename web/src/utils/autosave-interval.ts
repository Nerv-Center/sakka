/**
 * Resolves the autosave interval (ms) from a user override or the per-kind default.
 *
 * @param userOverride - raw localStorage string, or null if not set
 * @param isNotesMode  - true when the current space is a notes space
 * @returns interval in milliseconds
 */
export function resolveAutosaveInterval(
  userOverride: string | null,
  isNotesMode: boolean,
): number {
  if (userOverride !== null) return parseInt(userOverride, 10)
  return isNotesMode ? 500 : 2000
}
