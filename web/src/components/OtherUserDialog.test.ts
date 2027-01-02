import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { ref } from 'vue'

const page = vi.hoisted(() => ({ state: undefined as unknown as Record<string, unknown> }))
vi.mock('@/composables/useOtherUser', () => ({ useOtherUser: () => page.state }))
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user: ref({ id: 1, username: 'erik', display_name: 'Erik Sund' }) }) }))

import OtherUserDialog from './OtherUserDialog.vue'
import OtherUserStatus from './OtherUserStatus.vue'

const nora = { id: '2', name: 'Nora Lind', username: 'nora' }
const actions = { closeWindow: vi.fn(), signIn: vi.fn(), continueAsSignedIn: vi.fn() }
const open = (signedInNow: unknown, changesNotSaved = false, component: typeof OtherUserDialog | typeof OtherUserStatus = OtherUserDialog) => {
  page.state = { signedInNow: ref(signedInNow), changesNotSaved: ref(changesNotSaved), ...actions }
  return mount(component, { attachTo: document.body, global: { plugins: [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })] } })
}
beforeEach(() => vi.clearAllMocks())

describe('OtherUserDialog', () => {
  it('shows both users and what each button does', async () => {
    const view = open(nora, true)
    expect(view.get('h2').text()).toBe('Another user is signed in')
    expect(view.findAll('.signed-out-account').map(row => row.findAll('.who > div').map(line => line.text()))).toEqual([
      ['Signed in now', 'Nora Lind', '@nora'],
      ['Sign in as', 'Erik Sund', '@erik'],
    ])
    expect(view.text()).toContain('Changes on this page are not saved.')
    const buttons = view.findAll('button')
    expect(buttons.map(button => button.text())).toEqual(['Close', 'Continue as Nora Lind', 'Sign in'])
    for (const button of buttons) await button.trigger('click')
    for (const action of Object.values(actions)) expect(action).toHaveBeenCalledOnce()
    view.unmount()
  })

  it('leaves the line out when nothing was changed', () => {
    const view = open(nora)
    expect(view.text()).not.toContain('not saved')
    view.unmount()
  })

  it.each([['unknown', 'Another user is signed in'], ['nobody', 'You are signed out']])('offers only the sign-in when it is %s who is signed in', (who, title) => {
    const view = open(who)
    expect(view.get('h2').text()).toBe(title)
    expect(view.findAll('.signed-out-account')).toHaveLength(1)
    expect(view.findAll('button').map(button => button.text())).toEqual(['Close', 'Sign in'])
    view.unmount()
  })
})

describe('OtherUserStatus', () => {
  it.each([[nora, 'Another user signed in'], ['unknown', 'Another user signed in'], ['nobody', 'Signed out']])('says why nothing can be saved and signs in', async (who, text) => {
    const view = open(who, false, OtherUserStatus)
    expect(view.get('[role=status]').text()).toBe(text)
    await view.get('button').trigger('click')
    expect(actions.signIn).toHaveBeenCalledOnce()
    view.unmount()
  })
})
