import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import ManuscriptHead from './ManuscriptHead.vue'
import { useLocale } from '@/composables/useLocale'
import { getSettings } from '@/api/client'
import { formatDateTime } from '@/utils/time-format'

beforeEach(() => { vi.spyOn(console, 'warn') })
afterEach(() => {
  try { expect(console.warn).not.toHaveBeenCalled() }
  finally { vi.restoreAllMocks(); vi.unstubAllGlobals(); useLocale().setLocale(null); useLocale().setDateFormat(null) }
})

// Create a test instance of i18n
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

// Shared helper for all describe blocks
function makeProps(overrides: Partial<InstanceType<typeof ManuscriptHead>['$props']> = {}) {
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
    blockedTime: null,
    ...overrides,
  }
}

describe('ManuscriptHead — shell', () => {
  it('uses saved date preferences from the ordinary editor settings response on a cold load', async () => {
    const settings = {
      config: { title: 'Site', base_url: 'https://example.test', homepage_theme: 'vanilla-base', locale: 'en-GB', date_format: 'numeric', editor: {}, allow_custom_js: false, show_license_badge: false, show_license_footer: false },
      themes: [], runtime_settings: {},
    }
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(settings), { status: 200 }))
    vi.stubGlobal('fetch', fetchMock)
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    useLocale().setSiteConfig((await getSettings()).config)
    await w.vm.$nextTick()
    expect(w.get('[data-testid="head-dateline"]').text()).toContain('15/05/2026')
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(fetchMock).toHaveBeenCalledWith('/api/settings', expect.objectContaining({ credentials: 'include' }))
  })
  it('keeps malformed publication dates visible without inventing a formatted date', () => {
    const w = mount(ManuscriptHead, { props: makeProps({ publishedAt: 'not-a-date' }), global: { plugins: [i18n] } })
    expect(w.get('[data-testid="head-dateline"]').text()).toContain('not-a-date')
  })
  it('formats the publication date with the app locale and selected date style', () => {
    useLocale().setLocale('en-GB')
    useLocale().setDateFormat('numeric')
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.get('[data-testid="head-dateline"]').text()).toContain('15/05/2026')
  })
  it('renders #N kicker when postId is set', () => {
    // Breadcrumb (space/category) moved to TopBar; kicker carries only the post's #N identifier.
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="head-kicker"]').text()).toBe('#12')
  })

  it('omits kicker entirely when postId is null (new post)', () => {
    const w = mount(ManuscriptHead, { props: makeProps({ postId: null }), global: { plugins: [i18n] } })
    expect(w.find('[data-testid="head-kicker"]').exists()).toBe(false)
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
  })

  it.each([['draft', '--admin-muted'], ['published', '--admin-muted'], ['scheduled', '--admin-accent-text'], ['invalidPublishAt', '--admin-warning-text']] as const)('draws the status %s in %s', (status, token) => {
    const w = mount(ManuscriptHead, { props: makeProps({ status }), global: { plugins: [i18n] } })
    expect(w.get('.status').attributes('style')).toContain(`var(${token})`)
  })

  it('shows Schedule blocked with the time in place of the status', () => {
    const unreadable = mount(ManuscriptHead, { props: makeProps({ status: 'invalidPublishAt' }), global: { plugins: [i18n] } })
    expect(unreadable.get('.status').text()).toBe('INVALID PUBLISH TIME')
    const blockedTime = '2026-12-26T09:00:00Z'
    const w = mount(ManuscriptHead, { props: makeProps({ blockedTime }), global: { plugins: [i18n] } })
    const status = w.get('[data-testid="head-dateline"] .status')
    expect(status.text()).toBe(`Schedule blocked: ${formatDateTime(blockedTime, 'en')}`.toUpperCase())
  })

  it('does not duplicate the slug in the dateline', () => {
    // The slug lives in Settings > Identity; surfacing it next to the
    // title was redundant noise — title already shows the human form.
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    const dateline = w.find('[data-testid="head-dateline"]').text()
    expect(dateline.toLowerCase()).not.toContain('borrow-checking-music')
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

describe('ManuscriptHead — chips', () => {
  it('renders each tag as a chip', () => {
    const w = mount(ManuscriptHead, { props: makeProps({ tags: ['rust', 'craft'] }), global: { plugins: [i18n] } })
    const chips = w.findAll('[data-testid^="head-chip-"]').filter(el => {
      const t = el.attributes('data-testid') || ''
      return t === 'head-chip-rust' || t === 'head-chip-craft'
    })
    expect(chips).toHaveLength(2)
    expect(chips[0]!.text()).toContain('rust')
    expect(chips[1]!.text()).toContain('craft')
  })

  it('clicking × on a chip emits update:tags without that tag', async () => {
    const w = mount(ManuscriptHead, { props: makeProps({ tags: ['rust', 'craft'] }), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-chip-remove-rust"]').trigger('click')
    expect(w.emitted('update:tags')?.[0]).toEqual([['craft']])
  })

  it('clicking + chip exposes input', async () => {
    const w = mount(ManuscriptHead, { props: makeProps({ tags: [] }), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-chip-add"]').trigger('click')
    expect(w.find('[data-testid="head-chip-input"]').exists()).toBe(true)
  })

  it('typing new tag and pressing Enter emits update:tags with the new tag appended', async () => {
    const w = mount(ManuscriptHead, { props: makeProps({ tags: ['rust'] }), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-chip-add"]').trigger('click')
    const input = w.find('[data-testid="head-chip-input"]')
    await input.setValue('async')
    await input.trigger('keydown.enter')
    expect(w.emitted('update:tags')?.[0]).toEqual([['rust', 'async']])
  })

  it('Escape dismisses input without emitting', async () => {
    const w = mount(ManuscriptHead, { props: makeProps({ tags: ['rust'] }), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-chip-add"]').trigger('click')
    const input = w.find('[data-testid="head-chip-input"]')
    await input.setValue('discarded')
    await input.trigger('keydown.escape')
    expect(w.emitted('update:tags')).toBeUndefined()
    expect(w.find('[data-testid="head-chip-input"]').exists()).toBe(false)
  })
})

describe('ManuscriptHead — ⋯ menu', () => {
  it('clicking ⋯ opens menu', async () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-menu-trigger"]').trigger('click')
    expect(w.find('[data-testid="head-menu-duplicate"]').exists()).toBe(true)
    expect(w.find('[data-testid="head-menu-delete"]').exists()).toBe(true)
  })

  it('Duplicate emits duplicate event', async () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-menu-trigger"]').trigger('click')
    await w.find('[data-testid="head-menu-duplicate"]').trigger('click')
    expect(w.emitted('duplicate')).toHaveLength(1)
  })

  it('Delete emits delete event', async () => {
    const w = mount(ManuscriptHead, { props: makeProps(), global: { plugins: [i18n] } })
    await w.find('[data-testid="head-menu-trigger"]').trigger('click')
    await w.find('[data-testid="head-menu-delete"]').trigger('click')
    expect(w.emitted('delete')).toHaveLength(1)
  })
})
