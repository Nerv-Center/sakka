import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import DecorationPanel from './DecorationPanel.vue'
import type { DecorationLayer, WallpaperLayer, FloatingLayer } from '@/types/decoration'
import { createWallpaperLayer, createFloatingLayer, createGrainLayer } from '@/types/decoration'

/** Replicates the switchPlacement logic from DecorationPanel */
function switchPlacement(
  layers: DecorationLayer[],
  id: string,
  placement: 'wallpaper' | 'floating',
): DecorationLayer[] {
  return layers.map(layer => {
    if (layer.id !== id || layer.placement === placement) return layer

    if (placement === 'wallpaper') {
      const newLayer = createWallpaperLayer(layer.id, layer.url, layer.filename)
      newLayer.opacity = layer.opacity
      newLayer.blend = layer.blend
      newLayer.visibility = layer.visibility
      newLayer.visible = layer.visible
      return newLayer
    } else {
      const newLayer = createFloatingLayer(layer.id, layer.url, layer.filename)
      newLayer.opacity = layer.opacity
      newLayer.blend = layer.blend
      newLayer.visibility = layer.visibility
      newLayer.visible = layer.visible
      return newLayer
    }
  })
}

/** Replicates drag-to-reorder logic */
function reorderLayers(
  layers: DecorationLayer[],
  fromIdx: number,
  toIdx: number,
): DecorationLayer[] {
  const result = [...layers]
  const [moved] = result.splice(fromIdx, 1) as [DecorationLayer]
  result.splice(toIdx, 0, moved)
  return result
}

describe('DecorationPanel layer management', () => {
  it('adds a new wallpaper layer', () => {
    const layers: DecorationLayer[] = []
    const newLayer = createWallpaperLayer('l1', '/media/bg.jpg', 'bg.jpg')
    const updated = [...layers, newLayer]
    expect(updated).toHaveLength(1)
    expect(updated[0]!.placement).toBe('wallpaper')
  })

  it('removes a layer by id', () => {
    const layers: DecorationLayer[] = [
      createWallpaperLayer('l1', '/a.jpg', 'a.jpg'),
      createFloatingLayer('l2', '/b.png', 'b.png'),
    ]
    const updated = layers.filter(l => l.id !== 'l1')
    expect(updated).toHaveLength(1)
    expect(updated[0]!.id).toBe('l2')
  })

  it('toggles layer visibility', () => {
    const layer = createWallpaperLayer('l1', '/a.jpg', 'a.jpg')
    expect(layer.visible).toBe(true)
    const toggled = { ...layer, visible: !layer.visible }
    expect(toggled.visible).toBe(false)
  })
})

describe('DecorationPanel placement switching', () => {
  it('switches wallpaper to floating, preserving shared fields', () => {
    const layers: DecorationLayer[] = [
      { ...createWallpaperLayer('l1', '/a.jpg', 'a.jpg'), opacity: 75, blend: 'multiply', visibility: 'dark' },
    ]
    const updated = switchPlacement(layers, 'l1', 'floating')
    const layer = updated[0] as FloatingLayer

    expect(layer.placement).toBe('floating')
    expect(layer.opacity).toBe(75)
    expect(layer.blend).toBe('multiply')
    expect(layer.visibility).toBe('dark')
    expect(layer.x).toBe(5) // floating defaults
    expect(layer.y).toBe(50)
    expect(layer.width).toBe(300)
  })

  it('switches floating to wallpaper, preserving shared fields', () => {
    const layers: DecorationLayer[] = [
      { ...createFloatingLayer('l1', '/a.jpg', 'a.jpg'), opacity: 50, visibility: 'light' },
    ]
    const updated = switchPlacement(layers, 'l1', 'wallpaper')
    const layer = updated[0] as WallpaperLayer

    expect(layer.placement).toBe('wallpaper')
    expect(layer.opacity).toBe(50)
    expect(layer.visibility).toBe('light')
    expect(layer.size).toBe('cover') // wallpaper defaults
    expect(layer.position).toBe('center center')
  })

  it('does nothing when switching to same placement', () => {
    const original = createWallpaperLayer('l1', '/a.jpg', 'a.jpg')
    const layers = [original]
    const updated = switchPlacement(layers, 'l1', 'wallpaper')
    expect(updated[0]).toBe(original) // same reference
  })

  it('only affects the target layer', () => {
    const layers: DecorationLayer[] = [
      createWallpaperLayer('l1', '/a.jpg', 'a.jpg'),
      createWallpaperLayer('l2', '/b.jpg', 'b.jpg'),
    ]
    const updated = switchPlacement(layers, 'l1', 'floating')
    expect(updated[0]!.placement).toBe('floating')
    expect(updated[1]!.placement).toBe('wallpaper')
  })
})

