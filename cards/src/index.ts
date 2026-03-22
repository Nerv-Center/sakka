/**
 * sakka-cards -- Headless card templates for Sakka
 *
 * Cards define structure (shape, borders, clip-paths, blur, font).
 * Colors come from CSS variables (--fg, --accent, --border, etc.).
 *
 * Usage:
 *   import { applyCardStyle } from 'sakka-cards'
 *   const card = applyCardStyle('glass-shimmer', document.querySelector('.auth-card'))
 *   card.destroy() // cleanup
 */

export type { CardBase, CardStyleId, CardMeta, CardInstance } from './types'
export { applyCardStyle } from './apply'
export { CARD_REGISTRY, getCardMeta, getCardsByBase, suggestCard } from './registry'
