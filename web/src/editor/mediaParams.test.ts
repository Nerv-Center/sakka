import { describe, it, expect } from 'vitest'
import { parseMediaCall, buildMediaCall, replaceMediaOnLine } from './mediaParams'

describe('parseMediaCall', () => {
  it('parses basic call', () => {
    const result = parseMediaCall('#media("hero.jpg")')
    expect(result).toEqual({ filename: 'hero.jpg' })
  })

  it('parses call with params', () => {
    const result = parseMediaCall('#media("hero.jpg", width: 60%, fit: "contain")')
    expect(result).toEqual({ filename: 'hero.jpg', width: '60%', fit: 'contain' })
  })

  it('parses all params', () => {
    const result = parseMediaCall('#media("photo.png", align: "center", width: 80%, height: 200pt, fit: "stretch", scaling: "pixelated", alt: "A photo")')
    expect(result?.filename).toBe('photo.png')
    expect(result?.align).toBe('center')
    expect(result?.width).toBe('80%')
    expect(result?.height).toBe('200pt')
    expect(result?.fit).toBe('stretch')
    expect(result?.scaling).toBe('pixelated')
    expect(result?.alt).toBe('A photo')
  })

  it('returns null for non-media lines', () => {
    expect(parseMediaCall('= Heading')).toBeNull()
    expect(parseMediaCall('some text')).toBeNull()
  })

  it('parses native Typst alignment (no quotes)', () => {
    const result = parseMediaCall('#media("photo.jpg", align: center, width: 50%)')
    expect(result?.align).toBe('center')
    expect(result?.width).toBe('50%')
  })

  it('handles indented lines', () => {
    const result = parseMediaCall('  #media("photo.jpg", width: 50%)')
    expect(result?.filename).toBe('photo.jpg')
    expect(result?.width).toBe('50%')
  })
})

describe('buildMediaCall', () => {
  it('builds basic call', () => {
    expect(buildMediaCall({ filename: 'hero.jpg' })).toBe('#media("hero.jpg")')
  })

  it('skips default values', () => {
    expect(buildMediaCall({ filename: 'hero.jpg', width: '100%', fit: 'cover', align: 'left' }))
      .toBe('#media("hero.jpg")')
  })

  it('includes non-default values', () => {
    expect(buildMediaCall({ filename: 'hero.jpg', width: '60%', fit: 'contain' }))
      .toBe('#media("hero.jpg", width: 60%, fit: "contain")')
  })

  it('includes alignment as native Typst value', () => {
    expect(buildMediaCall({ filename: 'hero.jpg', align: 'center', width: '50%' }))
      .toBe('#media("hero.jpg", align: center, width: 50%)')
  })

  it('includes height when not auto', () => {
    expect(buildMediaCall({ filename: 'hero.jpg', height: '200pt' }))
      .toBe('#media("hero.jpg", height: 200pt)')
  })

  it('includes scaling when pixelated', () => {
    expect(buildMediaCall({ filename: 'hero.jpg', scaling: 'pixelated' }))
      .toBe('#media("hero.jpg", scaling: "pixelated")')
  })
})

describe('replaceMediaOnLine', () => {
  it('preserves links, captions and text around the edited call', () => {
    const source = '#link("https://example.com")[#media("photo.jpg", caption: [A *caption*, with (details)], width: 50%)] after'
    const params = parseMediaCall(source)!
    expect(replaceMediaOnLine(source, { ...params, width: '60%' }))
      .toBe(source.replace('width: 50%', 'width: 60%'))
  })

  it('retains arguments the inspector does not edit', () => {
    const source = '#media("photo.jpg", caption: [#text(fill: red)[A caption]], custom: (one: 1, two: 2))'
    expect(replaceMediaOnLine(source, { filename: 'photo.jpg', width: '60%' }))
      .toBe(source.replace(/\)$/, ', width: 60%)'))
  })

  it('keeps CSS pixel dimensions quoted', () => {
    const source = '#media("photo.jpg", width: "300px", alt: "A (photo), detail")'
    expect(parseMediaCall(source)?.width).toBe('300px')
    expect(replaceMediaOnLine(source, { ...parseMediaCall(source)!, align: 'center' }))
      .toContain('width: "300px"')
    expect(buildMediaCall({ filename: 'photo.jpg', width: '300px' }))
      .toBe('#media("photo.jpg", width: "300px")')
  })

  it('round trips escaped literal strings without injecting Typst', () => {
    const params = { filename: 'a"b\\c.jpg', alt: 'A "quote"\nand \\slash' }
    expect(parseMediaCall(buildMediaCall(params))).toEqual(params)
  })

  it.each([
    '#media("a.jpg") #media("b.jpg")',
    '// #media("a.jpg")',
    '`#media("a.jpg")`',
    '\\#media("a.jpg")',
    '#let example = "#media(\\"a.jpg\\")"',
    '#media("a.jpg", width: measure())',
    '#media("a.jpg", width: 20%, width: 30%)',
    '#media("a.jpg", caption: [unclosed)',
  ])('does not edit ambiguous or unsupported source: %s', (source) => {
    expect(parseMediaCall(source)).toBeNull()
    expect(replaceMediaOnLine(source, { filename: 'a.jpg', width: '60%' })).toBe(source)
  })

  it('leaves a line alone if the selected image has moved', () => {
    const line = '#media("other.jpg")'
    expect(replaceMediaOnLine(line, { filename: 'selected.jpg', width: '80%' })).toBe(line)
  })

  it('replaces with no alignment', () => {
    const result = replaceMediaOnLine(
      '#media("hero.jpg")',
      { filename: 'hero.jpg', width: '60%' },
    )
    expect(result).toBe('#media("hero.jpg", width: 60%)')
  })

  it('replaces with center alignment', () => {
    const result = replaceMediaOnLine(
      '#media("hero.jpg")',
      { filename: 'hero.jpg', align: 'center', width: '50%', fit: 'contain' },
    )
    expect(result).toBe('#media("hero.jpg", align: center, width: 50%, fit: "contain")')
  })

  it('preserves indentation', () => {
    const result = replaceMediaOnLine(
      '  #media("hero.jpg")',
      { filename: 'hero.jpg', width: '80%' },
    )
    expect(result).toBe('  #media("hero.jpg", width: 80%)')
  })
})
