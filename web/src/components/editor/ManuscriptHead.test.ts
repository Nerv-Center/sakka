import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import ManuscriptHead from './ManuscriptHead.vue'

// Create a test instance of i18n
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

// Shared helper for all describe blocks
function makeProps(overrides: Record<string, any> = {}) {
  return {
    postId: 12,
    space: 'drafts',
    category: 'essays',
    slug: 'borrow-checking-music',
    title: 'The Quiet Music of Borrow-Checking',
    summary: 'A short essay',
    tags: ['rust', 'craft'],
    publishedAt: '2026-05-15',
    wordCount: 1247,
    status: 'draft' as const,
    ...overrides,
  }
}

describe('ManuscriptHead — shell', () => {
  it('renders #N kicker with breadcrumb', () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="head-kicker"]').text()).toContain('#12')
    expect(w.find('[data-testid="head-kicker"]').text().toLowerCase()).toContain('drafts')
    expect(w.find('[data-testid="head-kicker"]').text().toLowerCase()).toContain('essays')
  })

  it('omits #N when postId is null (new post)', () => {
    const w = mount(ManuscriptHead, { props: makeProps({ postId: null }), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="head-kicker"]').text()).not.toContain('#')
  })

  it('renders title', () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="head-title"]').text()).toContain('The Quiet Music')
  })

  it('renders dek (summary)', () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="head-dek"]').text()).toContain('A short essay')
  })

  it('renders dateline with status', () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    const dateline = w.find('[data-testid="head-dateline"]').text()
    expect(dateline.toUpperCase()).toContain('DRAFT')
    expect(dateline).toContain('1,247')
    expect(dateline.toLowerCase()).toContain('borrow-checking-music')
  })
})

describe('ManuscriptHead — title editing', () => {
  it('click on title becomes editable input', async () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-title"]').trigger('click')
    expect(w.find('[data-testid="head-title-input"]').exists()).toBe(true)
  })

  it('Enter commits the new title', async () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-title"]').trigger('click')
    const input = w.find('[data-testid="head-title-input"]')
    await input.setValue('New Title')
    await input.trigger('keydown.enter')
    expect(w.emitted('update:title')?.[0]).toEqual(['New Title'])
  })

  it('Escape reverts without emitting', async () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-title"]').trigger('click')
    const input = w.find('[data-testid="head-title-input"]')
    await input.setValue('Discarded')
    await input.trigger('keydown.escape')
    expect(w.emitted('update:title')).toBeUndefined()
    expect(w.find('[data-testid="head-title-input"]').exists()).toBe(false)
  })

  it('blur commits the new title', async () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-title"]').trigger('click')
    const input = w.find('[data-testid="head-title-input"]')
    await input.setValue('Blurred Title')
    await input.trigger('blur')
    expect(w.emitted('update:title')?.[0]).toEqual(['Blurred Title'])
  })
})

describe('ManuscriptHead — dek editing', () => {
  it('click on dek becomes editable input', async () => {
    const w = mount(ManuscriptHead, { props: makeProps({ summary: 'X' }), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-dek"]').trigger('click')
    expect(w.find('[data-testid="head-dek-input"]').exists()).toBe(true)
  })

  it('Enter commits new dek', async () => {
    const w = mount(ManuscriptHead, { props: makeProps({ summary: 'X' }), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-dek"]').trigger('click')
    const input = w.find('[data-testid="head-dek-input"]')
    await input.setValue('New summary')
    await input.trigger('keydown.enter')
    expect(w.emitted('update:summary')?.[0]).toEqual(['New summary'])
  })

  it('Escape reverts dek', async () => {
    const w = mount(ManuscriptHead, { props: makeProps({ summary: 'X' }), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-dek"]').trigger('click')
    await w.find('[data-testid="head-dek-input"]').setValue('Discarded')
    await w.find('[data-testid="head-dek-input"]').trigger('keydown.escape')
    expect(w.emitted('update:summary')).toBeUndefined()
  })
})
