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
})
