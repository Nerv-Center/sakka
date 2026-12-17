// web/src/utils/kind-colours.ts
//
// Colours of tag kinds. Each kind has one of eight hues; mood-web's colour
// engine fits a fill, an ink (text on the fill, at least 7:1) and a line
// (a dot or a dashed edge, at least 3:1 on the admin backgrounds) for each
// hue from the default admin seed, so kind colours do not change with the
// user's seed, background preset or contrast setting.
import { ladder, toHex, type ColourRole } from 'mood-web'
import { DEFAULT_SEED } from './admin-tokens'

/** The hues in the order a new kind takes them: the first one no other kind of its list uses. */
export const KIND_HUES = ['grey', 'blue', 'violet', 'pink', 'red', 'amber', 'green', 'teal'] as const
export type KindHue = typeof KIND_HUES[number]

export interface KindColour { fill: string; ink: string; line: string }

const ROLES: Record<KindHue, ColourRole> = {
  grey: { hue: 95, chroma: 0.02 },
  blue: { hue: 255 },
  violet: { hue: 285 },
  pink: { hue: 340 },
  red: { hue: 25 },
  amber: { hue: 70 },
  green: { hue: 145 },
  teal: { hue: 195 },
}

const cache: Partial<Record<'light' | 'dark', Record<KindHue, KindColour>>> = {}

/** Hex colours of every kind hue in one mode. */
export function kindColours(mode: 'light' | 'dark'): Record<KindHue, KindColour> {
  const cached = cache[mode]
  if (cached) return cached
  const { roles } = ladder(DEFAULT_SEED, mode, { roles: ROLES })
  const colours = Object.fromEntries(KIND_HUES.map((hue) => {
    const role = roles[hue]
    if (!role) throw new Error(`mood-web's ladder returned no colours for the kind hue ${hue}`)
    return [hue, { fill: toHex(role.fill), ink: toHex(role.ink), line: toHex(role.line) }]
  })) as Record<KindHue, KindColour>
  cache[mode] = colours
  return colours
}
