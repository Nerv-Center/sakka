import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { describe, expect, it } from 'vitest'

describe('theme controls in an opaque preview', () => {
  it('renders and toggles when browser storage is unavailable', () => {
    const attributes = new Map<string, string>()
    let toggle: (() => void) | undefined
    const context = {
      document: {
        documentElement: {
          setAttribute: (key: string, value: string) => attributes.set(key, value),
          getAttribute: (key: string) => attributes.get(key),
        },
        getElementById: () => ({ addEventListener: (_: string, callback: () => void) => { toggle = callback } }),
        querySelector: () => null,
      },
      window: { matchMedia: () => ({ matches: true }) },
      get localStorage(): never { throw new Error('Storage blocked by sandbox') },
    }
    for (const file of ['theme-init.js', 'theme.js']) {
      const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static', file), 'utf8')
      expect(() => runInNewContext(source, context)).not.toThrow()
    }
    expect(() => toggle?.()).not.toThrow()
    expect(attributes.get('data-theme')).toBe('light')
  })
})
