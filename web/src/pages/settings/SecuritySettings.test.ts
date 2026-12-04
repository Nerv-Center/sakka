import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  listUsers: vi.fn(),
  patchInstanceSettings: vi.fn(),
  patchUserSettings: vi.fn(),
  patchSpaceSettings: vi.fn(),
  lastRestartRequired: { value: [] },
}))

import * as client from '@/api/client'
import SecuritySettings from './SecuritySettings.vue'
import type { PatchSettingsResponse } from '@/api/client'

const persisted = {
  roles: {
    admin: {
      local: { allowed: true, mfa: 'exempt' },
      lan: { allowed: true, mfa: 'required' },
      wan: { allowed: false, mfa: 'required' },
    },
    user: {
      local: { allowed: true, mfa: 'optional' },
      lan: { allowed: true, mfa: 'optional' },
      wan: { allowed: true, mfa: 'optional' },
    },
  },
  users: {
    42: {
      local: { allowed: true, mfa: 'required' },
      lan: { allowed: false, mfa: 'required' },
      wan: { allowed: false, mfa: 'required' },
    },
  },
}

const okResponse = (): PatchSettingsResponse => ({ values: {}, secrets_set: {}, restart_required: [] })

let wrappers: ReturnType<typeof mount>[] = []
async function mountPage() {
  const wrapper = mount(SecuritySettings, { attachTo: document.body })
  wrappers.push(wrapper)
  await flushPromises()
  return wrapper
}

async function expandAdmin(wrapper: ReturnType<typeof mount>) {
  await wrapper.findAllComponents({ name: 'DisclosureSection' })[0]!.vm.$emit('update:open', true)
  await flushPromises()
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.spyOn(console, 'warn')
  vi.mocked(client.listUsers).mockResolvedValue([{ id: 42, username: 'test-user', role: 'user' }] as never)
  vi.mocked(client.getSettings).mockResolvedValue({
    config: {}, themes: [], runtime_settings: { 'security.mac_config': JSON.stringify(persisted) },
  } as never)
  vi.mocked(client.patchInstanceSettings).mockResolvedValue(okResponse())
})

afterEach(() => {
  for (const wrapper of wrappers) wrapper.unmount()
  wrappers = []
  document.body.innerHTML = ''
  try { expect(console.warn).not.toHaveBeenCalled() }
  finally { vi.restoreAllMocks() }
})

