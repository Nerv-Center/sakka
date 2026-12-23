import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import { defineComponent } from 'vue'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  updateUserRole: vi.fn(),
  deleteUser: vi.fn(),
}))

vi.mock('@/api/users', () => ({
  getUserList: vi.fn(async () => ({
    users: [{
      id: 2,
      username: 'a_really_long_username_for_layout_testing',
      display_name: 'A display name long enough to overflow a phone card',
      email: null,
      role: 'user',
      disabled: false,
      can_change_access: true,
      providers: [],
      created_at: 1_760_000_000,
      updated_at: 1_760_000_000,
      upload_used_bytes: 1.2 * 1024 ** 3,
      upload_allowance: { kind: 'default', bytes: null },
    }],
    total: 1,
    default_upload_allowance_bytes: 2 * 1024 ** 3,
  })),
  updateUploadAllowance: vi.fn(async () => ({ kind: 'none', bytes: null })),
  setUserDisabled: vi.fn(),
}))

import { getUserList, setUserDisabled, updateUploadAllowance } from '@/api/users'
import { updateUserRole } from '@/api/client'
import { HttpError } from '@/api/http-error'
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
  const wrapper = mount(UsersPage, { global: { plugins: [router] }, attachTo: document.body })
  await flushPromises()
  return wrapper
}

// The popover reports a show or hide one task later, as the browser does.
const settle = async () => { await flushPromises(); await new Promise(resolve => setTimeout(resolve, 0)) }

it('counts one user in the singular', async () => {
  const wrapper = await mountOnPhone(false)
  expect(wrapper.text()).toContain('1 user')
  expect(wrapper.text()).not.toContain('1 users')
})

describe('UsersPage on a phone', () => {
  it('has no password replacement action', async () => {
    const wrapper = await mountOnPhone()
    expect(wrapper.text()).not.toContain('Reset password')
    expect(wrapper.text()).not.toContain('Password recovery')
    expect(wrapper.find('input[type="password"]').exists()).toBe(false)
  })
  it('ellipsizes a long username and display name inside the user card', async () => {
    const wrapper = await mountOnPhone()
    const card = wrapper.get('.data-card')
    const username = card.get('div.font-medium')
    const displayName = username.element.parentElement!.nextElementSibling!
    expect(username.text()).toBe('a_really_long_username_for_layout_testing')
    expect(displayName.textContent).toBe('A display name long enough to overflow a phone card')
    expect(username.classes()).toContain('truncate')
    expect(displayName.classList).toContain('truncate')

    // The names' column may shrink below its text; the role badge keeps its size.
    const names = username.element.parentElement!.parentElement!
    expect(names.classList).toContain('min-w-0')
    expect(names.nextElementSibling!.classList).toContain('shrink-0')
  })

  it('puts the role select on its own line, with Upload allowance and Delete on the next', async () => {
    const wrapper = await mountOnPhone()
    const card = wrapper.get('.data-card')
    expect(card.find('select').exists()).toBe(false)
    const select = card.get('.select-trigger').element.parentElement!
    const buttons = card.findAll('button').filter(b => ['Upload allowance', 'Delete'].includes(b.text()))
    const actions = buttons[0]!.element.parentElement!
    expect(buttons[1]!.element.parentElement).toBe(actions)
    expect(select.parentElement).not.toBe(actions)
    expect(select.nextElementSibling).toBe(actions)
    expect(actions.classList).toContain('flex-wrap')
  })

  it('draws the card Delete button on the danger tint', async () => {
    const wrapper = await mountOnPhone()
    const remove = wrapper.get('.data-card').findAll('button').find(b => b.text() === 'Delete')!
    expect(remove.classes()).toEqual(expect.arrayContaining(['bg-admin-danger-soft', 'text-admin-danger-text']))
    expect(remove.classes().filter(c => /red/.test(c))).toEqual([])
  })

  it('outlines the card Delete button in its text colour on hover', async () => {
    const wrapper = await mountOnPhone()
    const remove = wrapper.get('.data-card').findAll('button').find(b => b.text() === 'Delete')!
    expect(remove.classes()).toEqual(expect.arrayContaining(['hover:ring-1', 'hover:ring-inset', 'hover:ring-current']))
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
    const select = wrapper.get('.data-card .select-trigger').element.parentElement!
    const options = Array.from(select.querySelectorAll('[role="option"]')).map(option => option.textContent!.trim())
    expect(options).toEqual(['Admin', 'User'])
  })

  it('takes the header title, the Created label and the delete action names from the UI language', async () => {
    const wrapper = await mountOnPhone(false)
    expect(wrapper.get('h1').text()).toBe('Users')
    expect(wrapper.findAll('thead th').map(th => th.text())).toContain('Created')
    expect(wrapper.find('tbody tr button[aria-label="Delete a_really_long_username_for_layout_testing"]').exists()).toBe(true)
    expect(wrapper.find('tbody tr button[aria-label="Delete user"]').exists()).toBe(false)
  })
})

