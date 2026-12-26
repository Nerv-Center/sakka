import { describe, it, expect } from 'vitest'
import fc from 'fast-check'
import { mediaAddress, mediaFilename, storedMediaName } from './mediaPath'

describe('mediaFilename', () => {
  // ── Regression test for b328f41 ──────────────────────────────────
  // The media panel emits /media/path URLs, but #media() prepends
  // __MEDIA_BASE__/ internally. Without stripping, you get
  // /media//media/photo.jpg (double path).

  it('strips /media/ prefix from panel URLs', () => {
    expect(mediaFilename('/media/photo.jpg')).toBe('photo.jpg')
  })

  it('strips /media/ prefix from scoped paths', () => {
    expect(mediaFilename('/media/karryn-s-prison/kp-header.jpg'))
      .toBe('karryn-s-prison/kp-header.jpg')
  })

  it('leaves bare filenames unchanged', () => {
    expect(mediaFilename('photo.jpg')).toBe('photo.jpg')
  })

  it('leaves external URLs unchanged', () => {
    expect(mediaFilename('https://example.com/photo.jpg'))
      .toBe('https://example.com/photo.jpg')
  })

  it('only strips leading /media/, not embedded', () => {
    expect(mediaFilename('other/media/photo.jpg'))
      .toBe('other/media/photo.jpg')
  })

  // ── Property tests (fast-check) ──────────────────────────────────

  it('prop: output never contains leading /media/', () => {
    fc.assert(fc.property(fc.string(), (s) => {
      const result = mediaFilename(`/media/${s}`)
      expect(result).not.toMatch(/^\/media\//)
    }))
  })

  it('prop: bare filenames pass through unchanged', () => {
    fc.assert(fc.property(
      fc.stringMatching(/^[a-zA-Z0-9._-]+$/),
      (name) => {
        expect(mediaFilename(name)).toBe(name)
      },
    ))
  })

  it('prop: stripping is idempotent', () => {
    fc.assert(fc.property(fc.string(), (s) => {
      const once = mediaFilename(s)
      const twice = mediaFilename(once)
      expect(once).toBe(twice)
    }))
  })
})

describe('stored media values', () => {
  it('round-trips a file name', () => {
    expect(mediaAddress('vault/a.png')).toBe('/media/vault/a.png')
    expect(storedMediaName(mediaAddress('vault/a.png'))).toBe('vault/a.png')
  })

  it.each([['a.png', 'a.png'], ['media/a.png', 'a.png'], ['/logo.svg', null], ['https://cdn.example/a.png', null], ['', null]])(
    'names the file of %s', (value, name) => { expect(storedMediaName(value)).toBe(name) })
})
