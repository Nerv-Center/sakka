import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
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
  vi.mocked(client.getSettings).mockResolvedValue({
    config: {}, themes: [], runtime_settings: { 'security.mac_config': JSON.stringify(persisted) },
  } as never)
  vi.mocked(client.patchInstanceSettings).mockResolvedValue(okResponse())
})

afterEach(() => {
  for (const wrapper of wrappers) wrapper.unmount()
  wrappers = []
  document.body.innerHTML = ''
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

  it('rejects a nonnumeric user id before confirmation or PATCH', async () => {
    const wrapper = await mountPage()
    await wrapper.get('[data-testid="security-add-override"]').trigger('click')
    await wrapper.get('[data-testid="security-new-user-id"]').setValue('alice')
    await wrapper.get('[data-testid="security-confirm-add-override"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-testid="security-user-id-error"]').text()).toContain('numeric user ID')
    expect(document.querySelector('[data-testid="confirm-modal-confirm"]')).toBeNull()
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
  })
})
