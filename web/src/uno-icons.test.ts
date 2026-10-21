// An icon class draws its icon as a mask over the element's own box, so the
// icon shows only when that box has a size. An empty inline element such as
// <span> ignores width and height and measures 0x0 unless a flex or grid
// parent makes it a block-level item. The icon rules therefore set a display,
// and a display utility on the same element must still win over it.
import { describe, expect, it } from 'vitest'
import { createGenerator } from 'unocss'
import unoConfig from '../uno.config'

async function generate(classes: string): Promise<string> {
  const uno = await createGenerator(unoConfig)
  const { css } = await uno.generate(`<span class="${classes}"></span>`, { preflights: false, safelist: false })
  return css
}

describe('icon classes', () => {
  it.each(['i-carbon-close', 'i-simple-icons-github', 'i-sakka-body'])('%s sets a display', async (icon) => {
    const css = await generate(icon)
    const rule = css.match(new RegExp(`\\.${icon}\\{([^}]*)\\}`))?.[1]
    expect(rule, `.${icon} must generate a rule`).toBeDefined()
    // The SVG data URL is long and says nothing about the box.
    expect(rule?.replace(/--un-icon:url\("[^"]*"\);/, '')).toMatch(/(?:^|;)display:inline-block;/)
  })

  it('display utilities and shortcuts come after the icon rules', async () => {
    const css = await generate('i-carbon-close hidden block flex inline-flex md:hidden icon-btn')
    const icon = css.indexOf('.i-carbon-close{')
    expect(icon).toBeGreaterThanOrEqual(0)
    for (const rule of ['.hidden{', '.block{', '.flex{', '.inline-flex{', '.md\\:hidden{', '.icon-btn{']) {
      expect(css.indexOf(rule), `${rule} must follow the icon rule`).toBeGreaterThan(icon)
    }
  })
})
