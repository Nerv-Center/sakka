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

  it('pressing Space emits update:modelValue with the negated value', async () => {
    const w = mount(ToggleSwitch, { props: { modelValue: false } })
    await w.find('button').trigger('keydown', { key: ' ' })
    expect(w.emitted('update:modelValue')).toEqual([[true]])
  })

  it('has no aria-label by default, and renders one when given', () => {
    const bare = mount(ToggleSwitch, { props: { modelValue: false } })
    expect(bare.find('button').attributes('aria-label')).toBeUndefined()

    const labeled = mount(ToggleSwitch, { props: { modelValue: false, ariaLabel: 'Word wrap' } })
    expect(labeled.find('button').attributes('aria-label')).toBe('Word wrap')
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

  it('disabled blocks keydown-space activation too', async () => {
    const w = mount(ToggleSwitch, { props: { modelValue: false, disabled: true } })
    await w.find('button').trigger('keydown', { key: ' ' })
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })

  it('the amber color variant swaps the on-state background class', () => {
    const indigo = mount(ToggleSwitch, { props: { modelValue: true, color: 'indigo' } })
    expect(indigo.find('button').classes()).toContain('bg-admin-accent')

    const amber = mount(ToggleSwitch, { props: { modelValue: true, color: 'amber' } })
    expect(amber.find('button').classes()).toContain('bg-amber-400')
  })
})
