import { describe, expect, it } from 'vitest'
import type { CategoryInfo } from '@/api/types'
import { destinationCategories } from './categories'

const list: CategoryInfo[] = [
  { slug: 'general', name: 'General', post_count: 1 },
  { slug: 'travel', name: 'Travel', post_count: 9, deleting: true },
  { slug: 'reviews', name: 'Reviews', post_count: 2, deleting: false },
]

describe('destinationCategories', () => {
  it('leaves out deleting categories but keeps the current one', () => {
    expect(destinationCategories(list).map(c => c.slug)).toEqual(['general', 'reviews'])
    expect(destinationCategories(list, 'travel').map(c => c.slug)).toEqual(['general', 'travel', 'reviews'])
    expect(destinationCategories(list, 'reviews').map(c => c.slug)).toEqual(['general', 'reviews'])
  })
})
