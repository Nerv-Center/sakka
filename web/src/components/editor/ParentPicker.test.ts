import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import en from '@/i18n/locales/en.json'
import ParentPicker from './ParentPicker.vue'
import type { PostLight } from '@/api/types'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

const mockNotes = ref<PostLight[]>([])
vi.mock('@/composables/useSpaceNotesCache', () => ({
  useSpaceNotesCache: () => ({ notes: mockNotes, refresh: vi.fn() }),
}))

function p(slug: string, category: string, parent?: [string, string]): PostLight {
  return {
    slug, title: slug, category_slug: category, updated_at: 0, tags: [],
    parent_category: parent?.[0] ?? null,
    parent_slug:     parent?.[1] ?? null,
  }
}

beforeEach(() => { mockNotes.value = [] })

describe('ParentPicker', () => {
  it('renders the current parent as a chip when set', () => {
    mockNotes.value = [p('api', 'reference')]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug:       'docs',
        currentSlug:     'auth',
        currentCategory: 'reference',
        parentCategory:  'reference',
        parentSlug:      'api',
      },
      global: { plugins: [i18n] },
    })
    expect(w.find('[data-testid="parent-picker-chip"]').text()).toContain('api')
  })

  it('shows "no parent" placeholder when both fields are null', () => {
    const w = mount(ParentPicker, {
      props: {
        spaceSlug:       'docs',
        currentSlug:     'top',
        currentCategory: 'general',
        parentCategory:  null,
        parentSlug:      null,
      },
      global: { plugins: [i18n] },
    })
    expect(w.find('[data-testid="parent-picker-empty"]').exists()).toBe(true)
  })

  it('clearing the chip emits update with both fields null', async () => {
    mockNotes.value = [p('api', 'reference')]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug: 'docs', currentSlug: 'auth', currentCategory: 'reference',
        parentCategory: 'reference', parentSlug: 'api',
      },
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="parent-picker-clear"]').trigger('click')
    expect(w.emitted('update:parent')?.[0]).toEqual([{ category: null, slug: null }])
  })

  it('clicking the chip opens the search dropdown', async () => {
    mockNotes.value = [p('api', 'reference'), p('other', 'general')]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug: 'docs', currentSlug: 'auth', currentCategory: 'reference',
        parentCategory: null, parentSlug: null,
      },
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="parent-picker-trigger"]').trigger('click')
    expect(w.find('[data-testid="parent-picker-dropdown"]').exists()).toBe(true)
    // Both posts visible as options
    expect(w.find('[data-testid="parent-picker-option-api"]').exists()).toBe(true)
    expect(w.find('[data-testid="parent-picker-option-other"]').exists()).toBe(true)
  })

  it('excludes self + descendants from the dropdown', async () => {
    mockNotes.value = [
      p('parent', 'g'),
      p('self',   'g', ['g', 'parent']),
      p('child',  'g', ['g', 'self']),  // descendant of self
    ]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug: 'docs', currentSlug: 'self', currentCategory: 'g',
        parentCategory: 'g', parentSlug: 'parent',
      },
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="parent-picker-trigger"]').trigger('click')
    // 'self' (current) and 'child' (descendant) excluded; 'parent' still listed
    expect(w.find('[data-testid="parent-picker-option-self"]').exists()).toBe(false)
    expect(w.find('[data-testid="parent-picker-option-child"]').exists()).toBe(false)
    expect(w.find('[data-testid="parent-picker-option-parent"]').exists()).toBe(true)
  })

  it('selecting an option emits update with the chosen parent', async () => {
    mockNotes.value = [p('api', 'reference')]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug: 'docs', currentSlug: 'auth', currentCategory: 'reference',
        parentCategory: null, parentSlug: null,
      },
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="parent-picker-trigger"]').trigger('click')
    await w.find('[data-testid="parent-picker-option-api"]').trigger('click')
    expect(w.emitted('update:parent')?.[0]).toEqual([
      { category: 'reference', slug: 'api' },
    ])
  })

  it('closes the dropdown on Escape key in the search input', async () => {
    mockNotes.value = [p('api', 'reference')]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug: 'docs', currentSlug: 'auth', currentCategory: 'reference',
        parentCategory: null, parentSlug: null,
      },
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="parent-picker-trigger"]').trigger('click')
    expect(w.find('[data-testid="parent-picker-dropdown"]').exists()).toBe(true)
    // Escape closes the dropdown
    await w.find('input').trigger('keydown', { key: 'Escape' })
    expect(w.find('[data-testid="parent-picker-dropdown"]').exists()).toBe(false)
  })

  it('clicking the trigger again while open closes the dropdown', async () => {
    mockNotes.value = [p('api', 'reference')]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug: 'docs', currentSlug: 'auth', currentCategory: 'reference',
        parentCategory: null, parentSlug: null,
      },
      global: { plugins: [i18n] },
    })
    const trigger = w.find('[data-testid="parent-picker-trigger"]')
    await trigger.trigger('click')
    expect(w.find('[data-testid="parent-picker-dropdown"]').exists()).toBe(true)
    await trigger.trigger('click')
    expect(w.find('[data-testid="parent-picker-dropdown"]').exists()).toBe(false)
  })

  it('search input narrows candidates by title and slug', async () => {
    mockNotes.value = [
      p('api',         'reference'),
      p('auth-config', 'reference'),
      p('users',       'reference'),
    ]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug: 'docs', currentSlug: 'foo', currentCategory: 'reference',
        parentCategory: null, parentSlug: null,
      },
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="parent-picker-trigger"]').trigger('click')
    // All 3 candidates initially
    expect(w.find('[data-testid="parent-picker-option-api"]').exists()).toBe(true)
    expect(w.find('[data-testid="parent-picker-option-auth-config"]').exists()).toBe(true)
    expect(w.find('[data-testid="parent-picker-option-users"]').exists()).toBe(true)
    // Type "auth" — only auth-config matches
    await w.find('input').setValue('auth')
    expect(w.find('[data-testid="parent-picker-option-api"]').exists()).toBe(false)
    expect(w.find('[data-testid="parent-picker-option-auth-config"]').exists()).toBe(true)
    expect(w.find('[data-testid="parent-picker-option-users"]').exists()).toBe(false)
  })

  it('shows no-candidates placeholder when search filters everything', async () => {
    mockNotes.value = [p('api', 'reference')]
    const w = mount(ParentPicker, {
      props: {
        spaceSlug: 'docs', currentSlug: 'foo', currentCategory: 'reference',
        parentCategory: null, parentSlug: null,
      },
      global: { plugins: [i18n] },
    })
    await w.find('[data-testid="parent-picker-trigger"]').trigger('click')
    await w.find('input').setValue('nothing matches this')
    expect(w.find('[data-testid="parent-picker-option-api"]').exists()).toBe(false)
    expect(w.find('.option-empty').exists()).toBe(true)
  })
})
