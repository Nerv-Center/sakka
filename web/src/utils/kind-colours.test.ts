// web/src/utils/kind-colours.test.ts
import { describe, it, expect } from 'vitest'
import { contrastRatio, parseColour } from 'mood-web'
import { KIND_HUES, kindColours } from './kind-colours'
import { generateAdminPalette } from './admin-palette'
import { BG_PRESETS, DEFAULT_SEED, HIGH_CONTRAST_PALETTE } from './admin-tokens'

const MODES = ['light', 'dark'] as const

function ratio(a: string, b: string): number {
  return contrastRatio(parseColour(a), parseColour(b))
}

/** Every background a kind chip can sit on in the admin, by mode. */
function adminBackgrounds(mode: 'light' | 'dark'): [string, string][] {
  const seeded = generateAdminPalette(DEFAULT_SEED)[mode]
  const found: [string, string][] = [
    ['seed admin-bg', seeded['admin-bg']],
    ['seed admin-surface', seeded['admin-surface']],
    ['high contrast admin-bg', HIGH_CONTRAST_PALETTE[mode]['admin-bg']],
    ['high contrast admin-surface', HIGH_CONTRAST_PALETTE[mode]['admin-surface']],
  ]
  for (const [name, preset] of Object.entries(BG_PRESETS)) {
    if (!preset) continue
    found.push([`${name} bg`, preset[mode].bg], [`${name} surface`, preset[mode].surface])
  }
  return found
}

describe('kindColours', () => {
  it('lists the eight hues in the order a new kind takes them', () => {
    expect(KIND_HUES).toEqual(['grey', 'blue', 'violet', 'pink', 'red', 'amber', 'green', 'teal'])
  })

  it('ink on fill is at least 7 to 1 for every hue in both modes', () => {
    const failures: string[] = []
    for (const mode of MODES) {
      const colours = kindColours(mode)
      for (const hue of KIND_HUES) {
        const r = ratio(colours[hue].ink, colours[hue].fill)
        if (r < 7) failures.push(`${mode} ${hue}: ${r.toFixed(2)}`)
      }
    }
    expect(failures).toEqual([])
  })

  it('line is at least 3 to 1 on every admin background', () => {
    const failures: string[] = []
    for (const mode of MODES) {
      const colours = kindColours(mode)
      for (const [name, background] of adminBackgrounds(mode)) {
        for (const hue of KIND_HUES) {
          const r = ratio(colours[hue].line, background)
          if (r < 3) failures.push(`${mode} ${hue} on ${name} ${background}: ${r.toFixed(2)}`)
        }
      }
    }
    expect(failures).toEqual([])
  })

  it('matches the approved mockup in both modes', () => {
    expect(kindColours('light')).toEqual({
      grey: { fill: '#eeebe0', ink: '#4b483c', line: '#797568' },
      blue: { fill: '#dfedff', ink: '#02468b', line: '#3b76bf' },
      violet: { fill: '#e8e9ff', ink: '#433889', line: '#716ac0' },
      pink: { fill: '#ffe1f4', ink: '#72235d', line: '#ac5892' },
      red: { fill: '#ffe4e1', ink: '#861118', line: '#c34f4b' },
      amber: { fill: '#ffe7cc', ink: '#653e00', line: '#a46800' },
      green: { fill: '#d7f5d7', ink: '#005813', line: '#34853b' },
      teal: { fill: '#c5f6f5', ink: '#005353', line: '#008383' },
    })
    expect(kindColours('dark')).toEqual({
      grey: { fill: '#454239', ink: '#e2ded0', line: '#a19e90' },
      blue: { fill: '#144278', ink: '#c9e0ff', line: '#63a0ed' },
      violet: { fill: '#3e3877', ink: '#dadaff', line: '#9894ee' },
      pink: { fill: '#652853', ink: '#ffcced', line: '#d881bc' },
      red: { fill: '#751f1f', ink: '#ffd1cd', line: '#f37a73' },
      amber: { fill: '#5e3900', ink: '#ffd6a8', line: '#d58f30' },
      green: { fill: '#0f5018', ink: '#a3f6a6', line: '#5faf63' },
      teal: { fill: '#004d4d', ink: '#87f3f2', line: '#3caeae' },
    })
  })
})
