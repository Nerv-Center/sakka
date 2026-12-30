import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'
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
import { createTheme, deleteTheme, exportTheme, getComponentConfig, getSettings, getThemeOverrides, listComponents, putThemeTokens, updateComponentConfig, waitForBuild } from '@/api/client'
import BaseModal from '@/components/ui/BaseModal.vue'
import AssignThemeModal from '@/components/theme/AssignThemeModal.vue'
import { HttpError } from '@/api/http-error'
import { deferred } from '@/composables/visual-post/test-fixtures'
import ThemeDetailPage from './ThemeDetailPage.vue'

enableAutoUnmount(afterEach)

async function render(attachTo?: HTMLElement) {
  route.value = reactive({ params: { slug: 'harbour' } })
  push.mockClear()
  push.mockImplementation(async (path: string) => { route.value!.params.slug = path.split('/').pop()! })
  const wrapper = mount(ThemeDetailPage, { attachTo, global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { teleport: true, AssignThemeModal: true, RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' } },
  } })
  await flushPromises()
  return wrapper
}

async function duplicate(wrapper: Awaited<ReturnType<typeof render>>) {
  await wrapper.get('button[title="Duplicate"]').trigger('click')
  await wrapper.getComponent(BaseModal).get('form').trigger('submit')
  await flushPromises()
}

it('prints the component override count once', async () => {
  vi.mocked(listComponents).mockResolvedValueOnce([{ name: 'header', label: 'Header' }] as never)
  vi.mocked(getComponentConfig).mockResolvedValueOnce({ sources: { sticky: 'instance' } } as never)
  const wrapper = await render()
  expect(wrapper.get('[data-testid="chrome-overrides"] .chrome-head').text()).toBe('1 component override')
})

describe('theme page component overrides', () => {
  const overridden = { sources: { sticky: 'instance' } } as never
  const panel = (wrapper: VueWrapper) => wrapper.find('[data-testid="chrome-overrides"]')
  afterEach(() => {
    for (const mock of [listComponents, getComponentConfig, updateComponentConfig, getSettings]) vi.mocked(mock).mockReset()
  })

  async function renderOverridden() {
    vi.mocked(listComponents).mockResolvedValue([{ name: 'header', label: 'Header' }] as never)
    vi.mocked(getComponentConfig).mockResolvedValue(overridden)
    return await render()
  }
  const reset = async (wrapper: VueWrapper) => {
    await panel(wrapper).get('button').trigger('click')
    await flushPromises()
  }

  it('stay listed, with the error, when loading them again fails', async () => {
    const wrapper = await renderOverridden()
    vi.mocked(getComponentConfig).mockRejectedValue(new Error('server unreachable'))
    await wrapper.get('button.assign-btn').trigger('click')
    wrapper.getComponent(AssignThemeModal).vm.$emit('changed')
    await flushPromises()
    expect(panel(wrapper).exists()).toBe(true)
    expect(wrapper.text()).toContain('server unreachable')
  })

  it('leave the list with their reset, even when the reload after it fails', async () => {
    const wrapper = await renderOverridden()
    vi.mocked(getSettings).mockRejectedValueOnce(new Error('settings unreachable'))
    await reset(wrapper)
    expect(panel(wrapper).exists()).toBe(false)
  })

  it('give the focus to the theme name when the reset button goes', async () => {
    vi.mocked(listComponents).mockResolvedValueOnce([{ name: 'header', label: 'Header' }] as never).mockResolvedValue([])
    vi.mocked(getComponentConfig).mockResolvedValue(overridden)
    const wrapper = await render(document.body)
    panel(wrapper).get<HTMLElement>('button').element.focus()
    await reset(wrapper)
    expect(document.activeElement?.textContent).toBe('harbour')
  })

  it('report a failed reset only on the page of their theme', async () => {
    const wrapper = await renderOverridden()
    const answer = deferred<never>()
    vi.mocked(updateComponentConfig).mockReturnValueOnce(answer.promise)
    await reset(wrapper)
    route.value!.params.slug = 'other'
    await flushPromises()
    expect(panel(wrapper).get('button').attributes('disabled')).toBeUndefined()
    answer.reject(new Error('disk full'))
    await flushPromises()
    expect(wrapper.text()).not.toContain('disk full')
  })
})

