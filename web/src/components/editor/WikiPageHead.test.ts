import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import WikiPageHead from './WikiPageHead.vue'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

interface Contributor { username: string; displayName: string | null }
interface Crumb { slug: string; label: string; current?: boolean }

function makeProps(overrides: Record<string, unknown> = {}) {
  return {
    title: 'Getting started with Sakka',
    tags: ['guide', 'onboarding'],
    body: '= Introduction\nThis is a wiki page.',
    updatedAt: new Date(Date.now() - 2 * 60_000).toISOString(),  // 2 min ago
    editedBy: null as Contributor | null,
    contributors: [] as Contributor[],
    breadcrumbs: [] as Crumb[],
    ...overrides,
  }
}

describe('WikiPageHead — shell', () => {
  it('renders the title', () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="wikihead-title"]').text()).toContain('Getting started with Sakka')
  })

  it('renders the relative edited timestamp', () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    const meta = w.find('[data-testid="wikihead-meta"]').text()
    expect(meta).toMatch(/edited/i)
  })

  it('shows "not saved yet" placeholder when updatedAt is null', () => {
    const w = mount(WikiPageHead, { props: makeProps({ updatedAt: null }), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="wikihead-meta"]').text()).toMatch(/not saved yet/i)
  })

  it('renders word count derived from body', () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="wikihead-meta"]').text()).toMatch(/\d+\s+words/)
  })

  it('renders all tags', () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="wikihead-tag-guide"]').exists()).toBe(true)
    expect(w.find('[data-testid="wikihead-tag-onboarding"]').exists()).toBe(true)
  })

  it('renders italic placeholder for empty title', () => {
    const w = mount(WikiPageHead, { props: makeProps({ title: '' }), global: { plugins: [i18n] } })
    const title = w.find('[data-testid="wikihead-title"]')
    expect(title.classes()).toContain('placeholder')
    expect(title.text()).toBe('Untitled wiki page')
  })

  it('does not render dek / publish-status / menu (post-only chrome)', () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="head-dek"]').exists()).toBe(false)
    expect(w.find('[data-testid="head-kicker"]').exists()).toBe(false)
    expect(w.find('[data-testid="head-menu-trigger"]').exists()).toBe(false)
  })
})

