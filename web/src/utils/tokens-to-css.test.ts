import { describe, it, expect } from 'vitest'
import { tokensToCss, fullOverrideSet } from './tokens-to-css'

describe('tokensToCss', () => {
  it('emits a [data-theme="dark"] block from darkValues; mode-independent tokens stay light-only', () => {
    const css = tokensToCss(
      { 'color.accent': '#ffffff', 'type.font-body': 'Inter' },
      { 'color.accent': '--accent', 'type.font-body': '--font-family' },
      { 'color.accent': '#000000' }, // only accent carries a dark value
    )
    expect(css).toContain(':root {')
    expect(css).toContain('--accent: #ffffff;')
    expect(css).toContain('--font-family: Inter;')
    expect(css).toContain('[data-theme="dark"] {')
    expect(css).toContain('--accent: #000000;')
    // The font has no dark value -> it must not appear in the dark block.
    const darkBlock = css.slice(css.indexOf('[data-theme'))
    expect(darkBlock).not.toContain('--font-family')
  })

  it('omits the dark block when no darkValues are supplied', () => {
    const css = tokensToCss({ 'color.accent': '#fff' }, { 'color.accent': '--accent' })
    expect(css).not.toContain('data-theme')
  })
})

describe('fullOverrideSet — sequential saves never drop earlier overrides', () => {
  const paths = { accent: 'color.accent', radius: 'dimension.radius' }
  const resolved = { 'color.accent': 'blue', 'dimension.radius': '8px' }

  it('keeps a prior override when a different var is edited and saved next', () => {
    // Save 1: edit accent only.
    const set1 = fullOverrideSet(
      [{ name: 'accent', value: 'red' }, { name: 'radius', value: '8px' }],
      paths, {}, resolved,
    )
    expect(set1).toEqual({ 'color.accent': 'red' })

    // Save 2: edit radius. accent is already in `loaded`, so it must survive —
    // the old session-diff save dropped it here (the bug this fixes).
    const set2 = fullOverrideSet(
      [{ name: 'accent', value: 'red' }, { name: 'radius', value: '0px' }],
      paths, set1, resolved,
    )
    expect(set2).toEqual({ 'color.accent': 'red', 'dimension.radius': '0px' })
  })

  it('emits nothing when nothing is changed or previously overridden', () => {
    const set = fullOverrideSet(
      [{ name: 'accent', value: 'blue' }, { name: 'radius', value: '8px' }],
      paths, {}, resolved,
    )
    expect(set).toEqual({})
  })
})
