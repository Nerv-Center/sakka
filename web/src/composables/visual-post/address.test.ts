import { expect, it } from 'vitest'
import { changedLocation, titleSlug } from './address'

it('changedLocation returns null when the title changed but the field was not edited', () => {
  expect(changedLocation({ category: 'blog', slug: 'old' }, { category: 'blog', slug: 'old' })).toBeNull()
})

it('changedLocation returns the trimmed typed address', () => {
  expect(changedLocation({ category: 'blog', slug: 'old' }, { category: 'blog', slug: '  new-trip ' })).toEqual({ category: 'blog', slug: 'new-trip' })
  expect(changedLocation({ category: 'blog', slug: 'old' }, { category: 'blog', slug: ' old ' })).toBeNull()
  expect(changedLocation({ category: 'blog', slug: 'old' }, { category: 'notes', slug: 'old' })).toEqual({ category: 'notes', slug: 'old' })
})

it('titleSlug turns accented letters into plain ones', () => {
  expect(titleSlug('Café crème')).toBe('cafe-creme')
  expect(titleSlug('  My big trip! ')).toBe('my-big-trip')
})
