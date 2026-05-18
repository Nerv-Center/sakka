import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import BacklinksPanel from './BacklinksPanel.vue'
import { highlightWikilink } from '@/utils/highlight-wikilink'
import type { BacklinkRef } from '@/api/types'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

const globalPlugins = { plugins: [i18n] }

function makeBacklinks(overrides: Partial<BacklinkRef>[] = []): BacklinkRef[] {
  return overrides.map((o, i) => ({
    slug: `note-${i}`,
    title: `Note ${i}`,
    category_slug: `cat-${i}`,
    context_snippet: null,
    ...o,
  }))
}

// ── Component rendering ─────────────────────────────────────────────────────

describe('BacklinksPanel — list', () => {
  it('renders all backlinks when non-empty', () => {
    const bls = makeBacklinks([
      { slug: 'ownership', title: 'Ownership', category_slug: 'rust' },
      { slug: 'lifetimes', title: 'Lifetimes', category_slug: 'rust' },
    ])
    const w = mount(BacklinksPanel, {
      props: { backlinks: bls, currentSlug: 'rust-syntax' },
      global: globalPlugins,
    })
    expect(w.find('[data-testid="backlink-row-ownership"]').exists()).toBe(true)
    expect(w.find('[data-testid="backlink-row-lifetimes"]').exists()).toBe(true)
  })

  it('renders title and snippet when snippet is provided', () => {
    const bls = makeBacklinks([{
      slug: 'ownership',
      title: 'Ownership',
      category_slug: 'rust',
      context_snippet: 'see [[rust-syntax]] for details',
    }])
    const w = mount(BacklinksPanel, {
      props: { backlinks: bls, currentSlug: 'rust-syntax' },
      global: globalPlugins,
    })
    const row = w.find('[data-testid="backlink-row-ownership"]')
    expect(row.find('.backlink-title').text()).toBe('Ownership')
    expect(row.find('.backlink-snippet').exists()).toBe(true)
  })
})

describe('BacklinksPanel — empty state', () => {
  it('renders empty state when given []', () => {
    const w = mount(BacklinksPanel, {
      props: { backlinks: [], currentSlug: 'rust-syntax' },
      global: globalPlugins,
    })
    expect(w.find('[data-testid="backlinks-empty"]').exists()).toBe(true)
    expect(w.find('[data-testid="backlinks-empty"]').text()).toContain('No incoming links')
  })
})

describe('BacklinksPanel — loading', () => {
  it('renders loading skeleton rows when loading=true', () => {
    const w = mount(BacklinksPanel, {
      props: { backlinks: [], loading: true, currentSlug: 'rust-syntax' },
      global: globalPlugins,
    })
    const skels = w.findAll('[data-testid="backlinks-skeleton"]')
    expect(skels).toHaveLength(3)
    // No empty state should be visible
    expect(w.find('[data-testid="backlinks-empty"]').exists()).toBe(false)
  })
})

describe('BacklinksPanel — error state', () => {
  it('renders error message when error prop is set', () => {
    const w = mount(BacklinksPanel, {
      props: { backlinks: [], error: 'network error', currentSlug: 'rust-syntax' },
      global: globalPlugins,
    })
    expect(w.find('[data-testid="backlinks-error"]').exists()).toBe(true)
  })

  it('clicking Retry emits retry event', async () => {
    const w = mount(BacklinksPanel, {
      props: { backlinks: [], error: 'network error', currentSlug: 'rust-syntax' },
      global: globalPlugins,
    })
    await w.find('[data-testid="backlinks-retry"]').trigger('click')
    expect(w.emitted()['retry']).toBeTruthy()
  })
})

describe('BacklinksPanel — navigate emit', () => {
  it('clicking a backlink row emits navigate with (slug, categorySlug)', async () => {
    const bls = makeBacklinks([{ slug: 'ownership', category_slug: 'rust' }])
    const w = mount(BacklinksPanel, {
      props: { backlinks: bls, currentSlug: 'rust-syntax' },
      global: globalPlugins,
    })
    await w.find('[data-testid="backlink-row-ownership"]').trigger('click')
    expect(w.emitted()['navigate']).toBeTruthy()
    expect(w.emitted()['navigate']![0]).toEqual(['ownership', 'rust'])
  })
})

// ── highlightWikilink unit tests ────────────────────────────────────────────

describe('highlightWikilink', () => {
  it('wraps [[slug]] in <mark>', () => {
    const result = highlightWikilink('see [[rust-syntax]] here', 'rust-syntax')
    expect(result).toContain('<mark>[[rust-syntax]]</mark>')
    expect(result).toContain('see ')
    expect(result).toContain(' here')
  })

  it('wraps [[slug|custom text]] (pipe form) in <mark>', () => {
    const result = highlightWikilink('see [[rust-syntax|Rust]] here', 'rust-syntax')
    expect(result).toContain('<mark>[[rust-syntax|Rust]]</mark>')
  })

  it('handles slugs containing regex-special characters', () => {
    const result = highlightWikilink('see [[c++]] here', 'c++')
    expect(result).toContain('<mark>[[c++]]</mark>')
  })

  it('escapes HTML in the snippet before highlighting (injection guard)', () => {
    const snippet = '<script>alert(1)</script> [[rust-syntax]]'
    const result = highlightWikilink(snippet, 'rust-syntax')
    // The <script> tag must be entity-escaped
    expect(result).not.toContain('<script>')
    expect(result).toContain('&lt;script&gt;')
    // The wikilink still gets highlighted
    expect(result).toContain('<mark>[[rust-syntax]]</mark>')
  })

  it('does not alter text that has no matching wikilink', () => {
    const result = highlightWikilink('some plain text', 'rust-syntax')
    expect(result).toBe('some plain text')
  })

  it('handles multiple occurrences of the same wikilink', () => {
    const result = highlightWikilink('[[rust-syntax]] and [[rust-syntax]]', 'rust-syntax')
    const count = (result.match(/<mark>/g) ?? []).length
    expect(count).toBe(2)
  })
})