describe('WikiPageHead — breadcrumbs', () => {
  it('hides the crumbs row for a top-level page (no breadcrumbs)', () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    // Top-level pages have no ancestor chain; the row is hidden rather than
    // showing a lone crumb that duplicates the title.
    expect(w.find('[data-testid="wikihead-crumbs"]').exists()).toBe(false)
  })

  it('renders breadcrumb chain when crumbs are provided (phase-2 forward-compat)', () => {
    const w = mount(WikiPageHead, {
      props: makeProps({
        breadcrumbs: [
          { slug: 'docs',     label: 'Docs' },
          { slug: 'api',      label: 'API' },
          { slug: 'sessions', label: 'Sessions', current: true },
        ],
      }),
      global: { plugins: [i18n] },
    })
    const crumbs = w.find('[data-testid="wikihead-crumbs"]')
    expect(crumbs.classes()).not.toContain('placeholder')
    expect(crumbs.text()).toContain('Docs')
    expect(crumbs.text()).toContain('API')
    expect(crumbs.text()).toContain('Sessions')
    expect(w.find('[data-testid="wikihead-crumb-sessions"]').classes()).toContain('current')
  })

  it('emits navigate-to-crumb when a non-current crumb is clicked', async () => {
    const w = mount(WikiPageHead, {
      props: makeProps({
        breadcrumbs: [
          { slug: 'docs', label: 'Docs' },
          { slug: 'api',  label: 'API', current: true },
        ],
      }),
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="wikihead-crumb-docs"]').trigger('click')
    expect(w.emitted()['navigate-to-crumb']).toBeTruthy()
    expect(w.emitted()['navigate-to-crumb']![0]).toEqual(['docs'])
  })

  it('does not emit navigate-to-crumb for the current crumb', async () => {
    const w = mount(WikiPageHead, {
      props: makeProps({
        breadcrumbs: [
          { slug: 'docs', label: 'Docs', current: true },
        ],
      }),
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="wikihead-crumb-docs"]').trigger('click')
    expect(w.emitted()['navigate-to-crumb']).toBeFalsy()
  })
})

describe('WikiPageHead — contributors', () => {
  it('renders nothing in the contributor slot when contributors is empty', () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="wikihead-contributors"]').exists()).toBe(false)
  })

  it('renders an avatar per contributor (up to 4)', () => {
    const w = mount(WikiPageHead, {
      props: makeProps({
        contributors: [
          { username: 'alice', displayName: 'Alice Liu' },
          { username: 'bob',   displayName: 'Bob Tan' },
          { username: 'carla', displayName: null },
        ],
      }),
      global: { plugins: [i18n] },
    })
    expect(w.find('[data-testid="wikihead-contributors"]').exists()).toBe(true)
    expect(w.find('[data-testid="wikihead-contrib-alice"]').text()).toBe('AL')
    expect(w.find('[data-testid="wikihead-contrib-bob"]').text()).toBe('BO')
    // carla has no displayName — falls back to username initials
    expect(w.find('[data-testid="wikihead-contrib-carla"]').text()).toBe('CA')
  })

  it('collapses contributors beyond 4 into a +N chip', () => {
    const w = mount(WikiPageHead, {
      props: makeProps({
        contributors: [
          { username: 'a', displayName: 'A' },
          { username: 'b', displayName: 'B' },
          { username: 'c', displayName: 'C' },
          { username: 'd', displayName: 'D' },
          { username: 'e', displayName: 'E' },
          { username: 'f', displayName: 'F' },
          { username: 'g', displayName: 'G' },
        ],
      }),
      global: { plugins: [i18n] },
    })
    expect(w.find('[data-testid="wikihead-contrib-a"]').exists()).toBe(true)
    expect(w.find('[data-testid="wikihead-contrib-d"]').exists()).toBe(true)
    expect(w.find('[data-testid="wikihead-contrib-e"]').exists()).toBe(false)
    const more = w.find('[data-testid="wikihead-contrib-more"]')
    expect(more.exists()).toBe(true)
    expect(more.text()).toBe('+3')
  })

  it('emits navigate-to-author with the username when an avatar is clicked', async () => {
    const w = mount(WikiPageHead, {
      props: makeProps({
        contributors: [
          { username: 'alice', displayName: 'Alice Liu' },
        ],
      }),
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="wikihead-contrib-alice"]').trigger('click')
    expect(w.emitted()['navigate-to-author']).toBeTruthy()
    expect(w.emitted()['navigate-to-author']![0]).toEqual(['alice'])
  })
})

