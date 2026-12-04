import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { Value } from '@sinclair/typebox/value'
import { SpaceInfo } from '@/api/generated/space_info.tb'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import { createSpace, getSettings, listCategories, listSpaces } from '@/api/client'
import en from '@/i18n/locales/en.json'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SpacesPage from './SpacesPage.vue'
import spacesPageSource from './SpacesPage.vue?raw'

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
    expect(wrapper.find('input[type="text"]').exists()).toBe(false)
    await router.push('/admin/spaces?create=space')
    await flushPromises()
    expect(wrapper.find('input[type="text"]').exists()).toBe(true)
    await wrapper.get('button.btn-primary').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.query.create).toBeUndefined()
    expect(wrapper.find('input[type="text"]').exists()).toBe(false)
  })
  it('publishes the new space to its shell and clears the creation request', async () => {
    const created = { slug: 'new-space', name: 'New space', theme: null, category_count: 1 }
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
    expect((wrapper.get('input').element as HTMLInputElement).value).toBe('Duplicate')
    expect(wrapper.emitted('space-created')).toBeUndefined()
  })
})

it('shows category counts for 300 spaces without fetching each category list', async () => {
  vi.mocked(listSpaces).mockResolvedValue(Array.from({ length: 300 }, (_, i) => ({
    ...Value.Create(SpaceInfo), slug: `circle-${i}`, name: `Circle ${i}`, category_count: i % 3,
  })))
  const { wrapper } = await render()
  expect(wrapper.text()).toContain('Circle 299')
  expect(listCategories).not.toHaveBeenCalled()
  expect(wrapper.text()).toContain('2 categories')
  expect(wrapper.text()).toContain('0 categories')
})

it('stacks each space on a phone-width list so the theme picker cannot cover the name', async () => {
  const name = 'Kyoto Night Market Field Notes and Collected Recipes from the Old Quarter'
  const slug = 'kyoto-night-market-field-notes-and-collected-recipes-from-the-old-quarter'
  vi.mocked(listSpaces).mockResolvedValue([{ ...Value.Create(SpaceInfo), slug, name, category_count: 1 }])
  const { wrapper } = await render()
  const row = wrapper.get('.space-row')
  expect(row.get('.space-name').text()).toBe(`${name}${slug}`)
  // The stacked row names the picker itself, since the column headings are hidden there.
  expect(row.get('.space-theme-label').text()).toBe('Theme')
  expect(row.getComponent(SearchSelect).props('fullWidth')).toBe(true)
  expect(spacesPageSource).toMatch(/\.spaces-list\s*\{[^}]*container:\s*spaces-list\s*\/\s*inline-size/)
  expect(spacesPageSource).toMatch(/\.space-name\s*\{[^}]*overflow-wrap:\s*anywhere/)
  const stacked = spacesPageSource.slice(spacesPageSource.indexOf('@container spaces-list'))
  expect(stacked).toMatch(/^@container spaces-list \(max-width: [\d.]+rem\)/)
  expect(stacked).toMatch(/\.spaces-head\s*\{[^}]*display:\s*none/)
  expect(stacked).toMatch(/\.space-row\s*\{[^}]*flex-direction:\s*column/)
  expect(stacked).toMatch(/\.space-theme-label\s*\{[^}]*display:\s*block/)
  expect(stacked).toMatch(/:deep\(\.select-trigger\)\s*\{[^}]*min-height:\s*44px/)
})

it('opens a space on its home page when its name is clicked', async () => {
  vi.mocked(listSpaces).mockResolvedValue([{ ...Value.Create(SpaceInfo), slug: 'kyoto', name: 'Kyoto', category_count: 1 }])
  const { wrapper, router } = await render()
  await wrapper.get('.space-name').trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.fullPath).toBe('/s/kyoto')
})

describe('instance default theme', () => {
  it('names the instance theme in the theme field and its blank option', async () => {
    const { wrapper } = await render('?create=space')
    const select = wrapper.findComponent(SearchSelect)
    expect(select.props('placeholder')).toBe('Instance default (vanilla-base)')
    expect((select.props('options') as { name: string }[])[0]!.name).toBe('Instance default (vanilla-base)')
  })
})