it('keeps component overrides reset when an older reload answers later', async () => {
  const overridden = { sources: { sticky: 'instance' } } as never
  vi.mocked(listComponents).mockResolvedValueOnce([{ name: 'header', label: 'Header' }] as never)
    .mockResolvedValueOnce([{ name: 'header', label: 'Header' }] as never)
  vi.mocked(getComponentConfig).mockResolvedValueOnce(overridden)
  const wrapper = await render()
  // A reload that read the overrides before the reset and answers after it.
  const older = deferred<never>()
  vi.mocked(getComponentConfig).mockReturnValueOnce(older.promise)
  await wrapper.get('button.assign-btn').trigger('click')
  wrapper.getComponent(AssignThemeModal).vm.$emit('changed')
  await flushPromises()
  vi.mocked(getComponentConfig).mockResolvedValue({ sources: {} } as never)
  await wrapper.get('[data-testid="chrome-overrides"] button').trigger('click')
  await flushPromises()
  expect(updateComponentConfig).toHaveBeenCalledWith('header', { reset: ['sticky'] }, 'harbour')
  older.resolve(overridden)
  await flushPromises()
  expect(wrapper.find('[data-testid="chrome-overrides"]').exists()).toBe(false)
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
        { scope: 'default', name: 'Site-wide', kind: 'site', overrides: { 'color.paper': '#ffeedd', 'color.accent': '#c2410c' }, overridesDark: {} },
        { scope: 'space.anime', name: 'Anime', kind: 'space', overrides: { 'color.paper': '#000000' }, overridesDark: {} },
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
    expect(wrapper.getComponent(BaseModal).text()).toContain('Theme already exists')
  })
})

describe('theme page Delete', () => {
  it('asks first, then deletes the theme and opens the gallery', async () => {
    const wrapper = await render()
    await wrapper.get('button[title="Delete"]').trigger('click')
    const modal = wrapper.getComponent(BaseModal)
    expect(modal.get('h2').text()).toBe('Delete the theme “harbour”?')
    expect(deleteTheme).not.toHaveBeenCalled()
    await modal.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(deleteTheme).toHaveBeenCalledExactlyOnceWith('harbour')
    expect(push).toHaveBeenCalledWith('/admin/themes')
  })

  it('stays open with the error when the theme is not deleted', async () => {
    vi.mocked(deleteTheme).mockRejectedValueOnce(new Error('disk full'))
    const wrapper = await render()
    await wrapper.get('button[title="Delete"]').trigger('click')
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.getComponent(BaseModal).get('[role="alert"]').text()).toBe('disk full')
    expect(push).not.toHaveBeenCalled()
  })
})

