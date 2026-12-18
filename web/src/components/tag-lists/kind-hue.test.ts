import { describe, expect, it } from 'vitest'
import { checkedKindHue } from './kind-hue'
import { kindDotStyle } from '@/components/media/kind-dot'

describe('kind-hue', () => {
  it('keeps a kind hue and draws any other grey', () => {
    expect(checkedKindHue('teal')).toBe('teal')
    expect(checkedKindHue('mauve')).toBe('grey')
    expect(checkedKindHue('')).toBe('grey')
  })

  it('gives the kind dot the same check as the chip', () => {
    expect(kindDotStyle('teal')).toEqual({ '--kl': 'var(--kind-teal-line)' })
    expect(kindDotStyle('mauve')).toEqual({ '--kl': 'var(--kind-grey-line)' })
  })
})
