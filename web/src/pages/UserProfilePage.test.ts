import { describe, it, expect, beforeEach, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createRouter, createMemoryHistory } from 'vue-router'
import { ref } from 'vue'
import en from '@/i18n/locales/en.json'
import UserProfilePage from './UserProfilePage.vue'
import type { UserProfileResponse } from '@/api/types'

const mockProfile = ref<UserProfileResponse | null>(null)
const mockNotFound = ref(false)
const mockError = ref<string | null>(null)
const mockRefresh = vi.fn(async () => {})

vi.mock('@/composables/useUserProfile', () => ({
  useUserProfile: () => ({
    profile:  mockProfile,
    notFound: mockNotFound,
    loading:  ref(false),
    error:    mockError,
    refresh:  mockRefresh,
  }),
}))

const i18n   = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const router = createRouter({
  history: createMemoryHistory(),
  routes:  [{ path: '/u/:identity', name: 'user-profile', component: UserProfilePage }],
})
const globalPlugins = { plugins: [i18n, router] }

async function navigateTo(identity: string) {
  await router.push(`/u/${encodeURIComponent(identity)}`)
  await router.isReady()
}

describe('UserProfilePage', () => {
  beforeEach(() => {
    mockProfile.value  = null
    mockNotFound.value = false
    mockError.value    = null
    mockRefresh.mockClear()
  })

  it('renders rich profile for a local identity', async () => {
    mockProfile.value = {
      identity:          'alice@localhost',
      user_id:           1,
      display_name:      'alice',
      is_local:          true,
      member_since:      1700000000,
      posts_contributed: [
        { space: 'docs', category: 'general', slug: 'intro',
          title: 'Intro', last_seen: 2000, edit_count: 3 },
      ],
    }
    await navigateTo('alice@localhost')
    const w = mount(UserProfilePage, { global: globalPlugins })
    await flushPromises()

    expect(w.text()).toContain('alice')
    expect(w.text()).toContain('Local user')
    expect(w.text()).toContain('Intro')
  })

  it('renders lighter profile for a non-local identity', async () => {
    mockProfile.value = {
      identity:          'bob@external.com',
      user_id:           null,
      display_name:      'Bob',
      is_local:          false,
      member_since:      null,
      posts_contributed: [],
    }
    await navigateTo('bob@external.com')
    const w = mount(UserProfilePage, { global: globalPlugins })
    await flushPromises()

    expect(w.text()).toContain('Bob')
    expect(w.text()).toContain('External contributor')
    expect(w.text()).not.toContain('Local user')
  })

  it('renders not-found state when profile 404s', async () => {
    mockNotFound.value = true
    await navigateTo('ghost@nowhere.example')
    const w = mount(UserProfilePage, { global: globalPlugins })
    await flushPromises()

    expect(w.text()).toContain('User not found')
  })

  it('surfaces a non-404 error instead of rendering a blank page', async () => {
    mockError.value = 'Server error (500)'
    await navigateTo('alice@localhost')
    const w = mount(UserProfilePage, { global: globalPlugins })
    await flushPromises()

    expect(w.find('[data-testid="user-profile-error"]').exists()).toBe(true)
    expect(w.text()).toContain('Server error (500)')
    expect(w.find('[data-testid="user-profile-not-found"]').exists()).toBe(false)
  })
})