describe('theme page Reset', () => {
  async function openReset(attachTo?: HTMLElement) {
    vi.mocked(putThemeTokens).mockClear()
    vi.mocked(getThemeOverrides).mockResolvedValueOnce({
      base: { 'color.paper': '#fafafa' }, base_dark: {},
      scopes: [
        { scope: 'default', name: 'Site-wide', kind: 'site', overrides: { 'color.paper': '#eeeeee' }, overridesDark: {} },
        { scope: 'space.anime', name: 'Anime', kind: 'space', overrides: { 'color.paper': '#dddddd' }, overridesDark: { 'color.paper': '#111111' } },
      ],
    } as never)
    const wrapper = await render(attachTo)
    const reset = wrapper.findAll<HTMLButtonElement>('.row')[1]!.get<HTMLButtonElement>('button.ghost')
    reset.element.focus()
    await reset.trigger('click')
    return wrapper
  }

  it('asks first, naming the space and what is lost, and clears its row after', async () => {
    const wrapper = await openReset()
    const modal = wrapper.getComponent(BaseModal)
    expect(modal.get('h2').text()).toBe('Reset “Anime”?')
    expect(modal.findAll('p').map(p => p.text())).toEqual(['Its saved colors, fonts, sizes and symbols are deleted.', 'This cannot be undone.'])
    expect(putThemeTokens).not.toHaveBeenCalled()
    expect(modal.get('[data-testid="confirm-modal-confirm"]').text()).toBe('Reset')
    vi.mocked(getThemeOverrides).mockReturnValueOnce(new Promise(() => {}))
    await modal.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(putThemeTokens).toHaveBeenCalledExactlyOnceWith('harbour', { light: {}, dark: {} }, 'space.anime')
    expect(wrapper.findComponent(BaseModal).exists()).toBe(false)
    expect(wrapper.findAll('.row .count').map(c => c.text())).toEqual(['1', '0'])
  })

  // The row's Reset button goes with its last change.
  it('moves the focus to the row\'s Edit button after a reset', async () => {
    const wrapper = await openReset(document.body)
    vi.mocked(getThemeOverrides).mockReturnValueOnce(new Promise(() => {}))
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    const row = wrapper.findAll('.row')[1]!
    expect(row.find('button.ghost').exists()).toBe(false)
    expect(document.activeElement === row.get('button.edit').element).toBe(true)
  })

  it('stays open with the error when nothing is reset', async () => {
    const wrapper = await openReset()
    vi.mocked(putThemeTokens).mockRejectedValueOnce(new Error('disk full'))
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.getComponent(BaseModal).get('[role="alert"]').text()).toBe('disk full')
    expect(wrapper.findAll('.row .count').map(c => c.text())).toEqual(['1', '2'])
  })
})

// The page stays mounted when the slug changes, for example on browser Back
// after Duplicate.
describe('theme page dialogs when the slug changes', () => {
  const scopes = (color: string) => ({
    base: { 'color.paper': '#fafafa' }, baseDark: {},
    scopes: [{ scope: 'space.anime', name: 'Anime', kind: 'space', overrides: { 'color.paper': color }, overridesDark: {} }],
  }) as never

  async function renderAnime() {
    vi.mocked(putThemeTokens).mockReset()
    vi.mocked(getThemeOverrides).mockResolvedValueOnce(scopes('#dddddd'))
    return await render()
  }
  async function openOther() {
    vi.mocked(getThemeOverrides).mockResolvedValueOnce(scopes('#123456'))
    route.value!.params.slug = 'other'
    await flushPromises()
  }

  it('closes Reset and sends nothing', async () => {
    const wrapper = await renderAnime()
    await wrapper.get('.row button.ghost').trigger('click')
    expect(wrapper.findComponent(BaseModal).exists()).toBe(true)
    await openOther()
    expect(wrapper.findComponent(BaseModal).exists()).toBe(false)
    expect(putThemeTokens).not.toHaveBeenCalled()
  })

  it.each(['Duplicate', 'Delete'])('closes %s', async (title) => {
    const wrapper = await renderAnime()
    await wrapper.get(`button[title="${title}"]`).trigger('click')
    expect(wrapper.findComponent(BaseModal).exists()).toBe(true)
    await openOther()
    expect(wrapper.findComponent(BaseModal).exists()).toBe(false)
  })

  it('drops the error of the theme shown before', async () => {
    const wrapper = await renderAnime()
    vi.mocked(exportTheme).mockRejectedValueOnce(new Error('disk full'))
    await wrapper.get('button[title="Export"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('disk full')
    await openOther()
    expect(wrapper.text()).not.toContain('disk full')
  })

  it('does not show a late error of the theme shown before', async () => {
    const wrapper = await renderAnime()
    const answer = deferred<never>()
    vi.mocked(exportTheme).mockReturnValueOnce(answer.promise)
    await wrapper.get('button[title="Export"]').trigger('click')
    await openOther()
    answer.reject(new Error('disk full'))
    await flushPromises()
    expect(wrapper.text()).not.toContain('disk full')
  })

  it('moves the focus to the name of the new theme', async () => {
    vi.mocked(putThemeTokens).mockReset()
    vi.mocked(getThemeOverrides).mockResolvedValueOnce(scopes('#dddddd'))
    const wrapper = await render(document.body)
    wrapper.get<HTMLElement>('button[title="Duplicate"]').element.focus()
    await openOther()
    expect(document.activeElement?.textContent).toBe('other')
  })

  it('loads nothing when the page is left', async () => {
    await renderAnime()
    vi.mocked(getThemeOverrides).mockClear()
    route.value!.params.slug = undefined as never
    await flushPromises()
    expect(getThemeOverrides).not.toHaveBeenCalled()
  })

  it('closes Assign', async () => {
    const wrapper = await renderAnime()
    await wrapper.get('button.assign-btn').trigger('click')
    expect(wrapper.findComponent(AssignThemeModal).exists()).toBe(true)
    await openOther()
    expect(wrapper.findComponent(AssignThemeModal).exists()).toBe(false)
  })

  it.each([
    ['succeeds', () => Promise.resolve()],
    ['fails', () => Promise.reject(new Error('disk full'))],
  ])('keeps the new theme\'s rows and dialog when a reset of the old one %s', async (_, answer) => {
    const wrapper = await renderAnime()
    let finish!: () => void
    vi.mocked(putThemeTokens).mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve }).then(answer) as never)
    await wrapper.get('.row button.ghost').trigger('click')
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await openOther()
    await wrapper.get('.row button.ghost').trigger('click')
    const confirm = wrapper.get('[data-testid="confirm-modal-confirm"]')
    expect(confirm.attributes('disabled')).toBeUndefined()

    finish()
    await flushPromises()

    expect(putThemeTokens).toHaveBeenCalledExactlyOnceWith('harbour', { light: {}, dark: {} }, 'space.anime')
    expect(wrapper.get('.row .count').text()).toBe('1')
    expect(wrapper.findComponent(BaseModal).exists()).toBe(true)
    expect(wrapper.text()).not.toContain('disk full')
  })
})

