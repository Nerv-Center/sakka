/**
 * sakka-effects — Animated background effects library
 *
 * Usage:
 *   import { createEffect } from 'sakka-effects'
 *   const effect = createEffect('topographic', { canvas: '#myCanvas', speed: 5 })
 *   effect.start()
 *   effect.destroy()
 *
 * Debug tools (tree-shakeable):
 *   import { enableGroundDebug, enablePrismDebug } from 'sakka-effects/debug'
 */

export type { EffectInstance, EffectName, EffectOptions, EffectOptionsMap } from './types'
export type {
  CamouflageOptions,
  LavaOptions,
  PrismOptions,
  MondrianOptions,
  TopographicOptions,
  GrainOptions,
  PappiOptions,
  StarfieldOptions,
  SkyOptions,
} from './types'

// Core utilities
export { setupCanvas, resolveCanvas, srand } from './core'
export { applyGrain, GLSL_GRAIN } from './core'
export { drawVignette, GLSL_VIGNETTE } from './core'

// Effects
export {
  createTopographic,
  createCamouflage,
  createLava,
  createPrism,
  createMondrian,
  createGrain,
  createPappi,
  createStarfield,
  createSky,
} from './effects'

// Factory
import type { EffectInstance, EffectName, EffectOptionsMap } from './types'
import {
  createTopographic,
  createCamouflage,
  createLava,
  createPrism,
  createMondrian,
  createGrain,
  createPappi,
  createStarfield,
  createSky,
} from './effects'

const FACTORIES: Record<EffectName, (opts: any) => EffectInstance> = {
  topographic: createTopographic,
  camouflage: createCamouflage,
  lava: createLava,
  prism: createPrism,
  mondrian: createMondrian,
  grain: createGrain,
  pappi: createPappi,
  starfield: createStarfield,
  sky: createSky,
}

/**
 * Create an effect by name.
 *
 * @example
 * const effect = createEffect('camouflage', { canvas: '#bg', scheme: 2 })
 * effect.start()
 */
export function createEffect<N extends EffectName>(
  name: N,
  opts: EffectOptionsMap[N],
): EffectInstance {
  const factory = FACTORIES[name]
  if (!factory) {
    throw new Error(`sakka-effects: Unknown effect "${name}". Available: ${Object.keys(FACTORIES).join(', ')}`)
  }
  return factory(opts)
}
