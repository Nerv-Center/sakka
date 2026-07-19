import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// provideSettingsSave registers an onBeforeRouteLeave guard; no router in
// this unit mount, so stub it to a no-op — matching every per-page test
// file in this directory.
vi.mock('vue-router', () => ({ onBeforeRouteLeave: () => {} }))
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  triggerBuild: vi.fn(),
}))

import { getSettings, updateSettings, triggerBuild } from '@/api/client'
import { provideSettingsSave, type SettingsSaveContext } from '@/composables/useSettingsSave'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import BrandingSettings from './BrandingSettings.vue'

function makeSettings(rsOverrides: Record<string, string> = {}) {
  return {
    config: {},
    runtime_settings: {
      'header.logo_url': '/media/site/logo.svg',
      'header.logo_position': 'left',
      'header.logo_size': 'medium',
      'header.show_title': 'true',
      'site.footer_text': '© Test Site',
      'site.admin_bar_style': 'floating',
      ...rsOverrides,
    },
    themes: [],
  }
}

// The "Site tools" cross-links use RouterLink; no real router is installed
// in this unit mount, so stub it the same way kanri/panels/SettingsPanel.test.ts
// does for its own console-link.
function mountWithCtx() {
  let ctx!: SettingsSaveContext
  const Harness = defineComponent({
    setup() { ctx = provideSettingsSave(); return () => h(BrandingSettings) },
  })
  const wrapper = mount(Harness, {
    global: { stubs: { RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' } } },
  })
  return { wrapper, get ctx() { return ctx } }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(makeSettings() as never)
  vi.mocked(updateSettings).mockResolvedValue(undefined as never)
  vi.mocked(triggerBuild).mockResolvedValue(undefined as never)
})

describe('BrandingSettings — load', () => {
  it('mounts and loads the persisted values without marking the form dirty', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()

    expect(ctx.isDirty.value).toBe(false)
    const logoInput = wrapper.get('[data-setting-id="logo"] input')
    expect((logoInput.element as HTMLInputElement).value).toBe('/media/site/logo.svg')
    const footerInput = wrapper.get('[data-setting-id="footer-text"] input')
    expect((footerInput.element as HTMLInputElement).value).toBe('© Test Site')
    expect(wrapper.get('[data-setting-id="show-site-title"]').findComponent(ToggleSwitch).props('modelValue')).toBe(true)
    expect(wrapper.get('[data-setting-id="admin-bar-style"]').findComponent(SegmentedControl).props('modelValue')).toBe('floating')
  })

  it('maps an empty logo_position/logo_size to the "none" display option', async () => {
    vi.mocked(getSettings).mockResolvedValue(makeSettings({ 'header.logo_position': '', 'header.logo_size': '' }) as never)
    const { wrapper } = mountWithCtx()
    await flushPromises()

    const [position, size] = wrapper.get('[data-setting-id="logo"]').findAllComponents(SegmentedControl)
    expect(position!.props('modelValue')).toBe('none')
    expect(size!.props('modelValue')).toBe('none')
  })

  it('defaults show_title to true and admin_bar_style to floating when unset', async () => {
    vi.mocked(getSettings).mockResolvedValue({ config: {}, runtime_settings: {}, themes: [] } as never)
    const { wrapper } = mountWithCtx()
    await flushPromises()

    expect(wrapper.get('[data-setting-id="show-site-title"]').findComponent(ToggleSwitch).props('modelValue')).toBe(true)
    expect(wrapper.get('[data-setting-id="admin-bar-style"]').findComponent(SegmentedControl).props('modelValue')).toBe('floating')
  })

  it('reads show_title=false back as off', async () => {
    vi.mocked(getSettings).mockResolvedValue(makeSettings({ 'header.show_title': 'false' }) as never)
    const { wrapper } = mountWithCtx()
    await flushPromises()

    expect(wrapper.get('[data-setting-id="show-site-title"]').findComponent(ToggleSwitch).props('modelValue')).toBe(false)
  })
})

describe('BrandingSettings — save', () => {
  it('carries exactly the six legacy fields in the save payload', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()

    await wrapper.get('[data-setting-id="footer-text"] input').setValue('© New Footer')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()

    expect(updateSettings).toHaveBeenCalledTimes(1)
    const payload = vi.mocked(updateSettings).mock.calls[0]![0] as Record<string, unknown>
    expect(Object.keys(payload).sort()).toEqual([
      'admin_bar_style', 'footer_text', 'logo_position', 'logo_size', 'logo_url', 'show_title',
    ])
    expect(payload).toEqual({
      logo_url: '/media/site/logo.svg',
      logo_position: 'left',
      logo_size: 'medium',
      show_title: true,
      footer_text: '© New Footer',
      admin_bar_style: 'floating',
    })
  })

  it('mapping the logo position SegmentedControl to "none" saves an empty string', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()

    const position = wrapper.get('[data-setting-id="logo"]').findAllComponents(SegmentedControl)[0]!
    await position.vm.$emit('update:modelValue', 'none')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(expect.objectContaining({ logo_position: '' }))
  })

  it('save rebuilds the public site after writing the scalars', async () => {
    // The logo, title visibility, and footer text render into static HTML;
    // without a rebuild after the PATCH the public site silently keeps the
    // old branding (the portal page, this card's previous owner, always
    // rebuilt after saving these fields).
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()

    await wrapper.get('[data-setting-id="footer-text"] input').setValue('© Rebuilt')
    await flushPromises()
    await ctx.save()

    expect(triggerBuild).toHaveBeenCalledTimes(1)
    const patchOrder = vi.mocked(updateSettings).mock.invocationCallOrder[0]!
    const buildOrder = vi.mocked(triggerBuild).mock.invocationCallOrder[0]!
    expect(buildOrder).toBeGreaterThan(patchOrder)
  })

  it('toggling show_title marks dirty and saves a native boolean', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()

    await wrapper.get('[data-setting-id="show-site-title"]').findComponent(ToggleSwitch).vm.$emit('update:modelValue', false)
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(expect.objectContaining({ show_title: false }))
  })
})

describe('BrandingSettings — site tools cross-links', () => {
  it('links Navigation links to the Portal editor and Custom snippets to the Snippets editor', async () => {
    const { wrapper } = mountWithCtx()
    await flushPromises()

    expect(wrapper.get('[data-setting-id="nav-links"] a').attributes('href')).toBe('/admin/portal')
    expect(wrapper.get('[data-setting-id="custom-snippets"] a').attributes('href')).toBe('/admin/snippets')
  })
})
