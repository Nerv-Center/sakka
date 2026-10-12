import { describe, expect, it } from 'vitest'
import { instanceFieldDestination, spaceFieldDestination } from './field-destination'

describe('legacy setting field links', () => {
  it.each([
    ['/admin/settings/general', '#site.title', '/admin/settings/identity#site.title'],
    ['/admin/settings/general', '#site.locale', '/admin/settings/identity#site.locale'],
    ['/admin/settings/content', '#site.default_theme', '/admin/settings/appearance#site.default_theme'],
    ['/admin/settings/content', '#site.default_license', '/admin/settings/content#site.default_license'],
    ['/admin/settings/branding', '#header.logo_size', '/admin/settings/branding#header.logo_url'],
  ])('keeps %s%s pointing to its owning field', (path, hash, expected) => {
    expect(instanceFieldDestination(path, hash)).toBe(expected)
  })
  it('ignores unrelated pages, missing fields and malformed hashes', () => {
    expect(instanceFieldDestination('/profile', '#site.title')).toBeUndefined()
    expect(instanceFieldDestination('/admin/settings/general', '#missing')).toBeUndefined()
    expect(instanceFieldDestination('/admin/settings/general', '#%')).toBeUndefined()
  })
})

it('keeps bookmarked space presentation fields pointing to Customize', () => {
  expect(spaceFieldDestination('/s/alpha/settings', '#cover')).toBe('/s/alpha/customize#cover')
  expect(spaceFieldDestination('/s/alpha/settings', '#layout')).toBe('/s/alpha/portal#sections')
  expect(spaceFieldDestination('/s/alpha/settings', '#visibility')).toBeUndefined()
})
