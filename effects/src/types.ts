/** Configuration for any effect */
export interface EffectOptions {
  /** Canvas element or CSS selector */
  canvas: HTMLCanvasElement | string
  /** Max device pixel ratio (default: 1.5) */
  maxDpr?: number
}

/** Shared state for a running effect */
export interface EffectInstance {
  /** Start the render loop */
  start(): void
  /** Stop the render loop and clean up */
  destroy(): void
  /** Update options at runtime */
  update(opts: Partial<Record<string, unknown>>): void
  /** Force a resize recalculation */
  resize(): void
}

/** WebGL effect options (extends base) */
export interface WebGLEffectOptions extends EffectOptions {
  canvas: HTMLCanvasElement | string
}

/** Canvas 2D effect options (extends base) */
export interface Canvas2DEffectOptions extends EffectOptions {
  canvas: HTMLCanvasElement | string
}

// === Per-effect option types ===

export interface CamouflageOptions extends Canvas2DEffectOptions {
  /** Color scheme index (0-4) */
  scheme?: number
}

export interface LavaOptions extends WebGLEffectOptions {
  /** Chromatic aberration strength (0-15) */
  chroma?: number
  /** Animation speed (1-20) */
  speed?: number
  /** Color scheme index (0-3), or -1 for custom colors */
  scheme?: number
  /** Custom blob color 1 as hex (e.g. '#6366f1'). Used when scheme === -1. */
  customColor1?: string
  /** Custom blob color 2 as hex. Used when scheme === -1. */
  customColor2?: string
  /** Custom background color as hex. Used when scheme === -1. */
  customBg?: string
}

export interface PrismOptions extends Canvas2DEffectOptions {
  /** Glow intensity (0-20) */
  glow?: number
  /** Seconds between beams in auto mode (default: 4) */
  beamInterval?: number
  /** Use strict TIR validation (default: false) */
  strictValidation?: boolean
  /** Dispersion exaggeration scale (default: 12) */
  dispersionScale?: number
}

export interface MondrianOptions extends Canvas2DEffectOptions {
  /** Animation speed (1-10) */
  speed?: number
  /** Min splits (default: 15) */
  minSplits?: number
  /** Max splits (default: 25) */
  maxSplits?: number
  /** Card style: 'glass' | 'filled' */
  cardStyle?: 'glass' | 'filled'
}

export interface TopographicOptions extends Canvas2DEffectOptions {
  /** Animation speed (0-10) */
  speed?: number
  /** Number of contour lines (8-40) */
  density?: number
  /** Color scheme: 'white' | 'green' | 'blue' | 'amber' */
  colorScheme?: 'white' | 'green' | 'blue' | 'amber'
}

export interface GrainOptions extends Canvas2DEffectOptions {
  /** Grain intensity (0-100) */
  grain?: number
  /** Grain pixel size (1=fine, 4=chunky) */
  grainSize?: number
  /** Animation speed */
  speed?: 'still' | 'slow' | 'normal' | 'fast'
  /** Noise color mode */
  colorMode?: 'mono' | 'chromatic' | 'sepia'
  /** Vignette intensity (0-100) */
  vignette?: number
  /** Brightness flicker intensity (0-50) */
  flicker?: number
  /** Brightness-aware grain: more noise in shadows or highlights */
  brightnessGrain?: 'off' | 'shadows' | 'highlights'
}

export interface PappiOptions extends Canvas2DEffectOptions {
  /** Dark or light mode */
  mode?: 'dark' | 'light'
}

export interface StarfieldOptions extends Canvas2DEffectOptions {
  /** Total star count across all layers (default: 600) */
  stars?: number
  /** Drift direction (default: 'left') */
  drift?: 'left' | 'right' | 'up' | 'down'
  /** Drift speed preset (default: 'normal') */
  speed?: 'slow' | 'normal' | 'fast'
  /** Show shooting stars (default: true) */
  shooting?: boolean
  /** Enable mouse parallax (default: true) */
  parallax?: boolean
  /** Use dark dots on light background instead of light dots on dark (default: false) */
  invertColors?: boolean
}

export interface SkyOptions extends Canvas2DEffectOptions {
  /** Time of day palette (default: 'day'). 'auto' follows the user's local clock. */
  timeOfDay?: 'auto' | 'day' | 'sunset' | 'night'
  /** Wind / drift speed (default: 0.4) */
  windSpeed?: number
  /** Number of floating clouds (default: 18) */
  clouds?: number
  /** Number of ships — zeppelins and galleons (default: 3) */
  ships?: number
  /** Show zeppelins (default: true) */
  showZeppelins?: boolean
  /** Show galleons (default: true) */
  showGalleons?: boolean
  /** Show the floating castle (default: true) */
  castle?: boolean
  /** Enable mouse parallax (default: true) */
  parallax?: boolean
}

/** All effect names */
export type EffectName =
  | 'camouflage'
  | 'lava'
  | 'prism'
  | 'mondrian'
  | 'topographic'
  | 'grain'
  | 'pappi'
  | 'starfield'
  | 'sky'

/** Map effect names to their option types */
export interface EffectOptionsMap {
  camouflage: CamouflageOptions
  lava: LavaOptions
  prism: PrismOptions
  mondrian: MondrianOptions
  topographic: TopographicOptions
  grain: GrainOptions
  pappi: PappiOptions
  starfield: StarfieldOptions
  sky: SkyOptions
}
