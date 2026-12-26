import { describe, it, expect } from 'vitest'
import { coverBasename } from './coverUrl'

describe('coverBasename', () => {
  it('returns empty string for empty/null/undefined', () => {
    expect(coverBasename(null)).toBe('')
    expect(coverBasename(undefined)).toBe('')
    expect(coverBasename('')).toBe('')
  })

  it('returns the last path segment for absolute paths', () => {
    expect(coverBasename('/media/example/photo.jpg')).toBe('photo.jpg')
    expect(coverBasename('/photo.jpg')).toBe('photo.jpg')
  })

  it('returns the last path segment for full URLs', () => {
    expect(coverBasename('https://cdn.example.com/path/to/foo.jpg')).toBe('foo.jpg')
  })

  it('returns the value itself for bare basenames', () => {
    expect(coverBasename('photo.jpg')).toBe('photo.jpg')
  })
})
