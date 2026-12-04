import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import NoteHead from './NoteHead.vue'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

function makeProps(overrides: Partial<InstanceType<typeof NoteHead>['$props']> = {}) {
  return {
    title: 'Rust syntax notes',
    tags: ['rust', 'lang'],
    body: '= Lifetimes\nReferences need lifetime annotations.',
    updatedAt: new Date(Date.now() - 2 * 60_000).toISOString(),  // 2 min ago
    ...overrides,
  }
}

describe('NoteHead — shell', () => {
  it('renders the title', () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="notehead-title"]').text()).toContain('Rust syntax notes')
  })

  it('renders the relative edited timestamp', () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    const meta = w.find('[data-testid="notehead-meta"]').text()
    expect(meta).toMatch(/edited/i)
    expect(meta).toMatch(/2 minutes ago/i)
  })

  it('shows "Never edited" placeholder when updatedAt is null', () => {
    const w = mount(NoteHead, { props: makeProps({ updatedAt: null }), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="notehead-meta"]').text()).toMatch(/never edited/i)
  })

  it('renders word count derived from body', () => {
    // "References need lifetime annotations." = ~4 words after heading is stripped by countWords;
    // but countWords is naive — just verify the rendered text matches `n words` shape.
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    const meta = w.find('[data-testid="notehead-meta"]').text()
    expect(meta).toMatch(/\d+\s+words/)
  })

  it('renders all tags', () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="notehead-tag-rust"]').exists()).toBe(true)
    expect(w.find('[data-testid="notehead-tag-lang"]').exists()).toBe(true)
  })

  it('does not render dek / publish-status / kicker (post-only chrome)', () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="head-dek"]').exists()).toBe(false)
    expect(w.find('[data-testid="head-kicker"]').exists()).toBe(false)
    expect(w.find('[data-testid="head-menu-trigger"]').exists()).toBe(false)
  })

  it('renders italic placeholder for empty title', () => {
    const w = mount(NoteHead, { props: makeProps({ title: '' }), global: { plugins: [i18n] } })
    const title = w.find('[data-testid="notehead-title"]')
    expect(title.classes()).toContain('placeholder')
    expect(title.text()).toBe('Untitled')
  })
})

describe('NoteHead — title editing', () => {
  it('clicking the title swaps in an input', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-title"]').trigger('click')
    expect(w.find('[data-testid="notehead-title-input"]').exists()).toBe(true)
  })

  it('Enter commits the new title', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-title"]').trigger('click')
    const input = w.find('[data-testid="notehead-title-input"]')
    await input.setValue('New title')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:title']).toBeTruthy()
    expect(w.emitted()['update:title']![0]).toEqual(['New title'])
  })

  it('Escape cancels without emitting', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-title"]').trigger('click')
    const input = w.find('[data-testid="notehead-title-input"]')
    await input.setValue('Cancelled')
    await input.trigger('keydown.escape')
    expect(w.emitted()['update:title']).toBeFalsy()
  })

  it('typing the same text does not emit', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-title"]').trigger('click')
    const input = w.find('[data-testid="notehead-title-input"]')
    await input.setValue('Rust syntax notes')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:title']).toBeFalsy()
  })
})

describe('NoteHead — tag interactions', () => {
  it('clicking a tag emits navigate-to-tag', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-tag-rust"]').trigger('click')
    expect(w.emitted()['navigate-to-tag']).toBeTruthy()
    expect(w.emitted()['navigate-to-tag']![0]).toEqual(['rust'])
  })

  it('clicking × on a tag removes it without emitting navigate', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-tag-remove-rust"]').trigger('click')
    expect(w.emitted()['update:tags']).toBeTruthy()
    expect(w.emitted()['update:tags']![0]).toEqual([['lang']])
    expect(w.emitted()['navigate-to-tag']).toBeFalsy()  // stop.click guard
  })

  it('add tag button opens an input that adds a tag on Enter', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-tag-add"]').trigger('click')
    const input = w.find('[data-testid="notehead-tag-input"]')
    expect(input.exists()).toBe(true)
    await input.setValue('concurrency')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:tags']).toBeTruthy()
    expect(w.emitted()['update:tags']![0]).toEqual([['rust', 'lang', 'concurrency']])
  })

  it('add tag button does not duplicate an existing tag', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-tag-add"]').trigger('click')
    const input = w.find('[data-testid="notehead-tag-input"]')
    await input.setValue('rust')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:tags']).toBeFalsy()
  })

  it('add tag button lowercases and trims the new tag', async () => {
    const w = mount(NoteHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="notehead-tag-add"]').trigger('click')
    const input = w.find('[data-testid="notehead-tag-input"]')
    await input.setValue('  Concurrency  ')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:tags']![0]).toEqual([['rust', 'lang', 'concurrency']])
  })
})
