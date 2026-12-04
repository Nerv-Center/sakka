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
