import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import Badge from './Badge.vue'

describe('Badge', () => {
  it('renders the warning variant via the token-driven badge--warning class', () => {
    const w = mount(Badge, { props: { variant: 'warning' }, slots: { default: 'restart' } })
    expect(w.text()).toBe('restart')
    // Token-driven (color-mix) path, not the plain variantClasses map — see
    // Badge.vue's TOKEN_DRIVEN comment: a bare `bg-admin-warning/15` utility
    // class would silently drop its opacity and render invisible text.
    expect(w.classes()).toContain('badge--warning')
  })
})
