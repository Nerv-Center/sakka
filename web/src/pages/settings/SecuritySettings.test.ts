import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// provideSettingsSave registers an onBeforeRouteLeave guard; there's no router
// in this unit mount, so stub it to a no-op.
vi.mock('vue-router', () => ({ onBeforeRouteLeave: () => {} }))
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
}))

import { getSettings, updateSettings } from '@/api/client'
import { provideSettingsSave, type SettingsSaveContext } from '@/composables/useSettingsSave'
import SecuritySettings from './SecuritySettings.vue'

function makeSettings(rsOverrides: Record<string, string> = {}) {
  return {
    config: {},
    runtime_settings: { ...rsOverrides },
    themes: [],
  }
}

let ctx: SettingsSaveContext
const Harness = defineComponent({
  setup() { ctx = provideSettingsSave(); return () => h(SecuritySettings) },
})

function mountTab() {
  return mount(Harness)
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(makeSettings() as never)
  vi.mocked(updateSettings).mockResolvedValue(undefined as never)
})

// ── Regression: security.mac_config used to be Secret-flagged, so every
//    read stripped it unconditionally and loadSettings() always received
//    `undefined` for it — the page silently rendered its built-in DEFAULT
//    policy even over a site that had a real, custom policy already stored,
//    and saving that defaulted form then clobbered the real stored policy.
//    The key is now AdminPrivate: an admin GET returns the real value, and
//    the matrix below must reflect it rather than the defaults.

describe('SecuritySettings — mac_config load path', () => {
  it('falls back to built-in defaults when no mac_config is stored', async () => {
    const wrapper = mountTab()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)
    // Neither role's default policy ever sets a zone's MFA to "required", so
    // zoneStatusText's digit-prefixed "N MFA required" clause never renders
    // under pure defaults. (Not a bare 'MFA required' substring check: the
    // page's own static copy and its default WAN-without-MFA warning for the
    // "user" role — whose default policy allows WAN with optional MFA —
    // both legitimately contain those words elsewhere on the page.)
    expect(wrapper.text()).not.toMatch(/\d MFA required/)
  })

  it('renders a persisted CUSTOM policy, not the built-in defaults (the bug this fixes)', async () => {
    const custom = JSON.stringify({
      roles: {
        admin: {
          local: { allowed: true, mfa: 'exempt' },
          lan:   { allowed: true, mfa: 'required' },
          wan:   { allowed: true, mfa: 'required' },
        },
      },
      users: {},
    })
    vi.mocked(getSettings).mockResolvedValue(makeSettings({
      'security.mac_config': custom,
    }) as never)

    const wrapper = mountTab()
    await flushPromises()

    // Admin's built-in default only allows 1/3 zones (local) and never
    // requires MFA anywhere — "MFA required" can only render here if the
    // custom, persisted document was actually parsed and applied, not
    // defaulted. (Before the fix, loadSettings() always saw `undefined` for
    // this key and this assertion failed.)
    expect(wrapper.text()).toContain('2 MFA required')
    expect(ctx.isDirty.value).toBe(false)
  })

  it('editing one zone and saving carries the REST of a persisted custom policy through, not defaults', async () => {
    // The other half of the bug: since buildMacConfig() reconstructs the
    // whole roles object from current in-memory state on every save, a
    // silently-defaulted load (the bug) doesn't just mis-render — the very
    // next save clobbers the real stored policy with those defaults, even
    // for an edit that only touched one unrelated field.
    const custom = {
      roles: {
        admin: {
          local: { allowed: true, mfa: 'exempt' },
          lan:   { allowed: true, mfa: 'required' },
          wan:   { allowed: true, mfa: 'required' },
        },
      },
      users: {},
    }
    vi.mocked(getSettings).mockResolvedValue(makeSettings({
      'security.mac_config': JSON.stringify(custom),
    }) as never)

    const wrapper = mountTab()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)

    // Each role's zone grid (ToggleSwitch + SegmentedControl per zone) is
    // DisclosureSection's default-slot body, rendered only while expanded
    // (`v-if="open"`) — both roles start collapsed. Expand admin's section
    // the same way a click would, via the same update:open event
    // DisclosureSection's own trigger button emits.
    const sections = wrapper.findAllComponents({ name: 'DisclosureSection' })
    await sections[0]!.vm.$emit('update:open', true)
    await flushPromises()

    // Now that only admin's section is expanded, exactly its 3 zone toggles
    // (local, lan, wan, in that order) are mounted — toggle admin/local's
    // "allowed" switch off.
    const toggles = wrapper.findAllComponents({ name: 'ToggleSwitch' })
    expect(toggles.length).toBe(3)
    await toggles[0]!.trigger('click')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledTimes(1)
    const payload = vi.mocked(updateSettings).mock.calls[0]![0] as { mac_config: string }
    const saved = JSON.parse(payload.mac_config) as typeof custom

    expect(saved.roles.admin!.local.allowed).toBe(false)
    // The untouched zones must still carry the real, persisted "required"
    // policy this test seeded — not the built-in default (lan/wan
    // disallowed, optional) a silently-defaulted load would have produced.
    expect(saved.roles.admin!.lan).toEqual({ allowed: true, mfa: 'required' })
    expect(saved.roles.admin!.wan).toEqual({ allowed: true, mfa: 'required' })
  })
})
