import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { Value } from '@sinclair/typebox/value'
import { SpaceInfo } from '@/api/generated/space_info.tb'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import { createSpace, getSettings, listCategories, listSpaces } from '@/api/client'
import en from '@/i18n/locales/en.json'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import RowMenu from '@/components/ui/RowMenu.vue'
import SpacesPage from './SpacesPage.vue'

vi.mock('@/api/client', () => ({ createSpace: vi.fn(), getSettings: vi.fn(), listCategories: vi.fn(), listSpaces: vi.fn(), updateSpace: vi.fn() }))
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue({ themes: ['vanilla-base'], config: {} } as never)
  vi.mocked(listSpaces).mockResolvedValue([])
  vi.mocked(listCategories).mockResolvedValue([])
})
async function render(query = '') {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/spaces', component: SpacesPage }, { path: '/s/:space/:view?', component: { template: '<div />' } }] })
  await router.push(`/admin/spaces${query}`)
  const wrapper = mount(SpacesPage, { attachTo: document.body, global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return { wrapper, router }
}
describe('space creation shortcut', () => {
  it('opens and focuses the form when requested by the rail', async () => {
    const { wrapper } = await render('?create=space')
    const name = wrapper.get('input[type="text"]')
    expect(document.activeElement).toBe(name.element)
  })
  it('also opens when already on Spaces and cancellation clears the request', async () => {
    const { wrapper, router } = await render()
    expect(wrapper.find('form input[type="text"]').exists()).toBe(false)
    await router.push('/admin/spaces?create=space')
    await flushPromises()
    expect(wrapper.find('form input[type="text"]').exists()).toBe(true)
    await wrapper.get('button.btn-primary').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.query.create).toBeUndefined()
    expect(wrapper.find('form input[type="text"]').exists()).toBe(false)
  })
  it('publishes the new space to its shell and clears the creation request', async () => {
    const created = { ...Value.Create(SpaceInfo), slug: 'new-space', name: 'New space', theme: null, category_count: 1, visibility: 'public', space_type: 'blog' }
    vi.mocked(createSpace).mockResolvedValue(created as never)
    const { wrapper, router } = await render('?create=space')
    await wrapper.get('input[type="text"]').setValue('New space')
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    expect(createSpace).toHaveBeenCalledWith({ name: 'New space', theme: undefined })
    expect(wrapper.emitted('space-created')).toEqual([[created]])
    expect(router.currentRoute.value.query.create).toBeUndefined()
    expect(wrapper.find('form').exists()).toBe(false)
  })
  it('retains the draft after a failed create without adding a phantom space', async () => {
    vi.mocked(createSpace).mockRejectedValue(new Error('Name already exists'))
    const { wrapper } = await render('?create=space')
    await wrapper.get('input[type="text"]').setValue('Duplicate')
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    expect(wrapper.text()).toContain('Name already exists')
    expect((wrapper.get('form input').element as HTMLInputElement).value).toBe('Duplicate')
    expect(wrapper.emitted('space-created')).toBeUndefined()
  })
})

const space = (over: Record<string, unknown>) => ({ ...Value.Create(SpaceInfo), category_count: 0, visibility: 'public', space_type: 'blog', theme: null, ...over })
const sample = () => [
  space({ slug: 'team-wiki', name: 'Team wiki', space_type: 'wiki', visibility: 'private', theme: 'paper', category_count: 4 }),
  space({ slug: 'example', name: 'Example', category_count: 3 }),
  space({ slug: 'release-notes', name: 'Release notes', space_type: 'notes', visibility: 'unlisted', category_count: 1 }),
]
const spaceCell = (row: { findAll: (s: string) => { text: () => string }[] }) => row.findAll('.truncate').map(e => e.text()).join(' ')
const bodyRows = (wrapper: Awaited<ReturnType<typeof render>>['wrapper']) => wrapper.findAll('tbody tr[data-row-key]')

describe('spaces table', () => {
  it('lists one row per space, sorted by name, with the five columns', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper } = await render()
    const rows = bodyRows(wrapper)
    expect(rows.map(r => spaceCell(r))).toEqual(['Example example', 'Release notes release-notes', 'Team wiki team-wiki'])
    expect(wrapper.findAll('thead th').map(h => h.text())).toEqual(['Space', 'Type', 'Visibility', 'Theme', 'Categories', ''])
    const cells = rows[2]!.findAll('td').map(c => c.text())
    expect(cells.slice(1, 5)).toEqual(['Wiki', 'Private', 'paper', '4'])
    expect(rows[0]!.findAll('td').map(c => c.text()).slice(1, 3)).toEqual(['Blog', 'Public'])
  })

  it('shows no theme picker in the rows', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper } = await render()
    expect(wrapper.findComponent(SearchSelect).exists()).toBe(false)
  })

  it('links the theme to the space Customize tab, and names the instance default when the space has none', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper } = await render()
    const rows = bodyRows(wrapper)
    const own = rows[2]!.get('a[href$="/customize"]')
    expect(own.text()).toBe('paper')
    expect(own.attributes('href')).toBe('/s/team-wiki/customize')
    const inherited = rows[0]!.get('a[href$="/customize"]')
    expect(inherited.text()).toBe('Instance default (vanilla-base)')
    expect(inherited.attributes('href')).toBe('/s/example/customize')
  })

  it('renders the space name as a link to the space', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper } = await render()
    const rows = bodyRows(wrapper)
    const link = rows[0]!.get('td').get('a')
    expect(link.text()).toBe('Example')
    expect(link.attributes('href')).toBe('/s/example')
    expect(rows[2]!.get('td').get('a').attributes('href')).toBe('/s/team-wiki')
    expect(rows[0]!.get('td').classes()).not.toContain('cursor-pointer')
  })

  it('opens a space when its row is clicked', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper, router } = await render()
    await bodyRows(wrapper)[0]!.findAll('td')[1]!.trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.fullPath).toBe('/s/example')
  })

  it('offers Open, Settings and Customize in the row menu and no Delete', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper } = await render()
    const menu = bodyRows(wrapper)[0]!.getComponent(RowMenu)
    expect((menu.props('items') as { label: string }[]).map(i => i.label)).toEqual(['Open', 'Settings', 'Customize'])
  })

  it.each([['open', '/s/example'], ['settings', '/s/example/settings'], ['customize', '/s/example/customize']])(
    'the %s menu item goes to %s without also opening the row', async (id, path) => {
      vi.mocked(listSpaces).mockResolvedValue(sample() as never)
      const { wrapper, router } = await render()
      const row = bodyRows(wrapper)[0]!
      row.getComponent(RowMenu).vm.$emit('select', id)
      await flushPromises()
      expect(router.currentRoute.value.fullPath).toBe(path)
    })

  it('clicking the menu trigger does not open the row', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper, router } = await render()
    await bodyRows(wrapper)[0]!.get('button[aria-label="Actions"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.fullPath).toBe('/admin/spaces')
  })

  it('narrows the rows with the Type filter and the search', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper } = await render()
    const filter = wrapper.getComponent(OptionSelect)
    expect((filter.props('options') as { label: string }[]).map(o => o.label)).toEqual(['All', 'Blog', 'Wiki', 'Notes'])
    filter.vm.$emit('update:modelValue', 'wiki')
    await flushPromises()
    expect(bodyRows(wrapper).map(r => spaceCell(r))).toEqual(['Team wiki team-wiki'])
    filter.vm.$emit('update:modelValue', 'all')
    await wrapper.get('input[type="search"], input[placeholder*="Search"]').setValue('release')
    await flushPromises()
    expect(bodyRows(wrapper).map(r => spaceCell(r))).toEqual(['Release notes release-notes'])
  })

  it('shows the count in the header and a New space button', async () => {
    vi.mocked(listSpaces).mockResolvedValue(sample() as never)
    const { wrapper } = await render()
    expect(wrapper.text()).toContain('3 spaces')
    expect(wrapper.get('button.btn-primary').text()).toBe('New space')
  })

  it('lists 300 spaces without fetching each category list', async () => {
    vi.mocked(listSpaces).mockResolvedValue(Array.from({ length: 300 }, (_, i) => space({ slug: `circle-${i}`, name: `Circle ${i}`, category_count: i % 3 })) as never)
    const { wrapper } = await render()
    expect(listCategories).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('300 spaces')
  })
})

describe('instance default theme', () => {
  it('names the instance theme in the theme field and its blank option', async () => {
    const { wrapper } = await render('?create=space')
    const select = wrapper.findComponent(SearchSelect)
    expect(select.props('placeholder')).toBe('Instance default (vanilla-base)')
    expect((select.props('options') as { name: string }[])[0]!.name).toBe('Instance default (vanilla-base)')
  })
})
