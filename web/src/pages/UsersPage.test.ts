import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import { defineComponent } from 'vue'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  listUsers: vi.fn(async () => [{
    id: 2,
    username: 'a_really_long_username_for_layout_testing',
    display_name: 'A display name long enough to overflow a phone card',
    email: null,
    role: 'user',
    providers: [],
    created_at: 1_760_000_000,
    updated_at: 1_760_000_000,
  }]),
  updateUserRole: vi.fn(),
  deleteUser: vi.fn(),
}))

import UsersPage from './UsersPage.vue'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

const Stub = defineComponent({ template: '<div />' })

async function mountOnPhone(phone = true) {
  vi.spyOn(window, 'matchMedia').mockReturnValue({ matches: phone, addEventListener: vi.fn(), removeEventListener: vi.fn() } as unknown as MediaQueryList)
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/admin/users', component: Stub },
      { path: '/admin/invitations', name: 'admin-invitations', component: Stub },
    ],
  })
  router.push('/admin/users')
  await router.isReady()
  const wrapper = mount(UsersPage, { global: { plugins: [router] } })
  await flushPromises()
  return wrapper
}

it('counts one user in the singular', async () => {
  const wrapper = await mountOnPhone(false)
  expect(wrapper.text()).toContain('1 user')
  expect(wrapper.text()).not.toContain('1 users')
})

describe('UsersPage on a phone', () => {
  it('has no password replacement action', async () => {
    const wrapper = await mountOnPhone()
    expect(wrapper.text()).not.toContain('Reset password')
    expect(wrapper.text()).toContain('Password recovery for password-only accounts requires a local operator.')
    expect(wrapper.find('input[type="password"]').exists()).toBe(false)
  })
  it('ellipsizes a long username and display name inside the user card', async () => {
    const wrapper = await mountOnPhone()
    const card = wrapper.get('.data-card')
    const byText = (text: string) => card.findAll('div').find(div => div.text() === text)!

    const username = byText('a_really_long_username_for_layout_testing')
    const displayName = byText('A display name long enough to overflow a phone card')
    expect(username.classes()).toContain('truncate')
    expect(displayName.classes()).toContain('truncate')

    // The names' column may shrink below its text; the role badge keeps its size.
    const names = username.element.parentElement!
    expect(names.classList).toContain('min-w-0')
    expect(names.nextElementSibling!.classList).toContain('shrink-0')
  })

  it('wraps the card actions instead of pushing Delete out of a 320 px card', async () => {
    const wrapper = await mountOnPhone()
    const card = wrapper.get('.data-card')
    const actions = card.findAll('button').find(b => b.text() === 'Delete')!.element.parentElement!
    expect(actions.classList).toContain('flex-wrap')
  })
})

describe('UsersPage wording', () => {
  it('shows a dash, not the entity text, when a user has no email', async () => {
    const wrapper = await mountOnPhone(false)
    const row = wrapper.get('tbody tr')
    expect(row.text()).not.toContain('&mdash;')
    expect(row.text()).toContain('—')
  })

  it('writes the origin and the invite button in sentence case', async () => {
    const wrapper = await mountOnPhone(false)
    expect(wrapper.get('tbody tr').text()).toContain('Local')
    expect(wrapper.text()).toContain('Invite user')
  })

  it('names roles in the card view the same way as the table view', async () => {
    const wrapper = await mountOnPhone()
    const options = wrapper.get('.data-card select').findAll('option').map(option => option.text())
    expect(options).toEqual(['Admin', 'User'])
  })
})
