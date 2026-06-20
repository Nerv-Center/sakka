import { describe, it, expect, vi } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { settingsSections } from './settings/sections'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// provideSettingsSave registers an onBeforeRouteLeave guard; keep every other
// vue-router export real (RouterLink, useRoute) so the tab hrefs resolve.
vi.mock('vue-router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('vue-router')>()),
  onBeforeRouteLeave: () => {},
}))

import SettingsPage from './SettingsPage.vue'

const Stub = defineComponent({ template: '<div />' })

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      {
        path: '/admin/settings',
        component: Stub,
        children: settingsSections.map(s => ({ path: s.id, component: Stub })),
      },
    ],
  })
}

describe('SettingsPage tabs', () => {
  it('links each section tab under /admin/settings (not the stale /settings/*)', async () => {
    const router = makeRouter()
    router.push('/admin/settings/general')
    await router.isReady()
    const wrapper = mount(SettingsPage, {
      global: { plugins: [router], stubs: { SaveFooter: true, PageHeader: true } },
    })
    await flushPromises()

    const hrefs = wrapper.findAll('a').map(a => a.attributes('href'))
    // Every section tab points at its /admin/settings/<id> route — the route the
    // router actually defines. The kanri restructure moved settings under
    // /admin, so a bare /settings/<id> link navigates nowhere.
    for (const s of settingsSections) {
      expect(hrefs).toContain(`/admin/settings/${s.id}`)
    }
    // No stale top-level /settings/<id> tab links remain.
    expect(hrefs.some(h => h?.startsWith('/settings/'))).toBe(false)
  })
})