describe('DecorationPanel drag-to-reorder', () => {
  const layers: DecorationLayer[] = [
    createWallpaperLayer('l1', '/a.jpg', 'a.jpg'),
    createFloatingLayer('l2', '/b.png', 'b.png'),
    createWallpaperLayer('l3', '/c.jpg', 'c.jpg'),
  ]

  it('moves a layer from front to back', () => {
    const result = reorderLayers(layers, 0, 2)
    expect(result.map(l => l.id)).toEqual(['l2', 'l3', 'l1'])
  })

  it('moves a layer from back to front', () => {
    const result = reorderLayers(layers, 2, 0)
    expect(result.map(l => l.id)).toEqual(['l3', 'l1', 'l2'])
  })

  it('does nothing when source equals target', () => {
    const result = reorderLayers(layers, 1, 1)
    expect(result.map(l => l.id)).toEqual(['l1', 'l2', 'l3'])
  })
})

describe('DecorationPanel layer updates', () => {
  it('updates a single property on a layer', () => {
    const layers: DecorationLayer[] = [
      createWallpaperLayer('l1', '/a.jpg', 'a.jpg'),
    ]
    const updated = layers.map(l =>
      l.id === 'l1' ? { ...l, opacity: 50 } : l,
    ) as DecorationLayer[]
    expect(updated[0]!.opacity).toBe(50)
    expect(updated[0]!.placement).toBe('wallpaper')
  })

  it('updates floating-specific properties', () => {
    const layers: DecorationLayer[] = [
      createFloatingLayer('l1', '/a.png', 'a.png'),
    ]
    const updated = layers.map(l =>
      l.id === 'l1' ? { ...l, x: 25, y: 80, rotate: -15 } : l,
    ) as DecorationLayer[]
    const layer = updated[0] as FloatingLayer
    expect(layer.x).toBe(25)
    expect(layer.y).toBe(80)
    expect(layer.rotate).toBe(-15)
  })

  it('updates wallpaper-specific properties', () => {
    const layers: DecorationLayer[] = [
      createWallpaperLayer('l1', '/a.jpg', 'a.jpg'),
    ]
    const updated = layers.map(l =>
      l.id === 'l1' ? { ...l, size: 'contain', repeat: 'repeat' as const } : l,
    ) as DecorationLayer[]
    const layer = updated[0] as WallpaperLayer
    expect(layer.size).toBe('contain')
    expect(layer.repeat).toBe('repeat')
  })
})

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

// The placement chips are Badges, which carry their dark and high contrast colours.
describe('DecorationPanel placement chips', () => {
  it.each([['wallpaper', 'blue'], ['floating', 'rose'], ['grain', 'gray']])('draws %s as the %s Badge', (placement, variant) => {
    const layers = [
      createWallpaperLayer('w', '/media/wall.png', 'wall.png'),
      createFloatingLayer('f', '/media/float.png', 'float.png'),
      createGrainLayer('g'),
    ]
    const w = mount(DecorationPanel, {
      props: { layers },
      global: { plugins: [i18n], stubs: { MediaPickerModal: true, RangeSlider: true } },
    })
    const chip = w.findAll('[class*="badge--"]').find(el => el.text() === placement)
    expect(chip, placement).toBeDefined()
    expect(chip!.classes()).toContain(`badge--${variant}`)
  })
})
