import { describe, it, expect, vi, afterEach, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { settingsSections } from './settings/sections'
import { getInstanceSettings } from '@/api/client'
import { recordRestartPending } from '@/settings/restart'
import PageHeader from '@/components/ui/PageHeader.vue'
import SettingsShell from '@/components/settings/SettingsShell.vue'

vi.mock('@/api/client', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/client')>(),
  getInstanceSettings: vi.fn(),
}))

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = i18n.global.t
config.global.plugins = [i18n]

import SettingsPage from './SettingsPage.vue'

// A single stub reused for every section's child route. It carries a
// data-setting-id="site.title" probe element (site.title belongs to the
// 'general' section) so the jump-without-a-route test can prove the shell
// actually scrolled to and highlighted something after navigating there —
// which section's real content the stub "represents" doesn't matter, since
// this suite is only exercising SettingsPage's own navigate/jump wiring,
// not any individual section's fields (those get their own anchor coverage
// in settings/section-anchors.test.ts).
const Stub = defineComponent({ template: '<div data-setting-id="site.title">stub</div>' })

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      {
        path: '/admin/settings',
        component: Stub,
        children: settingsSections.map(s => ({ path: s.id, component: Stub })),
      },
      // Cross-route jump targets used by the "jump with a route" test below.
      { path: '/admin/firewall', component: Stub },
      { path: '/profile', component: Stub },
    ],
  })
}

async function mountPage(startPath: string, opts: { attachTo?: Element } = {}) {
  const router = makeRouter()
  router.push(startPath)
  await router.isReady()
  const wrapper = mount(SettingsPage, {
    global: { plugins: [router] },
    ...(opts.attachTo ? { attachTo: opts.attachTo } : {}),
  })
  await flushPromises()
  return { router, wrapper }
}

/** The restart list the settings read reports when the page opens. */
function serverRestartList(keys: string[]) {
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: {}, restart_required: keys })
}

beforeEach(() => serverRestartList([]))
afterEach(() => recordRestartPending([]))

describe('SettingsPage — single category navigation', () => {
  it('renders content without creating a second category sidebar or search', async () => {
    const { wrapper } = await mountPage('/admin/settings/general')
    expect(wrapper.findComponent(SettingsShell).exists()).toBe(false)
    expect(wrapper.find('nav').exists()).toBe(false)
    expect(wrapper.find('[data-testid="settings-search-input"]').exists()).toBe(false)
    expect(wrapper.find('h2.content-h2').exists()).toBe(false)
    expect(wrapper.findAll('h1')).toHaveLength(1)
    expect(wrapper.getComponent(PageHeader).get('h1').text()).toBe('General')
  })

  it('titles the header Settings when no section is open', async () => {
    const { wrapper } = await mountPage('/admin/settings')
    expect(wrapper.get('h1').text()).toBe('Settings')
  })

  it('highlights a bookmarked field after asynchronous content arrives', async () => {
    const scroll = vi.fn()
    Element.prototype.scrollIntoView = scroll
    const { wrapper } = await mountPage('/admin/settings/identity#site.title', { attachTo: document.body })
    await flushPromises()
    expect(scroll).toHaveBeenCalledWith({ block: 'center', behavior: 'smooth' })
    expect(wrapper.find('[data-setting-id="site.title"]').classes()).toContain('setting-highlight')
    wrapper.unmount()
  })
})

describe('SettingsPage — restart notice', () => {
  it('shows on load the settings the server says wait for a restart, by label', async () => {
    serverRestartList(['base_url'])
    const { wrapper } = await mountPage('/admin/settings/general')

    expect(wrapper.find('.restart-notice').text()).toBe(t('settings.restartNotice', { keys: 'Base URL' }, 1))
  })

  it('names every waiting setting, by key when it has no label', async () => {
    serverRestartList(['base_url', 'not.a.setting'])
    const { wrapper } = await mountPage('/admin/settings/general')

    expect(wrapper.find('.restart-notice').text())
      .toBe(t('settings.restartNotice', { keys: 'Base URL, not.a.setting' }, 2))
  })

  it('goes away when the server reports an empty list, as after the value is put back', async () => {
    serverRestartList(['base_url'])
    const { wrapper } = await mountPage('/admin/settings/general')
    expect(wrapper.find('.restart-notice').exists()).toBe(true)

    recordRestartPending([])
    await flushPromises()

    expect(wrapper.find('.restart-notice').exists()).toBe(false)
  })

  it('is absent when nothing waits for a restart', async () => {
    const { wrapper } = await mountPage('/admin/settings/general')

    expect(wrapper.find('.restart-notice').exists()).toBe(false)
  })

  it('can be dismissed', async () => {
    serverRestartList(['base_url'])
    const { wrapper } = await mountPage('/admin/settings/general')

    await wrapper.find('.restart-notice button').trigger('click')

    expect(wrapper.find('.restart-notice').exists()).toBe(false)
  })
})
