import { describe, it, expect } from 'vitest'
import { CARD_REGISTRY, getCardMeta, getCardsByBase, suggestCard } from './registry'
import type { CardStyleId } from './types'

describe('Card registry', () => {
  it('contains all 10 card styles', () => {
    expect(CARD_REGISTRY).toHaveLength(10)
  })

  it('every card has required metadata fields', () => {
    for (const card of CARD_REGISTRY) {
      expect(card.id).toBeTruthy()
      expect(card.name).toBeTruthy()
      expect(card.base).toMatch(/^(glass|rounded|solid|sketch)$/)
      expect(card.description).toBeTruthy()
      expect(Array.isArray(card.tags)).toBe(true)
      expect(card.tags.length).toBeGreaterThan(0)
    }
  })

  it('has no duplicate IDs', () => {
    const ids = CARD_REGISTRY.map(c => c.id)
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('all IDs match CardStyleId union', () => {
    const validIds: CardStyleId[] = [
      'glass-default', 'glass-shimmer', 'glass-frosted', 'glass-minimal',
      'rounded-default', 'rounded-prism', 'rounded-lava',
      'solid-default', 'solid-mondrian',
      'sketch-pappi',
    ]
    for (const card of CARD_REGISTRY) {
      expect(validIds).toContain(card.id)
    }
  })
})

describe('getCardMeta', () => {
  it('returns metadata for a valid ID', () => {
    const meta = getCardMeta('glass-shimmer')
    expect(meta).toBeDefined()
    expect(meta!.name).toBe('Glass Shimmer')
    expect(meta!.base).toBe('glass')
  })

  it('returns undefined for invalid ID', () => {
    expect(getCardMeta('nonexistent' as CardStyleId)).toBeUndefined()
  })
})

describe('getCardsByBase', () => {
  it('returns 4 glass variants', () => {
    expect(getCardsByBase('glass')).toHaveLength(4)
  })

  it('returns 3 rounded variants', () => {
    expect(getCardsByBase('rounded')).toHaveLength(3)
  })

  it('returns 2 solid variants', () => {
    expect(getCardsByBase('solid')).toHaveLength(2)
  })

  it('returns 1 sketch variant', () => {
    expect(getCardsByBase('sketch')).toHaveLength(1)
  })

  it('returns empty for unknown base', () => {
    expect(getCardsByBase('unknown')).toHaveLength(0)
  })
})

describe('suggestCard', () => {
  it('suggests mondrian card for mondrian effect', () => {
    const card = suggestCard('mondrian')
    expect(card).toBeDefined()
    expect(card!.id).toBe('solid-mondrian')
  })

  it('suggests pappi card for pappi effect', () => {
    const card = suggestCard('pappi')
    expect(card).toBeDefined()
    expect(card!.id).toBe('sketch-pappi')
  })

  it('suggests glass-default for topographic effect', () => {
    const card = suggestCard('topographic')
    expect(card).toBeDefined()
    expect(card!.id).toBe('glass-default')
  })

  it('returns undefined for effect with no paired card', () => {
    expect(suggestCard('starfield')).toBeUndefined()
  })
})
