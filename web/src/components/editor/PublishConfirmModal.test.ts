import { describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import en from '../../i18n/locales/en.json'
import PublishConfirmModal from './PublishConfirmModal.vue'

// Create a test instance of i18n
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

// Mock useEditorState to provide the required refs
vi.mock('../../composables/useEditorState', () => ({
  useEditorState: () => ({
    allSpaces: ref([]),
    siteConfig: ref(null),
  }),
}))

describe('PublishConfirmModal', () => {
  // BaseModal renders via <Teleport to="body">; stub it out so the teleported
  // content stays in the wrapper's own tree and is reachable via w.find/get
  // (see ConfirmModal.test.ts for the same pattern).
  function makeWrapper(overrides = {}) {
    return mount(PublishConfirmModal, {
      props: {
        mode: 'publish',
        title: 'Test post',
        space: 'drafts',
        category: 'essays',
        slug: 'test-post',
        visibility: 'public',
        license: null,
        cover: '/media/drafts/cover.jpg',
        publishAt: null,
        tags: ['rust', 'craft'],
        summary: 'A summary.',
        wordCount: 500,
        ...overrides,
      },
      global: { plugins: [i18n], stubs: { Teleport: true } },
    })
  }

  it('emits confirm when the primary action is clicked', async () => {
    const w = makeWrapper()
    await w.get('[data-testid="publish-modal-confirm"]').trigger('click')
    expect(w.emitted('confirm')).toHaveLength(1)
  })

  it('emits cancel when the cancel button is clicked', async () => {
    const w = makeWrapper()
    await w.get('[data-testid="publish-modal-cancel"]').trigger('click')
    expect(w.emitted('cancel')).toHaveLength(1)
  })

  it('computes warnings list correctly when all fields are populated', () => {
    const w = makeWrapper({
      cover: '/media/cover.jpg',
      tags: ['rust'],
      summary: 'A real summary',
      wordCount: 500,
    })
    // The warnings computed property should be empty
    const vm = w.vm as any
    expect(vm.warnings).toHaveLength(0)
  })

  it('includes cover warning when cover is missing', () => {
    const w = makeWrapper({ cover: null })
    const vm = w.vm as any
    expect(vm.warnings.length).toBeGreaterThan(0)
    const warningText = vm.warnings.join('')
    expect(warningText.toLowerCase()).toContain('cover')
  })

  it('includes tags warning when tags are empty', () => {
    const w = makeWrapper({ tags: [] })
    const vm = w.vm as any
    expect(vm.warnings.length).toBeGreaterThan(0)
    const warningText = vm.warnings.join('')
    expect(warningText.toLowerCase()).toContain('tag')
  })

  it('includes summary warning when summary is empty', () => {
    const w = makeWrapper({ summary: '' })
    const vm = w.vm as any
    expect(vm.warnings.length).toBeGreaterThan(0)
    const warningText = vm.warnings.join('')
    expect(warningText.toLowerCase()).toContain('summary')
  })

  it('includes word count warning when below 50', () => {
    const w = makeWrapper({ wordCount: 25 })
    const vm = w.vm as any
    expect(vm.warnings.length).toBeGreaterThan(0)
    const warningText = vm.warnings.join('')
    expect(warningText.toLowerCase()).toContain('word')
  })

  it('does NOT include word count warning for empty post (wordCount === 0)', () => {
    const w = makeWrapper({
      wordCount: 0,
      cover: '/media/cover.jpg',
      tags: ['rust'],
      summary: 'A real summary',
    })
    const vm = w.vm as any
    expect(vm.warnings).toHaveLength(0)
  })

  it('includes multiple warnings when multiple fields are missing', () => {
    const w = makeWrapper({ cover: null, tags: [], summary: '' })
    const vm = w.vm as any
    expect(vm.warnings.length).toBe(3) // cover, tags, summary
  })

  it('resolves post license when explicitly set', () => {
    const w = makeWrapper({ license: 'CC-BY-4.0' })
    const vm = w.vm as any
    expect(vm.resolved.slug).toBe('CC-BY-4.0')
    expect(vm.resolved.fromDefault).toBe(false)
    expect(vm.resolved.name).toBe('CC BY 4.0')
  })

  it('falls back to default license when post license is null', () => {
    const w = makeWrapper({ license: null })
    const vm = w.vm as any
    expect(vm.resolved.fromDefault).toBe(true)
    expect(vm.resolved.name).toBe('All Rights Reserved')
  })
})
