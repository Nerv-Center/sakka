import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import Badge from './Badge.vue'
import badgeSource from './Badge.vue?raw'

describe('Badge', () => {
  it('renders the warning variant via the token-driven badge--warning class', () => {
    const w = mount(Badge, { props: { variant: 'warning' }, slots: { default: 'restart' } })
    expect(w.text()).toBe('restart')
    // Token-driven (color-mix) path, not the plain variantClasses map — see
    // Badge.vue's TOKEN_DRIVEN comment: a bare `bg-admin-warning/15` utility
    // class would silently drop its opacity and render invisible text.
    expect(w.classes()).toContain('badge--warning')
  })

  it('renders the orange variant via the plain bg/text utility classes', () => {
    const w = mount(Badge, { props: { variant: 'orange' }, slots: { default: 'restrictive' } })
    expect(w.text()).toBe('restrictive')
    expect(w.classes()).toContain('bg-orange-50')
    expect(w.classes()).toContain('text-orange-700')
  })

  it('tags the named colour variants with the badge--variant class that carries their dark style', () => {
    for (const variant of ['indigo', 'red', 'emerald', 'amber', 'violet', 'rose', 'teal', 'pinned', 'wiki', 'notes']) {
      const w = mount(Badge, { props: { variant }, slots: { default: variant } })
      expect(w.classes(), variant).toContain(`badge--${variant}`)
    }
  })

  it('keeps the light pill classes for the named colour variants', () => {
    const w = mount(Badge, { props: { variant: 'indigo' }, slots: { default: 'User' } })
    expect(w.classes()).toEqual(expect.arrayContaining(['bg-indigo-50', 'text-indigo-700']))
  })

  it('draws the teal variant as a teal pill, not the grey fallback', () => {
    const w = mount(Badge, { props: { variant: 'teal' }, slots: { default: 'Tags' } })
    expect(w.classes()).toEqual(expect.arrayContaining(['bg-teal-50', 'text-teal-700']))
    expect(w.classes()).not.toContain('text-admin-muted')
  })

  it('draws Published as plain text in the size of the labels, with no fill and no padding', () => {
    for (const [size, text] of [[undefined, 'text-xs'], ['xs', 'text-[10px]']] as const) {
      const w = mount(Badge, { props: { variant: 'published', size }, slots: { default: 'Published' } })
      expect(w.classes()).toEqual(expect.arrayContaining([text, 'text-admin-muted']))
      expect(w.classes().filter(name => /^(?:bg|p[xy]?|rounded)-/.test(name))).toEqual([])
      expect(mount(Badge, { props: { variant: 'draft', size } }).classes()).toContain(text)
    }
  })

  it('draws no dot', () => {
    for (const variant of ['published', 'draft', 'scheduled', 'warning', 'amber']) {
      const w = mount(Badge, { props: { variant, dot: true } as never, slots: { default: variant } })
      expect(w.element.children, variant).toHaveLength(0)
      expect(w.text()).toBe(variant)
    }
  })

  it('renders the allow/block firewall-verdict variants via the token-driven classes', () => {
    const allow = mount(Badge, { props: { variant: 'allow' }, slots: { default: 'Allow' } })
    expect(allow.classes()).toContain('badge--allow')

    const block = mount(Badge, { props: { variant: 'block' }, slots: { default: 'Block' } })
    expect(block.classes()).toContain('badge--block')
  })

  it('draws a draft in the tint of the text colour that a private post has', () => {
    const rule = (variant: string) => new RegExp(`^\\.badge--${variant}\\s+\\{(.*)\\}$`, 'm').exec(badgeSource)?.[1]
    expect(rule('private')).toContain('var(--admin-fg) 10%')
    expect(rule('draft')).toBe(rule('private'))
  })
})
