import { describe, it, expect, beforeEach, vi, afterEach } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import type { SpaceInfo } from '@/api/types'

vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  updateSpaceSettings: vi.fn(),
  getSpace: vi.fn(),
}))

import SettingsSurface from './SettingsSurface.vue'
import { getSettings, getSpace, updateSpaceSettings, updateSettings } from '@/api/client'

enableAutoUnmount(afterEach)

const SETTINGS = {
  config: {
    title: 'T', base_url: '', description: null,
    default_theme: 'codex', posts_per_page: 10, locale: null, date_format: null,
    default_license: 'cc-by', allow_custom_js: false,
    show_license_footer: true, show_license_badge: true,
  },
  themes: ['codex', 'terminal'],
  runtime_settings: {},
}

const SPACE: SpaceInfo = {
  slug: 'alpha', name: 'Alpha', description: 'desc', theme: null, space_type: 'blog',
  layout: null, cover: null, cover_remix_id: null,
  visibility: 'public', default_visibility: null, default_license: null,
  backend_name: null, git_remote: null,
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(SETTINGS as never)
  vi.mocked(getSpace).mockResolvedValue(SPACE as never)
})

async function mountSurface(scope: SpaceInfo | null) {
  const w = mount(SettingsSurface, {
    props: { scope },
    global: {
      stubs: {
        // Keep the test about WHICH rows render, not their internals.
        InheritIndicator: { props: ['descriptor'], template: '<div class="indicator" :data-key="descriptor.key" />' },
        SettingControl: { props: ['descriptor'], template: '<div class="control" :data-key="descriptor.key" />' },
      },
    },
  })
  await flushPromises()
  return w
}

describe('SettingsSurface — save payload correctness', () => {
  it('space scope: Reset/clear sends empty string (not omitted) for inheritable fields', async () => {
    vi.mocked(updateSpaceSettings).mockResolvedValue({} as never)
    const w = await mountSurface(SPACE)

    // Call setSpaceOverride to clear the three inheritable fields
    // (simulates InheritIndicator emitting Reset for each).
    const vm = w.vm as unknown as {
      setSpaceOverride: (d: { key: string }, v: string) => void
      save: () => Promise<void>
    }
    vm.setSpaceOverride({ key: 'theme' }, '')
    vm.setSpaceOverride({ key: 'default_visibility' }, '')
    vm.setSpaceOverride({ key: 'default_license' }, '')

    // The header save button was removed in favor of a shared save-context
    // footer (SettingsPanel.vue); save() is invoked directly here, same as
    // the shared footer's @save handler would.
    await vm.save()
    await flushPromises()

    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledOnce()
    const [, payload] = vi.mocked(updateSpaceSettings).mock.calls[0]!
    // '' MUST be present — not undefined — so JSON.stringify serialises the field
    // and the backend receives Some(""), which clears the DB override.
    expect(payload.theme).toBe('')
    expect(payload.default_visibility).toBe('')
    expect(payload.default_license).toBe('')
  })

  it('instance scope: cleared value sends empty string (not omitted)', async () => {
    vi.mocked(updateSettings).mockResolvedValue({} as never)
    const w = await mountSurface(null)

    // setInstanceValue is an internal function in script setup.
    // Vue Test Utils exposes all setup bindings on w.vm directly.
    const vm = w.vm as unknown as {
      setInstanceValue: (d: { key: string }, v: string) => void
      save: () => Promise<void>
    }
    // Clear default_license (simulates the user clearing the field and saving).
    vm.setInstanceValue({ key: 'default_license' }, '')

    // The header save button was removed in favor of a shared save-context
    // footer (SettingsPanel.vue); save() is invoked directly here, same as
    // the shared footer's @save handler would.
    await vm.save()
    await flushPromises()

    expect(vi.mocked(updateSettings)).toHaveBeenCalledOnce()
    const [payload] = vi.mocked(updateSettings).mock.calls[0]!
    // '' MUST be present so the backend's `if let Some(v)` branch fires and
    // stores "" (which is read back as None / cleared).
    expect((payload as Record<string, unknown>).default_license).toBe('')
  })
})

describe('SettingsSurface', () => {
  it('instance scope (null): renders plain controls, no indicators, header reads INSTANCE', async () => {
    const w = await mountSurface(null)
    expect(w.get('[data-testid="settings-scope-badge"]').text()).toContain('INSTANCE')
    expect(w.findAll('.indicator').length).toBe(0)
    // The three inheritable rows render as plain controls at instance scope.
    const keys = w.findAll('.control').map(c => c.attributes('data-key'))
    expect(keys).toContain('theme')
    expect(keys).toContain('default_visibility')
    expect(keys).toContain('default_license')
    // Space-only rows (name/description/visibility) must NOT appear at instance.
    expect(keys).not.toContain('name')
    expect(keys).not.toContain('visibility')
  })

  it('space scope: inheritable rows are indicators; identity rows are controls; header names the space', async () => {
    const w = await mountSurface(SPACE)
    expect(w.get('[data-testid="settings-scope-badge"]').text()).toContain('SPACE')
    expect(w.get('[data-testid="settings-scope-badge"]').text()).toContain('Alpha')
    const indKeys = w.findAll('.indicator').map(c => c.attributes('data-key'))
    expect(indKeys).toEqual(expect.arrayContaining(['theme', 'default_visibility', 'default_license']))
    const ctlKeys = w.findAll('.control').map(c => c.attributes('data-key'))
    expect(ctlKeys).toContain('name')
    expect(ctlKeys).toContain('description')
    expect(ctlKeys).toContain('visibility')
    // Infra + space_type are not space-admin-editable; they must not appear.
    expect(ctlKeys).not.toContain('git_remote')
    expect(ctlKeys).not.toContain('backend_name')
    expect(ctlKeys).not.toContain('space_type')
  })
})
