import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import InheritIndicator from './InheritIndicator.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import type { SettingDescriptor } from './settings-registry'

const theme: SettingDescriptor = {
  key: 'theme', label: 'Theme', group: 'Appearance',
  scope: 'inheritable', kind: 'scalar', control: 'theme-picker',
  instanceField: 'default_theme', spaceField: 'theme',
}

function mountIndicator(override: string | null) {
  return mount(InheritIndicator, {
    props: { descriptor: theme, instanceDefault: 'codex', override, themes: ['codex', 'terminal'] },
    global: {
      stubs: {
        // Stub the control so we test the indicator's own behaviour, not SearchSelect.
        SettingControl: {
          props: ['descriptor', 'modelValue', 'themes'],
          template: '<input class="ctl" :value="modelValue" @input="$emit(\'update:modelValue\', $event.target.value)" />',
        },
      },
    },
  })
}

describe('InheritIndicator', () => {
  it('inheriting (null override): shows the Inherited line, no control, no Reset', () => {
    const w = mountIndicator(null)
    expect(w.get('[data-testid="inherit-line"]').text()).toContain('Inherited')
    expect(w.get('[data-testid="inherit-line"]').text()).toContain('codex')
    expect(w.find('.ctl').exists()).toBe(false)
    expect(w.find('[data-testid="inherit-reset"]').exists()).toBe(false)
  })

  it('turning the switch on emits an override seeded with the default', async () => {
    const w = mountIndicator(null)
    await w.get('[data-testid="inherit-switch"]').trigger('click')
    // Switching on takes ownership seeded from the default value.
    expect(w.emitted('update:override')!.at(-1)).toEqual(['codex'])
  })

  it('overriding (set override): shows the control, the default line, and Reset', () => {
    const w = mountIndicator('terminal')
    expect(w.find('.ctl').exists()).toBe(true)
    expect((w.get('.ctl').element as HTMLInputElement).value).toBe('terminal')
    expect(w.get('[data-testid="inherit-default"]').text()).toContain('Default: codex')
    expect(w.find('[data-testid="inherit-reset"]').exists()).toBe(true)
  })

  it('editing the control while overriding emits the new override value', async () => {
    const w = mountIndicator('terminal')
    await w.get('.ctl').setValue('codex')
    expect(w.emitted('update:override')!.at(-1)).toEqual(['codex'])
  })

  it('Reset emits an empty-string override (back to inherited)', async () => {
    const w = mountIndicator('terminal')
    await w.get('[data-testid="inherit-reset"]').trigger('click')
    expect(w.emitted('update:override')!.at(-1)).toEqual([''])
  })

  // Regression (found via MCP runtime check): when the INSTANCE DEFAULT is empty
  // — the common fresh-instance case — the switch must still engage and reveal
  // the control row so the user can pick a value. Previously `overriding` was
  // derived purely from isOverridden(value); the empty seed read as "unset" and
  // the switch silently reverted, making the setting impossible to override.
  it('can override even when the instance default is empty (switch engages, control appears)', async () => {
    const w = mount(InheritIndicator, {
      props: { descriptor: theme, instanceDefault: '', override: null, themes: ['codex', 'terminal'] },
      global: {
        stubs: {
          SettingControl: {
            props: ['descriptor', 'modelValue', 'themes'],
            template: '<input class="ctl" :value="modelValue" @input="$emit(\'update:modelValue\', $event.target.value)" />',
          },
        },
      },
    })
    expect(w.find('.ctl').exists()).toBe(false)            // starts inherited
    await w.get('[data-testid="inherit-switch"]').trigger('click')
    expect(w.find('.ctl').exists()).toBe(true)             // switch engaged → row 2 visible
    expect(w.find('[data-testid="inherit-reset"]').exists()).toBe(true)
  })
})
