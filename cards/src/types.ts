/** Base card type — the structural family */
export type CardBase = 'glass' | 'rounded' | 'solid' | 'sketch'

/** All available card style IDs */
export type CardStyleId =
  | 'glass-default'
  | 'glass-shimmer'
  | 'glass-frosted'
  | 'glass-minimal'
  | 'rounded-default'
  | 'rounded-prism'
  | 'rounded-lava'
  | 'solid-default'
  | 'solid-mondrian'
  | 'sketch-pappi'

/** Card metadata — describes the card for UI, search, and preset matching */
export interface CardMeta {
  id: CardStyleId
  name: string
  base: CardBase
  description: string
  /** Which effect this card was designed for (preset hint) */
  pairedEffect?: string
  /** Searchable tags */
  tags: string[]
}

/** Return value from applying a card style */
export interface CardInstance {
  /** Remove all injected styles, classes, and SVG elements */
  destroy(): void
}
