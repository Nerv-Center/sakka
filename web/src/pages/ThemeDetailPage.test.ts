import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, describe, expect, it, onTestFinished, vi } from 'vitest'
import { reactive } from 'vue'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

const route = vi.hoisted(() => ({ value: null as null | { params: { slug: string } } }))
const push = vi.hoisted(() => vi.fn())
vi.mock('vue-router', () => ({
  useRoute: () => route.value,
  useRouter: () => ({ push }),
}))

vi.mock('@/api/theme-manifest', () => ({ getThemeManifest: vi.fn(async () => null) }))
vi.mock('@/api/client', () => ({
  getThemeOverrides: vi.fn(async () => ({ base: {}, base_dark: {}, scopes: [] })),
  getThemeAssignments: vi.fn(async () => [['default', 'vanilla-base']]),
  listComponents: vi.fn(async () => []),
  getComponentConfig: vi.fn(),
  updateComponentConfig: vi.fn(),
  putThemeTokens: vi.fn(),
  setThemeAssignment: vi.fn(),
  deleteTheme: vi.fn(),
  exportTheme: vi.fn(),
  createTheme: vi.fn(),
  waitForBuild: vi.fn(),
  getSettings: vi.fn(async () => ({ config: { homepage_theme: 'vanilla-base', default_theme: 'harbour' } })),
}))

import { getThemeManifest } from '@/api/theme-manifest'
import { createTheme, getComponentConfig, getThemeOverrides, listComponents, waitForBuild } from '@/api/client'
import ThemeDetailPage from './ThemeDetailPage.vue'

enableAutoUnmount(afterEach)

async function render() {
  route.value = reactive({ params: { slug: 'harbour' } })
  push.mockClear()
  push.mockImplementation(async (path: string) => { route.value!.params.slug = path.split('/').pop()! })
  const wrapper = mount(ThemeDetailPage, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { AssignThemeModal: true, RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' } },
  } })
  await flushPromises()
  return wrapper
}

async function duplicate(wrapper: Awaited<ReturnType<typeof render>>) {
  vi.stubGlobal('prompt', vi.fn(() => 'harbour-copy'))
  onTestFinished(() => { vi.unstubAllGlobals() })
  await wrapper.get('button[title="Duplicate"]').trigger('click')
  await flushPromises()
}

it('prints the component override count once', async () => {
  vi.mocked(listComponents).mockResolvedValueOnce([{ name: 'header', label: 'Header' }] as never)
  vi.mocked(getComponentConfig).mockResolvedValueOnce({ sources: { sticky: 'instance' } } as never)
  const wrapper = await render()
  expect(wrapper.get('[data-testid="chrome-overrides"] .chrome-head').text()).toBe('1 component override')
})

it('draws the component override count as the amber Badge', async () => {
  vi.mocked(listComponents).mockResolvedValueOnce([{ name: 'header', label: 'Header' }] as never)
  vi.mocked(getComponentConfig).mockResolvedValueOnce({ sources: { sticky: 'instance' } } as never)
  const wrapper = await render()
  expect(wrapper.get('[data-testid="chrome-overrides"] .chrome-head [class*="badge--"]').classes()).toContain('badge--amber')
})

it('colours the homepage scope tile for dark mode and both high contrast modes', () => {
  // The tile uses Badge's teal colours; a fixed light tile would stay pastel in dark mode.
  const source = readFileSync(join(__dirname, 'ThemeDetailPage.vue'), 'utf8')
  const rules = [...source.matchAll(/^(.*\.ico\.homepage)\s*\{([^}]*)\}/gm)].map(([, selector, body]) => [selector!.trim(), body!.includes('color:')])
  expect(rules).toEqual([
    ['.ico.homepage', true],
    ['[data-admin-theme="dark"] .ico.homepage', true],
    ['[data-contrast="high"][data-admin-theme="light"] .ico.homepage', true],
    ['[data-contrast="high"][data-admin-theme="dark"] .ico.homepage', true],
  ])
})

it('links the Portal tile to the site home Portal', async () => {
  const wrapper = await render()
  expect(wrapper.get('[data-testid="theme-tool-portal"]').attributes('href')).toBe('/admin/portal')
})

