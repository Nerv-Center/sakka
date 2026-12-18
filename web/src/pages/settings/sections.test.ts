import { describe, expect, it } from 'vitest'
import { HOUSE_DOMAINS } from '@/kanri/shell-nav-map'
import { settingsSections } from './sections'

describe('settings sections', () => {
  it('label each page with the locale key of the sub-nav item that opens it', () => {
    const navKeys = new Map(HOUSE_DOMAINS.flatMap(d => d.groups.flatMap(g => g.views)).map(v => [v.path, v.labelKey]))
    expect(settingsSections.map(s => [s.id, s.labelKey]))
      .toEqual(settingsSections.map(s => [s.id, navKeys.get(`/admin/settings/${s.id}`)]))
  })

  it('puts Tag lists between Publishing and Branding', () => {
    const ids = settingsSections.map(s => s.id)
    expect(ids.indexOf('tag-lists')).toBe(ids.indexOf('content') + 1)
    expect(ids.indexOf('branding')).toBe(ids.indexOf('tag-lists') + 1)
  })
})
