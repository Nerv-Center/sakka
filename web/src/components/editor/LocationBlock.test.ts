import { describe, it, expect, vi } from 'vitest'
import { ref } from 'vue'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({ createCategory: vi.fn() }))
vi.mock('@/composables/useEditorState', () => ({
  useEditorState: () => ({
    selectedSpace: ref('example'), selectedCategory: ref('general'), customSlug: ref('my-first-trip'), slug: ref('my-first-trip'),
    slugManuallyEdited: ref(false), slugEditing: ref(true), isNew: ref(false),
    allSpaces: ref([]), categories: ref([]), clientSlugify: (value: string) => value, title: ref('My first trip'),
  }),
}))
import LocationBlock from './LocationBlock.vue'

describe('LocationBlock address rename', () => {
  // The rename input keeps its warning colour as the warning tint and sets the admin text colour, so it reads in dark mode.
  it('draws the rename input on the warning tint with the admin text colour', () => {
    const w = mount(LocationBlock, { props: { zone: 'header' }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
    const input = w.get('input[type="text"]')
    expect(input.classes()).toEqual(expect.arrayContaining(['bg-admin-warning-soft', 'border-admin-warning-border', 'text-admin-fg']))
    expect(input.classes().filter(c => /amber/.test(c))).toEqual([])
  })
})
