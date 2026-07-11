import { describe, it, expect } from 'vitest'
import { isBgOverridden } from './FileThemeEditor.vue'
import { DEFAULT_BACKDROP, type BackdropConfig } from '@/composables/useThemePageScope'

// isBgOverridden backs the Background panel's override/inherit banner (and
// what the Clear button resets) for a non-default scope. A scope must read
// as "overridden" whenever EITHER half of the stored blob differs from
// site-wide — the effect, the backdrop, or both — since a backdrop-only
// override never touches bgEffect at all.
describe('isBgOverridden', () => {
  it('is false when the effect is the default and there is no backdrop', () => {
    expect(isBgOverridden('none', null)).toBe(false)
  })

  it('is true for an effect-only override, even with no backdrop', () => {
    expect(isBgOverridden('starfield', null)).toBe(true)
  })

  it('is true for a backdrop-only override (effect none, usable backdrop)', () => {
    const backdrop: BackdropConfig = { ...DEFAULT_BACKDROP, image: '/media/hero.jpg' }
    expect(isBgOverridden('none', backdrop)).toBe(true)
  })

  it('is true for a hidden-but-populated backdrop (a persisted override row, must stay clearable)', () => {
    // A hidden backdrop that still carries media is stored and whole-object-
    // shadows the inherited background, so the banner must show the override +
    // Clear rather than a misleading "inheriting from site-wide".
    const hidden: BackdropConfig = { ...DEFAULT_BACKDROP, image: '/media/hero.jpg', visible: false }
    expect(isBgOverridden('none', hidden)).toBe(true)
  })

  it('is false when a backdrop is stored but carries no media (no image or video)', () => {
    const empty: BackdropConfig = { ...DEFAULT_BACKDROP }
    expect(isBgOverridden('none', empty)).toBe(false)
  })

  it('is true when both the effect and the backdrop are overridden', () => {
    const backdrop: BackdropConfig = { ...DEFAULT_BACKDROP, video: '/media/hero.mp4' }
    expect(isBgOverridden('starfield', backdrop)).toBe(true)
  })
})
