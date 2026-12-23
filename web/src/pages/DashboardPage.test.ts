import { afterEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import DashboardBody from '@/components/dashboard/DashboardBody.vue'
import DashboardPage from './DashboardPage.vue'

vi.mock('@/api/client', () => ({ listReadablePosts: async () => [], listSpaces: async () => [], getStats: async () => null }))
vi.mock('@/api/post-lists', () => ({ countBlockedPosts: async () => 4 }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))
enableAutoUnmount(afterEach)

it('hands the count of posts with a blocked schedule to the dashboard', async () => {
  const wrapper = mount(DashboardPage, {
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { DashboardBody: true, NewPostModal: true } },
  })
  await flushPromises()
  expect(wrapper.getComponent(DashboardBody).props('blockedCount')).toBe(4)
})
