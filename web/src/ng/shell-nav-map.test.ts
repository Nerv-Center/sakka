import { describe, it, expect } from 'vitest'
import { resolveNav, HOUSE_DOMAINS } from './shell-nav-map'

describe('resolveNav (house level)', () => {
  it('maps an atom route to its domain + view + group', () => {
    expect(resolveNav('/admin/themes', undefined)).toEqual(
      { level: 'global', domain: 'admin', view: 'themes', group: 'appearance' })
  })
  it('maps a non-grouped Manage atom', () => {
    expect(resolveNav('/admin/posts', 'posts')).toMatchObject(
      { level: 'global', domain: 'manage', view: 'posts' })
  })
  it('treats any /admin/themes/* sub-route as the themes view', () => {
    expect(resolveNav('/admin/themes/vanilla-base/style', undefined)).toMatchObject(
      { domain: 'admin', view: 'themes', group: 'appearance' })
  })
  it('returns null for an unmapped path (caller falls back)', () => {
    expect(resolveNav('/profile', undefined)).toBeNull()
  })
  it('HOUSE_DOMAINS lists manage then admin, each with grouped views', () => {
    expect(HOUSE_DOMAINS.map(d => d.id)).toEqual(['manage', 'admin'])
    const admin = HOUSE_DOMAINS.find(d => d.id === 'admin')!
    expect(admin.groups.map(g => g.title)).toEqual(['Appearance', 'Access', 'Defense', 'Site'])
  })
})
