import { describe, it, expect } from 'vitest'
import { buildMediaLineMap, injectMediaLineAttrs } from './mediaLineMap'

describe('buildMediaLineMap', () => {
  it('does not point repeated filenames at the last occurrence', () => {
    expect(buildMediaLineMap('#media("a.jpg")\n#media("a.jpg")').has('a.jpg')).toBe(false)
  })

  it('does not annotate multiple calls on one line or calls in comments', () => {
    const source = '/*\n#media("comment.jpg")\n*/\n#media("a.jpg") #media("b.jpg")\n#media("real.jpg")'
    expect([...buildMediaLineMap(source)]).toEqual([['real.jpg', 5]])
  })

  it('finds media calls with line numbers', () => {
    const source = `#import "sakka.typ": media
= Hello

#media("hero.jpg")

Some text

#media("banner.png", width: 60%)`

    const map = buildMediaLineMap(source)
    expect(map.get('hero.jpg')).toBe(4)
    expect(map.get('banner.png')).toBe(8)
  })

  it('handles scoped paths', () => {
    const source = `#media("blog/photo.jpg")`
    const map = buildMediaLineMap(source)
    expect(map.get('blog/photo.jpg')).toBe(1)
  })

  it('does not attach controls to another scoped image with the same basename', () => {
    const source = '<img src="/media/other/photo.jpg">'
    expect(injectMediaLineAttrs(source, new Map([['photo.jpg', 3]]))).toBe(source)
  })

  it('returns empty map for no media calls', () => {
    const map = buildMediaLineMap('= Just a heading\n\nSome text.')
    expect(map.size).toBe(0)
  })
})

describe('injectMediaLineAttrs', () => {
  it('does not annotate repeated rendered media, including unsupported source calls', () => {
    const map = buildMediaLineMap('#media("a.jpg", width: measure())\n#media("a.jpg")')
    const html = '<img src="/media/a.jpg"><img src="/media/a.jpg">'
    expect(injectMediaLineAttrs(html, map)).toBe(html)
  })

  it('does not confuse remote URLs with registered local media', () => {
    const html = '<img src="https://example.com/photo.jpg">'
    expect(injectMediaLineAttrs(html, new Map([['photo.jpg', 4]]))).toBe(html)
  })

  it('adds data-media-line to matching img tags', () => {
    const html = '<img src="/media/hero.jpg" alt="" style="width:100%">'
    const map = new Map([['hero.jpg', 4]])
    const result = injectMediaLineAttrs(html, map)
    expect(result).toContain('data-media-line="4"')
  })

  it('adds data-media-line to video tags', () => {
    const html = '<video src="/media/clip.mp4" controls></video>'
    const map = new Map([['clip.mp4', 7]])
    const result = injectMediaLineAttrs(html, map)
    expect(result).toContain('data-media-line="7"')
  })

  it('handles scoped paths', () => {
    const html = '<img src="/media/blog/photo.jpg" alt="">'
    const map = new Map([['blog/photo.jpg', 3]])
    const result = injectMediaLineAttrs(html, map)
    expect(result).toContain('data-media-line="3"')
  })

  it('leaves unmatched images alone', () => {
    const html = '<img src="/media/unknown.jpg" alt="">'
    const map = new Map([['hero.jpg', 1]])
    const result = injectMediaLineAttrs(html, map)
    expect(result).not.toContain('data-media-line')
    expect(result).toBe(html)
  })

  it('matches media in the storages of the site only', () => {
    const map = new Map([['blog/photo.jpg', 3]])
    const bases = ['https://cdn.example/files', '/media']
    const stored = '<img src="https://cdn.example/files/blog/photo.jpg" alt="">'
    expect(injectMediaLineAttrs(stored, map, bases)).toContain('data-media-line="3"')
    const other = '<img src="https://other.example/files/blog/photo.jpg" alt="">'
    expect(injectMediaLineAttrs(other, map, bases)).toBe(other)
  })

  it('handles empty map', () => {
    const html = '<img src="/media/hero.jpg">'
    const result = injectMediaLineAttrs(html, new Map())
    expect(result).toBe(html)
  })
})
