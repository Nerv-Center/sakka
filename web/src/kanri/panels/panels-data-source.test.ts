import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// The management panels must read from RBAC-scoped sources, NEVER the anonymous
// public feed (`listAllPosts`), which hides drafts and private content:
//   - space scope (a SpaceInfo) → `listEverySpacePost` (one space)
//   - house scope (null)        → `listEveryReadablePost` (cross-space readable set)
// These tests guard against a revert to the public feed; the backend RBAC tests
// prove the scoped sources actually return drafts + private content.

vi.mock('@/api/client', () => ({
  listAllPosts: vi.fn(),
  listSpaces: vi.fn(),
  listTags: vi.fn(),
  deletePost: vi.fn(),
  movePost: vi.fn(),
  updatePost: vi.fn(),
  getMySpacePermission: vi.fn(),
  getSettings: vi.fn().mockResolvedValue({ config: {} }),
}))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn(), listEverySpacePost: vi.fn(), findSpacePost: vi.fn() }))
vi.mock('@/composables/useLocale', () => ({
  useLocale: () => ({ formatDate: (d: string) => d }),
}))

import PostsPanel from './PostsPanel.vue'
import OverviewPanel from './OverviewPanel.vue'
import WritePanel from './WritePanel.vue'
import ContentFilterBar from '@/components/content/ContentFilterBar.vue'
import { listAllPosts, listSpaces, listTags, updatePost } from '@/api/client'
import { findSpacePost, listEveryReadablePost, listEverySpacePost } from '@/api/post-lists'

enableAutoUnmount(afterEach)

const SPACE = {
  slug: 'alpha', name: 'Alpha', space_type: 'blog', description: '',
  category_count: 0,
  theme: null, layout: null, cover: null,
  cover_remix_id: null, visibility: 'private' as const, default_visibility: null,
  default_license: null, backend_name: null, git_remote: null,
}

function post(slug: string, draft: boolean) {
  return {
    slug, title: slug, category: 'general', space: 'alpha',
    date: '2026-01-01', tags: [] as string[], draft, summary: null,
    content_type: 'post', publish_at: null, visibility: 'public',
    sticky: false, parent_category: null, parent_slug: null,
    license: null, cover: null, modified: null, last_editor: null,
  }
}

const router = createRouter({
  history: createMemoryHistory(),
  routes: [{ path: '/:p(.*)*', component: defineComponent({ template: '<div/>' }) }],
})

const stubs = {
  PostTable: true, NotesList: true, EmptyState: true, LoadingPlaceholder: true,
  ErrorBanner: true, ConfirmModal: true, MoveModal: true, NewPostModal: true,
  Badge: true, ContentFilterBar: true, TagFilterModal: true,
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listTags).mockResolvedValue([] as never)
  vi.mocked(listAllPosts).mockResolvedValue([] as never)
  vi.mocked(listEverySpacePost).mockResolvedValue([] as never)
  vi.mocked(listEveryReadablePost).mockResolvedValue([] as never)
  vi.mocked(findSpacePost).mockResolvedValue(undefined)
  vi.mocked(listSpaces).mockResolvedValue([] as never)
})

