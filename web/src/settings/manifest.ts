import { SETTINGS_MANIFEST, type SettingsManifestEntry } from '@/api/generated/settings-manifest'

const byKey = new Map<string, SettingsManifestEntry>(SETTINGS_MANIFEST.map(e => [e.key, e]))

export function manifestEntry(key: string): SettingsManifestEntry {
  const entry = byKey.get(key)
  if (!entry) throw new Error(`settings manifest has no key '${key}'`)
  return entry
}

export type RowControl = 'toggle' | 'segmented' | 'select' | 'stepper' | 'text' | 'textarea'

/** Segmented control up to this many values; a select above it. */
export const SEGMENTED_MAX = 3

export function controlFor(entry: SettingsManifestEntry, opts: { multiline?: boolean } = {}): RowControl {
  switch (entry.type.kind) {
    case 'bool': return 'toggle'
    case 'enum': return (entry.type.allowed?.length ?? 0) <= SEGMENTED_MAX ? 'segmented' : 'select'
    case 'uint':
    case 'int':
    case 'float': return 'stepper'
    case 'str': return opts.multiline ? 'textarea' : 'text'
    case 'json': throw new Error(`'${entry.key}' is json: render a link to its editor, not a row`)
  }
}

export function enumOptions(entry: SettingsManifestEntry): string[] {
  return [...(entry.type.allowed ?? [])]
}

/** Renderable as a row: every kind except json, and never an internal key. */
export function isRowKey(entry: SettingsManifestEntry): boolean {
  return entry.type.kind !== 'json' && !entry.flags.includes('internal')
}
