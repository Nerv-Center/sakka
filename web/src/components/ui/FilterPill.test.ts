import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import FilterPill from './FilterPill.vue'

// Each colour draws an admin fill and the text colour the palette tests measure on it (badge-test-fixtures.ts), so a
// pill reads in dark mode and high contrast. The remove button takes the pill's text colour.
describe('FilterPill', () => {
  it.each([
    ['accent', ['bg-admin-accent-soft', 'text-admin-accent-text']],
    ['included', ['bg-admin-success-soft', 'text-admin-success-text', 'ring-admin-success-border']],
    ['excluded', ['bg-admin-danger-soft', 'text-admin-danger-text', 'ring-admin-danger-border']],
    ['draft', ['bg-admin-warning-soft', 'text-admin-warning-text', 'ring-admin-warning-border']],
    ['published', ['bg-admin-success-soft', 'text-admin-success-text', 'ring-admin-success-border']],
    ['scheduled', ['filter-pill--scheduled']],
  ] as const)('draws the %s colour with admin fill and text classes', (color, classes) => {
    const pill = mount(FilterPill, { props: { color }, slots: { default: 'travel' } })
    expect(pill.classes()).toEqual(expect.arrayContaining([...classes]))
    expect(pill.get('button').classes().filter(name => name.startsWith('text-'))).toEqual(['text-xs'])
  })

  it('emits remove when the remove button is clicked', async () => {
    const pill = mount(FilterPill, { props: { color: 'excluded' }, slots: { default: '-drafts' } })
    await pill.get('button').trigger('click')
    expect(pill.emitted('remove')).toHaveLength(1)
  })
})
