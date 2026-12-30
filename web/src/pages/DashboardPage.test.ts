import { afterEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import DashboardBody from '@/components/dashboard/DashboardBody.vue'
import DashboardPage from './DashboardPage.vue'

const { countBlockedPosts } = vi.hoisted(() => ({ countBlockedPosts: vi.fn() }))
vi.mock('@/api/client', () => ({ listSpaces: async () => [{ slug: 'news' }], getStats: async () => null }))
vi.mock('@/api/post-lists', () => ({ countBlockedPosts, listEveryReadablePost: async () => [{ slug: 'a' }] }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))
enableAutoUnmount(afterEach)

async function dashboard() {
  const wrapper = mount(DashboardPage, {
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { DashboardBody: true, NewPostModal: true } },
  })
  await flushPromises()
  return wrapper.getComponent(DashboardBody)
}

it('hands the count of posts with a blocked schedule to the dashboard', async () => {
  countBlockedPosts.mockResolvedValue(4)
  expect((await dashboard()).props('blockedCount')).toBe(4)
})

it('shows the posts and spaces when only the count fails', async () => {
  countBlockedPosts.mockRejectedValue(new Error('Database is unavailable.'))
  const body = await dashboard()
  expect([body.props('posts').length, body.props('spaces').length, body.props('blockedCount')]).toEqual([1, 1, null])
})
