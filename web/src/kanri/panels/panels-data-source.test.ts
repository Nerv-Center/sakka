import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'

// The space management panels must read from the RBAC-scoped per-space source
// (`listSpacePosts`), NOT the anonymous public feed (`listAllPosts`). The public
// feed hides drafts and returns nothing for private spaces, so a management
// surface built on it is blind to exactly the content it exists to manage.
// These tests guard against a revert to the public feed; the backend RBAC tests
// prove the scoped source actually returns drafts + private content.

vi.mock('@/api/client', () => ({
  listAllPosts: vi.fn(),
  listSpacePosts: vi.fn(),
  listTags: vi.fn(),
  deletePost: vi.fn(),
  movePost: vi.fn(),
  updatePost: vi.fn(),
}))
vi.mock('@/composables/useLocale', () => ({
  useLocale: () => ({ formatDate: (d: string) => d }),
}))

import PostsPanel from './PostsPanel.vue'
import OverviewPanel from './OverviewPanel.vue'
import { listAllPosts, listSpacePosts, listTags } from '@/api/client'

enableAutoUnmount(afterEach)

const SPACE = {
  slug: 'alpha', name: 'Alpha', space_type: 'blog', description: '',
  theme: null, layout: null, cover: null, cover_display: null,
  cover_remix_id: null, visibility: 'private', default_visibility: null,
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
  Badge: true,
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listTags).mockResolvedValue([] as never)
  vi.mocked(listAllPosts).mockResolvedValue([] as never)
  vi.mocked(listSpacePosts).mockResolvedValue([] as never)
})

describe('PostsPanel data source', () => {
  it('space scope → fetches the RBAC-scoped per-space list, not the public feed', async () => {
    vi.mocked(listSpacePosts).mockResolvedValue([post('draft-1', true)] as never)
    mount(PostsPanel, { props: { scope: SPACE, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    expect(listSpacePosts).toHaveBeenCalledWith('alpha')
    expect(listAllPosts).not.toHaveBeenCalled()
  })

  it('house scope (null) → fetches the cross-space public feed', async () => {
    mount(PostsPanel, { props: { scope: null, canWrite: true }, global: { plugins: [router], stubs } })
    await flushPromises()
    expect(listAllPosts).toHaveBeenCalled()
    expect(listSpacePosts).not.toHaveBeenCalled()
  })
})

describe('OverviewPanel data source', () => {
  it('fetches the scoped per-space list (so drafts are countable)', async () => {
    vi.mocked(listSpacePosts).mockResolvedValue([post('d', true), post('p', false)] as never)
    mount(OverviewPanel, {
      props: { space: SPACE, role: 'editor', canWrite: true },
      global: { plugins: [router], stubs },
    })
    await flushPromises()
    expect(listSpacePosts).toHaveBeenCalledWith('alpha')
    expect(listAllPosts).not.toHaveBeenCalled()
  })

  it('reflects the draft count from the scoped source (public feed would show 0)', async () => {
    vi.mocked(listSpacePosts).mockResolvedValue([post('d', true), post('p', false)] as never)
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