describe('theme page identity', () => {
  it('shows the thumbnail and palette in the colours saved for all pages', async () => {
    vi.mocked(getThemeOverrides).mockResolvedValueOnce({
      base: { 'color.paper': '#fafafa', 'color.ink': '#222222', 'color.accent': '#2563eb', 'color.rule': '#e5e5e5' }, base_dark: {},
      scopes: [
        { scope: 'default', name: 'Site-wide', kind: 'site', overrides: { 'color.paper': '#ffeedd', 'color.accent': '#c2410c' } },
        { scope: 'space.anime', name: 'Anime', kind: 'space', overrides: { 'color.paper': '#000000' } },
      ],
    } as never)
    const wrapper = await render()
    const colour = (el: { element: Element }) => (el.element as HTMLElement).style.background
    expect(wrapper.findAll('.palette .sw').map(colour)).toEqual(['#ffeedd', '#222222', '#c2410c', '#e5e5e5'])
    expect(colour(wrapper.get('.thumb'))).toBe('#ffeedd')
    expect(colour(wrapper.get('.thumb-body .th'))).toBe('#c2410c')
  })
})

describe('theme page Duplicate', () => {
  it('opens the copy even when its rebuild fails, and shows the failure there', async () => {
    vi.mocked(createTheme).mockResolvedValueOnce({ slug: 'harbour-copy', templates: [], build_id: 'build-9' })
    vi.mocked(waitForBuild).mockRejectedValueOnce(new Error('Build failed. Check the server logs.'))
    const wrapper = await render()

    await duplicate(wrapper)

    expect(push).toHaveBeenCalledWith('/admin/themes/harbour-copy')
    expect(getThemeOverrides).toHaveBeenLastCalledWith('harbour-copy')
    expect(wrapper.text()).toContain('Build failed. Check the server logs.')
    expect(wrapper.text()).not.toContain('Could not duplicate theme')
  })

  it('stays and shows the error when the copy is not created', async () => {
    vi.mocked(createTheme).mockRejectedValueOnce(new Error('Theme already exists'))
    const wrapper = await render()

    await duplicate(wrapper)

    expect(push).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('Theme already exists')
  })
})

/** Buttons whose name (text, title or aria-label) mentions "default". */
function defaultButtons(wrapper: VueWrapper) {
  return wrapper.findAll('button').filter(b =>
    [b.text(), b.attributes('title'), b.attributes('aria-label')].some(name => /default/i.test(name ?? '')))
}

describe('theme page site default', () => {
  it('has no Make default action and labels the site default theme', async () => {
    const wrapper = await render()
    expect(defaultButtons(wrapper)).toHaveLength(0)
    const label = wrapper.findAll('a.site-default')
    expect(label.map(a => [a.text(), a.attributes('href')])).toEqual([['Instance default', '/admin/settings/appearance']])
  })
})

describe('theme page header', () => {
  it('labels the assign button Assign theme', async () => {
    const wrapper = await render()
    expect(wrapper.get('button.assign-btn').text()).toBe('Assign theme')
  })
})

describe('theme page applied-to rows', () => {
  it('labels the base row All pages without a raw id, and shows each override by its editable label', async () => {
    vi.mocked(getThemeOverrides).mockResolvedValueOnce({
      base: { 'color.paper': '#fff' }, base_dark: {},
      scopes: [
        { scope: 'default', name: 'Site default', kind: 'site', overrides: { 'color.paper': '#eee', 'type.font-body': 'Georgia', 'type.line-height': '1.6' } },
        { scope: 'space.anime', name: 'Anime', kind: 'space', overrides: {} },
      ],
    } as never)
    vi.mocked(getThemeManifest).mockResolvedValueOnce({
      editable: { 'color.paper': { control: 'color', label: 'Background' }, 'type.font-body': { control: 'select', label: 'Body font' } },
    } as never)
    const wrapper = await render()

    const rows = wrapper.findAll('.row')
    expect(rows[0]!.find('.row-sub').text()).toBe('All pages')
    expect(rows[0]!.find('.pill').exists()).toBe(false)
    expect(rows[1]!.find('.row-sub .pill').text()).toBe('space.anime')
    expect(rows[0]!.findAll('.tk').map(n => n.text())).toEqual(['Background', 'Body font', 'Line height'])
    expect(wrapper.text()).not.toContain('·')
  })
})
