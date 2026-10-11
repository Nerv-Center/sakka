import { describe, expect, it } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import { ThemeInfo } from './theme_info.tb'

const color = { r: 10, g: 20, b: 30, a: 1 }
const palette = { paper: color, ink: color, accent: color, muted: color, rule: color, panel: color }
const theme = { slug: 'example', templates: [], palette }

describe('generated numeric theme palette contract', () => {
  it('accepts numeric palettes and unavailable metadata', () => {
    expect(Value.Check(ThemeInfo, theme)).toBe(true)
    expect(Value.Check(ThemeInfo, { ...theme, palette: null })).toBe(true)
  })

  it('rejects strings, missing roles and additional CSS properties', () => {
    for (const bad of [
      'url(https://example.invalid)', {}, { ...palette, paper: '#fff' },
      { ...palette, accent: { ...color, r: '12' } },
      { ...palette, accent: { ...color, background: 'red' } },
      { ...palette, style: 'body { display:none }' },
    ]) expect(Value.Check(ThemeInfo, { ...theme, palette: bad })).toBe(false)
  })

  it('rejects non-finite and out-of-range channel values', () => {
    for (const [key, value] of [['r', -1], ['g', 256], ['b', Infinity], ['a', -0.1], ['a', 1.1], ['a', NaN]] as const) {
      expect(Value.Check(ThemeInfo, { ...theme, palette: { ...palette, accent: { ...color, [key]: value } } })).toBe(false)
    }
  })
})
