// The dimensions ↔ CSS bridge.
//
// The Size panel (aspect ratio + density) and the Style panel (hand-written
// CSS) must never clobber each other. They live in one stored `css` string,
// so we keep the Size output in a clearly-marked managed block:
//
//   /* sakka:dimensions */
//   .space-card--<key> .card-media { aspect-ratio: 16/9; }
//   .space-card--<key> { --card-min: 18rem; }
//   /* /sakka:dimensions */
//
// composeCardCss(userCss, dims, key)  — user CSS + the managed block (for save)
// splitCardCss(storedCss)             — { userCss, dimensions } (for load)
//
// The round-trip is lossless for the managed block: whatever splitCardCss
// pulls out, composeCardCss can regenerate from the structured dimensions.

import type { CardDimensions, DensityKey } from './CardDimensions.vue'

export type { CardDimensions }

export const DEFAULT_DIMENSIONS: CardDimensions = {
  ratioW: 1,
  ratioH: 1,
  density: 'comfortable',
}

const BEGIN = '/* sakka:dimensions */'
const END = '/* /sakka:dimensions */'

/** Density → the responsive min card-width floor (a rem string). */
const DENSITY_MIN: Record<DensityKey, string> = {
  compact: '14rem',
  comfortable: '18rem',
  spacious: '24rem',
}

/** Build just the managed dimensions block for a card key. */
export function buildDimensionsBlock(dims: CardDimensions, key: string): string {
  const sel = `.space-card--${key}`
  const min = DENSITY_MIN[dims.density] ?? DENSITY_MIN.comfortable
  return [
    BEGIN,
    `${sel} .card-media { aspect-ratio: ${dims.ratioW}/${dims.ratioH}; }`,
    // --card-min is the responsive grid floor (consumed where the grid template
    // reads it); exposing it as a custom property keeps it a floor, not a fixed
    // width. The density label is recorded so split-on-load can recover it.
    `${sel} { --card-min: ${min}; } /* density: ${dims.density} */`,
    END,
  ].join('\n')
}

/** Compose the persisted CSS = user CSS + the managed dimensions block. */
export function composeCardCss(userCss: string, dims: CardDimensions, key: string): string {
  const trimmed = userCss.replace(/\s+$/, '')
  const block = buildDimensionsBlock(dims, key)
  return trimmed ? `${trimmed}\n\n${block}\n` : `${block}\n`
}

/**
 * True if hand-written CSS already contains the managed dimensions markers.
 * Those markers are owned by the Size panel; if the author types them into the
 * Style CSS, splitCardCss on the next load would treat that hand-written region
 * as the managed block and strip it — silent loss of the author's own content.
 * The editor rejects a save that trips this, mirroring the engine's block-marker
 * guard.
 */
export function hasManagedMarker(css: string): boolean {
  return css.includes(BEGIN) || css.includes(END)
}

/** Escape a string for use inside a RegExp. */
function escapeRe(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/**
 * Rewrite every `.space-card--<oldKey>` selector in a CSS string to
 * `.space-card--<newKey>`. Used when a card's key changes (duplicate flow, or a
 * new card whose key is still being typed) so the hand-written Style CSS keeps
 * targeting the current key — otherwise the rules would reference a stale class
 * and the live preview (which renders the card as `space-card--<currentKey>`)
 * would be unstyled.
 *
 * Only the exact `--<oldKey>` token is replaced (anchored on a non-identifier
 * boundary), so `.space-card--foo` is not rewritten when oldKey is `fo`. A no-op
 * when oldKey === newKey or oldKey is empty.
 */
export function rekeyCardCss(css: string, oldKey: string, newKey: string): string {
  if (!oldKey || oldKey === newKey) return css
  // `.space-card--<oldKey>` where the key ends at a non [A-Za-z0-9_-] char (or
  // end of string) — the same charset the key validator allows.
  const re = new RegExp(`(\\.space-card--)${escapeRe(oldKey)}(?![A-Za-z0-9_-])`, 'g')
  return css.replace(re, `$1${newKey}`)
}

/**
 * Rewrite every `.section--<oldKey>` selector in a CSS string to
 * `.section--<newKey>`. The section analogue of [`rekeyCardCss`]: used when a
 * section style's key changes (duplicate flow, or a new style whose key is still
 * being typed) so the hand-written CSS keeps targeting the current key —
 * otherwise the rules reference a stale class and the live preview (which renders
 * the section as `.section--<currentKey>`) is unstyled.
 *
 * Only the exact `--<oldKey>` token is replaced (anchored on a non-identifier
 * boundary), so `.section--foo` is not rewritten when oldKey is `fo`. A no-op
 * when oldKey === newKey or oldKey is empty.
 */
export function rekeySectionCss(css: string, oldKey: string, newKey: string): string {
  if (!oldKey || oldKey === newKey) return css
  const re = new RegExp(`(\\.section--)${escapeRe(oldKey)}(?![A-Za-z0-9_-])`, 'g')
  return css.replace(re, `$1${newKey}`)
}

/**
 * Split stored CSS into the hand-written part and the recovered dimensions.
 * The managed block (between the BEGIN/END markers) is removed from userCss
 * and parsed back into a CardDimensions. When no block is present (legacy CSS
 * authored before Size existed), userCss is returned untouched and dimensions
 * fall back to the defaults — so existing cards load cleanly.
 */
export function splitCardCss(storedCss: string): { userCss: string; dimensions: CardDimensions } {
  // Non-global on purpose: we read the dimensions from the FIRST managed block,
  // so we must strip exactly that one. A global regex would strip EVERY block
  // while reading only the first — silently dropping any anomalous extra block
  // (e.g. a hand-merged theme file) the author never knew was "managed". With a
  // single match, an extra block instead survives as visible CSS.
  const blockRe = new RegExp(`${escapeRe(BEGIN)}[\\s\\S]*?${escapeRe(END)}`)
  const match = storedCss.match(blockRe)

  const dimensions: CardDimensions = { ...DEFAULT_DIMENSIONS }
  if (match && match[0]) {
    const block = match[0]
    // aspect-ratio: W/H
    const ar = block.match(/aspect-ratio:\s*([0-9.]+)\s*\/\s*([0-9.]+)/)
    if (ar) {
      const w = Number(ar[1])
      const h = Number(ar[2])
      if (Number.isFinite(w) && w > 0) dimensions.ratioW = Math.round(w)
      if (Number.isFinite(h) && h > 0) dimensions.ratioH = Math.round(h)
    }
    // density recorded in the trailing comment
    const den = block.match(/density:\s*(compact|comfortable|spacious)/)
    if (den && den[1]) dimensions.density = den[1] as DensityKey
  }

  // Strip the one block we read (replace acts on the first match only, matching
  // the non-global regex above), then tidy blank tails.
  const userCss = storedCss.replace(blockRe, '').replace(/\n{3,}/g, '\n\n').replace(/\s+$/, '')
  return { userCss, dimensions }
}
