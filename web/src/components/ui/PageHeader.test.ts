import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import PageHeader from './PageHeader.vue'

describe('PageHeader', () => {
  it('renders one h1 with the title', () => {
    const w = mount(PageHeader, { props: { title: 'Posts' } })
    expect(w.findAll('h1')).toHaveLength(1)
    expect(w.get('h1').text()).toBe('Posts')
  })

  it('shows the count when given, including zero, and nothing when not', () => {
    expect(mount(PageHeader, { props: { title: 'Posts' } }).find('[data-testid="page-header-count"]').exists()).toBe(false)
    expect(mount(PageHeader, { props: { title: 'Posts', count: '3 posts' } }).get('[data-testid="page-header-count"]').text()).toBe('3 posts')
    expect(mount(PageHeader, { props: { title: 'Posts', count: 0 } }).get('[data-testid="page-header-count"]').text()).toBe('0')
  })

  it('renders the actions slot', () => {
    const w = mount(PageHeader, { props: { title: 'Posts' }, slots: { actions: '<button data-testid="act">New</button>' } })
    expect(w.get('[data-testid="act"]').text()).toBe('New')
  })

  it('wraps so the actions drop below the title on a narrow screen', () => {
    const w = mount(PageHeader, { props: { title: 'Posts' } })
    expect(w.classes()).toContain('flex-wrap')
    expect(w.classes()).toContain('gap-y-2')
  })
})
