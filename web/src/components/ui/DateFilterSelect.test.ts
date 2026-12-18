import { afterEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { useDateFilter } from '@/composables/useDateFilter'
import DateFilterSelect from './DateFilterSelect.vue'

enableAutoUnmount(afterEach)
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }
const presets = [
  { value: '7', label: 'Last 7 days', days: 7 },
  { value: '30', label: 'Last 30 days', days: 30 },
]

// The popover reports a show or hide one task later, as the browser does.
const settle = async () => { await flushPromises(); await new Promise(resolve => setTimeout(resolve, 0)) }

async function mountFilter() {
  const filter = useDateFilter(presets)
  const w = mount(DateFilterSelect, { props: { filter, placeholder: 'Joined', rangeLabel: 'Custom range', icon: 'i-carbon-calendar' }, global, attachTo: document.body })
  await settle()
  return { w, filter }
}

// A browser opens the panel from the button's popovertarget; happy-dom has no such invoker.
async function open(w: Awaited<ReturnType<typeof mountFilter>>['w']) {
  ;(w.get('[role="dialog"]').element as HTMLElement).showPopover()
  await settle()
}

describe('DateFilterSelect', () => {
  it('keeps the date inputs outside the listbox, after it in the panel', async () => {
    const { w } = await mountFilter()
    const listbox = w.get('[role="listbox"]')
    const inputs = w.findAll('input[type="date"]')
    expect(inputs).toHaveLength(2)
    for (const input of inputs) {
      expect(listbox.element.contains(input.element)).toBe(false)
      expect(w.get('[role="dialog"]').element.contains(input.element)).toBe(true)
      expect(input.attributes('tabindex')).toBeUndefined()
    }
    expect(listbox.element.compareDocumentPosition(inputs[0]!.element) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(w.findAll('[role="option"]').map(o => o.text())).toEqual(['Last 7 days', 'Last 30 days'])
  })

  it('moves focus into the list on opening and keeps the panel open when focus moves to a date input', async () => {
    const { w } = await mountFilter()
    await open(w)
    expect(document.activeElement).toBe(w.get('[role="listbox"]').element)
    ;(w.get('input[type="date"]').element as HTMLInputElement).focus()
    await settle()
    expect(w.get('.select-trigger').attributes('aria-expanded')).toBe('true')
  })

  it('sets the preset with the arrow keys in the list', async () => {
    const { w, filter } = await mountFilter()
    await open(w)
    const list = w.get('[role="listbox"]')
    await list.trigger('keydown', { key: 'ArrowDown' })
    expect(filter.preset.value).toBe('30')
    await list.trigger('keydown', { key: 'ArrowUp' })
    expect(filter.preset.value).toBe('7')
    expect(w.get('.select-trigger').text()).toBe('Last 7 days')
  })

  it('chooses the highlighted preset on Enter, closes and returns focus to the button', async () => {
    const { w, filter } = await mountFilter()
    await open(w)
    const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })
    w.get('[role="listbox"]').element.dispatchEvent(enter)
    await settle()
    // Focus is on the button by the time the keydown ends; a browser would click it and its popovertarget would reopen the panel.
    expect(enter.defaultPrevented).toBe(true)
    expect(filter.preset.value).toBe('7')
    expect(w.get('.select-trigger').attributes('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(w.get('.select-trigger').element)
  })

  it('chooses a clicked preset, closes, and keeps it when clicked again', async () => {
    const { w, filter } = await mountFilter()
    await open(w)
    await w.get('[role="option"][data-value="30"]').trigger('click')
    await settle()
    expect(filter.preset.value).toBe('30')
    expect(w.get('.select-trigger').attributes('aria-expanded')).toBe('false')
    await open(w)
    await w.get('[role="option"][data-value="30"]').trigger('click')
    await settle()
    expect(filter.preset.value).toBe('30')
  })

  it('sets the custom preset and closes once both dates are filled', async () => {
    const { w, filter } = await mountFilter()
    await open(w)
    const [from, to] = w.findAll('input[type="date"]')
    await from!.setValue('2026-01-01')
    await from!.trigger('change')
    await settle()
    expect(filter.preset.value).toBe('custom')
    expect(w.get('.select-trigger').attributes('aria-expanded')).toBe('true')
    await to!.setValue('2026-02-01')
    await to!.trigger('change')
    await settle()
    expect(w.get('.select-trigger').attributes('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(w.get('.select-trigger').element)
    expect(filter.customFrom.value).toBe('2026-01-01')
    expect(filter.customTo.value).toBe('2026-02-01')
  })

  it('closes on Escape and focuses the button', async () => {
    const { w, filter } = await mountFilter()
    await open(w)
    await w.get('[role="listbox"]').trigger('keydown', { key: 'Escape' })
    await settle()
    expect(w.get('.select-trigger').attributes('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(w.get('.select-trigger').element)
    expect(filter.preset.value).toBe('')
  })

  it('shows the placeholder, then the preset, and clears the whole filter', async () => {
    const { w, filter } = await mountFilter()
    expect(w.get('.select-trigger').text()).toBe('Joined')
    expect(w.find('button[aria-label="Clear"]').exists()).toBe(false)
    filter.preset.value = '30'
    await settle()
    expect(w.get('.select-trigger').text()).toBe('Last 30 days')
    await w.get('button[aria-label="Clear"]').trigger('click')
    expect(filter.preset.value).toBe('')
    expect(filter.active.value).toBe(false)
    await settle()
    expect(w.get('.select-trigger').text()).toBe('Joined')
  })

  it('shows the presets as chips with the date inputs below them in a filter sheet', async () => {
    const filter = useDateFilter(presets)
    const w = mount(DateFilterSelect, { props: { filter, placeholder: 'Joined', rangeLabel: 'Custom range' }, global: { ...global, provide: { 'filter-sheet': true } } })
    const chips = w.findAll('button')
    expect(chips.map(c => c.text())).toEqual(['Last 7 days', 'Last 30 days'])
    await chips[1]!.trigger('click')
    expect(filter.preset.value).toBe('30')
    expect(chips[1]!.attributes('aria-pressed')).toBe('true')
    await chips[1]!.trigger('click')
    expect(filter.preset.value).toBe('')
    const [from] = w.findAll('input[type="date"]')
    await from!.setValue('2026-01-01')
    await from!.trigger('change')
    expect(filter.preset.value).toBe('custom')
  })
})
