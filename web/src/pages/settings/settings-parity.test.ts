import { describe, expect, it } from 'vitest'
import { SETTINGS_MANIFEST } from '@/api/generated/settings-manifest'
import { isRowKey } from '@/settings/manifest'
import { buildEditorIndex, buildInstanceIndex } from '@/settings/search-index'

// The same indexes drive navigation, and section-anchors.test.ts mounts their
// destinations. Count their actual ownership instead of scanning Vue literals:
// slots and keyed loops are valid renderers, and must not need fake counts.
describe('every instance and user row has one searchable owner', () => {
  const indexes = { instance: buildInstanceIndex(key => key), user: buildEditorIndex(key => key) }
  for (const entry of SETTINGS_MANIFEST.filter(isRowKey)) {
    if (entry.scope !== 'instance' && entry.scope !== 'user') continue
    it(entry.key, () => {
      const owners = indexes[entry.scope as 'instance' | 'user'].filter(result => result.covers.includes(entry.key))
      expect(owners.map(owner => owner.id)).toHaveLength(1)
    })
  }
})
