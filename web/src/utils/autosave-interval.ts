/**
 * Resolves the autosave interval (ms) from a user override or the per-kind default.
 *
 * @param userOverride - raw localStorage string, or null if not set
 * @param isLiveMode   - true when the current space edits are "always-live"
 *                       (notes or wiki — no draft/publish boundary). Blog mode
 *                       has a publish step so the interval is more relaxed.
 * @returns interval in milliseconds
 */
export function resolveAutosaveInterval(
  userOverride: string | null,
  isLiveMode: boolean,
): number {
  if (userOverride !== null) return parseInt(userOverride, 10)
  return isLiveMode ? 500 : 2000
}