describe('UsersPage role select', () => {
  it('uses the shared select in the table row and commits a chosen role at once', async () => {
    vi.mocked(updateUserRole).mockResolvedValue({ ...(await getUserList()).users[0]!, role: 'admin' })
    const wrapper = await mountOnPhone(false)
    const row = wrapper.get('tbody tr')
    expect(row.find('select').exists()).toBe(false)
    await row.get('.select-trigger').trigger('click')
    await settle()
    await row.get('[role="option"][data-value="admin"]').trigger('click')
    await settle()
    expect(updateUserRole).toHaveBeenCalledTimes(1)
    expect(updateUserRole).toHaveBeenCalledWith(2, 'admin')
    expect(wrapper.get('tbody tr .select-trigger').text()).toBe('Admin')
  })

  it('choosing a role on the phone card commits it without opening anything else', async () => {
    vi.mocked(updateUserRole).mockResolvedValue({ ...(await getUserList()).users[0]!, role: 'admin' })
    const wrapper = await mountOnPhone()
    const card = wrapper.get('.data-card')
    await card.get('.select-trigger').trigger('click')
    await settle()
    await card.get('[role="option"][data-value="admin"]').trigger('click')
    await settle()
    expect(updateUserRole).toHaveBeenCalledWith(2, 'admin')
    expect(document.querySelector('dialog')).toBeNull()
  })
})

describe('UsersPage uploads', () => {
  it('puts the Uploads column between Origin and Created', async () => {
    const wrapper = await mountOnPhone(false)
    const headers = wrapper.findAll('thead th').map(th => th.text())
    const origin = headers.indexOf('Origin')
    expect(headers.slice(origin, origin + 3)).toEqual(['Origin', 'Uploads', 'Created'])
  })

  it('shows usage against the site default allowance', async () => {
    const wrapper = await mountOnPhone(false)
    const row = wrapper.get('tbody tr')
    expect(row.text()).toContain('1.2 GB of 2.0 GB')
    expect(row.find('[role="progressbar"]').exists()).toBe(true)
  })

  it('wraps a long username in the table', async () => {
    const wrapper = await mountOnPhone(false)
    const name = wrapper.get('tbody tr td div.font-medium')
    expect(name.text()).toBe('a_really_long_username_for_layout_testing')
    expect(name.classes()).toContain('[overflow-wrap:anywhere]')
    expect(name.classes()).toContain('max-w-[200px]')
  })

  it('sets an allowance from the row action and updates the row without a reload', async () => {
    const wrapper = await mountOnPhone(false)
    const loads = vi.mocked(getUserList).mock.calls.length
    await wrapper.get('tbody tr button[aria-label="Upload allowance"]').trigger('click')
    await flushPromises()
    const dialog = document.querySelector('dialog') as HTMLElement
    expect(dialog.textContent).toContain('Upload allowance for a_really_long_username_for_layout_testing')
    const none = Array.from(dialog.querySelectorAll<HTMLInputElement>('input[type="radio"]'))
      .find(r => r.closest('label')!.textContent!.trim() === 'No limit')!
    none.checked = true
    none.dispatchEvent(new Event('change'))
    await flushPromises()
    Array.from(dialog.querySelectorAll('button')).find(b => b.textContent!.trim() === 'Save')!.click()
    await flushPromises()

    expect(updateUploadAllowance).toHaveBeenCalledWith(2, 'none')
    expect(document.querySelector('dialog')).toBeNull()
    const row = wrapper.get('tbody tr')
    expect(row.text()).toContain('1.2 GB')
    expect(row.text()).toContain('No limit')
    expect(row.find('[role="progressbar"]').exists()).toBe(false)
    expect(getUserList).toHaveBeenCalledTimes(loads)
  })

  it('shows an Uploads line and an Upload allowance button on the phone card', async () => {
    const wrapper = await mountOnPhone()
    const card = wrapper.get('.data-card')
    const labels = card.findAll('.data-card-label').map(l => l.text())
    expect(labels).toEqual(['Email', 'Origin', 'Uploads', 'Created'])
    expect(card.text()).toContain('1.2 GB of 2.0 GB')
    const buttons = card.findAll('button').filter(b => !b.classes('select-trigger')).map(b => b.text())
    expect(buttons).toEqual(['Upload allowance', 'Disable', 'Delete'])
  })
})

