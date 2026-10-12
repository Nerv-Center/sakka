import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { patchInstanceSettings } from '@/api/client'
import { scheduleRebuild } from '@/settings/rebuild'
import NavigationLinksSettings from './NavigationLinksSettings.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({ patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(), lastRestartRequired: { value: [] } }))
vi.mock('@/settings/rebuild', () => ({ scheduleRebuild: vi.fn() }))
const about = { label: 'About', url: '/about', icon: '★', extra: 'preserve me' }
const mountLinks = (initialValue: unknown = JSON.stringify([about])) => mount(NavigationLinksSettings, { props: { initialValue } })
const button = (wrapper: ReturnType<typeof mountLinks>, text: string) => wrapper.findAll('button').find(b => b.text() === text)!

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: {}, restart_required: [] })
})

describe('NavigationLinksSettings', () => {
  it('saves only navigation, preserves other entry fields and rebuilds on success', async () => {
    const w = mountLinks()
    await w.findAll('input')[0]!.setValue('About us')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    await w.get('form').trigger('submit'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.nav_links': JSON.stringify([{ ...about, label: 'About us' }]) })
    expect(scheduleRebuild).toHaveBeenCalledOnce()
    expect(w.get('[role="status"]').text()).toBe('Links saved')
  })

  it('retains a failed draft and retries it without claiming it was saved', async () => {
    const w = mountLinks()
    vi.mocked(patchInstanceSettings).mockRejectedValueOnce(new Error('Network unavailable'))
    await w.findAll('input')[0]!.setValue('Draft label')
    await w.get('form').trigger('submit'); await flushPromises()
    expect(w.get<HTMLInputElement>('input').element.value).toBe('Draft label')
    expect(w.get('[role="alert"]').text()).toContain('Network unavailable')
    expect(w.find('[role="status"]').exists()).toBe(false)
    expect(scheduleRebuild).not.toHaveBeenCalled()
    await w.get('form').trigger('submit'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(2)
    expect(w.find('[role="alert"]').exists()).toBe(false)
  })

  it('supports adding, ordering, removing and resetting without autosaving', async () => {
    const w = mountLinks()
    await button(w, 'Add link').trigger('click')
    const inputs = w.findAll('input')
    await inputs[3]!.setValue('Contact'); await inputs[4]!.setValue('/contact')
    await w.get('[aria-label="Move link 2 up"]').trigger('click')
    expect(w.get<HTMLInputElement>('input').element.value).toBe('Contact')
    await w.get('[aria-label="Remove link 2"]').trigger('click')
    expect(w.findAll('.navigation-row')).toHaveLength(1)
    await button(w, 'Reset changes').trigger('click')
    expect(w.get<HTMLInputElement>('input').element.value).toBe('About')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('does not silently drop incomplete or whitespace-only links on save', async () => {
    const w = mountLinks()
    await button(w, 'Add link').trigger('click')
    await w.findAll('input')[3]!.setValue('   ')
    await w.get('form').trigger('submit'); await flushPromises()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    expect(w.get('[role="alert"]').text()).toContain('Give each link a label and destination')
    expect(w.findAll('.navigation-row')).toHaveLength(2)
  })

  it.each(['broken JSON', '{}', '[{"label":"Only a label"}]'])('keeps invalid saved data protected: %s', async raw => {
    const w = mountLinks(raw)
    expect(w.text()).toContain('Saved navigation links could not be read')
    expect(w.find('form').exists()).toBe(false)
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('can explicitly save an empty list after removing the last link', async () => {
    const w = mountLinks()
    await w.get('[aria-label="Remove link 1"]').trigger('click')
    await w.get('form').trigger('submit'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.nav_links': '[]' })
    expect(w.text()).toContain('No custom links yet.')
  })

  it('blocks duplicate writes while a save is pending', async () => {
    let resolve!: (value: Awaited<ReturnType<typeof patchInstanceSettings>>) => void
    vi.mocked(patchInstanceSettings).mockImplementation(() => new Promise(done => { resolve = done }))
    const w = mountLinks()
    await w.get('input').setValue('Changed')
    await w.get('form').trigger('submit')
    expect(w.get('fieldset').attributes('disabled')).toBeDefined()
    await w.get('form').trigger('submit')
    expect(patchInstanceSettings).toHaveBeenCalledOnce()
    resolve({ values: {}, restart_required: [] }); await flushPromises()
    expect(w.get('fieldset').attributes('disabled')).toBeUndefined()
  })
})
