import type { CardMeta, CardStyleId } from './types'

export const CARD_REGISTRY: CardMeta[] = [
  // Glass family
  {
    id: 'glass-default',
    name: 'Glass',
    base: 'glass',
    description: 'Semi-transparent with backdrop blur and hard corners.',
    pairedEffect: 'topographic',
    tags: ['minimal', 'dark', 'blur'],
  },
  {
    id: 'glass-shimmer',
    name: 'Glass Shimmer',
    base: 'glass',
    description: 'Glass with a light streak shimmer animation on the CTA button.',
    tags: ['minimal', 'dark', 'blur', 'animated'],
  },
  {
    id: 'glass-frosted',
    name: 'Frosted Glass',
    base: 'glass',
    description: 'Stronger blur with a subtle tint for a frosted window look.',
    pairedEffect: 'grain',
    tags: ['minimal', 'dark', 'blur', 'frosted'],
  },
  {
    id: 'glass-minimal',
    name: 'Minimal',
    base: 'glass',
    description: 'Barely visible card — very subtle borders and minimal blur.',
    pairedEffect: 'grain',
    tags: ['minimal', 'subtle', 'clean'],
  },

  // Rounded family
  {
    id: 'rounded-default',
    name: 'Rounded',
    base: 'rounded',
    description: 'Rounded corners with backdrop blur and soft shadow.',
    tags: ['soft', 'modern', 'blur'],
  },
  {
    id: 'rounded-prism',
    name: 'Prism',
    base: 'rounded',
    description: 'Rounded card with a prismatic rainbow border gradient on the CTA.',
    pairedEffect: 'prism',
    tags: ['colorful', 'rainbow', 'animated'],
  },
  {
    id: 'rounded-lava',
    name: 'Lava',
    base: 'rounded',
    description: 'Rounded card with gradient CTA button and breathing logo animation.',
    pairedEffect: 'lava',
    tags: ['vibrant', 'animated', 'gradient'],
  },

  // Solid family
  {
    id: 'solid-default',
    name: 'Solid',
    base: 'solid',
    description: 'Opaque background with visible borders. No blur or transparency.',
    tags: ['opaque', 'bold', 'clean'],
  },
  {
    id: 'solid-mondrian',
    name: 'Mondrian',
    base: 'solid',
    description: 'Thick borders, blocky layout inspired by Piet Mondrian.',
    pairedEffect: 'mondrian',
    tags: ['bold', 'geometric', 'artistic', 'colorful'],
  },

  // Sketch family
  {
    id: 'sketch-pappi',
    name: 'Pappi',
    base: 'sketch',
    description: 'Hand-drawn wobbly borders with SVG clip-paths and playful cursive font.',
    pairedEffect: 'pappi',
    tags: ['playful', 'hand-drawn', 'whimsical', 'svg'],
  },
]

/** Get metadata for a card style */
export function getCardMeta(id: CardStyleId): CardMeta | undefined {
  return CARD_REGISTRY.find(c => c.id === id)
}

/** Get all card styles for a given base */
export function getCardsByBase(base: string): CardMeta[] {
  return CARD_REGISTRY.filter(c => c.base === base)
}

/** Suggest a card style for a given effect */
export function suggestCard(effectId: string): CardMeta | undefined {
  return CARD_REGISTRY.find(c => c.pairedEffect === effectId)
}