describe('UsersPage account access', () => {
  const username = 'a_really_long_username_for_layout_testing'
  const accessButton = (action: 'Enable' | 'Disable') =>
    `button[aria-label="${action} account ${username}"]`

  it('only offers account access changes for rows with the capability', async () => {
    const list = await getUserList()
    vi.mocked(getUserList).mockResolvedValueOnce({
      ...list,
      users: [
        list.users[0]!,
        { ...list.users[0]!, id: 1, username: 'admin', role: 'admin', can_change_access: false },
      ],
      total: 2,
    })
    const wrapper = await mountOnPhone(false)
    expect(wrapper.get(accessButton('Disable')).find('.i-carbon-locked').exists()).toBe(true)
    const protectedRow = wrapper.findAll('tbody tr').find(row => row.text().includes('admin'))!
    expect(protectedRow.find('button[aria-label^="Disable account"]').exists()).toBe(false)
  })

  it('preserves current access and allowance when a role response contains older values', async () => {
    const list = await getUserList()
    const enabled = list.users[0]!
    const disabled = { ...enabled, id: 3, username: 'disabled-user', disabled: true }
    vi.mocked(getUserList).mockResolvedValueOnce({ ...list, users: [enabled, disabled], total: 2 })
    vi.mocked(updateUserRole).mockResolvedValueOnce({
      ...disabled,
      role: 'admin',
      disabled: false,
      upload_allowance: { kind: 'none', bytes: null },
    })
    const wrapper = await mountOnPhone(false)
    const row = wrapper.findAll('tbody tr').find(candidate => candidate.text().includes(disabled.username))!
    const enabledRow = wrapper.findAll('tbody tr').find(candidate => candidate.text().includes(username))!
    const enabledRowText = enabledRow.text()
    const assertAccess = () => {
      expect(row.get('button[aria-label="Enable account disabled-user"]').find('.i-carbon-unlocked').exists()).toBe(true)
      expect(row.get('.badge--warning').text()).toBe('Disabled')
      expect(enabledRow.find(accessButton('Disable')).exists()).toBe(true)
      expect(enabledRow.find('.badge--warning').exists()).toBe(false)
      expect(enabledRow.text()).toBe(enabledRowText)
    }

    await row.get('.select-trigger').trigger('click')
    await settle()
    await row.get('[role="option"][data-value="admin"]').trigger('click')
    await settle()
    expect(row.get('.select-trigger').text()).toBe('Admin')
    assertAccess()

    await row.get('button[aria-label="Upload allowance"]').trigger('click')
    await flushPromises()
    const dialog = document.querySelector('dialog')!
    const none = Array.from(dialog.querySelectorAll<HTMLInputElement>('input[type="radio"]'))
      .find(radio => radio.closest('label')!.textContent!.trim() === 'No limit')!
    const selected = dialog.querySelector<HTMLInputElement>('input[type="radio"]:checked')!
    expect(selected.closest('label')!.textContent!.trim()).toBe('Default (2.0 GB)')
    expect(none.checked).toBe(false)
    none.checked = true
    none.dispatchEvent(new Event('change'))
    await flushPromises()
    Array.from(dialog.querySelectorAll('button')).find(button => button.textContent!.trim() === 'Save')!.click()
    await flushPromises()
    expect(updateUploadAllowance).toHaveBeenLastCalledWith(disabled.id, 'none')
    assertAccess()
  })

  it.each([
    { disabled: false, action: 'Disable', lines: ['This signs them out.', 'Their API tokens are revoked and their scheduled posts are blocked.'] },
    { disabled: true, action: 'Enable', lines: ['They can sign in again.', 'Revoked API tokens stay revoked.'] },
  ])('names the account as code and what $action does, one sentence per paragraph', async ({ disabled, action, lines }) => {
    const name = 'n'.repeat(64)
    const list = await getUserList()
    vi.mocked(getUserList).mockResolvedValueOnce({ ...list, users: [{ ...list.users[0]!, username: name, disabled }] })
    const wrapper = await mountOnPhone()
    await wrapper.get(`button[aria-label="${action} account ${name}"]`).trigger('click')
    const dialog = document.querySelector('dialog')!
    expect(dialog.querySelector('h2')!.textContent!.trim()).toBe(`${action} account`)
    expect(dialog.querySelector('code')!.textContent).toBe(name)
    expect(dialog.querySelector('code')!.className).toContain('[overflow-wrap:anywhere]')
    expect(Array.from(dialog.querySelectorAll('p')).map(p => p.textContent!.trim())).toEqual(lines)
  })

  it('shows why the server refused to disable an account', async () => {
    const reason = 'Cannot disable the last admin'
    vi.mocked(setUserDisabled).mockRejectedValueOnce(new HttpError(reason, 400))
    const wrapper = await mountOnPhone()
    await wrapper.get(accessButton('Disable')).trigger('click')
    document.querySelector<HTMLButtonElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()
    expect(document.querySelector('dialog [role="alert"]')!.textContent!.trim()).toBe(reason)
    expect(wrapper.find('.badge--warning').exists()).toBe(false)
  })

  it('asks to try again when the server could not be reached', async () => {
    vi.mocked(setUserDisabled).mockRejectedValueOnce(new TypeError('Failed to fetch'))
    const wrapper = await mountOnPhone()
    await wrapper.get(accessButton('Disable')).trigger('click')
    document.querySelector<HTMLButtonElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()
    expect(document.querySelector('dialog [role="alert"]')!.textContent!.trim()).toBe('Could not disable this account. Try again.')
  })

  it('changes just the confirmed row after a successful save', async () => {
    const list = await getUserList()
    const other = { ...list.users[0]!, id: 3, username: 'another-user' }
    vi.mocked(getUserList).mockResolvedValueOnce({ ...list, users: [...list.users, other], total: 2 })
    vi.mocked(setUserDisabled).mockResolvedValueOnce({ id: 2, disabled: true })
    const wrapper = await mountOnPhone()
    await wrapper.get(accessButton('Disable')).trigger('click')
    document.querySelector<HTMLButtonElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()
    expect(setUserDisabled).toHaveBeenLastCalledWith(2, true)
    expect(wrapper.get(accessButton('Enable')).text()).toBe('Enable')
    expect(wrapper.get('button[aria-label="Disable account another-user"]').text()).toBe('Disable')
    expect(wrapper.findAll('.badge--warning').map(badge => badge.text())).toEqual(['Disabled'])
  })
})
