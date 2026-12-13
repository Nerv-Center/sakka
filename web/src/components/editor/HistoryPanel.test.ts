import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import HistoryPanel from './HistoryPanel.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function mountPanel(message: string) {
  return mount(HistoryPanel, {
    props: {
      entries: [{ id: 'abc1234', full_id: 'abc1234def', message, timestamp: '2026-12-01T10:00:00Z' }],
      loading: false,
      activeVersionId: null,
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