describe('SecuritySettings — whole-policy commits', () => {
  it('loads the persisted custom policy rather than replacing it with defaults', async () => {
    const wrapper = await mountPage()
    expect(wrapper.text()).toContain('1 MFA required')
  })

  it('asks before newly allowing admin WAN; cancel sends nothing and confirm patches the whole blob', async () => {
    const wrapper = await mountPage()
    await expandAdmin(wrapper)
    const wan = wrapper.get('[data-role="admin"][data-zone="wan"]')

    await wan.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(document.body.textContent).toContain('Reduce protection?')
    expect(document.body.textContent).toContain('This reduces protection for admin. Network: Internet.')
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()

    document.querySelector<HTMLElement>('[data-testid="confirm-modal-cancel"]')!.click()
    await flushPromises()
    expect(wan.get('[role="switch"]').attributes('aria-checked')).toBe('false')
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()

    await wan.get('[role="switch"]').trigger('click')
    document.querySelector<HTMLElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()

    const patch = vi.mocked(client.patchInstanceSettings).mock.calls[0]![0] as Record<string, string>
    expect(patch).toHaveProperty('security.mac_config')
    expect(patch['security.mac_config']).toContain('"wan":{"allowed":true')
  })

  it('rolls visible state back on failure and Retry reapplies the failed whole-policy snapshot', async () => {
    vi.mocked(client.patchInstanceSettings).mockRejectedValueOnce(new Error('write failed'))
    const wrapper = await mountPage()
    await expandAdmin(wrapper)
    const localSwitch = wrapper.get('[data-role="admin"][data-zone="local"] [role="switch"]')

    await localSwitch.trigger('click')
    await flushPromises()

    expect(localSwitch.attributes('aria-checked')).toBe('true')
    expect(wrapper.get('[data-testid="security-policy-error"]').text()).toContain('write failed')

    vi.mocked(client.patchInstanceSettings).mockResolvedValueOnce(okResponse())
    await wrapper.get('[data-testid="security-policy-retry"]').trigger('click')
    await flushPromises()

    expect(localSwitch.attributes('aria-checked')).toBe('false')
    expect(wrapper.find('[data-testid="security-policy-error"]').exists()).toBe(false)
  })

  it('uses one page-wide busy guard for every zone control', async () => {
    let resolvePatch!: (response: PatchSettingsResponse) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValueOnce(new Promise(resolve => { resolvePatch = resolve }))
    const wrapper = await mountPage()
    await expandAdmin(wrapper)

    await wrapper.get('[data-role="admin"][data-zone="local"] [role="switch"]').trigger('click')
    await flushPromises()

    for (const toggle of wrapper.findAll('[data-zone] [role="switch"]')) {
      expect(toggle.attributes('disabled')).toBeDefined()
    }

    resolvePatch(okResponse())
    await flushPromises()
  })

  it('routes user override creation, deletion, and zone changes through the same whole-blob commit', async () => {
    const wrapper = await mountPage()

    await wrapper.get('[data-testid="security-add-override"]').trigger('click')
    await wrapper.get('[data-testid="security-new-user-id"]').setValue('17')
    await wrapper.get('[data-testid="security-confirm-add-override"]').trigger('click')
    await flushPromises()
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
    expect(document.body.textContent).toContain('Change user override?')
    document.querySelector<HTMLElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()
    expect(client.patchInstanceSettings).toHaveBeenCalledTimes(1)

    await wrapper.get('[data-user-id="42"] [data-testid="security-remove-override"]').trigger('click')
    await flushPromises()
    expect(client.patchInstanceSettings).toHaveBeenCalledTimes(1)
    document.querySelector<HTMLElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()
    expect(client.patchInstanceSettings).toHaveBeenCalledTimes(2)

    const userWan = wrapper.get('[data-user-id="17"] [data-zone="wan"]')
    await userWan.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(client.patchInstanceSettings).toHaveBeenCalledTimes(3)
  })

  it('applies the same lowering confirmation to a user override zone', async () => {
    const wrapper = await mountPage()
    const bobWan = wrapper.get('[data-user-id="42"] [data-zone="wan"]')

    await bobWan.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(document.body.textContent).toContain('Reduce protection?')
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()

    document.querySelector<HTMLElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()
    expect(client.patchInstanceSettings).toHaveBeenCalledTimes(1)
  })

  it('shows the server error in the User ID row when the account is unknown and adds nothing', async () => {
    vi.mocked(client.patchInstanceSettings).mockRejectedValueOnce(new Error('User 999 does not exist'))
    const wrapper = await mountPage()
    await wrapper.get('[data-testid="security-add-override"]').trigger('click')
    const row = wrapper.get('[data-testid="security-add-row"]')
    expect(row.text()).toContain('User ID')
    expect(row.text()).not.toContain('New overrides start')
    await wrapper.get('[data-testid="security-new-user-id"]').setValue('999')
    await wrapper.get('[data-testid="security-confirm-add-override"]').trigger('click')
    await flushPromises()
    document.querySelector<HTMLElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(row.get('[role="alert"]').text()).toBe('User 999 does not exist')
    expect(row.text()).toContain('User 999 does not exist')
    expect(wrapper.find('[data-testid="security-policy-error"]').exists()).toBe(false)
    expect(wrapper.find('[data-user-id="999"]').exists()).toBe(false)
    expect(wrapper.findAll('[data-testid="security-remove-override"]')).toHaveLength(1)
    const input = wrapper.get<HTMLInputElement>('[data-testid="security-new-user-id"]')
    expect(input.element.value).toBe('999')
    expect(input.attributes('aria-describedby')).toBe(row.get('[role="alert"]').attributes('id'))
    const buttons = row.findAll('button').map(button => button.text())
    expect(buttons).toEqual(['Add', 'Cancel'])
  })

  it('adds a valid account from the row and shows its heading row with name, role and Remove', async () => {
    vi.mocked(client.listUsers).mockResolvedValue([
      { id: 42, username: 'test-user', role: 'user' },
      { id: 17, username: 'Mira Okafor', role: 'admin' },
    ] as never)
    const wrapper = await mountPage()
    await wrapper.get('[data-testid="security-add-override"]').trigger('click')
    await wrapper.get('[data-testid="security-new-user-id"]').setValue('17')
    await wrapper.get('[data-testid="security-confirm-add-override"]').trigger('click')
    await flushPromises()
    document.querySelector<HTMLElement>('[data-testid="confirm-modal-confirm"]')!.click()
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledTimes(1)
    const heading = wrapper.get('[data-user-id="17"] .override-heading')
    expect(heading.text()).toContain('Mira Okafor')
    expect(heading.text()).toContain('Mira Okafor Admin')
    expect(heading.getComponent({ name: 'Badge' }).text()).toBe('Admin')
    expect(heading.get('[data-testid="security-remove-override"]').text()).toBe('Remove')
    expect(wrapper.find('[data-testid="security-add-row"]').exists()).toBe(false)
  })

  it('rejects a nonnumeric user id before confirmation or PATCH', async () => {
    const wrapper = await mountPage()
    await wrapper.get('[data-testid="security-add-override"]').trigger('click')
    await wrapper.get('[data-testid="security-new-user-id"]').setValue('alice')
    await wrapper.get('[data-testid="security-confirm-add-override"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-testid="security-add-row"] [role="alert"]').text()).toContain('numeric user ID')
    expect(document.querySelector('[data-testid="confirm-modal-confirm"]')).toBeNull()
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
  })
})


