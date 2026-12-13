import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { CardStyleId } from 'sakka-cards'
import BodyPanel from './BodyPanel.vue'

interface Preset {
  name: string
  effect: string
  card: CardStyleId
}

const PRESETS: Preset[] = [
  { name: 'Night Sky', effect: 'starfield', card: 'glass-default' },
  { name: 'Topographic', effect: 'topographic', card: 'glass-default' },
  { name: 'Film Grain', effect: 'grain', card: 'glass-frosted' },
  { name: 'Mondrian', effect: 'mondrian', card: 'solid-mondrian' },
  { name: 'Pappi', effect: 'pappi', card: 'sketch-pappi' },
  { name: 'Prism', effect: 'prism', card: 'rounded-prism' },
  { name: 'Lava', effect: 'lava', card: 'rounded-lava' },
  { name: 'Clean', effect: 'none', card: 'glass-minimal' },
]

/** Replicates activePreset detection logic */
function detectPreset(effect: string, card: string): Preset | null {
  return PRESETS.find(p => p.effect === effect && p.card === card) ?? null
}

describe('BodyPanel preset detection', () => {
  it('detects Night Sky preset', () => {
    const p = detectPreset('starfield', 'glass-default')
    expect(p?.name).toBe('Night Sky')
  })

  it('detects Mondrian preset', () => {
    const p = detectPreset('mondrian', 'solid-mondrian')
    expect(p?.name).toBe('Mondrian')
  })

  it('detects Clean preset (no effect)', () => {
    const p = detectPreset('none', 'glass-minimal')
    expect(p?.name).toBe('Clean')
  })

  it('returns null for mismatched combo', () => {
    expect(detectPreset('starfield', 'solid-mondrian')).toBeNull()
  })

  it('returns null for unknown effect', () => {
    expect(detectPreset('unknown', 'glass-default')).toBeNull()
  })

  it('every preset has a unique effect+card combo', () => {
    const keys = PRESETS.map(p => `${p.effect}:${p.card}`)
    expect(new Set(keys).size).toBe(keys.length)
  })
})

describe('BodyPanel suggestion logic', () => {
  /** Replicates suggestCard: finds a preset whose effect matches */
  function suggestCardForEffect(effect: string): Preset | null {
    if (!effect || effect === 'none') return null
    return PRESETS.find(p => p.effect === effect) ?? null
  }

  it('suggests Prism card for prism effect', () => {
    expect(suggestCardForEffect('prism')?.card).toBe('rounded-prism')
  })

  it('suggests Pappi card for pappi effect', () => {
    expect(suggestCardForEffect('pappi')?.card).toBe('sketch-pappi')
  })

  it('returns null for no effect', () => {
    expect(suggestCardForEffect('none')).toBeNull()
  })

  it('returns null for empty string', () => {
    expect(suggestCardForEffect('')).toBeNull()
  })

  it('returns null for unknown effect', () => {
    expect(suggestCardForEffect('unknown')).toBeNull()
  })
})

describe('BodyPanel preset application', () => {
  it('applying a preset produces both effect and card values', () => {
    const preset = PRESETS.find(p => p.name === 'Lava')!
    expect(preset.effect).toBe('lava')
    expect(preset.card).toBe('rounded-lava')
  })

  it('Clean preset sets effect to none', () => {
    const preset = PRESETS.find(p => p.name === 'Clean')!
    expect(preset.effect).toBe('none')
    expect(preset.card).toBe('glass-minimal')
  })

  it('all presets have a valid effect name', () => {
    const validEffects = ['none', 'starfield', 'topographic', 'camouflage', 'lava', 'prism', 'mondrian', 'grain', 'pappi']
    for (const p of PRESETS) {
      expect(validEffects).toContain(p.effect)
    }
  })
})

describe('BodyPanel Paired label', () => {
  // The label is the amber Badge with its dot, which carries dark and high contrast colours.
  it('draws the suggested card style label as the amber Badge', async () => {
    const w = mount(BodyPanel, {
      props: { contentBg: 'var(--bg)', contentRadius: '8px', authMode: true, cardStyle: 'glass-default', bgEffect: 'topographic' },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })], stubs: { ChromePicker: true } },
    })
    await w.findAll('button').find(b => b.text() === 'Custom')!.trigger('click')
    const label = w.findAll('[class*="badge--"]').find(el => el.text() === 'Paired')
    expect(label).toBeDefined()
    expect(label!.classes()).toContain('badge--amber')
    expect(label!.find('.badge-dot').exists()).toBe(true)
  })
})
