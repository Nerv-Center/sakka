import { buildInstanceIndex } from './search-index'
import { SETTINGS_MANIFEST } from '@/api/generated/settings-manifest'

// Use the search inventory as the source of truth for relocated field links.
const entries = buildInstanceIndex(key => key)
export function instanceFieldDestination(path: string, hash: string): string | undefined {
  if (!path.startsWith('/admin/settings/') || !hash) return
  let id: string
  try { id = decodeURIComponent(hash.slice(1)) } catch { return }
  const entry = entries.find(entry => entry.id === id || entry.covers.includes(id))
  if (!entry) return
  return entry.route ?? `/admin/settings/${entry.sectionId}#${entry.id}`
}


const spacePresentationFields = new Set<string>(SETTINGS_MANIFEST
  .filter(entry => entry.scope === 'space' && entry.flags.includes('presentation'))
  .map(entry => entry.key))
export function spaceFieldDestination(path: string, hash: string): string | undefined {
  const match = path.match(/^\/s\/([^/]+)\/settings$/)
  if (!match || !hash) return
  let id: string
  try { id = decodeURIComponent(hash.slice(1)) } catch { return }
  if (id === 'layout' || id === 'sections') return `/s/${match[1]}/portal#sections`
  if (spacePresentationFields.has(id)) return `/s/${match[1]}/customize#${id}`
}