describe('PostsPanel data source', () => {
  it('space scope → fetches the RBAC-scoped per-space list, not the public feed', async () => {
    vi.mocked(listEverySpacePost).mockResolvedValue([post('draft-1', true)] as never)
    mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    expect(listEverySpacePost).toHaveBeenCalledWith('alpha')
    expect(listEveryReadablePost).not.toHaveBeenCalled()
    expect(listAllPosts).not.toHaveBeenCalled()
  })

  it('house scope (null) → fetches the cross-space readable list, not the public feed', async () => {
    mount(PostsPanel, { props: { scope: null, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    expect(listEveryReadablePost).toHaveBeenCalled()
    expect(listAllPosts).not.toHaveBeenCalled()
    expect(listEverySpacePost).not.toHaveBeenCalled()
  })
})

describe('PostsPanel scope-awareness', () => {
  // The filter bar shows only once there is a post to filter.
  const onePost = [{
    slug: 'a', title: 'A', category: 'general', space: 'blog', date: '2026-01-01', tags: [], draft: false,
    summary: null, content_type: 'post', publish_at: null, visibility: 'public', sticky: false,
    parent_category: null, parent_slug: null, license: null, cover: null, modified: null, last_editor: null,
  }]
  beforeEach(() => {
    vi.mocked(listEverySpacePost).mockResolvedValue(onePost as never)
    vi.mocked(listEveryReadablePost).mockResolvedValue(onePost as never)
  })

  it('space scope hides + locks the Space and Type filters', async () => {
    const w = mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    const cfb = w.findComponent(ContentFilterBar)
    expect(cfb.props('showSpace')).toBe(false)
    expect(cfb.props('showType')).toBe(false)
  })

  it('house scope exposes the cross-space Space and Type filters', async () => {
    const w = mount(PostsPanel, { props: { scope: null, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    const cfb = w.findComponent(ContentFilterBar)
    expect(cfb.props('showSpace')).toBe(true)
    expect(cfb.props('showType')).toBe(true)
  })
})

describe('WritePanel data source', () => {
  it('fetches the per-space list so the caller\'s drafts appear (public feed hid them)', async () => {
    vi.mocked(listEverySpacePost).mockResolvedValue([post('wip', true), post('done', false)] as never)
    const wrapper = mount(WritePanel, {
      props: { space: SPACE },
      global: { plugins: [router], stubs: { NewPostModal: true } },
    })
    await flushPromises()
    expect(listEverySpacePost).toHaveBeenCalledWith('alpha')
    expect(listAllPosts).not.toHaveBeenCalled()
    // The draft must surface in the "Continue a draft" section.
    expect(wrapper.text()).toContain('wip')
  })
})

describe('OverviewPanel data source', () => {
  it('fetches the scoped per-space list (so drafts are countable)', async () => {
    vi.mocked(listEverySpacePost).mockResolvedValue([post('d', true), post('p', false)] as never)
    mount(OverviewPanel, {
      props: { space: SPACE, role: 'editor', canWrite: true },
      global: { plugins: [router], stubs },
    })
    await flushPromises()
    expect(listEverySpacePost).toHaveBeenCalledWith('alpha')
    expect(listAllPosts).not.toHaveBeenCalled()
  })

  it('reflects the draft count from the scoped source (public feed would show 0)', async () => {
    vi.mocked(listEverySpacePost).mockResolvedValue([post('d', true), post('p', false)] as never)
    // StatCard rendered (not stubbed) so the figures are observable in the DOM.
    // Cards render in order: Posts, Drafts, Your role — the value lives in a
    // `.text-2xl` div (see StatCard.vue).
    const wrapper = mount(OverviewPanel, {
      props: { space: SPACE, role: 'editor', canWrite: true },
      global: { plugins: [router], stubs: { Badge: true, NewPostModal: true } },
    })
    await flushPromises()
    const values = wrapper.findAll('.text-2xl').map(n => n.text())
    expect(values[0]).toBe('2') // Posts
    expect(values[1]).toBe('1') // Drafts — impossible via the drafts-excluding public feed
  })
})


describe('PostsPanel publication filtering', () => {
  it('counts one post in the singular, with and without a filter', async () => {
    vi.mocked(listEverySpacePost).mockResolvedValue([post('published', false)] as never)
    const w = mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    expect(w.get('[data-testid="page-header-count"]').text()).toBe('1 post')
    w.findComponent(ContentFilterBar).vm.$emit('update:filterStatus', 'published')
    await flushPromises()
    expect(w.get('[data-testid="page-header-count"]').text()).toBe('1 of 1 post')
  })

  it('keeps future scheduled posts out of Published and offers a Scheduled filter', async () => {
    const scheduled = { ...post('scheduled', false), publish_at: '2999-01-01T00:00:00Z' }
    vi.mocked(listEverySpacePost).mockResolvedValue([post('published', false), post('draft', true), scheduled] as never)
    const w = mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    const filters = w.findComponent(ContentFilterBar)
    filters.vm.$emit('update:filterStatus', 'published')
    await flushPromises()
    expect(w.findComponent({ name: 'PostTable' }).props('posts').map((p: { slug: string }) => p.slug)).toEqual(['published'])
    expect(filters.props('statusOptions')).toContainEqual({ name: 'Scheduled', slug: 'scheduled' })
    filters.vm.$emit('update:filterStatus', 'scheduled')
    await flushPromises()
    expect(w.findComponent({ name: 'PostTable' }).props('posts').map((p: { slug: string }) => p.slug)).toEqual(['scheduled'])
  })
})


it('preserves milliseconds from the update response without changing the date', async () => {
  const entry = { ...post('edited', true), modified: 1791763200000 }
  vi.mocked(listEverySpacePost).mockResolvedValue([entry] as never)
  vi.mocked(updatePost).mockResolvedValue({ ...entry, title: 'Saved', modified: 1791849600000 } as never)
  const w = mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
  await flushPromises()
  const table = w.findComponent({ name: 'PostTable' })
  await table.props('savePost')(entry, { title: 'Saved' })
  await flushPromises()
  expect(table.props('posts')[0].modified).toBe(1791849600000)
})

describe('PostsPanel row state after a quick edit', () => {
  const status = (state: string) => ({ state, draftDiffers: false, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: null, live: null })
  const before = { ...post('edited', true), status: status('scheduleBlocked') }

  async function save() {
    vi.mocked(listEverySpacePost).mockResolvedValueOnce([before] as never)
    vi.mocked(updatePost).mockResolvedValue(post('edited', false) as never)
    const w = mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    const table = w.findComponent({ name: 'PostTable' })
    await table.props('savePost')(before, { draft: false })
    await flushPromises()
    return table.props('posts')[0]
  }

  it('shows the state the server gives the saved post', async () => {
    vi.mocked(findSpacePost).mockResolvedValue({ ...post('edited', false), title: 'From the list', status: status('published') } as never)
    const row = await save()
    expect([row.title, row.draft, row.status.state]).toEqual(['edited', false, 'published'])
  })

  it('keeps the saved fields when the state cannot be read', async () => {
    vi.mocked(findSpacePost).mockRejectedValue(new Error('Offline'))
    const row = await save()
    expect([row.draft, row.status.state]).toEqual([false, 'scheduleBlocked'])
  })

  it('shows the visibility a post is published with once the edit took it offline', async () => {
    const live = { ...post('edited', false), visibility: 'private', status: status('published') }
    vi.mocked(listEverySpacePost).mockResolvedValueOnce([live] as never)
    vi.mocked(findSpacePost).mockResolvedValue({ ...live, draft: true, visibility: 'public', status: status('draft') } as never)
    vi.mocked(updatePost).mockResolvedValue({ ...post('edited', true), visibility: 'private' } as never)
    const w = mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    const table = w.findComponent({ name: 'PostTable' })
    await table.props('savePost')(live, { draft: true })
    await flushPromises()
    const row = table.props('posts')[0]
    expect([row.draft, row.visibility, row.status.state]).toEqual([true, 'public', 'draft'])
  })

  it('keeps the visibility of a row when the lists cannot be read', async () => {
    const listed = { ...post('edited', true), visibility: 'public', status: status('draft') }
    vi.mocked(listEverySpacePost).mockResolvedValueOnce([listed] as never)
    vi.mocked(findSpacePost).mockRejectedValue(new Error('Offline'))
    vi.mocked(updatePost).mockResolvedValue({ ...post('edited', true), visibility: 'private' } as never)
    const w = mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    const table = w.findComponent({ name: 'PostTable' })
    await table.props('savePost')(listed, { title: 'Edited' })
    await flushPromises()
    expect(table.props('posts')[0].visibility).toBe('public')
  })

  it.each([
    ['published while the lists still have it as a draft', { draft: false }, 'published', false],
    ['a draft after an edit that did not publish it', { title: 'Edited' }, 'draft', true],
  ])('shows a post as %s', async (_, data, state, differs) => {
    // The stored text of a post can say that it is no draft before it was ever published.
    const listed = { ...post('edited', false), status: { ...status('draft'), draftDiffers: true } }
    vi.mocked(listEverySpacePost).mockResolvedValue([listed] as never)
    vi.mocked(findSpacePost).mockResolvedValue(listed as never)
    vi.mocked(updatePost).mockResolvedValue(post('edited', false) as never)
    const w = mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    const table = w.findComponent({ name: 'PostTable' })
    await table.props('savePost')(listed, data)
    await flushPromises()
    const row = table.props('posts')[0]
    expect([row.status.state, row.status.draftDiffers]).toEqual([state, differs])
  })
})
