import { describe, expect, it } from 'vitest'
import { createGenerator } from 'unocss'
import unoConfig from '../../../uno.config'
import { DEFAULT_LIST_ICON, LIST_ICONS, listIconClass } from './list-icons'

describe('list icons', () => {
  it('offers 24 distinct icons that include the default', () => {
    expect(LIST_ICONS).toHaveLength(24)
    expect(new Set(LIST_ICONS).size).toBe(24)
    expect(LIST_ICONS).toContain(DEFAULT_LIST_ICON)
  })

  it('draws the default for a name it does not offer', () => {
    expect(listIconClass('star')).toBe('i-carbon-star')
    expect(listIconClass('not-an-icon')).toBe(`i-carbon-${DEFAULT_LIST_ICON}`)
  })

  // The classes are built from data, so only the safelist puts them in the stylesheet.
  it('has a rule in the generated stylesheet for every icon', async () => {
    const generator = await createGenerator(unoConfig)
    const { css } = await generator.generate('')
    const missing = LIST_ICONS.filter(icon => !css.includes(`.i-carbon-${icon}`))
    expect(missing).toEqual([])
  })

  it('has every list icon in the safelist, and no entry twice', () => {
    const safelist = (unoConfig.safelist ?? []) as string[]
    expect(LIST_ICONS.map(icon => `i-carbon-${icon}`).filter(cls => !safelist.includes(cls))).toEqual([])
    expect(safelist.filter((cls, i) => safelist.indexOf(cls) !== i)).toEqual([])
  })
})