describe('theme page reloads', () => {
  afterEach(() => {
    for (const mock of [getThemeOverrides, getThemeManifest, getSettings, putThemeTokens]) vi.mocked(mock).mockReset()
  })

  type Overrides = Awaited<ReturnType<typeof getThemeOverrides>>
  /** A space row with one changed setting per colour. */
  const scopes = (...colors: string[]) => ({
    base: { 'color.paper': '#fafafa', 'color.ink': '#222222' }, baseDark: {},
    scopes: [{ scope: 'space.anime', name: 'Anime', kind: 'space', overrides: Object.fromEntries(colors.map((c, i) => [['color.paper', 'color.ink'][i], c])), overridesDark: {} }],
  }) as unknown as Overrides
  const count = (wrapper: VueWrapper) => wrapper.findAll('.row .count').map(c => c.text())

  it('shows and focuses the new theme while the initial load is pending', async () => {
    const initial = deferred<Overrides>()
    vi.mocked(getThemeOverrides)
      .mockReturnValueOnce(initial.promise)
      .mockResolvedValueOnce(scopes('#dddddd'))

    const host = document.body.appendChild(document.createElement('div'))
    try {
      const wrapper = await render(host)
      const loading = () =>
        wrapper.findComponent({ name: 'LoadingPlaceholder' }).exists()
      const state = () => {
        const name = host.querySelector('.ident-name [tabindex="-1"]')
        return {
          loading: loading(),
          slug: name?.textContent,
          counts: count(wrapper),
          focused: name !== null && document.activeElement === name,
        }
      }
      const ready = {
        loading: false,
        slug: 'other',
        counts: ['1'],
        focused: true,
      }

      try {
        expect(getThemeOverrides).toHaveBeenLastCalledWith('harbour')
        expect(loading()).toBe(true)

        route.value!.params.slug = 'other'
        await flushPromises()

        expect(getThemeOverrides).toHaveBeenLastCalledWith('other')
        expect.soft(state()).toEqual(ready)
      } finally {
        initial.resolve(scopes())
        await flushPromises()
      }

      expect(state()).toEqual(ready)
    } finally {
      host.remove()
    }
  })

  async function renderAnime() {
    vi.mocked(getThemeOverrides).mockResolvedValueOnce(scopes('#dddddd'))
    const wrapper = await render()
    await wrapper.get('button.assign-btn').trigger('click')
    return wrapper
  }
  /** Start a reload the way a changed assignment does. */
  function startReload(wrapper: VueWrapper) {
    const answer = deferred<Overrides>()
    vi.mocked(getThemeOverrides).mockReturnValueOnce(answer.promise)
    wrapper.getComponent(AssignThemeModal).vm.$emit('changed')
    return answer
  }
  async function reset(wrapper: VueWrapper) {
    await wrapper.get('.row button.ghost').trigger('click')
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
  }

  it('keeps a row reset when an older reload answers with its old values', async () => {
    const wrapper = await renderAnime()
    const older = startReload(wrapper)
    const newer = deferred<Overrides>()
    vi.mocked(getThemeOverrides).mockReturnValueOnce(newer.promise)
    await reset(wrapper)
    expect(count(wrapper)).toEqual(['0'])
    older.resolve(scopes('#dddddd'))
    await flushPromises()
    expect(count(wrapper)).toEqual(['0'])
    newer.resolve(scopes())
    await flushPromises()
    expect(count(wrapper)).toEqual(['0'])
  })

  it('empties the row now shown when a reload replaced it while Reset was open', async () => {
    const wrapper = await renderAnime()
    await wrapper.get('.row button.ghost').trigger('click')
    startReload(wrapper).resolve(scopes('#dddddd', '#111111'))
    await flushPromises()
    expect(count(wrapper)).toEqual(['2'])
    vi.mocked(getThemeOverrides).mockReturnValueOnce(new Promise(() => {}))
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(count(wrapper)).toEqual(['0'])
  })

  it('shows the newest of two reloads that answer in reverse order', async () => {
    const wrapper = await renderAnime()
    const older = startReload(wrapper)
    const newer = startReload(wrapper)
    newer.resolve(scopes('#dddddd', '#111111'))
    await flushPromises()
    older.resolve(scopes())
    await flushPromises()
    expect(count(wrapper)).toEqual(['2'])
  })

  it('keeps the rows and labels when a reload fails, and shows the error on the page', async () => {
    vi.mocked(getThemeManifest).mockResolvedValueOnce({ editable: { 'color.paper': { control: 'color', label: 'Background' } } } as never)
    const wrapper = await renderAnime()
    vi.mocked(getThemeManifest).mockRejectedValueOnce(new Error('manifest unreachable'))
    startReload(wrapper).reject(new Error('server unreachable'))
    await flushPromises()
    expect(count(wrapper)).toEqual(['1'])
    expect(wrapper.get('.row .tk').text()).toBe('Background')
    expect(wrapper.text()).toContain('server unreachable')
  })

  it('shows a failed settings request of a changed assignment on the page', async () => {
    const wrapper = await renderAnime()
    vi.mocked(getSettings).mockRejectedValueOnce(new Error('settings unreachable'))
    startReload(wrapper).resolve(scopes('#dddddd'))
    await flushPromises()
    expect(wrapper.text()).toContain('settings unreachable')
  })

  it('drops the error of a failed reload once a reload succeeds', async () => {
    const wrapper = await renderAnime()
    startReload(wrapper).reject(new Error('server unreachable'))
    await flushPromises()
    expect(wrapper.text()).toContain('server unreachable')
    startReload(wrapper).resolve(scopes('#dddddd'))
    await flushPromises()
    expect(wrapper.text()).not.toContain('server unreachable')
  })

  // The server answers 400 for a theme edited as a stylesheet: it has no tokens.
  it.each([[400, false], [500, true]])('on the first load reports answer %i for the values: %s', async (status, reported) => {
    vi.mocked(getThemeOverrides).mockRejectedValueOnce(new HttpError('no values', status))
    const wrapper = await render()
    expect(wrapper.text().includes('no values')).toBe(reported)
    expect(wrapper.text()).not.toContain('applied to 0 spaces')
  })

  it('does not report the failure of an older reload', async () => {
    const wrapper = await renderAnime()
    const older = startReload(wrapper)
    startReload(wrapper).resolve(scopes('#dddddd'))
    await flushPromises()
    older.reject(new Error('server unreachable'))
    await flushPromises()
    expect(wrapper.text()).not.toContain('server unreachable')
  })

  it('closes Reset and reports a failed reload after it on the page', async () => {
    const wrapper = await renderAnime()
    vi.mocked(getThemeOverrides).mockRejectedValueOnce(new Error('server unreachable'))
    await reset(wrapper)
    expect(wrapper.findComponent(BaseModal).exists()).toBe(false)
    expect(count(wrapper)).toEqual(['0'])
    expect(wrapper.text()).toContain('server unreachable')
  })

  it('never shows the old theme\'s rows when the new theme fails to load', async () => {
    const wrapper = await renderAnime()
    vi.mocked(getThemeOverrides).mockRejectedValueOnce(new Error('server unreachable'))
    route.value!.params.slug = 'other'
    await flushPromises()
    expect(wrapper.get('.ident-name').text()).toContain('other')
    expect(wrapper.findAll('.row')).toHaveLength(0)
  })
})

