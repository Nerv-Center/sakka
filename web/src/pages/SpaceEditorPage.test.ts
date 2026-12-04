import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import {
  getSpace, getSettings, listSpaces, listCategories,
  listSpacePermissions, listUsers, getThemeAssignments, listGitRemotes,
} from '@/api/client'
import { listMediaBackends } from '@/api/media'
import en from '@/i18n/locales/en.json'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import SpaceEditorPage from './SpaceEditorPage.vue'

vi.mock('@/api/client', () => ({
  getSpace: vi.fn(), updateSpace: vi.fn(), getSettings: vi.fn(),
  listSpaces: vi.fn(), listCategories: vi.fn(), listPosts: vi.fn(),
  createCategory: vi.fn(), updateCategory: vi.fn(), deleteCategory: vi.fn(),
  listSpacePermissions: vi.fn(), setSpacePermission: vi.fn(), deleteSpacePermission: vi.fn(),
  listUsers: vi.fn(), getThemeAssignments: vi.fn(), listGitRemotes: vi.fn(),
}))
vi.mock('@/api/media', () => ({ listMediaBackends: vi.fn() }))
enableAutoUnmount(afterEach)

const space = { name: 'Notes', slug: 'notes', description: '', space_type: 'blog', visibility: 'public' }

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(getSpace).mockResolvedValue(space as never)
  vi.mocked(getSettings).mockResolvedValue({ themes: ['vanilla-base'], config: { default_license: 'CC BY 4.0' } } as never)
  vi.mocked(listSpaces).mockResolvedValue([])
  vi.mocked(listCategories).mockResolvedValue([])
  vi.mocked(listSpacePermissions).mockResolvedValue([])
  vi.mocked(listUsers).mockResolvedValue([])
  vi.mocked(getThemeAssignments).mockResolvedValue([])
  vi.mocked(listGitRemotes).mockResolvedValue([])
  vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', backends: ['bunny', 'local'] })
})

function storageSelect(wrapper: ReturnType<typeof mount>) {
  return wrapper.findAllComponents(SearchSelect).find(s => (s.props('options') as { slug: string }[]).some(o => o.slug === 'bunny'))
}

async function render() {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/spaces/:slug', component: SpaceEditorPage }, { path: '/:rest(.*)*', component: { template: '<div />' } }] })
  await router.push('/admin/spaces/notes')
  const wrapper = mount(SpaceEditorPage, { attachTo: document.body, global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return wrapper
}

describe('space editor instance defaults', () => {
  it('names the instance default backend in the empty option and the placeholder', async () => {
    const wrapper = await render()
    const select = storageSelect(wrapper)!
    expect(select.props('placeholder')).toBe('Instance default (local)')
    expect((select.props('options') as { name: string, slug: string }[])[0]).toEqual({ name: 'Instance default (local)', slug: '' })
  })

  it('hides the media section when there is a single backend', async () => {
    vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', backends: ['local'] })
    const wrapper = await render()
    expect(wrapper.text()).not.toContain(en.pages.spaceEditorPage.labelStorageBackend)
  })

  it('names the instance default license in the license placeholder', async () => {
    const wrapper = await render()
    expect(wrapper.getComponent(LicensePicker).props('placeholder')).toBe('Instance default (CC BY 4.0)')
  })
})
