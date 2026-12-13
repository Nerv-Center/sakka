import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import HistoryPanel from './HistoryPanel.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function mountPanel(message: string, activeVersionId: string | null = null) {
  return mount(HistoryPanel, {
    props: {
      entries: [{ id: 'abc1234', full_id: 'abc1234def', message, timestamp: '2026-12-01T10:00:00Z' }],
      loading: false,
      activeVersionId,
      diffLoading: false,
    },
    global: { plugins: [i18n] },
  })
}

describe('HistoryPanel change types', () => {
  // Each change type is a Badge, which carries its dark and high contrast colours.
  it.each([
    ['title', 'blue'],
    ['body', 'purple'],
    ['tags', 'teal'],
    ['summary', 'gray'],
    ['publish', 'emerald'],
    ['unpublish', 'amber'],
    ['cover', 'gray'],
  ])('draws %s as the %s Badge', (tag, variant) => {
    const w = mountPanel(`Edit: ${tag}`)
    const chip = w.findAll('[class*="badge--"]').find(el => el.text() === tag)
    expect(chip, tag).toBeDefined()
    expect(chip!.classes()).toContain(`badge--${variant}`)
  })
})

describe('HistoryPanel active version', () => {
  // UnoCSS emits bg-transparent after bg-admin-accent-soft, so a static bg-transparent on the entry hides the active
  // version's tint.
  it.each([
    ['abc1234def', ['bg-admin-accent-soft']],
    [null, ['bg-transparent']],
  ])('gives the entry one fill utility when the active version is %s', (activeVersionId, fills) => {
    const w = mountPanel('Edit: body', activeVersionId)
    expect(w.get('button').classes().filter(c => /^bg-/.test(c))).toEqual(fills)
  })
})
