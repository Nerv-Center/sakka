import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { AddonPlacement, AddonSlot, AddonType } from '@/api/client'
// Vite's `?raw` suffix: the SFC's own source, for the layout rules that only
// exist in its scoped style block (Happy DOM does no layout).
import addonsSource from './AddonsPage.vue?raw'
import PageHeader from '@/components/ui/PageHeader.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'

const slots: AddonSlot[] = [{ id: 'site-header', label: 'Site header', container: '.site-header', description: '' }]
const types: AddonType[] = [{
  id: 'header-accent',
  manifest: { name: 'Header Accent', slots: ['site-header'], params: {} },
  preview_class: 'sakka-fx-header-accent',
  preview_slot: 'site-header',
}]
const placements: AddonPlacement[] = [{
  slot_id: 'site-header',
  addon_id: 'header-accent',
  params: {},
  scan: { rejected: false, findings: [] },
}]

vi.mock('@/api/client', () => ({
  getAddonSlots: vi.fn(async () => slots),
  getAddonTypes: vi.fn(async () => types),
  getAddonPlacements: vi.fn(async () => placements),
  putAddonPlacement: vi.fn(),
  deleteAddonPlacement: vi.fn(),
  previewAddons: vi.fn(async () => ({ css: '' })),
  listSpaces: vi.fn(async () => []),
}))

import AddonsPage from './AddonsPage.vue'

enableAutoUnmount(afterEach)

function mountPage() {
  return mount(AddonsPage, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { FixturePreview: true },
  } })
}

describe('addons page on narrow screens', () => {
  it('keeps the scope selector inside the screen edge', () => {
    // A minimum width on the selector's outer box made it wider than a
    // phone row and parked its clear button away from the trigger.
    expect(addonsSource).not.toMatch(/\.scope-sel\s*\{[^}]*min-width/)
    expect(addonsSource).toMatch(/\.scope-sel[^{]*\{[^}]*max-width:\s*100%/)
  })

  it('lets the region picker and its effect count wrap', () => {
    expect(addonsSource).toMatch(/\.picker-bar\s*\{[^}]*flex-wrap:\s*wrap/)
    expect(addonsSource).not.toMatch(/\.region-sel\s*\{[^}]*min-width/)
    expect(addonsSource).toMatch(/\.region-sel[^{]*\{[^}]*max-width:\s*100%/)
  })

  it('keeps a placed effect\'s scan result and buttons in one group that can take its own row', async () => {
    const wrapper = mountPage()
    await flushPromises()
    const head = wrapper.get('.effect-head')
    expect(head.text()).toContain('Header Accent')
    const actions = head.get('.effect-actions')
    expect(actions.get('.scan.badge--published').text()).toContain('Clean')
    expect(actions.find('button[aria-label="Configure"]').exists()).toBe(true)
    expect(actions.find('button[aria-label="Remove"]').exists()).toBe(true)
    expect(addonsSource).toMatch(/\.effect-head\s*\{[^}]*flex-wrap:\s*wrap/)
    expect(addonsSource).toMatch(/\.effect-actions\s*\{[^}]*margin-left:\s*auto/)
  })
})

describe('addons scope selector', () => {
  // A cleared scope was empty, so effects added after that were saved under a
  // scope no page renders.
  it('offers no way to clear the scope', async () => {
    const wrapper = mountPage()
    await flushPromises()
    const scope = wrapper.get('.scope-sel')
    expect(scope.text()).toContain('All pages')
    expect(scope.find('button[aria-label="Clear"]').exists()).toBe(false)
  })

  it('names the scope select for a screen reader', async () => {
    const wrapper = mountPage()
    await flushPromises()
    const trigger = wrapper.get('.scope-sel [aria-labelledby]')
    const [nameId] = trigger.attributes('aria-labelledby')!.split(' ')
    expect(wrapper.get(`#${nameId}`).text()).toBe('Applies to')
  })

  it('is an option select in the page header that changes scope', async () => {
    const wrapper = mountPage()
    await flushPromises()
    const header = wrapper.getComponent(PageHeader)
    expect(header.findAll('h1')).toHaveLength(1)
    expect(wrapper.findAll('h1')).toHaveLength(1)
    expect(header.get('h1').text()).toBe('Addons')
    expect(wrapper.find('.crumb').exists()).toBe(false)
    const select = header.getComponent(OptionSelect)
    expect(select.props('options').map((o: { value: string }) => o.value)).toEqual(['default', 'homepage'])
    select.vm.$emit('update:modelValue', 'homepage')
    await flushPromises()
    expect(select.props('modelValue')).toBe('homepage')
  })
})
