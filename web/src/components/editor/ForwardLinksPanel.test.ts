import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import ForwardLinksPanel from './ForwardLinksPanel.vue'
import type { ForwardLink } from '@/composables/useForwardLinks'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

const globalPlugins = { plugins: [i18n] }

function makeLinks(items: Array<{ slug: string; resolved: boolean }>): ForwardLink[] {
  return items
}

describe('ForwardLinksPanel — list rendering', () => {
  it('renders resolved and broken links with distinct classes', () => {
    const links = makeLinks([
      { slug: 'rust-syntax', resolved: true },
      { slug: 'missing-note', resolved: false },
    ])
    const w = mount(ForwardLinksPanel, {
      props: { links },
      global: globalPlugins,
    })
    const resolved = w.find('[data-testid="forward-link-rust-syntax"]')
    const broken   = w.find('[data-testid="forward-link-missing-note"]')
    expect(resolved.exists()).toBe(true)
    expect(resolved.classes()).not.toContain('broken')
    expect(broken.exists()).toBe(true)
    expect(broken.classes()).toContain('broken')
  })

  it('renders the slug text inside each row', () => {
    const links = makeLinks([{ slug: 'ownership', resolved: true }])
    const w = mount(ForwardLinksPanel, { props: { links }, global: globalPlugins })
    expect(w.find('[data-testid="forward-link-ownership"]').text()).toContain('ownership')
  })
})

describe('ForwardLinksPanel — empty state', () => {
  it('renders empty state when links is []', () => {
    const w = mount(ForwardLinksPanel, {
      props: { links: [] },
      global: globalPlugins,
    })
    expect(w.find('[data-testid="forward-links-empty"]').exists()).toBe(true)
    expect(w.find('[data-testid="forward-links-empty"]').text()).toContain('No links from this note')
  })
})

describe('ForwardLinksPanel — emits', () => {
  it('clicking a resolved link emits navigate with slug', async () => {
    const links = makeLinks([{ slug: 'rust-syntax', resolved: true }])
    const w = mount(ForwardLinksPanel, { props: { links }, global: globalPlugins })
    await w.find('[data-testid="forward-link-rust-syntax"]').trigger('click')
    expect(w.emitted()['navigate']).toBeTruthy()
    expect(w.emitted()['navigate']![0]).toEqual(['rust-syntax'])
    expect(w.emitted()['create-new']).toBeFalsy()
  })

  it('clicking a broken link emits create-new with slug', async () => {
    const links = makeLinks([{ slug: 'missing-note', resolved: false }])
    const w = mount(ForwardLinksPanel, { props: { links }, global: globalPlugins })
    await w.find('[data-testid="forward-link-missing-note"]').trigger('click')
    expect(w.emitted()['create-new']).toBeTruthy()
    expect(w.emitted()['create-new']![0]).toEqual(['missing-note'])
    expect(w.emitted()['navigate']).toBeFalsy()
  })
})
