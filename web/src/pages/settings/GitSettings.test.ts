import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type DOMWrapper, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('vue-router', () => ({ onBeforeRouteLeave: () => {} }))
vi.mock('@/api/client', () => ({
  getGitStatus: vi.fn(),
  getGitConfig: vi.fn(),
  updateGitConfig: vi.fn(),
  syncToRemote: vi.fn(),
  listGitRemotes: vi.fn(),
  createGitRemote: vi.fn(),
  updateGitRemote: vi.fn(),
  deleteGitRemote: vi.fn(),
  syncGitRemote: vi.fn(),
  getGitRemoteStatuses: vi.fn(),
  patchInstanceSettings: vi.fn(),
  patchUserSettings: vi.fn(),
  patchSpaceSettings: vi.fn(),
  lastRestartRequired: { value: [] },
}))

import * as client from '@/api/client'
import GitSettings from './GitSettings.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import FormField from '@/components/ui/FormField.vue'

const gitConfig = (overrides: Record<string, unknown> = {}) => ({
  enabled: true,
  remote_url: 'https://old.example/repo.git',
  auth_method: 'token',
  username: 'alice',
  has_token: true,
  ...overrides,
})

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(client.getGitStatus).mockResolvedValue({
    initialized: true, total_versions: 2, remote_configured: true, unpushed_count: 0,
  } as never)
  vi.mocked(client.getGitConfig).mockResolvedValue(gitConfig() as never)
  vi.mocked(client.listGitRemotes).mockResolvedValue([])
  vi.mocked(client.getGitRemoteStatuses).mockResolvedValue([])
  vi.mocked(client.updateGitConfig).mockImplementation(async patch => gitConfig({
    ...patch,
    ...(patch.token !== undefined ? { has_token: patch.token !== '' } : {}),
  }) as never)
})

async function mountPage() {
  const wrapper = mount(GitSettings)
  await flushPromises()
  return wrapper
}

describe('GitSettings — per-field commits', () => {
  it('commits the remote URL as the only field in the partial PUT', async () => {
    const wrapper = await mountPage()
    const input = wrapper.get('[data-setting-id="git.remote_url"] input')
    await input.setValue('https://new.example/repo.git')
    await input.trigger('blur')
    await flushPromises()

    expect(client.updateGitConfig).toHaveBeenCalledWith({ remote_url: 'https://new.example/repo.git' })
  })

  it('uses explicit Set and Clear token actions that send only token', async () => {
    const wrapper = await mountPage()

    await wrapper.get('[data-setting-id="git.token"] [data-testid="secret-clear"]').trigger('click')
    await flushPromises()
    expect(client.updateGitConfig).toHaveBeenLastCalledWith({ token: '' })

    await wrapper.get('[data-setting-id="git.token"] [data-testid="secret-input"]').setValue('replacement')
    await wrapper.get('[data-setting-id="git.token"] [data-testid="secret-set"]').trigger('click')
    await flushPromises()
    expect(client.updateGitConfig).toHaveBeenLastCalledWith({ token: 'replacement' })
  })

  it('serializes different row writes so whole-config PUTs cannot race', async () => {
    let resolveUrl!: (value: ReturnType<typeof gitConfig>) => void
    let resolveAuth!: (value: ReturnType<typeof gitConfig>) => void
    vi.mocked(client.updateGitConfig)
      .mockReturnValueOnce(new Promise(resolve => { resolveUrl = resolve }))
      .mockReturnValueOnce(new Promise(resolve => { resolveAuth = resolve }))

    const wrapper = await mountPage()
    const url = wrapper.get('[data-setting-id="git.remote_url"] input')
    await url.setValue('https://new.example/repo.git')
    await url.trigger('blur')
    await wrapper.get('[data-setting-id="git.auth_method"]').findComponent(SearchSelect).vm.$emit('update:modelValue', 'none')
    await flushPromises()

    expect(client.updateGitConfig).toHaveBeenCalledTimes(1)
    expect(client.updateGitConfig).toHaveBeenNthCalledWith(1, { remote_url: 'https://new.example/repo.git' })

    resolveUrl(gitConfig({ remote_url: 'https://new.example/repo.git' }))
    await flushPromises()
    expect(client.updateGitConfig).toHaveBeenCalledTimes(2)
    expect(client.updateGitConfig).toHaveBeenNthCalledWith(2, { auth_method: 'none' })

    resolveAuth(gitConfig({ remote_url: 'https://new.example/repo.git', auth_method: 'none' }))
    await flushPromises()
  })
})

