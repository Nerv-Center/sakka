import { createEffect, type EffectInstance, type EffectName, type EffectOptionsMap } from 'sakka-effects'

const VALID_EFFECTS: readonly string[] = [
  'topographic', 'camouflage', 'lava', 'prism', 'mondrian', 'grain', 'pappi', 'starfield', 'sky',
]

/**
 * Create a background effect from a theme object.
 *
 * Returns the EffectInstance (already started), or null if the theme has no
 * valid effect. The caller is responsible for calling `destroy()` on unmount.
 */
export function startThemeEffect(
  canvasSelector: string,
  theme: { effect?: string } & Record<string, unknown>,
): EffectInstance | null {
  if (!theme.effect || typeof theme.effect !== 'string') return null
  if (!VALID_EFFECTS.includes(theme.effect)) return null

  const opts = { canvas: canvasSelector, ...theme } as EffectOptionsMap[EffectName]
  const instance = createEffect(theme.effect as EffectName, opts)
  instance.start()
  return instance
}

export { VALID_EFFECTS }
