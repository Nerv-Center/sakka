import type { ThemeManifest } from './client'
import { ThemeManifest as ThemeManifestSchema } from './generated'
import { request } from './http-request'

const e = encodeURIComponent

export function getThemeManifest(theme: string): Promise<ThemeManifest> {
  return request(`/themes/${e(theme)}/manifest`, {}, ThemeManifestSchema)
}