describe('theme page dark mode changes', () => {
  async function renderScopes(baseDark: Record<string, string>, scopes: unknown[]) {
    vi.mocked(getThemeOverrides).mockResolvedValueOnce({ base: { 'color.accent': '#2563eb' }, baseDark, scopes } as never)
    return await render()
  }

  it('counts a space\'s dark only change and clears it on Reset', async () => {
    const wrapper = await renderScopes({ 'color.accent': '#60a5fa' }, [
      { scope: 'space.anime', name: 'Anime', kind: 'space', overrides: {}, overridesDark: { 'color.accent': '#ff8800' } },
    ])
    expect(wrapper.get('.row .count').text()).toBe('1')
    await wrapper.get('.row button.ghost').trigger('click')
    vi.mocked(getThemeOverrides).mockReturnValueOnce(new Promise(() => {}))
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('.row .count').text()).toBe('0')
    expect(wrapper.find('.row button.ghost').exists()).toBe(false)
  })

  it('marks a dark only change and draws it against the dark value the row inherits', async () => {
    const wrapper = await renderScopes({ 'color.accent': '#60a5fa', 'color.ink': '#eeeeee' }, [
      { scope: 'default', name: 'Site-wide', kind: 'site', overrides: {}, overridesDark: { 'color.accent': '#111111' } },
      { scope: 'space.anime', name: 'Anime', kind: 'space', overrides: {}, overridesDark: { 'color.accent': '#222222', 'color.ink': '#333333' } },
    ])
    const rows = wrapper.findAll('.row')
    const chips = (i: number) => rows[i]!.findAll('.dev').map(d => [
      d.get('.tk').text(), ...d.findAll('.sw').map(el => (el.element as HTMLElement).style.background),
    ])
    expect(chips(0)).toEqual([['Accent (dark)', '#60a5fa', '#111111']])
    expect(chips(1)).toEqual([['Accent (dark)', '#111111', '#222222'], ['Ink (dark)', '#eeeeee', '#333333']])
  })

  it('lists the light and the dark value of a setting changed in both modes', async () => {
    const wrapper = await renderScopes({ 'color.accent': '#60a5fa' }, [
      { scope: 'default', name: 'Site-wide', kind: 'site', overrides: { 'color.accent': '#c2410c' }, overridesDark: { 'color.accent': '#111111' } },
    ])
    expect(wrapper.findAll('.row .dev').map(d => [
      d.get('.tk').text(), ...d.findAll('.sw').map(el => (el.element as HTMLElement).style.background),
    ])).toEqual([['Accent', '#2563eb', '#c2410c'], ['Accent (dark)', '#60a5fa', '#111111']])
    expect(wrapper.get('.row .count').text()).toBe('2')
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
        { scope: 'default', name: 'Site default', kind: 'site', overrides: { 'color.paper': '#eee', 'type.font-body': 'Georgia', 'type.line-height': '1.6' }, overridesDark: {} },
        { scope: 'space.anime', name: 'Anime', kind: 'space', overrides: {}, overridesDark: {} },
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
