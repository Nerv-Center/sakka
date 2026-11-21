import { describe, expect, it } from 'vitest'
import { formatFileSize } from './file-size'

describe('formatFileSize', () => {
  it('formats sizes', () => {
    expect(formatFileSize(2048, 'en')).toBe('2 kB')
    expect(formatFileSize(1_500_000, 'en')).toBe('1.5 MB')
    expect(formatFileSize(999, 'en')).toBe(new Intl.NumberFormat('en', { style: 'unit', unit: 'byte', unitDisplay: 'short' }).format(999))
    expect(formatFileSize(999_960, 'en')).toBe('1 MB')
  })
  it('keeps one decimal at most and follows the locale', () => {
    expect(formatFileSize(1_234, 'en')).toBe('1.2 kB')
    expect(formatFileSize(1_500_000, 'de')).toBe('1,5 MB')
  })
})
