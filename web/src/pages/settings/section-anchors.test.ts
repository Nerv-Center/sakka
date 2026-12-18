vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises, config, RouterLinkStub, type Stubs } from '@vue/test-utils'
import { type Component } from 'vue'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
const en = { ...base, tagLists }
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// Union of every '@/api/client', '@/api/settings-export' and '@/api/media' export the six section components import.
// Static mocks cover all of them; each describe block below configures
// only the functions its own section actually calls.
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  listUsers: vi.fn().mockResolvedValue([]),
  updateSettings: vi.fn(),
  triggerBuild: vi.fn(),
  getLspStatus: vi.fn(),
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
  getInstanceSettings: vi.fn(),
  patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(), lastRestartRequired: { value: [] },
  putInstanceSecret: vi.fn(),
  deleteInstanceSecret: vi.fn(),
  listHoneypot: vi.fn(),
  unblockHoneypot: vi.fn(),
  getRobotsPreview: vi.fn(),
  verifyCanary: vi.fn(),
}))
vi.mock('@/api/settings-export', () => ({
  exportSettings: vi.fn(),
  importSettings: vi.fn(),
}))
vi.mock('@/api/media', () => ({
  getMediaConfig: vi.fn(),
  getUploadUsage: vi.fn(),
  upsertBackendConfig: vi.fn(),
  deleteBackendConfig: vi.fn(),
  migrateMedia: vi.fn(),
}))

import {
  getSettings, updateSettings, triggerBuild, getLspStatus,
  getGitStatus, getGitConfig, updateGitConfig, listGitRemotes, getGitRemoteStatuses,
  getInstanceSettings, listHoneypot, getRobotsPreview,
} from '@/api/client'
import { exportSettings, importSettings } from '@/api/settings-export'
import { getMediaConfig, getUploadUsage } from '@/api/media'
import { buildInstanceIndex } from '@/settings/search-index'
import GeneralSettings from './GeneralSettings.vue'
import IdentitySettings from './IdentitySettings.vue'
import AppearanceSettings from './AppearanceSettings.vue'
import ContentSettings from './ContentSettings.vue'
import BrandingSettings from './BrandingSettings.vue'
import GitSettings from './GitSettings.vue'
import MediaSettings from './MediaSettings.vue'
import IntegrationsSettings from './IntegrationsSettings.vue'
import SecuritySettings from './SecuritySettings.vue'
import BotProtectionSettings from './BotProtectionSettings.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = i18n.global.t

/** Every data-setting-id the mounted section must expose, per the instance
 *  search index — excludes cross-route entries, since their real control
 *  lives on a different top-level page, not in this section's own DOM. This
 *  is derived from search-index.ts rather than hand-typed, so a future entry
 *  added there without a matching data-setting-id fails here automatically —
 *  that's the whole point of this test file. */
function anchorsFor(sectionId: string): string[] {
  return buildInstanceIndex(t)
    .filter(e => e.sectionId === sectionId && !e.route)
    .map(e => e.id)
}

function mountSection(component: Component, stubs: Stubs = {}) {
  return { wrapper: mount(component, { global: { stubs: { RouterLink: RouterLinkStub, ...stubs } } }) }
}

function expectAnchors(wrapper: ReturnType<typeof mountSection>['wrapper'], sectionId: string, componentName: string) {
  const anchors = anchorsFor(sectionId)
  expect(anchors.length, `no search-index entries found for section "${sectionId}" — anchorsFor() likely drifted from search-index.ts`).toBeGreaterThan(0)
  for (const id of anchors) {
    expect(wrapper.find(`[data-setting-id="${id}"]`).exists(), `missing data-setting-id="${id}" in ${componentName}`).toBe(true)
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.spyOn(console, 'warn')
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: {}, secrets_set: {} })
})
afterEach(() => {
  try {
    expect(vi.mocked(console.warn).mock.calls.filter(([message]) => /Failed to resolve component: router-?link/i.test(String(message)))).toEqual([])
  } finally { vi.restoreAllMocks() }
})

