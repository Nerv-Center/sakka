import { describe, it, expect, afterEach } from 'vitest'
import { mount, enableAutoUnmount } from '@vue/test-utils'
import { nextTick } from 'vue'
import { createI18n } from 'vue-i18n'
import WorkspaceNavigation from './WorkspaceNavigation.vue'
import type { ResolvedGroupDef } from './useShellNav'

enableAutoUnmount(afterEach)

const groups = [{
  id: 'site', titleKey: 'kanri.shell.nav.views.layout',
  views: [
    { id: 'layout', labelKey: 'kanri.shell.nav.views.layout', icon: 'i-carbon-grid', path: '/admin/layout' },
    { id: 'themes', labelKey: 'kanri.shell.nav.views.layout', icon: 'i-carbon-grid', path: '/admin/themes' },
  ],
}] as unknown as ResolvedGroupDef[]

const rect = HTMLElement.prototype.getBoundingClientRect
afterEach(() => { HTMLElement.prototype.getBoundingClientRect = rect })

async function mountAt(width: number) {
  HTMLElement.prototype.getBoundingClientRect = function () {
    return { width, height: 800, top: 0, left: 0, right: width, bottom: 800, x: 0, y: 0, toJSON() {} } as DOMRect
  }
  const wrapper = mount(WorkspaceNavigation, {
    props: { groups, activeId: 'layout', label: 'Section navigation' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en-US', missingWarn: false, messages: { 'en-US': {} } })] },
  })
  await nextTick()
  return wrapper
}

describe('WorkspaceNavigation', () => {
  it('shows the side column when the window is wide', async () => {
    const wrapper = await mountAt(1280)
    expect(wrapper.find('.workspace-layout--horizontal').exists()).toBe(false)
    expect(wrapper.find('nav.kanri-subnav').exists()).toBe(true)
  })

  it('turns into a top strip when the window is narrow', async () => {
    const wrapper = await mountAt(600)
    expect(wrapper.find('.workspace-layout--horizontal').exists()).toBe(true)
  })
})
