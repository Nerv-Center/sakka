import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import SettingsShell, { type ShellSection } from './SettingsShell.vue'
import type { SettingsSearchEntry } from './SettingsSearch.vue'

const sections: ShellSection[] = [
  { id: 'general', label: 'General', icon: 'i-carbon-settings' },
  { id: 'content', label: 'Content' },
  { id: 'branding', label: 'Branding' },
]

describe('SettingsShell', () => {
  it('renders every section label as a rail item', () => {
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings' } })
    for (const s of sections) {
      expect(w.find(`[data-testid="shell-rail-item-${s.id}"]`).text()).toContain(s.label)
    }
  })

  it('marks the active section with aria-current, and no others', () => {
    const w = mount(SettingsShell, { props: { sections, activeId: 'content', scopeLabel: 'Instance settings' } })
    expect(w.find('[data-testid="shell-rail-item-content"]').attributes('aria-current')).toBe('page')
    expect(w.find('[data-testid="shell-rail-item-general"]').attributes('aria-current')).toBeUndefined()
    expect(w.find('[data-testid="shell-rail-item-branding"]').attributes('aria-current')).toBeUndefined()
  })

  it('emits navigate with the section id when a rail item is clicked', async () => {
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings' } })
    await w.find('[data-testid="shell-rail-item-branding"]').trigger('click')
    expect(w.emitted('navigate')?.[0]).toEqual(['branding'])
  })

  it('shows the scope label and the optional foot label', () => {
    const w = mount(SettingsShell, {
      props: { sections, activeId: 'general', scopeLabel: 'Instance settings', footLabel: '8 sections · from the settings manifest' },
    })
    expect(w.text()).toContain('Instance settings')
    expect(w.text()).toContain('8 sections · from the settings manifest')
  })

  it('omits the foot label region when not given', () => {
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings' } })
    expect(w.find('.rail-foot').exists()).toBe(false)
  })

  it('renders the content-pane default slot', () => {
    const w = mount(SettingsShell, {
      props: { sections, activeId: 'general', scopeLabel: 'Instance settings' },
      slots: { default: '<p data-testid="content-probe">Branding fields</p>' },
    })
    expect(w.find('[data-testid="content-probe"]').text()).toBe('Branding fields')
  })

  it('hides the search box when no searchIndex is given', () => {
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings' } })
    expect(w.find('[data-testid="settings-search-input"]').exists()).toBe(false)
  })

  it('shows the search box when a searchIndex is given', () => {
    const index: SettingsSearchEntry[] = [{ id: 'font-size', sectionId: 'editor', label: 'Font size' }]
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index } })
    expect(w.find('[data-testid="settings-search-input"]').exists()).toBe(true)
  })

  it('re-emits jump from the search box', async () => {
    const index: SettingsSearchEntry[] = [{ id: 'font-size', sectionId: 'editor', label: 'Font size' }]
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index } })
    const input = w.find('[data-testid="settings-search-input"]')
    await input.setValue('font')
    await input.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('jump')?.[0]).toEqual([index[0]])
  })

  it('omits the search box shortcut-hint chip when shortcutHint is not given', () => {
    const index: SettingsSearchEntry[] = [{ id: 'font-size', sectionId: 'editor', label: 'Font size' }]
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index } })
    expect(w.find('[data-testid="settings-search-shortcut-hint"]').exists()).toBe(false)
  })

  it('re-emits query-change from the search box', async () => {
    const index: SettingsSearchEntry[] = [{ id: 'font-size', sectionId: 'editor', label: 'Font size' }]
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index } })
    await w.find('[data-testid="settings-search-input"]').setValue('font')
    expect(w.emitted('query-change')?.at(-1)).toEqual(['font'])
  })
})
