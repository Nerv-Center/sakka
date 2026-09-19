import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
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
