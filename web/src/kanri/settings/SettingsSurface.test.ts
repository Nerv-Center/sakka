import { describe, it, expect, beforeEach, vi, afterEach } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { ref } from 'vue'
import type { SpaceInfo } from '@/api/types'

// Auth: default admin; tests flip user.value.role to exercise adminOnlyInSpace.
const user = ref<{ role: string } | null>({ role: 'admin' })
vi.mock('@/composables/useAuth', () => ({
  useAuth: () => ({ user, isAdmin: { get value() { return user.value?.role === 'admin' } } }),
}))

vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  updateSpace: vi.fn(),
  getSpace: vi.fn(),
}))

import SettingsSurface from './SettingsSurface.vue'
import { getSettings, getSpace } from '@/api/client'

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
  layout: null, cover: null, cover_display: null, cover_remix_id: null,
  visibility: 'public', default_visibility: null, default_license: null,
  backend_name: null, git_remote: null,
}

beforeEach(() => {
  vi.clearAllMocks()
  user.value = { role: 'admin' }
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
    expect(ctlKeys).toContain('visibility')
  })

  it('space scope as instance admin: adminOnlyInSpace rows (git_remote) DO render', async () => {
    user.value = { role: 'admin' }
    const w = await mountSurface(SPACE)
    const ctlKeys = w.findAll('.control').map(c => c.attributes('data-key'))
    expect(ctlKeys).toContain('git_remote')
  })

  it('space scope as a non-admin: adminOnlyInSpace rows are hidden', async () => {
    user.value = { role: 'user' }
    const w = await mountSurface(SPACE)
    const ctlKeys = w.findAll('.control').map(c => c.attributes('data-key'))
    expect(ctlKeys).not.toContain('git_remote')
    expect(ctlKeys).not.toContain('backend_name')
  })
})
