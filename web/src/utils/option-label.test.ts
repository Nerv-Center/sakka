import { describe, it, expect } from 'vitest'
import { optionLabel } from './option-label'

describe('optionLabel', () => {
  it('names the density options', () => {
    expect(optionLabel('compact')).toBe('Compact')
    expect(optionLabel('comfy')).toBe('Comfortable')
    expect(optionLabel('spacious')).toBe('Spacious')
  })

  it('names the system monospace font', () => {
    expect(optionLabel('ui-monospace')).toBe('Monospace')
  })

  it('capitalises the first letter of any other value and keeps the rest', () => {
    expect(optionLabel('system-ui')).toBe('System-ui')
    expect(optionLabel('IBM Plex Sans')).toBe('IBM Plex Sans')
    expect(optionLabel('700')).toBe('700')
    expect(optionLabel('')).toBe('')
  })
})
