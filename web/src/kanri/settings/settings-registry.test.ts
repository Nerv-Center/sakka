import { describe, it, expect } from 'vitest'
import {
  SETTINGS_REGISTRY,
  scopeApplies,
  effectiveValue,
  isOverridden,
  type SettingDescriptor,
} from './settings-registry'

describe('SETTINGS_REGISTRY shape', () => {
  it('has unique keys', () => {
    const keys = SETTINGS_REGISTRY.map(d => d.key)
    expect(new Set(keys).size).toBe(keys.length)
  })

  it('the v1 inheritable set is exactly theme, default_visibility, default_license', () => {
    const inh = SETTINGS_REGISTRY.filter(d => d.scope === 'inheritable').map(d => d.key).sort()
    expect(inh).toEqual(['default_license', 'default_visibility', 'theme'])
  })

  it('every inheritable descriptor declares both instanceField and spaceField', () => {
    for (const d of SETTINGS_REGISTRY.filter(d => d.scope === 'inheritable')) {
      expect(d.instanceField, `${d.key} instanceField`).toBeTruthy()
      expect(d.spaceField, `${d.key} spaceField`).toBeTruthy()
    }
  })

  it('layout is NOT in the registry (excluded from v1 inheritable set)', () => {
    expect(SETTINGS_REGISTRY.some(d => d.key === 'layout')).toBe(false)
  })
})

describe('scopeApplies', () => {
  const instanceOnly: SettingDescriptor = {
    key: 'smtp_host', label: 'SMTP host', group: 'Integrations',
    scope: 'instance', kind: 'scalar', control: 'text',
  }
  const spaceOnly: SettingDescriptor = {
    key: 'name', label: 'Name', group: 'Identity',
    scope: 'space', kind: 'scalar', control: 'text',
  }
  const inheritable: SettingDescriptor = {
    key: 'theme', label: 'Theme', group: 'Appearance',
    scope: 'inheritable', kind: 'scalar', control: 'theme-picker',
    instanceField: 'default_theme', spaceField: 'theme',
  }

  it('instance scope (null) shows instance + inheritable, hides space-only', () => {
    const at = scopeApplies(null)
    expect(at(instanceOnly)).toBe(true)
    expect(at(inheritable)).toBe(true)
    expect(at(spaceOnly)).toBe(false)
  })

  it('space scope (non-null) shows space + inheritable, hides instance-only', () => {
    const at = scopeApplies('alpha')
    expect(at(spaceOnly)).toBe(true)
    expect(at(inheritable)).toBe(true)
    expect(at(instanceOnly)).toBe(false)
  })
})

describe('effectiveValue / isOverridden (inheritable)', () => {
  const theme: SettingDescriptor = {
    key: 'theme', label: 'Theme', group: 'Appearance',
    scope: 'inheritable', kind: 'scalar', control: 'theme-picker',
    instanceField: 'default_theme', spaceField: 'theme',
  }

  it('null override → inherits the instance default; not overridden', () => {
    expect(effectiveValue(theme, 'codex', null)).toBe('codex')
    expect(isOverridden(theme, null)).toBe(false)
  })

  it('empty-string override → inherits (treated as unset); not overridden', () => {
    expect(effectiveValue(theme, 'codex', '')).toBe('codex')
    expect(isOverridden(theme, '')).toBe(false)
  })

  it('set override → uses the override; overridden', () => {
    expect(effectiveValue(theme, 'codex', 'terminal')).toBe('terminal')
    expect(isOverridden(theme, 'terminal')).toBe(true)
  })
})