describe('SecuritySettings — accurate and recoverable policy display', () => {
  it.each([undefined, '{}', '{"roles":{"admin":{"local":{"mfa":"required"}}}}'])('matches server defaults for missing policy fields: %s', async raw => {
    vi.mocked(client.getSettings).mockResolvedValue({ runtime_settings: { 'security.mac_config': raw } } as never)
    const wrapper = await mountPage()
    await expandAdmin(wrapper)
    for (const zone of ['local', 'lan', 'wan']) {
      expect(wrapper.get(`[data-role="admin"][data-zone="${zone}"] [role="switch"]`).attributes('aria-checked')).toBe('true')
    }
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
  })

  it.each(['{bad', '{"roles":{"admin":{"wan":{"allowed":"false"}}}}'])('blocks editing an unreadable stored policy: %s', async raw => {
    vi.mocked(client.getSettings).mockResolvedValue({ runtime_settings: { 'security.mac_config': raw } } as never)
    const wrapper = await mountPage()
    expect(wrapper.find('[data-testid="security-add-override"]').exists()).toBe(false)
    expect(wrapper.find('[role="switch"]').exists()).toBe(false)
    expect(wrapper.get('[role="alert"]').text()).toContain('could not be read')
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('shows a retry instead of editable defaults after loading fails', async () => {
    vi.mocked(client.getSettings).mockRejectedValueOnce(new Error('Policy unavailable'))
    const wrapper = await mountPage()
    expect(wrapper.find('[data-testid="security-add-override"]').exists()).toBe(false)
    expect(wrapper.get('[role="alert"]').text()).toContain('Policy unavailable')
    await wrapper.get('[data-testid="security-load-retry"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="security-add-override"]').exists()).toBe(true)
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('keeps unrelated stored roles when editing a visible role', async () => {
    const stored = { ...persisted, roles: { ...persisted.roles, legacy: persisted.roles.user } }
    vi.mocked(client.getSettings).mockResolvedValue({ runtime_settings: { 'security.mac_config': JSON.stringify(stored) } } as never)
    const wrapper = await mountPage()
    await expandAdmin(wrapper)
    await wrapper.get('[data-role="admin"][data-zone="local"] [role="switch"]').trigger('click')
    await flushPromises()
    const patch = vi.mocked(client.patchInstanceSettings).mock.calls[0]![0] as Record<string, string>
    expect(JSON.parse(patch['security.mac_config']!).roles.legacy).toEqual(stored.roles.legacy)
  })

  it('puts internet warnings on the affected role and user override', async () => {
    const stored = structuredClone(persisted)
    stored.users[42].wan = { allowed: true, mfa: 'exempt' }
    vi.mocked(client.getSettings).mockResolvedValue({ runtime_settings: { 'security.mac_config': JSON.stringify(stored) } } as never)
    const wrapper = await mountPage()
    expect(wrapper.get('[data-role-panel="user"]').text()).toContain('Internet sign-in does not require MFA')
    expect(wrapper.get('[data-role-panel="admin"]').text()).not.toContain('Internet sign-in does not require MFA')
    expect(wrapper.get('[data-user-id="42"]').text()).toContain('MFA is skipped for internet sign-in')
    expect(wrapper.text()).not.toContain('Privileged roles')
  })

  it('confirms a weaker MFA selection and preserves the old selection on cancel', async () => {
    const wrapper = await mountPage()
    await expandAdmin(wrapper)
    const picker = wrapper.get('[data-user-id="42"] [data-zone="local"]').findComponent({ name: 'SearchSelect' })
    await picker.vm.$emit('update:modelValue', 'optional')
    await flushPromises()
    expect(document.body.textContent).toContain('Reduce protection?')
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
    document.querySelector<HTMLElement>('[data-testid="confirm-modal-cancel"]')!.click()
    await flushPromises()
    expect(picker.props('modelValue')).toBe('required')
  })
})


it('shows enforced admin MFA without rewriting the stored policy', async () => {
  vi.mocked(client.getSettings).mockResolvedValue({ runtime_settings: {} } as never)
  const wrapper = await mountPage()
  const lan = wrapper.get('[data-role="admin"][data-zone="lan"]')
  expect(lan.text()).toContain('Always required for site admins')
  expect(lan.findComponent({ name: 'SearchSelect' }).exists()).toBe(false)
  expect(client.patchInstanceSettings).not.toHaveBeenCalled()
})

it('applies the admin MFA floor to an account override too', async () => {
  vi.mocked(client.listUsers).mockResolvedValue([{ id: 42, username: 'test-admin', role: 'admin' }] as never)
  const stored = structuredClone(persisted)
  stored.users[42].wan = { allowed: true, mfa: 'exempt' }
  vi.mocked(client.getSettings).mockResolvedValue({ runtime_settings: { 'security.mac_config': JSON.stringify(stored) } } as never)
  const wrapper = await mountPage()
  const wan = wrapper.get('[data-user-id="42"] [data-zone="wan"]')
  expect(wan.text()).toContain('Always required for site admins')
  expect(wan.findComponent({ name: 'SearchSelect' }).exists()).toBe(false)
  expect(wrapper.get('[data-user-id="42"]').text()).not.toContain('MFA is skipped')
})