describe('WikiPageHead — edited-by link', () => {
  it('does not render the "by author" link when editedBy is null', () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="wikihead-edited-by"]').exists()).toBe(false)
  })

  it('renders the "by author" link when editedBy is provided', () => {
    const w = mount(WikiPageHead, {
      props: makeProps({ editedBy: { username: 'alice', displayName: 'Alice Liu' } }),
      global: { plugins: [i18n] },
    })
    const link = w.find('[data-testid="wikihead-edited-by"]')
    expect(link.exists()).toBe(true)
    expect(link.text()).toContain('Alice Liu')
  })

  it('falls back to username when the editor has no displayName', () => {
    const w = mount(WikiPageHead, {
      props: makeProps({ editedBy: { username: 'alice', displayName: null } }),
      global: { plugins: [i18n] },
    })
    expect(w.find('[data-testid="wikihead-edited-by"]').text()).toContain('alice')
  })

  it('falls back to username when displayName is empty string', () => {
    const w = mount(WikiPageHead, {
      props: makeProps({
        editedBy: { username: 'alice@my-sakka.example.com', displayName: '' },
      }),
      global: { plugins: [i18n] },
    })
    // The label should be the username, NOT an empty string.
    expect(w.find('[data-testid="wikihead-edited-by"]').text()).toContain('alice@my-sakka.example.com')
  })

  it('emits navigate-to-author when the editor link is clicked', async () => {
    const w = mount(WikiPageHead, {
      props: makeProps({ editedBy: { username: 'alice', displayName: 'Alice Liu' } }),
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="wikihead-edited-by"]').trigger('click')
    expect(w.emitted()['navigate-to-author']).toBeTruthy()
    expect(w.emitted()['navigate-to-author']![0]).toEqual(['alice'])
  })

  it('emits navigate-to-author with the identity (not display name) when edited-by link is clicked', async () => {
    const w = mount(WikiPageHead, {
      props: makeProps({
        editedBy: { username: 'alice@my-sakka.example.com', displayName: 'Alice Liu' },
      }),
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="wikihead-edited-by"]').trigger('click')
    // The emit should carry the identity (username), not the display name.
    expect(w.emitted('navigate-to-author')?.[0]).toEqual(['alice@my-sakka.example.com'])
  })
})

describe('WikiPageHead — title editing', () => {
  it('clicking the title swaps in an input', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-title"]').trigger('click')
    expect(w.find('[data-testid="wikihead-title-input"]').exists()).toBe(true)
  })

  it('Enter commits the new title', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-title"]').trigger('click')
    const input = w.find('[data-testid="wikihead-title-input"]')
    await input.setValue('Sessions')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:title']).toBeTruthy()
    expect(w.emitted()['update:title']![0]).toEqual(['Sessions'])
  })

  it('Escape cancels without emitting', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-title"]').trigger('click')
    const input = w.find('[data-testid="wikihead-title-input"]')
    await input.setValue('Cancelled')
    await input.trigger('keydown.escape')
    expect(w.emitted()['update:title']).toBeFalsy()
  })

  it('typing the same text does not emit', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-title"]').trigger('click')
    const input = w.find('[data-testid="wikihead-title-input"]')
    await input.setValue('Getting started with Sakka')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:title']).toBeFalsy()
  })
})

describe('WikiPageHead — tag interactions', () => {
  it('clicking a tag emits navigate-to-tag', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-tag-guide"]').trigger('click')
    expect(w.emitted()['navigate-to-tag']).toBeTruthy()
    expect(w.emitted()['navigate-to-tag']![0]).toEqual(['guide'])
  })

  it('clicking × on a tag removes it without emitting navigate', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-tag-remove-guide"]').trigger('click')
    expect(w.emitted()['update:tags']).toBeTruthy()
    expect(w.emitted()['update:tags']![0]).toEqual([['onboarding']])
    expect(w.emitted()['navigate-to-tag']).toBeFalsy()
  })

  it('add tag button opens an input that adds a tag on Enter', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-tag-add"]').trigger('click')
    const input = w.find('[data-testid="wikihead-tag-input"]')
    expect(input.exists()).toBe(true)
    await input.setValue('reference')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:tags']).toBeTruthy()
    expect(w.emitted()['update:tags']![0]).toEqual([['guide', 'onboarding', 'reference']])
  })

  it('add tag button does not duplicate an existing tag', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-tag-add"]').trigger('click')
    const input = w.find('[data-testid="wikihead-tag-input"]')
    await input.setValue('guide')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:tags']).toBeFalsy()
  })

  it('add tag button lowercases and trims the new tag', async () => {
    const w = mount(WikiPageHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="wikihead-tag-add"]').trigger('click')
    const input = w.find('[data-testid="wikihead-tag-input"]')
    await input.setValue('  Reference  ')
    await input.trigger('keydown.enter')
    expect(w.emitted()['update:tags']![0]).toEqual([['guide', 'onboarding', 'reference']])
  })
})
