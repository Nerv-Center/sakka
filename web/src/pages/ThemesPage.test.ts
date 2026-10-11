import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ThemesPage from './ThemesPage.vue'
import FilterBar from '@/components/ui/FilterBar.vue'

vi.mock('@/api/client', () => ({
  listThemes: vi.fn(async () => ['codex', 'editorial', 'terminal', 'vanilla-base'].map(slug => ({ slug, templates: [] }))),
  getThemeAssignments: vi.fn(async () => [['default', 'vanilla-base']]),
  createTheme: vi.fn(), deleteTheme: vi.fn(), importTheme: vi.fn(), exportTheme: vi.fn(), setThemeAssignment: vi.fn(),
}))
enableAutoUnmount(afterEach)

describe('theme gallery search', () => {
  it('uses the shared FilterBar and keeps filtering case-insensitive and trimmed', async () => {
    const wrapper = mount(ThemesPage, { global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { ThemeThumbnail: true, AssignThemeModal: true, RouterLink: { template: '<a><slot /></a>' } },
    } })
    await flushPromises()
    const filter = wrapper.getComponent(FilterBar)
    expect(filter.props('expandable')).toBe('never')
    const input = filter.get('input')
    expect(input.attributes('aria-label')).toBe('Search themes...')
    await input.setValue(' TERMinal ')
    expect(wrapper.findAll('.theme-name').map(el => el.text())).toEqual(['terminal'])
    await input.setValue('nothing')
    expect(wrapper.text()).toContain('No themes matching "nothing"')
    await input.setValue('')
    expect(wrapper.findAll('.theme-card')).toHaveLength(4)
  })
})
