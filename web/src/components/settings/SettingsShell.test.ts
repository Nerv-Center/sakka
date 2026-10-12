import { describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import SettingsShell, { type ShellSection } from './SettingsShell.vue'
import settingsShellSource from './SettingsShell.vue?raw'
import type { SettingsSearchEntry } from '@/settings/search-entry'

const sections: ShellSection[] = [
  { id: 'general', label: 'General', icon: 'i-carbon-settings' },
  { id: 'content', label: 'Content' },
  { id: 'branding', label: 'Branding' },
]

describe('SettingsShell', () => {
  it('keeps section navigation in a named, horizontally scrollable narrow-screen strip', () => {
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings' } })
    expect(w.get('.rail-items').attributes('aria-label')).toBe('Instance settings')
    expect(settingsShellSource).toMatch(/@media \(max-width: 760px\)[\s\S]*\.rail-items\s*\{[^}]*overflow-x:\s*auto/)
    expect(settingsShellSource).toMatch(/@media \(max-width: 760px\)[\s\S]*\.rail-item\s*\{[^}]*flex:\s*0 0 auto/)
  })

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

  it('shows "/" as the search box shortcut-hint chip by default', () => {
    const index: SettingsSearchEntry[] = [{ id: 'font-size', sectionId: 'editor', label: 'Font size' }]
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index } })
    expect(w.find('[data-testid="settings-search-shortcut-hint"]').text()).toBe('/')
  })

  it('lets a caller override the default shortcut-hint text', () => {
    const index: SettingsSearchEntry[] = [{ id: 'font-size', sectionId: 'editor', label: 'Font size' }]
    const w = mount(SettingsShell, {
      props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index, shortcutHint: 'Ctrl K' },
    })
    expect(w.find('[data-testid="settings-search-shortcut-hint"]').text()).toBe('Ctrl K')
  })

  it('re-emits query-change from the search box', async () => {
    const index: SettingsSearchEntry[] = [{ id: 'font-size', sectionId: 'editor', label: 'Font size' }]
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index } })
    await w.find('[data-testid="settings-search-input"]').setValue('font')
    expect(w.emitted('query-change')?.at(-1)).toEqual(['font'])
  })
})

describe('SettingsShell — \'/\' focuses the search box', () => {
  const index: SettingsSearchEntry[] = [{ id: 'font-size', sectionId: 'editor', label: 'Font size' }]

  it('pressing / with no editable element focused focuses the search input and prevents the default keystroke', () => {
    const w = mount(SettingsShell, {
      props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index },
      attachTo: document.body,
    })
    const input = w.find('[data-testid="settings-search-input"]').element as HTMLInputElement
    expect(document.activeElement).not.toBe(input)

    const event = new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true })
    document.dispatchEvent(event)

    expect(document.activeElement).toBe(input)
    expect(event.defaultPrevented).toBe(true)
    w.unmount()
  })

  it('/ typed while an input already has focus is not hijacked', () => {
    const w = mount(SettingsShell, {
      props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index },
      attachTo: document.body,
    })
    const input = w.find('[data-testid="settings-search-input"]').element as HTMLInputElement
    input.focus()
    expect(document.activeElement).toBe(input)

    // Typing '/' into the already-focused search input is a normal
    // keystroke — the hotkey must not preventDefault it (that would break
    // typing a literal '/' into the query).
    const event = new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true })
    input.dispatchEvent(event)

    expect(event.defaultPrevented).toBe(false)
    w.unmount()
  })

  it('ignores / with a modifier held', () => {
    const w = mount(SettingsShell, {
      props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index },
      attachTo: document.body,
    })
    const input = w.find('[data-testid="settings-search-input"]').element as HTMLInputElement

    const event = new KeyboardEvent('keydown', { key: '/', ctrlKey: true, bubbles: true, cancelable: true })
    document.dispatchEvent(event)

    expect(document.activeElement).not.toBe(input)
    expect(event.defaultPrevented).toBe(false)
    w.unmount()
  })

  it('focuses on shift+/ — the only way German-family layouts type a slash', () => {
    const w = mount(SettingsShell, {
      props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index },
      attachTo: document.body,
    })
    const input = w.find('[data-testid="settings-search-input"]').element as HTMLInputElement

    const event = new KeyboardEvent('keydown', { key: '/', shiftKey: true, bubbles: true, cancelable: true })
    document.dispatchEvent(event)

    expect(document.activeElement).toBe(input)
    expect(event.defaultPrevented).toBe(true)
    w.unmount()
  })

  it('removes the document keydown listener on unmount', () => {
    const addSpy = vi.spyOn(document, 'addEventListener')
    const removeSpy = vi.spyOn(document, 'removeEventListener')
    const w = mount(SettingsShell, { props: { sections, activeId: 'general', scopeLabel: 'Instance settings', searchIndex: index } })

    const registered = addSpy.mock.calls.find(([type]) => type === 'keydown')
    expect(registered).toBeDefined()
    const [, handler] = registered!

    w.unmount()
    expect(removeSpy).toHaveBeenCalledWith('keydown', handler)

    addSpy.mockRestore()
    removeSpy.mockRestore()
  })
})