// The trigger of a SearchSelect is a button, which FormField's <label for>
// does not reach; aria-labelledby names it by the label and its value.
function expectPickerNamedByItsLabel(form: Omit<DOMWrapper<Element>, 'exists'>) {
  const fields: VueWrapper<InstanceType<typeof FormField>>[] = form.findAllComponents(FormField)
  const field = fields.find(f => f.find('button[aria-haspopup="listbox"]').exists())!
  const [labelId] = field.get('button[aria-haspopup="listbox"]').attributes('aria-labelledby')?.split(' ') ?? []
  expect(labelId).toBeTruthy()
  expect(field.get(`[id="${labelId}"]`).text()).toBe(field.props('label'))
}

describe('GitSettings — remote edit form', () => {
  const remote = {
    codename: 'codeberg', remote_url: 'https://codeberg.org/a/b.git', auth_method: 'token',
    username: 'bot', has_token: true, assigned_spaces: 1,
  }

  async function openEdit() {
    vi.mocked(client.listGitRemotes).mockResolvedValue([remote] as never)
    const wrapper = await mountPage()
    const edit = wrapper.findAll('button').find(b => b.text() === 'Edit')!
    await edit.trigger('click')
    return wrapper
  }

  it('lays the fields out as rows', async () => {
    const wrapper = await openEdit()
    const fields = wrapper.get('[data-setting-id="git-remotes"]').findAllComponents(FormField)
    expect(fields.length).toBe(4)
    for (const f of fields) expect(f.props('layout')).toBe('row')
  })

  it('names the authentication picker by its label', async () => {
    const wrapper = await openEdit()
    expectPickerNamedByItsLabel(wrapper.get('[data-setting-id="git-remotes"]'))
  })

  it('keeps the token hint as the row hint', async () => {
    const wrapper = await openEdit()
    const tokenRow = wrapper.findAll('.form-field--row').find(r => r.text().includes('Token'))!
    expect(tokenRow.get('.form-field__text').text()).toContain('Leave blank to keep existing token')
  })

  it('Save sends the whole form once', async () => {
    vi.mocked(client.updateGitRemote).mockResolvedValue({ ...remote, remote_url: 'https://new.example/r.git' } as never)
    const wrapper = await openEdit()
    const inputs = wrapper.get('[data-setting-id="git-remotes"]').findAll('input')
    await inputs[0]!.setValue('https://new.example/r.git')
    await inputs[1]!.setValue('new-bot')
    await inputs[2]!.setValue('secret')
    await wrapper.findAll('button').find(b => b.text() === 'Save')!.trigger('click')
    await flushPromises()
    expect(client.updateGitRemote).toHaveBeenCalledTimes(1)
    expect(client.updateGitRemote).toHaveBeenCalledWith('codeberg', {
      remote_url: 'https://new.example/r.git', auth_method: 'token', username: 'new-bot', token: 'secret',
    })
  })
})

describe('GitSettings — new remote form', () => {
  it('lays the fields out as rows', async () => {
    const wrapper = await mountPage()
    await wrapper.findAll('button').find(b => b.text() === 'Add remote')!.trigger('click')
    const fields = wrapper.get('[data-setting-id="git-remotes"]').findAllComponents(FormField)
    expect(fields.length).toBeGreaterThanOrEqual(3)
    for (const f of fields) expect(f.props('layout')).toBe('row')
  })

  it('names the authentication picker by its label', async () => {
    const wrapper = await mountPage()
    await wrapper.findAll('button').find(b => b.text() === 'Add remote')!.trigger('click')
    expectPickerNamedByItsLabel(wrapper.get('[data-setting-id="git-remotes"]'))
  })
})
