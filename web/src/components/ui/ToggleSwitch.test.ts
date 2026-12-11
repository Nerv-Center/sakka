import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import ToggleSwitch from './ToggleSwitch.vue'

describe('ToggleSwitch', () => {
  it('reflects modelValue via aria-checked', () => {
    const on = mount(ToggleSwitch, { props: { modelValue: true } })
    expect(on.find('button').attributes('aria-checked')).toBe('true')

    const off = mount(ToggleSwitch, { props: { modelValue: false } })
    expect(off.find('button').attributes('aria-checked')).toBe('false')
  })

  it('clicking emits update:modelValue with the negated value', async () => {
    const w = mount(ToggleSwitch, { props: { modelValue: false } })
    await w.find('button').trigger('click')
    expect(w.emitted('update:modelValue')).toEqual([[true]])
  })

  // No bespoke Space-key handler exists here (or is needed): the control
  // renders a real native <button>, and browsers already synthesize a
  // click when a focused button receives Space or Enter — the click test
  // above is the activation contract. happy-dom doesn't replay that
  // native key-to-click synthesis from a raw dispatched keydown, so a
  // from-scratch "pressing Space emits..." test would only be exercising
  // a handler that no longer exists, not real browser behavior.

  it('has no aria-label by default, and renders one when given', () => {
    const bare = mount(ToggleSwitch, { props: { modelValue: false } })
    expect(bare.find('button').attributes('aria-label')).toBeUndefined()

    const labeled = mount(ToggleSwitch, { props: { modelValue: false, ariaLabel: 'Word wrap' } })
    expect(labeled.find('button').attributes('aria-label')).toBe('Word wrap')
  })

  it('is positioned so its phone hit area can extend past the drawn switch', () => {
    const w = mount(ToggleSwitch, { props: { modelValue: false } })
    expect(w.classes()).toContain('relative')
    expect(w.classes()).toContain('toggle-switch')
  })

  it('is not disabled by default', () => {
    const w = mount(ToggleSwitch, { props: { modelValue: false } })
    expect(w.find('button').attributes('disabled')).toBeUndefined()
  })

  it('disabled renders the real disabled attribute and blocks click', async () => {
    const w = mount(ToggleSwitch, { props: { modelValue: false, disabled: true } })
    expect(w.find('button').attributes('disabled')).toBeDefined()
    await w.find('button').trigger('click')
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })

  it('disabled buttons cannot receive focus, so Space/Enter keyboard activation can never reach them', () => {
    const w = mount(ToggleSwitch, { props: { modelValue: false, disabled: true }, attachTo: document.body })
    const button = w.find('button').element as HTMLButtonElement
    button.focus()
    expect(document.activeElement).not.toBe(button)
    w.unmount()
  })

  it('the amber color variant swaps the on-state background class', () => {
    const indigo = mount(ToggleSwitch, { props: { modelValue: true, color: 'indigo' } })
    expect(indigo.find('button').classes()).toContain('bg-admin-accent')

    const amber = mount(ToggleSwitch, { props: { modelValue: true, color: 'amber' } })
    expect(amber.find('button').classes()).toContain('bg-amber-400')
  })

  it('the emerald color variant is a fixed green, not the theme-reactive admin accent', () => {
    const w = mount(ToggleSwitch, { props: { modelValue: true, color: 'emerald' } })
    expect(w.find('button').classes()).toContain('bg-emerald-500')
  })
})