describe('settings section anchors (pins every search-index entry to a real DOM element)', () => {
  it('relocated Customize fields retain their searchable anchors', async () => {
    vi.mocked(getSettings).mockResolvedValue({ themes: [] } as never)
    for (const [component, section] of [[IdentitySettings, 'identity'], [AppearanceSettings, 'appearance']] as const) {
      const { wrapper } = mountSection(component)
      await flushPromises()
      expectAnchors(wrapper, section, section)
      expect(wrapper.find('[data-setting-id="base_url"]').exists()).toBe(false)
      expect(wrapper.find('[data-setting-id="site.default_visibility"]').exists()).toBe(false)
      wrapper.unmount()
    }
  })

  it('GeneralSettings covers every "general" entry', async () => {
    vi.mocked(getSettings).mockResolvedValue({
      config: { title: 'Test', base_url: 'http://localhost', description: '', locale: '', date_format: 'short' },
      runtime_settings: { registration_open: 'false', invite_ttl_hours: '72' },
      themes: [],
    } as never)
    vi.mocked(updateSettings).mockResolvedValue(undefined as never)
    vi.mocked(triggerBuild).mockResolvedValue(undefined as never)
    vi.mocked(exportSettings).mockResolvedValue({} as never)
    vi.mocked(importSettings).mockResolvedValue(undefined as never)

    const { wrapper } = mountSection(GeneralSettings)
    await flushPromises()
    expectAnchors(wrapper, 'general', 'GeneralSettings')
  })

  it('ContentSettings covers every "content" entry', async () => {
    vi.mocked(getSettings).mockResolvedValue({
      config: {
        default_theme: '', posts_per_page: 10, default_license: '',
        default_visibility: null, show_license_footer: true, show_license_badge: true,
        editor: { tinymist_lsp: true },
      },
      runtime_settings: {},
      themes: [],
    } as never)
    vi.mocked(getLspStatus).mockResolvedValue({ enabled: true, path: null, source: null } as never)
    vi.mocked(updateSettings).mockResolvedValue(undefined as never)
    vi.mocked(triggerBuild).mockResolvedValue(undefined as never)

    const { wrapper } = mountSection(ContentSettings, { LicensePicker: true })
    await flushPromises()
    expectAnchors(wrapper, 'content', 'ContentSettings')
  })

  it('BrandingSettings covers every "branding" entry', async () => {
    vi.mocked(getSettings).mockResolvedValue({
      config: {},
      runtime_settings: {
        'header.logo_url': '', 'header.logo_position': 'left', 'header.logo_size': 'medium',
        'header.show_title': 'true', 'site.footer_text': '', 'site.admin_bar_style': 'floating',
      },
      themes: [],
    } as never)
    vi.mocked(updateSettings).mockResolvedValue(undefined as never)

    // BrandingSettings' "Site tools" cross-links use RouterLink; there's no
    // router installed in this unit mount, so stub it the same way
    // kanri/panels/SettingsPanel.test.ts does for its own console-link.
    const { wrapper } = mountSection(BrandingSettings, {
      RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
    })
    await flushPromises()
    expectAnchors(wrapper, 'branding', 'BrandingSettings')
  })

  it('GitSettings covers every "git" entry', async () => {
    vi.mocked(getGitStatus).mockResolvedValue({
      enabled: false, initialized: false, remote_configured: false,
      remote_url: null, unpushed_count: 0, total_versions: 0,
    } as never)
    vi.mocked(getGitConfig).mockResolvedValue({
      enabled: false, remote_url: null, auth_method: null, username: null, has_token: false,
    } as never)
    vi.mocked(updateGitConfig).mockResolvedValue({
      enabled: false, remote_url: null, auth_method: null, username: null, has_token: false,
    } as never)
    vi.mocked(listGitRemotes).mockResolvedValue([] as never)
    vi.mocked(getGitRemoteStatuses).mockResolvedValue([] as never)

    const { wrapper } = mountSection(GitSettings)
    await flushPromises()
    expectAnchors(wrapper, 'git', 'GitSettings')
  })

  it('MediaSettings covers every "media" entry', async () => {
    vi.mocked(getSettings).mockResolvedValue({
      config: {},
      runtime_settings: {
        'media.convert.webp': 'true', 'media.convert.avif': 'false', 'media.convert.jxl': 'false',
        'media.convert.quality': '80', 'media.convert.video_thumbnails': 'true',
        'media.convert.video.normalize': 'true', 'media.convert.video.optimize': 'true',
        'media.convert.video.crf': '23', 'media.convert.video.av1': 'false',
        'media.convert.video.max_height': '0',
      },
      themes: [],
    } as never)
    vi.mocked(getMediaConfig).mockResolvedValue({
      backends: [{ name: 'local', type: 'local', path_style: false }],
      default_backend: 'local',
      s3_available: false,
    } as never)
    vi.mocked(getUploadUsage).mockResolvedValue({ used_bytes: 0, site_used_bytes: 0 })
    vi.mocked(updateSettings).mockResolvedValue(undefined as never)

    const { wrapper } = mountSection(MediaSettings, { SearchSelect: true })
    await flushPromises()
    expectAnchors(wrapper, 'media', 'MediaSettings')
  })

  it('IntegrationsSettings covers every "integrations" entry', async () => {
    vi.mocked(getSettings).mockResolvedValue({
      config: {},
      runtime_settings: {},
      themes: [],
    } as never)
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: {}, secrets_set: {} } as never)

    const { wrapper } = mountSection(IntegrationsSettings, { Teleport: true })
    await flushPromises()
    expectAnchors(wrapper, 'integrations', 'IntegrationsSettings')
  })

  it('SecuritySettings covers every "security" entry', async () => {
    vi.mocked(getSettings).mockResolvedValue({
      config: {},
      runtime_settings: {},
      themes: [],
    } as never)
    vi.mocked(updateSettings).mockResolvedValue(undefined as never)

    const { wrapper } = mountSection(SecuritySettings)
    await flushPromises()
    expectAnchors(wrapper, 'security', 'SecuritySettings')
  })

  it('BotProtectionSettings covers every "bot-protection" entry', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: { 'crawler.policy': 'standard' }, secrets_set: {} })
    // policy: 'custom' reveals every anchor at once — the custom flags panel
    // (bot-protection-flags) only renders for the custom tier, and the
    // canary tool (bot-protection-honeypot) renders for any tier but 'open'.
    // bot-protection-policy (the tier picker itself) is unconditional.
    vi.mocked(getSettings).mockResolvedValue({
      config: {},
      runtime_settings: { 'crawler.policy': 'custom' },
      themes: [],
    } as never)
    vi.mocked(updateSettings).mockResolvedValue(undefined as never)
    vi.mocked(listHoneypot).mockResolvedValue({ entries: [] } as never)
    vi.mocked(getRobotsPreview).mockResolvedValue({ robots_txt: '', policy: 'standard', effective: { seo_index: true, ai_robots: true, ai_403: false, ai_x_robots: true, honeypot: false, tarpit: false } })

    const { wrapper } = mountSection(BotProtectionSettings, { RouterLink: true })
    await flushPromises()
    expectAnchors(wrapper, 'bot-protection', 'BotProtectionSettings')
  })
})
