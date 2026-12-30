import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// The house (global) home must read from the RBAC-scoped cross-space source
// (`listEveryReadablePost`), NOT the anonymous public feed (`listAllPosts`). The
// public feed hides drafts and returns nothing for private spaces, so the home
// dashboard's post counts + recent list would be blind to the caller's own
// drafts and joined-private content. This test guards against a revert to the
// public feed; the backend RBAC tests prove the scoped source actually returns
// the caller's readable set.

vi.mock('@/api/client', () => ({
  listAllPosts: vi.fn(),
  listSpaces: vi.fn(),
  getStats: vi.fn(),
}))
vi.mock('@/api/post-lists', () => ({ countBlockedPosts: vi.fn(), listEveryReadablePost: vi.fn() }))
vi.mock('@/composables/useAuth', () => ({
  useAuth: () => ({ user: ref({ username: 'tester', display_name: 'Tester', role: 'user' }) }),
}))

import HomePanel from './HomePanel.vue'
import { listAllPosts, listSpaces, getStats } from '@/api/client'
import { countBlockedPosts, listEveryReadablePost } from '@/api/post-lists'
import DashboardBody from '@/components/dashboard/DashboardBody.vue'

enableAutoUnmount(afterEach)

const router = createRouter({
  history: createMemoryHistory(),
  routes: [{ path: '/:p(.*)*', component: defineComponent({ template: '<div/>' }) }],
})

const stubs = {
  DashboardBody: true,
  NewPostModal: true,
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listEveryReadablePost).mockResolvedValue([] as never)
  vi.mocked(listAllPosts).mockResolvedValue([] as never)
  vi.mocked(listSpaces).mockResolvedValue([] as never)
  vi.mocked(countBlockedPosts).mockResolvedValue(0)
  vi.mocked(getStats).mockResolvedValue(null as never)
})

describe('HomePanel data source', () => {
  it('fetches the RBAC-scoped cross-space list, not the public feed', async () => {
    mount(HomePanel, { global: { plugins: [router], stubs } })
    await flushPromises()
    expect(listEveryReadablePost).toHaveBeenCalled()
    expect(listAllPosts).not.toHaveBeenCalled()
  })

  it('says that there are no spaces only once they are loaded', async () => {
    const wrapper = mount(HomePanel, { global: { plugins: [router], stubs } })
    const text = () => wrapper.get('.spaces-strip').text()
    expect(text()).not.toContain('No spaces yet')
    await flushPromises()
    expect(text()).toContain('No spaces yet')
  })

  it('shows the spaces that loaded when the post list fails', async () => {
    const failure = new Error('Second page failed')
    vi.mocked(listSpaces).mockResolvedValueOnce([{ slug: 'news', name: 'News' }] as never)
    vi.mocked(listEveryReadablePost).mockRejectedValueOnce(failure)
    const errorHandler = vi.fn()
    const wrapper = mount(HomePanel, { global: { plugins: [router], stubs, config: { errorHandler } } })
    await flushPromises()

    expect(errorHandler).toHaveBeenCalledOnce()
    expect(errorHandler.mock.calls[0]![0]).toBe(failure)
    expect(wrapper.text()).not.toContain('No spaces yet')
    expect(wrapper.text()).toContain('News')
    await wrapper.get('[data-testid="home-space-news"]').trigger('click')
    expect(wrapper.emitted('openSpace')).toEqual([['news']])
    expect(wrapper.find('.sc-sub').exists()).toBe(false)
    expect(wrapper.findComponent(DashboardBody).exists()).toBe(false)
  })

  it('hands the count of posts with a blocked schedule to the dashboard', async () => {
    vi.mocked(countBlockedPosts).mockResolvedValue(4)
    const wrapper = mount(HomePanel, { global: { plugins: [router], stubs } })
    await flushPromises()
    expect(wrapper.getComponent(DashboardBody).props('blockedCount')).toBe(4)
  })

  it('shows the posts and spaces when only the count fails', async () => {
    vi.mocked(listEveryReadablePost).mockResolvedValue([{ slug: 'a', space: 'news' }] as never)
    vi.mocked(listSpaces).mockResolvedValue([{ slug: 'news', name: 'News' }] as never)
    vi.mocked(countBlockedPosts).mockRejectedValue(new Error('Database is unavailable.'))
    const wrapper = mount(HomePanel, { global: { plugins: [router], stubs } })
    await flushPromises()
    const body = wrapper.getComponent(DashboardBody)
    expect([body.props('posts').length, body.props('spaces').length, body.props('blockedCount')]).toEqual([1, 1, null])
  })
})
