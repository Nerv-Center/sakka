import type { useI18n } from 'vue-i18n'

type Translate = ReturnType<typeof useI18n>['t']

/**
 * The text of a failed save or delete. `key` names a message with two forms, "What failed: {reason} | What failed.";
 * the first is used when the server gave a reason, the second when it did not.
 */
export function failureText(t: Translate, key: string, cause: unknown, params: Record<string, unknown> = {}): string {
  const reason = (cause instanceof Error ? cause.message : typeof cause === 'string' ? cause : '').trim()
  return t(key, { ...params, reason }, reason ? 1 : 0)
}

/** Whether the server refused a name: a clash (409) or a name that cannot be used (400). Other refusals are not about the name. */
export function isNameRefusal(cause: unknown): boolean {
  const status = (cause as { status?: unknown } | null)?.status
  return status === 400 || status === 409
}
