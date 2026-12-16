import { describe, it, expect } from 'vitest'
import { defineComponent, h } from 'vue'
import { mount } from '@vue/test-utils'
import FormField from './FormField.vue'

describe('FormField', () => {
  it('renders the label text and hint', () => {
    const w = mount(FormField, {
      props: { label: 'API Key', hint: 'Free tier: 1,000/day' },
      slots: { default: '<input class="input-base">' },
    })
    expect(w.find('label').text()).toContain('API Key')
    expect(w.text()).toContain('Free tier: 1,000/day')
  })

  it('renders the labelSuffix slot inline with the label when provided', () => {
    const w = mount(FormField, {
      props: { label: 'API Key' },
      slots: {
        default: '<input>',
        labelSuffix: '<span data-testid="suffix">beta</span>',
      },
    })
    expect(w.find('[data-testid="suffix"]').exists()).toBe(true)
  })

  it('prop-less usage (no scoped slot) keeps working: the slotted control renders with no id, label "for" points at an id nothing claims', () => {
    const w = mount(FormField, {
      props: { label: 'API Key' },
      slots: { default: '<input class="input-base" data-testid="plain-input">' },
    })
    const label = w.find('label')
    const input = w.find('[data-testid="plain-input"]')
    expect(input.attributes('id')).toBeUndefined()
    // The label still has a `for` (harmless — points at nothing since the
    // consumer never adopted the scoped `id`), not a regression from before
    // this change (there was no association at all previously either).
    expect(label.attributes('for')).toBeTruthy()
  })

  it('a consumer that adopts the scoped slot id gets a real label/control association', () => {
    const w = mount(FormField, {
      props: { label: 'API Key' },
      slots: {
        default: `<template #default="{ id }"><input :id="id" data-testid="assoc-input"></template>`,
      },
    })
    const label = w.find('label')
    const input = w.find('[data-testid="assoc-input"]')
    expect(label.attributes('for')).toBeTruthy()
    expect(label.attributes('for')).toBe(input.attributes('id'))
  })

  it('generates distinct ids for two instances in the same tree (useId() is scoped per-app, not global — mounting each FormField standalone would misleadingly give both "v-0")', () => {
    const Parent = defineComponent({
      render() {
        return h('div', [
          h(FormField, { label: 'A' }, { default: () => h('input') }),
          h(FormField, { label: 'B' }, { default: () => h('input') }),
        ])
      },
    })
    const w = mount(Parent)
    const labels = w.findAll('label')
    expect(labels[0]!.attributes('for')).toBeTruthy()
    expect(labels[1]!.attributes('for')).toBeTruthy()
    expect(labels[0]!.attributes('for')).not.toBe(labels[1]!.attributes('for'))
  })

  it('stays stacked by default: no row columns', () => {
    const w = mount(FormField, {
      props: { label: 'API Key', hint: 'Hint' },
      slots: { default: '<input>' },
    })
    expect(w.find('.form-field--row').exists()).toBe(false)
    expect(w.find('.form-field__text').exists()).toBe(false)
    expect(w.find('.form-field__control').exists()).toBe(false)
  })

  describe('layout="row"', () => {
    const mountRow = () => mount(FormField, {
      props: { label: 'Region', hint: 'Leave empty for us-east-1', layout: 'row' },
      slots: { default: '<input data-testid="ctl">' },
    })

    it('puts the label and hint in the first column and the slot in the second', () => {
      const w = mountRow()
      const text = w.get('.form-field__text')
      const control = w.get('.form-field__control')
      expect(text.get('label').text()).toBe('Region')
      expect(text.text()).toContain('Leave empty for us-east-1')
      expect(text.find('[data-testid="ctl"]').exists()).toBe(false)
      expect(control.find('[data-testid="ctl"]').exists()).toBe(true)
      expect(control.text()).not.toContain('Region')
    })

    it('keeps the label tied to the control through the scoped id', () => {
      const w = mount(FormField, {
        props: { label: 'Region', layout: 'row' },
        slots: { default: '<template #default="{ id }"><input :id="id" data-testid="assoc"></template>' },
      })
      expect(w.get('label').attributes('for')).toBe(w.get('[data-testid="assoc"]').attributes('id'))
    })

    it('declares a container so it stacks by its own width, not the viewport', () => {
      const w = mountRow()
      expect(w.get('.form-field--row').classes()).toContain('form-field')
    })
  })
})

describe('FormField hint state', () => {
  const slot = '<template #default="{ hintId }"><input data-testid="ctl" :data-hint-id="hintId"></template>'
  it.each(['row', 'stacked'] as const)('shows an invalid hint as an alert in danger colour (%s layout)', layout => {
    const w = mount(FormField, { props: { label: 'User ID', hint: 'Not found', invalid: true, layout }, slots: { default: slot } })
    const hint = w.get('[role="alert"]')
    expect(hint.text()).toBe('Not found')
    expect(hint.classes()).toContain('text-admin-danger-text')
  })

  it.each(['row', 'stacked'] as const)('shows a plain hint without alert or danger colour (%s layout)', layout => {
    const w = mount(FormField, { props: { label: 'User ID', hint: 'Digits only', layout }, slots: { default: slot } })
    expect(w.find('[role="alert"]').exists()).toBe(false)
    expect(w.text()).toContain('Digits only')
    expect(w.html()).not.toContain('text-admin-danger-text')
  })

  it.each(['row', 'stacked'] as const)('gives the label the id the slot receives as labelId (%s layout)', layout => {
    const picker = '<template #default="{ labelId }"><button data-testid="ctl" :aria-labelledby="labelId">Local</button></template>'
    const w = mount(FormField, { props: { label: 'Type', layout }, slots: { default: picker } })
    const labelId = w.get('[data-testid="ctl"]').attributes('aria-labelledby')!
    expect(labelId).toBeTruthy()
    expect(w.get('label').attributes('id')).toBe(labelId)
  })

  it.each(['row', 'stacked'] as const)('gives the hint the id the slot receives (%s layout)', layout => {
    const w = mount(FormField, { props: { label: 'User ID', hint: 'Not found', invalid: true, layout }, slots: { default: slot } })
    const hintId = w.get('[data-testid="ctl"]').attributes('data-hint-id')!
    expect(hintId).toBeTruthy()
    expect(w.get('[role="alert"]').attributes('id')).toBe(hintId)
  })
})
