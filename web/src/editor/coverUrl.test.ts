import { describe, it, expect } from 'vitest'
import { reconstructCoverUrl, coverBasename } from './coverUrl'

describe('reconstructCoverUrl', () => {
  it('returns null for empty/null/undefined input', () => {
    expect(reconstructCoverUrl(null)).toBe(null)
    expect(reconstructCoverUrl(undefined)).toBe(null)
    expect(reconstructCoverUrl('')).toBe(null)
  })

  it('passes through absolute paths starting with /', () => {
    expect(reconstructCoverUrl('/media/example/photo.jpg')).toBe('/media/example/photo.jpg')
    expect(reconstructCoverUrl('/photo.jpg')).toBe('/photo.jpg')
  })

  it('passes through full https:// URLs', () => {
    expect(reconstructCoverUrl('https://cdn.example.com/foo.jpg')).toBe(
      'https://cdn.example.com/foo.jpg',
    )
  })

  it('passes through full http:// URLs', () => {
    expect(reconstructCoverUrl('http://localhost:4444/media/foo.jpg')).toBe(
      'http://localhost:4444/media/foo.jpg',
    )
  })

  it('prefixes /media/ for legacy basename-only values (back-compat with old posts)', () => {
    // This is the regression: old posts stored just the basename, which broke
    // for space-scoped media. Back-compat keeps them rendering when the file
    // happens to live at the media root.
    expect(reconstructCoverUrl('photo.jpg')).toBe('/media/photo.jpg')
    expect(reconstructCoverUrl('borrow-fig-1.png')).toBe('/media/borrow-fig-1.png')
  })
})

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
