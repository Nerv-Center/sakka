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
    const warnings = w.findAll('.warnings-list li')
    expect(warnings).toHaveLength(0)
  })

  it('includes cover warning when cover is missing', () => {
    const w = makeWrapper({ cover: null })
    const warnings = w.findAll('.warnings-list li')
    expect(warnings.length).toBeGreaterThan(0)
    const warningText = warnings.map(warning => warning.text()).join('')
    expect(warningText.toLowerCase()).toContain('cover')
  })

  it('includes tags warning when tags are empty', () => {
    const w = makeWrapper({ tags: [] })
    const warnings = w.findAll('.warnings-list li')
    expect(warnings.length).toBeGreaterThan(0)
    const warningText = warnings.map(warning => warning.text()).join('')
    expect(warningText.toLowerCase()).toContain('tag')
  })

  it('includes summary warning when summary is empty', () => {
    const w = makeWrapper({ summary: '' })
    const warnings = w.findAll('.warnings-list li')
    expect(warnings.length).toBeGreaterThan(0)
    const warningText = warnings.map(warning => warning.text()).join('')
    expect(warningText.toLowerCase()).toContain('summary')
  })

  it('includes word count warning when below 50', () => {
    const w = makeWrapper({ wordCount: 25 })
    const warnings = w.findAll('.warnings-list li')
    expect(warnings.length).toBeGreaterThan(0)
    const warningText = warnings.map(warning => warning.text()).join('')
    expect(warningText.toLowerCase()).toContain('word')
  })

  it('does NOT include word count warning for empty post (wordCount === 0)', () => {
    const w = makeWrapper({
      wordCount: 0,
      cover: '/media/cover.jpg',
      tags: ['rust'],
      summary: 'A real summary',
    })
    const warnings = w.findAll('.warnings-list li')
    expect(warnings).toHaveLength(0)
  })

  it('includes multiple warnings when multiple fields are missing', () => {
    const w = makeWrapper({ cover: null, tags: [], summary: '' })
    const warnings = w.findAll('.warnings-list li')
    expect(warnings.length).toBe(3) // cover, tags, summary
  })

  it('resolves post license when explicitly set', () => {
    const w = makeWrapper({ license: 'CC-BY-4.0' })
    expect(w.text()).toContain('CC BY 4.0')
    expect(w.find('.row-value-default-suffix').exists()).toBe(false)
  })

  it('falls back to default license when post license is null', () => {
    const w = makeWrapper({ license: null })
    expect(w.text()).toContain('All Rights Reserved')
    expect(w.get('.row-value-default-suffix').text()).toContain('default')
  })

  // The engine reads any value other than public or unlisted as private.
  it.each([
    ['public', 'Public'],
    ['unlisted', 'Unlisted'],
    ['private', 'Private'],
    ['', 'Private'],
    ['members', 'Private'],
  ])('names visibility %j as %s', (visibility, label) => {
    const w = makeWrapper({ visibility })
    const row = w.findAll('.row').find(r => r.get('.row-label').text() === 'Visibility')
    expect(row?.get('.row-value').text()).toBe(label)
  })

  it.each([
    ['public', 'This post will become visible to readers immediately.'],
    ['unlisted', 'This post will become visible to readers immediately.'],
    ['private', 'Only people with access will see this post.'],
    ['members', 'Only people with access will see this post.'],
  ])('notes who will see a published %j post', (visibility, note) => {
    const w = makeWrapper({ visibility })
    expect(w.get('.note-text').text()).toBe(note)
  })

  it('keeps the schedule note for a private post', () => {
    const w = makeWrapper({ mode: 'schedule', visibility: 'private', publishAt: '2099-01-01T12:00:00Z' })
    expect(w.get('.note-text').text()).toContain('will be published automatically at')
    expect(w.get('.note-text').text()).toContain('2099')
  })
})
