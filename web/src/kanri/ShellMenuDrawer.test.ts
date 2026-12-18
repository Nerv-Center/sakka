import { afterEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import investigations from '@/i18n/locales/investigations.en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import ShellMenuDrawer from './ShellMenuDrawer.vue'
import { deriveShell } from './useShellNav'
import { spaceViewPath } from './shell-nav-map'

const en = { ...base, investigations, tagLists }
const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = i18n.global.t
config.global.plugins = [i18n]
enableAutoUnmount(afterEach)

const shell = deriveShell('/s/example/overview', undefined, { value: { role: 'admin' } }, { role: 'space-admin', can_write: true } as never, true)
const domains = shell.tabs

function fixture(props: Record<string, unknown> = {}) {
  return mount(ShellMenuDrawer, {
    attachTo: document.body,
    props: {
      scopeGlyph: 'E', scopeName: 'Example', scopeKind: 'blog', domains, activeView: 'overview',
      themeIcon: 'i-carbon-contrast', themeTitle: 'Theme: Auto', showSettings: true, menuLabel: 'Menu', ...props,
    },
  })
}

describe('ShellMenuDrawer', () => {
  it('brings the active view into view when it opens', async () => {
    const scrolled: { id: string | undefined; options: unknown }[] = []
    const original = Element.prototype.scrollIntoView
    Element.prototype.scrollIntoView = vi.fn(function (this: Element, options?: unknown) {
      scrolled.push({ id: this.getAttribute('data-testid') ?? undefined, options })
    }) as never
    try {
      fixture({ activeView: 'settings' })
      await flushPromises()
      expect(scrolled).toEqual([{ id: 'kanri-menu-view-settings', options: { block: 'nearest' } }])
    } finally { Element.prototype.scrollIntoView = original }
  })

  it('lists every view of every passed domain under its domain heading', () => {
    const wrapper = fixture()
    const sections = wrapper.findAll('[data-testid^="kanri-menu-section-"]')
    expect(sections.map(s => s.attributes('data-testid'))).toEqual(domains.map(d => `kanri-menu-section-${d.id}`))
    for (const domain of domains) {
      const section = wrapper.get(`[data-testid="kanri-menu-section-${domain.id}"]`)
      expect(section.get('h2').text().toLowerCase()).toBe(t(domain.labelKey).toLowerCase())
      const views = domain.groups.flatMap(g => g.views)
      expect(section.findAll('button').length).toBe(views.length)
      for (const view of views) expect(section.find(`[data-testid="kanri-menu-view-${view.id}"]`).exists()).toBe(true)
    }
  })

  it('marks only the active view and emits navigate with the path of the chosen view', async () => {
    const wrapper = fixture({ activeView: 'overview' })
    expect(wrapper.findAll('[aria-current="page"]').map(e => e.attributes('data-testid'))).toEqual(['kanri-menu-view-overview'])
    await wrapper.get('[data-testid="kanri-menu-view-posts"]').trigger('click')
    expect(wrapper.emitted('navigate')).toEqual([[spaceViewPath('example', 'posts')]])
  })

  it('shows the scope and emits pickSpace from it', async () => {
    const wrapper = fixture()
    const scope = wrapper.get('[data-testid="kanri-menu-scope"]')
    expect(scope.text()).toContain('Example')
    expect(scope.text()).toContain('Blog')
    await scope.trigger('click')
    expect(wrapper.emitted('pickSpace')).toHaveLength(1)
  })

  it('emits an event per footer row and leaves out Settings when not admin', async () => {
    const wrapper = fixture()
    for (const [id, event] of [['theme', 'cycleTheme'], ['settings', 'settings'], ['profile', 'profile'], ['signout', 'signOut']] as const) {
      await wrapper.get(`[data-testid="kanri-menu-${id}"]`).trigger('click')
      expect(wrapper.emitted(event), event).toHaveLength(1)
    }
    expect(wrapper.get('[data-testid="kanri-menu-theme"]').text()).toContain('Theme: Auto')
    const reader = fixture({ showSettings: false })
    expect(reader.find('[data-testid="kanri-menu-settings"]').exists()).toBe(false)
  })

  it('is a modal dialog named Menu that emits close on Escape', async () => {
    const wrapper = fixture()
    const dialog = wrapper.get('dialog')
    expect(dialog.attributes('aria-label')).toBe('Menu')
    dialog.element.dispatchEvent(new Event('cancel', { cancelable: true }))
    expect(wrapper.emitted('close')).toHaveLength(1)
  })

  it('labels the space type as the Spaces table does and shows an unknown type as stored', () => {
    expect(fixture({ scopeKind: 'wiki' }).get('[data-testid="kanri-menu-scope"]').text()).toContain('Wiki')
    expect(fixture({ scopeKind: 'gallery' }).get('[data-testid="kanri-menu-scope"]').text()).toContain('gallery')
  })

  it('names the Spaces list the scope row opens', () => {
    expect(fixture().get('[data-testid="kanri-menu-scope"]').attributes('aria-haspopup')).toBe('dialog')
  })

  it('emits close when the dimmed page beside the drawer is clicked', async () => {
    const wrapper = fixture()
    await flushPromises()
    const dialog = wrapper.get('dialog').element
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) dialog.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: 380, clientY: 400 }))
    expect(wrapper.emitted('close')).toHaveLength(1)
  })

  it('does not emit close when a row inside the drawer is clicked', async () => {
    const wrapper = fixture()
    await flushPromises()
    await wrapper.get('[data-testid="kanri-menu-view-posts"]').trigger('click')
    expect(wrapper.emitted('close')).toBeUndefined()
  })

  it('moves focus into the drawer on open and back to the opener on close', async () => {
    const opener = document.createElement('button')
    document.body.append(opener)
    opener.focus()
    const wrapper = fixture()
    await flushPromises()
    expect(wrapper.get('dialog').element.contains(document.activeElement)).toBe(true)
    wrapper.unmount()
    expect(document.activeElement).toBe(opener)
    opener.remove()
  })
})
