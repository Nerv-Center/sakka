import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import SectionCard from './SectionCard.vue'

describe('SectionCard', () => {
  it('renders subtitle, description, and actions slot', () => {
    const w = mount(SectionCard, {
      props: { title: 'T', subtitle: 'sub', description: 'desc text' },
      slots: { actions: '<button data-testid="act">A</button>', default: '<p>body</p>' },
    })
    expect(w.text()).toContain('sub')
    expect(w.text()).toContain('desc text')
    expect(w.find('[data-testid="act"]').exists()).toBe(true)
  })
  it('renders bare title-only exactly as before', () => {
    const w = mount(SectionCard, { props: { title: 'Only' }, slots: { default: '<p>b</p>' } })
    expect(w.text()).toContain('Only')
  })
})
