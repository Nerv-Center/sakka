import { licenseName } from '@/data/licenses'
import type { SiteConfig, SpaceInfo } from '@/api/types'

export interface ResolvedLicense {
  /** Human-readable license name (e.g. "CC BY-SA 4.0"). Never empty — falls back to "All Rights Reserved". */
  name: string
  /** True when the post itself doesn't specify a license — the name comes from space or site default. */
  fromDefault: boolean
  /** The actual license slug being applied (post's, space's, site's, or null when nothing resolves). */
  slug: string | null
}

/**
 * Resolve a post's effective license by walking the chain:
 *   post.license  →  space.default_license  →  siteConfig.default_license
 * Falls back to "All Rights Reserved" when no link in the chain provides a value.
 */
export function resolveLicense(
  postLicense: string | null | undefined,
  space: SpaceInfo | undefined,
  siteConfig: SiteConfig | null | undefined,
): ResolvedLicense {
  if (postLicense) {
    return { name: licenseName(postLicense) ?? postLicense, fromDefault: false, slug: postLicense }
  }
  const fallback = space?.default_license ?? siteConfig?.default_license ?? null
  if (fallback) {
    return { name: licenseName(fallback) ?? fallback, fromDefault: true, slug: fallback }
  }
  return { name: 'All Rights Reserved', fromDefault: true, slug: null }
}
