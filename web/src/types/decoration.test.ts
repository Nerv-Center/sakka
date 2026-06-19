import { describe, it, expect } from 'vitest'
import {
  createWallpaperLayer,
  createFloatingLayer,
  createGrainLayer,
  domDecoLayers,
  BG_POSITIONS,
  BLEND_MODES,
} from './decoration'
import type { WallpaperLayer, FloatingLayer, DecorationLayer } from './decoration'

describe('createWallpaperLayer', () => {
  it('creates a wallpaper layer with defaults', () => {
    const layer = createWallpaperLayer('id-1', '/media/img.jpg', 'img.jpg')
    expect(layer.id).toBe('id-1')
    expect(layer.url).toBe('/media/img.jpg')
    expect(layer.filename).toBe('img.jpg')
    expect(layer.placement).toBe('wallpaper')
    expect(layer.opacity).toBe(100)
    expect(layer.blend).toBe('normal')
    expect(layer.visibility).toBe('both')
    expect(layer.visible).toBe(true)
    expect(layer.size).toBe('cover')
    expect(layer.position).toBe('center center')
    expect(layer.repeat).toBe('no-repeat')
    expect(layer.attachment).toBe('scroll')
  })
})

describe('createFloatingLayer', () => {
  it('creates a floating layer with defaults', () => {
    const layer = createFloatingLayer('id-2', '/media/char.png', 'char.png')
    expect(layer.id).toBe('id-2')
    expect(layer.placement).toBe('floating')
    expect(layer.x).toBe(5)
    expect(layer.y).toBe(50)
    expect(layer.width).toBe(300)
    expect(layer.scale).toBe(1)
    expect(layer.rotate).toBe(0)
    expect(layer.opacity).toBe(100)
    expect(layer.visible).toBe(true)
  })
})

describe('BG_POSITIONS', () => {
  it('has exactly 9 positions', () => {
    expect(BG_POSITIONS).toHaveLength(9)
  })

  it('contains all 9-point grid values', () => {
    expect(BG_POSITIONS).toContain('top left')
    expect(BG_POSITIONS).toContain('center center')
    expect(BG_POSITIONS).toContain('bottom right')
  })
})

describe('BLEND_MODES', () => {
  it('has normal as first option', () => {
    expect(BLEND_MODES[0]!.value).toBe('normal')
  })

  it('includes common blend modes', () => {
    const values = BLEND_MODES.map(b => b.value)
    expect(values).toContain('multiply')
    expect(values).toContain('screen')
    expect(values).toContain('overlay')
  })
})

describe('type discrimination', () => {
  it('can discriminate wallpaper from floating via placement field', () => {
    const wall = createWallpaperLayer('w', '/a.jpg', 'a.jpg')
    const float = createFloatingLayer('f', '/b.png', 'b.png')

    // Type guard
    function isWallpaper(l: DecorationLayer): l is WallpaperLayer {
      return l.placement === 'wallpaper'
    }
    function isFloating(l: DecorationLayer): l is FloatingLayer {
      return l.placement === 'floating'
    }

    expect(isWallpaper(wall)).toBe(true)
    expect(isFloating(wall)).toBe(false)
    expect(isFloating(float)).toBe(true)
    expect(isWallpaper(float)).toBe(false)
  })
})

describe('domDecoLayers', () => {
  it('excludes grain layers (they render via a separate canvas, no deco div)', () => {
    const grain = createGrainLayer('g')
    const wall = createWallpaperLayer('w', '/a.jpg', 'a.jpg')
    const result = domDecoLayers([grain, wall])
    expect(result).toHaveLength(1)
    expect(result[0]!.id).toBe('w')
  })

  it('excludes non-visible layers', () => {
    const wall = createWallpaperLayer('w', '/a.jpg', 'a.jpg')
    const hidden = { ...createFloatingLayer('f', '/b.png', 'b.png'), visible: false }
    expect(domDecoLayers([wall, hidden])).toHaveLength(1)
    expect(domDecoLayers([wall, hidden])[0]!.id).toBe('w')
  })

  it('keeps wallpaper + floating in array order', () => {
    const layers: DecorationLayer[] = [
      createFloatingLayer('f', '/b.png', 'b.png'),
      createWallpaperLayer('w', '/a.jpg', 'a.jpg'),
    ]
    const result = domDecoLayers(layers)
    expect(result.map(l => l.id)).toEqual(['f', 'w'])
  })

  it('excludes a non-visible grain layer (placement AND visibility both filter)', () => {
    const hiddenGrain = { ...createGrainLayer('g'), visible: false }
    const wall = createWallpaperLayer('w', '/a.jpg', 'a.jpg')
    expect(domDecoLayers([hiddenGrain, wall]).map(l => l.id)).toEqual(['w'])
  })

  it('yields an empty list when every layer is grain (no deco div is built)', () => {
    expect(domDecoLayers([createGrainLayer('g1'), createGrainLayer('g2')])).toEqual([])
  })

  it('regression: a visible grain layer before a wallpaper does not shift the pairing', () => {
    // The build (HTML) and inject (style fast-path) both iterate this list, so
    // grain must drop out of BOTH or the wallpaper element below it gets the
    // grain layer's styles. domDecoLayers([grain, wallpaper]) must yield just
    // the wallpaper at index 0 — matching the single DOM element produced.
    const grain = createGrainLayer('g')
    const wall = createWallpaperLayer('w', '/a.jpg', 'a.jpg')
    const result = domDecoLayers([grain, wall])
    expect(result).toEqual([wall])
    expect(result[0]!.placement).toBe('wallpaper')
  })
})

describe('layer serialization round-trip', () => {
  it('survives JSON.stringify/parse', () => {
    const original = createWallpaperLayer('rt-1', '/media/test.jpg', 'test.jpg')
    const json = JSON.stringify(original)
    const parsed = JSON.parse(json) as WallpaperLayer

    expect(parsed.id).toBe(original.id)
    expect(parsed.placement).toBe('wallpaper')
    expect(parsed.size).toBe('cover')
    expect(parsed.position).toBe('center center')
    expect(parsed.opacity).toBe(100)
  })

  it('round-trips an array of mixed layers', () => {
    const layers: DecorationLayer[] = [
      createWallpaperLayer('l1', '/a.jpg', 'a.jpg'),
      createFloatingLayer('l2', '/b.png', 'b.png'),
    ]
    const parsed = JSON.parse(JSON.stringify(layers)) as DecorationLayer[]
    expect(parsed).toHaveLength(2)
    expect(parsed[0]!.placement).toBe('wallpaper')
    expect(parsed[1]!.placement).toBe('floating')
  })
})
