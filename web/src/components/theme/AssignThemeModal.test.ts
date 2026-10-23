import { describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(async () => [{ slug: 'example', name: 'Example', space_type: 'blog' }]),
  getThemeAssignments: vi.fn(async () => [['default', 'vanilla-base']]),
  setThemeAssignment: vi.fn(),
  deleteThemeAssignment: vi.fn(),
}))

import AssignThemeModal from './AssignThemeModal.vue'

// The homepage theme is set in Settings, Appearance only; the homepage never
// reads an assignment, so the dialog doesn't offer one.
describe('AssignThemeModal', () => {
  it('offers no Homepage assignment', async () => {
    const wrapper = mount(AssignThemeModal, {
      props: { theme: 'harbour' },
      global: {
        plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: { teleport: true },
      },
    })
    await flushPromises()
    const rows = wrapper.findAll('.assign-row').map(row => row.find('.text-sm').text())
    expect(rows).toEqual(['Login', 'Invitation', 'Example'])
  })
})
