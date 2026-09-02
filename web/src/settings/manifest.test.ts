import { describe, it, expect } from 'vitest'
import { manifestEntry, controlFor, enumOptions } from './manifest'

describe('manifestEntry', () => {
  it('returns the entry for a known key', () => {
    expect(manifestEntry('site.title').type.kind).toBe('str')
  })
  it('throws for an unknown key', () => {
    expect(() => manifestEntry('nope.key')).toThrow("settings manifest has no key 'nope.key'")
  })
})

describe('controlFor', () => {
  it('bool -> toggle', () => expect(controlFor(manifestEntry('media.convert.webp'))).toBe('toggle'))
  it('enum with <= 3 values -> segmented', () => expect(controlFor(manifestEntry('site.admin_bar_style'))).toBe('segmented'))
  it('enum with > 3 values -> select', () => expect(controlFor(manifestEntry('crawler.policy'))).toBe('select'))
  it('uint -> stepper', () => expect(controlFor(manifestEntry('site.posts_per_page'))).toBe('stepper'))
  it('int -> stepper', () => expect(controlFor(manifestEntry('cover_remix_id'))).toBe('stepper'))
  it('str -> text', () => expect(controlFor(manifestEntry('site.title'))).toBe('text'))
  it('str + multiline -> textarea', () => expect(controlFor(manifestEntry('site.description'), { multiline: true })).toBe('textarea'))
  it('json throws', () => expect(() => controlFor(manifestEntry('security.mac_config'))).toThrow('is json'))
})

describe('enumOptions', () => {
  it('returns allowed values including the empty string', () => {
    expect(enumOptions(manifestEntry('site.default_visibility'))).toEqual(['public', 'unlisted', ''])
  })
})
