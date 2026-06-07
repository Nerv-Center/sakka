import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'

// The admin /admin/posts page must read from the RBAC-scoped cross-space source
// (`listReadablePosts`), NOT the anonymous public feed (`listAllPosts`). The
// public feed hides drafts and returns nothing for private spaces, so the admin
// post list would be blind to the admin's own drafts and joined-private content.
// This test guards against a revert to the public feed; the backend RBAC tests
// prove the scoped source returns the caller's readable set.

vi.mock('@/api/client', () => ({
  listAllPosts: vi.fn(),
  listReadablePosts: vi.fn(),
  listSpaces: vi.fn(),
  listTags: vi.fn(),
  deletePost: vi.fn(),
  movePost: vi.fn(),
  updatePost: vi.fn(),
  getMySpacePermission: vi.fn(),
}))
vi.mock('vue-i18n', () => ({
  useI18n: () => ({ t: (k: string) => k }),
}))

import ContentPage from './ContentPage.vue'
import { listAllPosts, listReadablePosts, listSpaces, listTags } from '@/api/client'

enableAutoUnmount(afterEach)

const router = createRouter({
  history: createMemoryHistory(),
  routes: [{ path: '/:p(.*)*', component: defineComponent({ template: '<div/>' }) }],
})

const stubs = {
  PageHeader: true, ErrorBanner: true, ContentFilterBar: true,
  LoadingPlaceholder: true, EmptyState: true, NotesList: true, PostTable: true,
  ConfirmModal: true, MoveModal: true, NewPostModal: true, TagFilterModal: true,
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listReadablePosts).mockResolvedValue([] as never)
  vi.mocked(listAllPosts).mockResolvedValue([] as never)
  vi.mocked(listSpaces).mockResolvedValue([] as never)
  vi.mocked(listTags).mockResolvedValue([] as never)
})

describe('ContentPage data source', () => {
  it('fetches the RBAC-scoped cross-space list, not the public feed', async () => {
    mount(ContentPage, { global: { plugins: [router], stubs } })
    await flushPromises()
    expect(listReadablePosts).toHaveBeenCalled()
    expect(listAllPosts).not.toHaveBeenCalled()
  })
})
