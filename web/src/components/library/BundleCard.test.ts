import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import BundleCard from './BundleCard.vue'
import type { BundleInfo } from '@/api/types'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function bundle(overrides: Partial<BundleInfo> = {}): BundleInfo {
  return {
    slug: 'letter', name: 'Letter', description: 'A letter template', package: 'letter', version: '1.0.0',
    template: 'letter', installed: true, installed_version: '1.0.0', update_available: false, frozen: false, ...overrides,
  }
}

describe('BundleCard freeze toggle', () => {
  // A frozen bundle's toggle takes the warning tint and text, which pass in every admin theme.
  it('draws a frozen bundle on the warning tint', () => {
    const w = mount(BundleCard, { props: { bundle: bundle({ frozen: true }) }, global: { plugins: [i18n] } })
    const toggle = w.get('button[title="Unfreeze"]')
    expect(toggle.classes()).toEqual(expect.arrayContaining(['bg-admin-warning-soft', 'text-admin-warning-text']))
    expect(toggle.classes().filter(c => /amber/.test(c))).toEqual([])
  })
})

describe('BundleCard star tile', () => {
  // The star is drawn in the warning text colour, which needs the warning tint under it.
  it('draws the star on the warning tint', () => {
    const w = mount(BundleCard, { props: { bundle: bundle() }, global: { plugins: [i18n] } })
    const tile = w.get('.i-carbon-star-filled').element.parentElement!
    expect(Array.from(tile.classList)).toContain('bg-admin-warning-soft')
    expect(Array.from(tile.classList).filter(c => /amber/.test(c))).toEqual([])
  })
})

describe('BundleCard freeze toggle hover', () => {
  // The frozen toggle keeps its tint and icon colour on hover and gains an outline in that colour.
  it('outlines a frozen toggle in its icon colour on hover', () => {
    const w = mount(BundleCard, { props: { bundle: bundle({ frozen: true }) }, global: { plugins: [i18n] } })
    expect(w.get('button[title="Unfreeze"]').classes()).toEqual(expect.arrayContaining(['hover:ring-1', 'hover:ring-inset', 'hover:ring-current']))
  })
})
