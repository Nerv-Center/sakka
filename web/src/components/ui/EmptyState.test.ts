import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import EmptyState from './EmptyState.vue'

describe('EmptyState', () => {
  it('renders the line from the slot', () => {
    const w = mount(EmptyState, { slots: { default: 'No themes yet.' } })
    expect(w.text()).toBe('No themes yet.')
  })

  it('draws the icon only when one is given', () => {
    const plain = mount(EmptyState, { slots: { default: 'No themes yet.' } })
    expect(plain.find('.text-3xl').exists()).toBe(false)
    const withIcon = mount(EmptyState, { props: { icon: 'i-carbon-color-palette' }, slots: { default: 'No themes yet.' } })
    expect(withIcon.find('.i-carbon-color-palette').exists()).toBe(true)
  })

  it('uses the small padding when compact', () => {
    expect(mount(EmptyState, { props: { compact: true } }).classes()).toContain('py-4')
    expect(mount(EmptyState).classes()).toContain('py-12')
  })

  it('draws the button only when actionLabel is set', () => {
    expect(mount(EmptyState, { slots: { default: 'No sections.' } }).find('button').exists()).toBe(false)
    const w = mount(EmptyState, { props: { actionLabel: 'Add section' }, slots: { default: 'No sections.' } })
    const button = w.find('button')
    expect(button.text()).toBe('Add section')
    expect(button.classes()).toContain('btn-secondary')
    expect(button.find('.i-carbon-add').exists()).toBe(true)
  })

  it('puts the phone size hook on the button', () => {
    const w = mount(EmptyState, { props: { actionLabel: 'Add section' } })
    expect(w.get('button').classes()).toContain('empty-state__action')
  })

  it('emits action when the button is clicked', async () => {
    const w = mount(EmptyState, { props: { actionLabel: 'Add section' } })
    await w.find('button').trigger('click')
    expect(w.emitted('action')).toHaveLength(1)
  })

  it('disables the button and does not emit when actionDisabled is set', async () => {
    const w = mount(EmptyState, { props: { actionLabel: 'Add section', actionDisabled: true } })
    const button = w.find('button')
    expect(button.attributes('disabled')).toBeDefined()
    await button.trigger('click')
    expect(w.emitted('action')).toBeUndefined()
  })
})
