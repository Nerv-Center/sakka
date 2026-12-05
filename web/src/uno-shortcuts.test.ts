// Runs the real UnoCSS generator with the real config, so these tests see the
// CSS a shortcut actually produces.
import { describe, expect, it } from 'vitest'
import { createGenerator } from 'unocss'
import unoConfig from '../uno.config'

async function rulesFor(className: string): Promise<string[]> {
  const uno = await createGenerator(unoConfig)
  const { css } = await uno.generate(`<input class="${className}">`, { preflights: false })
  return css.split('\n').filter(line => line.startsWith(`.${className}`))
}

describe('input-base', () => {
  it('outlines text inputs with the control border, which keeps 3:1 in dark mode', async () => {
    const [base] = await rulesFor('input-base')
    expect(base).toContain('--un-ring-color:var(--admin-control-border)')
  })
})

describe('btn-danger', () => {
  it('fills destructive buttons with the admin danger colour, not a fixed red', async () => {
    const [base] = await rulesFor('btn-danger')
    expect(base).toContain('var(--admin-danger)')
    const shortcuts = unoConfig.shortcuts as Record<string, string>
    expect(shortcuts['btn-danger']).not.toMatch(/\bred-\d/)
  })
})

// A tab reached with the keyboard shows its 2px focus ring at once. With every
// property animated, the outline grew from a 3px grey ring for 150 ms.
describe('tab-btn', () => {
  it('animates colours only, not the focus outline', async () => {
    const [base] = await rulesFor('tab-btn')
    const property = /transition-property:([^;}]+)/.exec(base ?? '')?.[1] ?? ''
    expect(property).not.toBe('')
    expect(property).not.toMatch(/\ball\b|outline/)
  })
})

// Disabled controls keep their colours instead of fading to half opacity, which
// made disabled selects unreadable in dark mode.
const disabledStyle = 'disabled:bg-admin-bg disabled:text-admin-muted disabled:cursor-not-allowed'

describe.each(['select-trigger', 'input-base'])('%s disabled state', shortcut => {
  const shortcuts = unoConfig.shortcuts as Record<string, string>
  const classes = shortcuts[shortcut]

  it('does not fade to half opacity when disabled', () => {
    expect(classes).not.toContain('disabled:opacity-50')
  })

  it('shows disabled controls in the admin background and muted text', () => {
    expect(classes).toContain(disabledStyle)
  })
})

interface CssRule {
  selector: string
  body: string
}

async function rulesForMarkup(markup: string): Promise<CssRule[]> {
  const uno = await createGenerator(unoConfig)
  const { css } = await uno.generate(markup, { preflights: false })
  const rules: CssRule[] = []
  for (const match of css.matchAll(/([^{}]+)\{([^}]*)\}/g))
    rules.push({ selector: (match[1] ?? '').trim(), body: match[2] ?? '' })
  return rules
}

describe('select-trigger hover and disabled rules', () => {
  it('applies hover styles only to enabled selects', async () => {
    const rules = await rulesForMarkup('<button class="select-trigger"></button>')
    const hoverRules = rules.filter(rule => rule.selector.includes(':hover'))
    expect(hoverRules.length).toBeGreaterThan(0)
    for (const rule of hoverRules)
      expect(rule.selector, rule.selector).toContain(':enabled')
  })

  it('sets no opacity on disabled selects', async () => {
    const rules = await rulesForMarkup('<button class="select-trigger"></button>')
    const disabledRules = rules.filter(rule => rule.selector.includes(':disabled'))
    expect(disabledRules.length).toBeGreaterThan(0)
    for (const rule of disabledRules)
      expect(rule.body, rule.selector).not.toMatch(/(^|;)\s*opacity:/)
  })
})

// Vue sources that set a disabled fade on a shared input or select class would
// bring back the faded text the shortcuts were changed to remove.
const vueSources = import.meta.glob('/src/**/*.vue', { query: '?raw', import: 'default', eager: true }) as Record<string, string>

describe('vue sources', () => {
  it('do not fade disabled input-base or select-trigger elements', () => {
    const offenders: string[] = []
    for (const [path, source] of Object.entries(vueSources))
      for (const match of source.matchAll(/class="([^"]*)"/g)) {
        const classes = match[1] ?? ''
        const shared = /\b(input-base|select-trigger)\b/.test(classes)
        if (shared && classes.includes('disabled:opacity-'))
          offenders.push(`${path}: ${classes}`)
      }
    expect(offenders).toEqual([])
  })
})
