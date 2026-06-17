/**
 * Decoration layer system — multi-image layers for the theme editor.
 *
 * Layers are stored per (theme, scope) in `theme_configs` under the
 * `decoration` key, NOT as CSS vars. Each layer is an independent image
 * with its own placement mode (wallpaper or floating) and visual controls.
 *
 * Rendering order: solid bg → gradient → bg image → deco layers (bottom→top) → effect canvas
 */

/** How a layer fills the page */
export type LayerPlacement = 'wallpaper' | 'floating' | 'grain'

/** When a layer is visible */
export type LayerVisibility = 'both' | 'light' | 'dark'

/** CSS background-size presets */
export type BgSizePreset = 'cover' | 'contain' | 'auto' | 'custom'

/** CSS background-repeat values */
export type BgRepeat = 'no-repeat' | 'repeat' | 'repeat-x' | 'repeat-y'

/** CSS background-attachment values */
export type BgAttachment = 'scroll' | 'fixed'

/** 9-point position grid value */
export type BgPosition =
  | 'top left' | 'top center' | 'top right'
  | 'center left' | 'center center' | 'center right'
  | 'bottom left' | 'bottom center' | 'bottom right'

/** CSS blend mode subset (common useful ones) */
export type BlendMode =
  | 'normal' | 'multiply' | 'screen' | 'overlay'
  | 'soft-light' | 'darken' | 'lighten'

/** Shared controls for both wallpaper and floating modes */
interface LayerBase {
  /** Unique layer id (crypto.randomUUID) */
  id: string
  /** Media URL (relative path from /media/) */
  url: string
  /** Original filename for display */
  filename: string
  /** Placement mode */
  placement: LayerPlacement
  /** 0–100 */
  opacity: number
  /** CSS blend mode */
  blend: BlendMode
  /** Light/dark/both visibility */
  visibility: LayerVisibility
  /** Whether layer is visible (eye toggle) */
  visible: boolean
}

/** Wallpaper mode: fills the background like a CSS background-image */
export interface WallpaperLayer extends LayerBase {
  placement: 'wallpaper'
  /** Background size preset */
  size: BgSizePreset
  /** Custom width/height when size === 'custom' (CSS values, e.g. "200px 300px") */
  customSize: string
  /** 9-point position */
  position: BgPosition
  /** Repeat mode */
  repeat: BgRepeat
  /** Scroll or fixed */
  attachment: BgAttachment
}

/** Floating mode: absolute-positioned (character illustrations, ornaments) */
export interface FloatingLayer extends LayerBase {
  placement: 'floating'
  /** Horizontal position as % (-50 to 150) */
  x: number
  /** Vertical position as % (-50 to 150) */
  y: number
  /** Width in px (50–800) */
  width: number
  /** Scale factor (0–3) */
  scale: number
  /** Rotation in degrees (-180 to 180) */
  rotate: number
}

/** Film filter presets applied to the page background beneath the grain overlay */
export type FilmPreset = 'none' | 'bw' | 'desaturated' | 'warm' | 'cool' | 'faded'

/** CSS filter strings for each film preset */
export const FILM_PRESETS: Record<FilmPreset, string> = {
  none: 'none',
  bw: 'grayscale(1) contrast(1.1)',
  desaturated: 'grayscale(0.6) contrast(1.1)',
  warm: 'grayscale(0.5) sepia(0.3) contrast(1.1)',
  cool: 'grayscale(0.5) saturate(1.2) hue-rotate(10deg) contrast(1.05)',
  faded: 'grayscale(0.4) contrast(0.85) brightness(1.1)',
}

/** Grain overlay: transparent noise canvas rendered as a decoration layer */
export interface GrainLayer extends LayerBase {
  placement: 'grain'
  /** Grain intensity (0-100) */
  grain: number
  /** Pixel size (1-4) */
  grainSize: number
  /** Animation speed */
  speed: 'still' | 'slow' | 'normal' | 'fast'
  /** Noise color mode */
  colorMode: 'mono' | 'chromatic' | 'sepia'
  /** Vignette intensity (0-100) */
  vignette: number
  /** Brightness flicker (0-50) */
  flicker: number
  /** Brightness-aware grain */
  brightnessGrain: 'off' | 'shadows' | 'highlights'
  /** Film filter preset applied to the page background */
  filmPreset: FilmPreset
}

export type DecorationLayer = WallpaperLayer | FloatingLayer | GrainLayer

/** Default values for a new wallpaper layer */
export function createWallpaperLayer(id: string, url: string, filename: string): WallpaperLayer {
  return {
    id,
    url,
    filename,
    placement: 'wallpaper',
    opacity: 100,
    blend: 'normal',
    visibility: 'both',
    visible: true,
    size: 'cover',
    customSize: '100% auto',
    position: 'center center',
    repeat: 'no-repeat',
    attachment: 'scroll',
  }
}

/** Default values for a new floating layer */
export function createFloatingLayer(id: string, url: string, filename: string): FloatingLayer {
  return {
    id,
    url,
    filename,
    placement: 'floating',
    opacity: 100,
    blend: 'normal',
    visibility: 'both',
    visible: true,
    x: 5,
    y: 50,
    width: 300,
    scale: 1,
    rotate: 0,
  }
}

/** Default values for a new grain layer */
export function createGrainLayer(id: string): GrainLayer {
  return {
    id,
    url: '',
    filename: 'Film Grain',
    placement: 'grain',
    opacity: 100,
    blend: 'normal',
    visibility: 'both',
    visible: true,
    grain: 40,
    grainSize: 1,
    speed: 'normal',
    colorMode: 'mono',
    vignette: 0,
    flicker: 0,
    brightnessGrain: 'off',
    filmPreset: 'none',
  }
}

/** Layers that render as a DOM element in the preview's deco container.
 *  Grain renders via a separate canvas (no deco div), so it is excluded —
 *  this is the single source of truth that keeps the HTML build and the
 *  style-injection fast path on the SAME index ordering. A visible grain
 *  layer must never shift the element/layer pairing of the wallpaper and
 *  floating layers around it. */
export function domDecoLayers(layers: DecorationLayer[]): DecorationLayer[] {
  return layers.filter(
    l => l.visible && (l.placement === 'wallpaper' || l.placement === 'floating'),
  )
}

/** All 9-point positions for the grid selector */
export const BG_POSITIONS: BgPosition[] = [
  'top left', 'top center', 'top right',
  'center left', 'center center', 'center right',
  'bottom left', 'bottom center', 'bottom right',
]

/** Blend modes available in the dropdown */
export const BLEND_MODES: { value: BlendMode; label: string }[] = [
  { value: 'normal', label: 'Normal' },
  { value: 'multiply', label: 'Multiply' },
  { value: 'screen', label: 'Screen' },
  { value: 'overlay', label: 'Overlay' },
  { value: 'soft-light', label: 'Soft Light' },
  { value: 'darken', label: 'Darken' },
  { value: 'lighten', label: 'Lighten' },
]
