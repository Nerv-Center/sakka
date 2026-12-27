import { afterEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostEntry, SpaceInfo } from '@/api/types'
import WritePanel from './WritePanel.vue'

const postLists = vi.hoisted(() => ({ listEverySpacePost: vi.fn() }))
vi.mock('@/api/post-lists', () => postLists)
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))
enableAutoUnmount(afterEach)

const status = (state: 'published' | 'draft' | 'scheduled' | 'scheduleBlocked', draftDiffers = false) => ({ state, scheduledFor: null, invalidPublishAt: null, draftDiffers, liveChanged: false, live: null, draftSavedAt: 0 })
function post(slug: string, fields: Partial<PostEntry> = {}): PostEntry {
  return { slug, title: slug, category: 'general', space: 'news', date: '2026-01-01', tags: [], draft: false, summary: null, content_type: 'post',
    publish_at: null, visibility: 'public', sticky: false, parent_category: null, parent_slug: null, license: null, cover: null, modified: null,
    last_editor: null, ...fields } as PostEntry
}

it('lists a published post with a saved change as published, not as a draft', async () => {
  postLists.listEverySpacePost.mockResolvedValue([
    post('Live with changes', { draft: true, status: status('published', true) }),
    post('Unpublished', { draft: true, status: status('draft') }),
    post('Blocked', { draft: true, status: status('scheduleBlocked') }),
  ])
  const wrapper = mount(WritePanel, { props: { space: { slug: 'news', name: 'News' } as SpaceInfo },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { NewPostModal: true } } })
  await flushPromises()
  const [drafts, recent] = wrapper.findAll('section.block')
  expect(drafts!.findAll('.row-title').map(row => row.text())).toEqual(['Unpublished', 'Blocked'])
  expect(recent!.findAll('.row-title').map(row => row.text())).toEqual(['Live with changes'])
})

it('lists a draft with no date without failing to render', async () => {
  postLists.listEverySpacePost.mockResolvedValue([post('No date', { draft: true, date: '', status: status('draft') })])
  const wrapper = mount(WritePanel, { props: { space: { slug: 'news', name: 'News' } as SpaceInfo },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { NewPostModal: true } } })
  await flushPromises()
  expect(wrapper.findAll('.row-title').map(row => row.text())).toEqual(['No date'])
})
