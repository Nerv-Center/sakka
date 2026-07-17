import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import RadioCardGroup from './RadioCardGroup.vue'

const OPTS = [
  { value: 'a', label: 'Alpha', desc: 'first', badge: 'A', badgeVariant: 'emerald' },
  { value: 'b', label: 'Beta', desc: 'second' },
]
describe('RadioCardGroup', () => {
  it('selects on click and exposes detail slot only on the selected card', async () => {
    const w = mount(RadioCardGroup, {
      props: { modelValue: 'a', options: OPTS },
      slots: { detail: '<p data-testid="detail">{{ params.option.value }}</p>' },
    })
    const radios = w.findAll('[role="radio"]')
    expect(radios).toHaveLength(2)
    expect(radios[0]!.attributes('aria-checked')).toBe('true')
    expect(w.findAll('[data-testid="detail"]')).toHaveLength(1)
    expect(radios[0]!.find('[data-testid="detail"]').exists()).toBe(false)
    await radios[1]!.trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual(['b'])
  })
  it('navigates with arrow keys', async () => {
    const w = mount(RadioCardGroup, { props: { modelValue: 'a', options: OPTS } })
    await w.find('[role="radiogroup"]').trigger('keydown', { key: 'ArrowDown' })
    expect(w.emitted('update:modelValue')?.[0]).toEqual(['b'])
  })
})
