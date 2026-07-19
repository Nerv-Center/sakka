import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// provideSettingsSave registers an onBeforeRouteLeave guard; no router in
// unit mounts, so stub it to a no-op — matching every per-section test file
// in this directory.
vi.mock('vue-router', () => ({ onBeforeRouteLeave: () => {} }))
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  listHoneypot: vi.fn(),
  unblockHoneypot: vi.fn(),
  getRobotsPreview: vi.fn(),
  verifyCanary: vi.fn(),
}))

import { getSettings, updateSettings, listHoneypot, unblockHoneypot, getRobotsPreview } from '@/api/client'
import { provideSettingsSave, type SettingsSaveContext } from '@/composables/useSettingsSave'
import BotProtectionSection from './BotProtectionSection.vue'

function makeSettings(rsOverrides: Record<string, string> = {}) {
  return {
    config: {},
    runtime_settings: { ...rsOverrides },
    themes: [],
  }
}

// BotProtectionSection carries no provideSettingsSave of its own — the hub's
// SettingsPage.vue provides it, and BotProtectionSettings.vue registers as a
// consumer child underneath. This harness stands in for that ancestor
// provider, matching section-anchors.test.ts's mountSection() pattern.
function mountWithCtx() {
  let ctx!: SettingsSaveContext
  const Harness = defineComponent({
    setup() { ctx = provideSettingsSave(); return () => h(BotProtectionSection) },
  })
  const wrapper = mount(Harness)
  return { wrapper, get ctx() { return ctx } }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(makeSettings() as never)
  vi.mocked(updateSettings).mockResolvedValue(undefined as never)
  vi.mocked(listHoneypot).mockResolvedValue({ entries: [], total: 0 } as never)
  vi.mocked(getRobotsPreview).mockResolvedValue({ policy: 'standard', robots_txt: 'User-agent: *\n' } as never)
})

describe('BotProtectionSection', () => {
  it('renders both halves: the settings tier picker and the honeypot table', async () => {
    const { wrapper } = mountWithCtx()
    await flushPromises()

    // Settings half (BotProtectionSettings.vue) — tier picker with presets.
    expect(wrapper.find('[data-testid="radio-card-standard"]').exists()).toBe(true)

    // Honeypot half (this section's own Trapped IPs card) — no entries yet,
    // so the empty state shows.
    expect(wrapper.text()).toContain('Trapped IPs')
    expect(wrapper.text()).toContain('No bots trapped yet.')
  })

  it('lists trapped IPs from listHoneypot and unblocks one via unblockHoneypot', async () => {
    vi.mocked(listHoneypot).mockResolvedValue({
      entries: [
        { ip: '203.0.113.9', user_agent: 'EvilBot/1.0', hits: 42, first_seen: 1_700_000_000, last_seen: 1_700_000_500 },
      ],
      total: 1,
    } as never)
    vi.mocked(unblockHoneypot).mockResolvedValue(undefined as never)

    const { wrapper } = mountWithCtx()
    await flushPromises()

    expect(wrapper.text()).toContain('203.0.113.9')
    expect(wrapper.text()).toContain('EvilBot/1.0')
    expect(wrapper.text()).not.toContain('No bots trapped yet.')

    const unblockBtn = wrapper.findAll('button').find(b => b.text() === 'Unblock')
    expect(unblockBtn, 'Unblock button not found in the trapped-IPs table').toBeTruthy()
    await unblockBtn!.trigger('click')
    await flushPromises()

    expect(unblockHoneypot).toHaveBeenCalledWith('203.0.113.9')
    expect(wrapper.text()).not.toContain('203.0.113.9')
    expect(wrapper.text()).toContain('No bots trapped yet.')
  })

  it('does not provide its own settings-save context — BotProtectionSettings registers under the ambient one', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)

    // Selecting a different tier dirties the AMBIENT context provided by the
    // harness (standing in for the hub's SettingsPage.vue), proving
    // BotProtectionSettings.vue's useSettingsSave() call registered against
    // it rather than a provider of its own.
    await wrapper.find('[data-testid="radio-card-restrictive"]').trigger('click')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)
  })
})
