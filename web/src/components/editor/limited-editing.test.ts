import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { nextTick, type Component } from 'vue'
import en from '@/i18n/locales/en.json'
import type { PostFull, SpaceInfo } from '@/api/types'
import { listShares } from '@/api/client'
import { useEditorState } from '@/composables/useEditorState'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import EditorMetaRail from './EditorMetaRail.vue'
import ManuscriptHead from './ManuscriptHead.vue'
import NoteHead from './NoteHead.vue'
import SettingsTab from './SettingsTab.vue'
import WikiPageHead from './WikiPageHead.vue'

const route = vi.hoisted(() => ({ query: {} as Record<string, string> }))
vi.mock('vue-router', () => ({ useRoute: () => route, useRouter: () => ({ replace: vi.fn() }) }))
vi.mock('@/api/client', () => ({
  getBacklinks: async () => [], listPostsLight: async () => [], listSpaceMembers: async () => [],
  listShares: vi.fn(async () => [{ user_id: 2, username: 'reader' }]),
}))
enableAutoUnmount(afterEach)

const state = useEditorState()
const post = (limited: boolean) => ({
  slug: 'due', title: 'Due', date: '2026-10-27', tags: ['one'], summary: 'Summary', draft: true, body: 'Text', visibility: 'public',
  publish_at: '2026-10-27T09:00:00Z', cover: '/media/cover.png', license: 'Own terms', schedule_blocked: true, limited_editing: limited,
}) as unknown as PostFull

beforeEach(() => {
  state.reset()
  vi.mocked(listShares).mockClear()
  localStorage.setItem(STORAGE_KEYS.META_RAIL_NOTE_INFO_OPEN, 'true')
})

const open = (component: Component, props: Record<string, unknown> = {}) =>
  mount(component, { props, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })

/** The controls in `root` that can be used, each by its test id, type or text. */
function usable(wrapper: VueWrapper, root: string) {
  return wrapper.get(root).findAll<HTMLButtonElement>('button, input, textarea, [tabindex="0"]')
    .filter(control => !control.element.disabled)
    .map(control => control.attributes('data-testid') ?? (control.element.tagName === 'INPUT' ? control.attributes('type') : control.text()))
}

const head = { postId: 1, space: 'home', category: 'general', slug: 'due', title: 'Due', summary: 'Summary', tags: ['one'], body: 'Text', updatedAt: null, publishedAt: '', wordCount: 1, status: 'draft', blockedTime: null }

it.each([
  ['note', NoteHead, ['notehead-title'], ['notehead-tag-remove-one', 'notehead-tag-add']],
  ['wiki page', WikiPageHead, ['wikihead-title'], ['wikihead-tag-remove-one', 'wikihead-tag-add']],
  ['article', ManuscriptHead, ['head-title', 'head-menu-trigger', 'head-menu-duplicate'], ['head-dek', 'head-chip-remove-one', 'head-chip-add', 'head-menu-delete']],
])('leaves only the title to change in the head of a %s that is changed in part', async (_, component, always, otherwise) => {
  for (const limited of [true, false]) {
    const wrapper = open(component, { ...head, limited })
    if (component === ManuscriptHead) await wrapper.get('[data-testid="head-menu-trigger"]').trigger('click')
    expect(usable(wrapper, 'section').sort()).toEqual([...always, ...(limited ? [] : otherwise)].sort())
  }
})

it('does not open the summary of an article that is changed in part', async () => {
  const wrapper = open(ManuscriptHead, { ...head, limited: true })
  await wrapper.get('[data-testid="head-dek"]').trigger('click')
  expect(wrapper.find('[data-testid="head-dek-input"]').exists()).toBe(false)
})

it.each([
  ['publishing', ['settings-article-title', 'datetime-local', 'Clear schedule', 'text']],
  ['identity', []], ['sharing', []], ['presentation', []], ['danger', []],
])('leaves only the title, the time and the version note to change in the %s settings', async (section, always) => {
  route.query = { section }
  for (const limited of [true, false]) {
    state.reset()
    state.allSpaces.value = [{ slug: 'home', name: 'Home', space_type: section === 'identity' ? 'wiki' : 'blog' } as SpaceInfo]
    state.selectedSpace.value = 'home'
    state.selectedCategory.value = 'general'
    state.loadPost(post(limited), 'due')
    const wrapper = open(SettingsTab)
    await flushPromises()
    if (limited) expect(usable(wrapper, '.settings-content')).toEqual(always)
    else expect(usable(wrapper, '.settings-content').length).toBeGreaterThan(always.length)
    wrapper.unmount()
  }
  expect(listShares).toHaveBeenCalledTimes(section === 'sharing' ? 1 : 0)
})

it('gives the controls of the rail back when the post may be changed in full', async () => {
  state.loadPost(post(true), 'due')
  const wrapper = open(EditorMetaRail, { body: 'Text', spaceSlug: 'home', postSlug: 'due', cursorLine: 1 })
  await flushPromises()
  const info = '[data-testid="meta-note-info-body"]'
  expect(usable(wrapper, info)).toEqual([])
  state.limitedEditing.value = false
  await nextTick()
  expect(usable(wrapper, info)).toEqual(['note-info-rename', 'note-info-license', 'note-info-delete'])
})
