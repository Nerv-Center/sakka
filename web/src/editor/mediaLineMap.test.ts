import { describe, it, expect } from 'vitest'
import { buildMediaLineMap, injectMediaLineAttrs } from './mediaLineMap'

describe('buildMediaLineMap', () => {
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

  it('returns empty map for no media calls', () => {
    const map = buildMediaLineMap('= Just a heading\n\nSome text.')
    expect(map.size).toBe(0)
  })
})

describe('injectMediaLineAttrs', () => {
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

  it('handles empty map', () => {
    const html = '<img src="/media/hero.jpg">'
    const result = injectMediaLineAttrs(html, new Map())
    expect(result).toBe(html)
  })
})
