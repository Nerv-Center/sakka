import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { settingsSections } from './settings/sections'
import { buildInstanceIndex } from '@/settings/search-index'
import { lastRestartRequired } from '@/api/client'
import SettingsShell from '@/components/settings/SettingsShell.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = i18n.global.t
config.global.plugins = [i18n]

// provideSettingsSave registers an onBeforeRouteLeave guard; keep every other
// vue-router export real (RouterLink, RouterView, useRoute, useRouter) so
// navigation actually resolves.
vi.mock('vue-router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('vue-router')>()),
  onBeforeRouteLeave: () => {},
}))

import SettingsPage from './SettingsPage.vue'

// A single stub reused for every section's child route. It carries a
// data-setting-id="site-title" probe element (site-title belongs to the
// 'general' section) so the jump-without-a-route test can prove the shell
// actually scrolled to and highlighted something after navigating there —
// which section's real content the stub "represents" doesn't matter, since
// this suite is only exercising SettingsPage's own navigate/jump wiring,
// not any individual section's fields (those get their own anchor coverage
// in settings/section-anchors.test.ts).
const Stub = defineComponent({ template: '<div data-setting-id="site-title">stub</div>' })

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

afterEach(() => {
  lastRestartRequired.value = []
})

describe('SettingsPage — shell rail', () => {
  it('renders a rail item for every registered section, with the instance scope + foot labels', async () => {
    const { wrapper } = await mountPage('/admin/settings/general')

    for (const s of settingsSections) {
      expect(wrapper.find(`[data-testid="shell-rail-item-${s.id}"]`).exists()).toBe(true)
    }
    const shell = wrapper.findComponent(SettingsShell)
    expect(shell.props('scopeLabel')).toBe(t('settings.scopeInstance'))
    expect(shell.props('footLabel')).toBe(t('settings.railFoot', { n: settingsSections.length }))
  })

  it('shows the active section content header (eyebrow, H2, lede)', async () => {
    const { wrapper } = await mountPage('/admin/settings/security')
    const security = settingsSections.find(s => s.id === 'security')!

    expect(wrapper.text()).toContain(`${t('settings.scopeInstance')} · ${security.label}`)
    expect(wrapper.find('h2.content-h2').text()).toBe(security.label)
    expect(wrapper.text()).toContain(t('settings.ledes.security'))
  })
})

describe('SettingsPage — navigate', () => {
  it('clicking a rail item pushes that section route', async () => {
    const { router, wrapper } = await mountPage('/admin/settings/general')

    await wrapper.find('[data-testid="shell-rail-item-content"]').trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.path).toBe('/admin/settings/content')
  })
})

describe('SettingsPage — jump', () => {
  let scrollIntoViewSpy: ReturnType<typeof vi.fn<Element['scrollIntoView']>>

  beforeEach(() => {
    scrollIntoViewSpy = vi.fn<Element['scrollIntoView']>()
    Element.prototype.scrollIntoView = scrollIntoViewSpy
    // Deterministic, synchronous rAF so the jump handler's DOM query runs
    // immediately in the test instead of waiting on a real animation-frame
    // timer (happy-dom's rAF timing isn't guaranteed to land within a
    // single flushPromises() tick).
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => { cb(0); return 0 })
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('jump on an entry that carries a route navigates straight there, without scrolling', async () => {
    const routeEntry = buildInstanceIndex(t).find(e => e.route)!
    const { router, wrapper } = await mountPage('/admin/settings/general', { attachTo: document.body })

    await wrapper.find('[data-testid="settings-search-input"]').setValue(routeEntry.label)
    await flushPromises()
    await wrapper.find(`[data-testid="search-hit-${routeEntry.id}"]`).trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.path).toBe(routeEntry.route)
    expect(scrollIntoViewSpy).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('jump on an entry with no route pushes its section, then scrolls to and highlights the setting', async () => {
    // site-title belongs to 'general'; starting on a different section
    // proves the push actually happens, not just an in-place highlight.
    const jumpEntry = buildInstanceIndex(t).find(e => e.id === 'site-title')!
    const { router, wrapper } = await mountPage('/admin/settings/security', { attachTo: document.body })

    await wrapper.find('[data-testid="settings-search-input"]').setValue(jumpEntry.label)
    await flushPromises()
    await wrapper.find(`[data-testid="search-hit-${jumpEntry.id}"]`).trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.path).toBe('/admin/settings/general')
    expect(scrollIntoViewSpy).toHaveBeenCalledWith({ block: 'center', behavior: 'smooth' })
    const target = document.querySelector('[data-setting-id="site-title"]')
    expect(target?.classList.contains('setting-highlight')).toBe(true)
    wrapper.unmount()
  })
})

describe('SettingsPage — restart notice', () => {
  it('renders when lastRestartRequired is non-empty, and dismissing clears it', async () => {
    lastRestartRequired.value = ['base_url']
    const { wrapper } = await mountPage('/admin/settings/general')

    expect(wrapper.text()).toContain(t('settings.restartNotice', { keys: 'base_url' }))

    await wrapper.find('.restart-notice button').trigger('click')
    expect(lastRestartRequired.value).toEqual([])
  })

  it('is absent when lastRestartRequired is empty', async () => {
    lastRestartRequired.value = []
    const { wrapper } = await mountPage('/admin/settings/general')

    expect(wrapper.find('.restart-notice').exists()).toBe(false)
  })
})
