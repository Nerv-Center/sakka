import { describe, it, expect } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { EDITORS } from '.'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// Every component the server's registry has (engine/src/api/components.rs).
// A component without an editor opens a blank page with no controls.
const SERVER_COMPONENTS = ['spoiler', 'carousel', 'compare', 'figure', 'cards', 'shape', 'buttons']

async function emittedSettings(name: string): Promise<Record<string, string[]>> {
  const editor = EDITORS[name]!
  const settings: Record<string, string[]> = {}
  for (const group of editor.groups) {
    const w = mount(editor.component, { props: { config: {}, activeGroup: group.key, theme: 'vanilla-base' } })
    await flushPromises()
    for (const button of w.findAll('button')) await button.trigger('click')
    for (const [key, value] of (w.emitted('update') ?? []) as [string, string][]) {
      ;(settings[key] ??= []).push(value)
    }
  }
  return settings
}

function injected(name: string, config: Record<string, string>): Record<string, string> {
  const vars: Record<string, string> = {}
  EDITORS[name]!.syncPreview(config, () => {}, (varName, value) => { vars[varName] = value })
  return vars
}

describe('component editors', () => {
  it('has an editor with controls for every server component', () => {
    for (const name of SERVER_COMPONENTS) {
      expect(EDITORS[name], name).toBeDefined()
      expect(EDITORS[name]!.groups.length, name).toBeGreaterThan(0)
    }
  })

  it('offers the Shape presets the server accepts', async () => {
    expect(await emittedSettings('shape')).toEqual({ preset: ['sharp', 'soft', 'rounded'] })
  })

  it('offers the Buttons depths and borders the server accepts', async () => {
    expect(await emittedSettings('buttons')).toEqual({
      depth: ['flat', 'subtle', 'raised'],
      borders: ['none', 'hairline', 'visible'],
    })
  })

  it('previews a Shape preset with the radius scale the build writes', () => {
    expect(injected('shape', { preset: 'rounded' })).toEqual({
      '--radius': '0.75rem', '--radius-sm': '0.375rem', '--radius-lg': '1rem',
    })
  })

  it('previews Buttons settings with the values the build writes', () => {
    expect(injected('buttons', { depth: 'raised', borders: 'none' })).toEqual({
      '--btn-shadow': '0 2px 4px rgb(0 0 0 / 12%)', '--btn-border': 'none',
    })
  })
})
