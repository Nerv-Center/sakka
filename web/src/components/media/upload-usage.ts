// Which upload limit a usage response is shown against.
import type { UploadUsage } from '@/api/types'
import type { UploadUsageFigure } from '@/editor/visual/editor-host'

/** The smallest allowance the server accepts, 1 MiB. */
export const MIN_ALLOWANCE_BYTES = 1048576

/** The account's allowance first, else the site cap when the site total is known; null when neither applies. */
export function usageFigure(usage: UploadUsage): UploadUsageFigure | null {
  if (usage.allowance_bytes) return { scope: 'account', used: usage.used_bytes, limit: usage.allowance_bytes }
  if (usage.site_cap_bytes && usage.site_used_bytes != null) return { scope: 'site', used: usage.site_used_bytes, limit: usage.site_cap_bytes }
  return null
}
